# cortex9-config-invariants

Verificador de **invariantes numéricas entre archivos de configuración** (YAML, TOML y JSON).
Sirve para reglas como `retries * (perTryTimeout + backoff) < timeout del gateway` o
`replicas * memoria <= cuota`, que cruzan archivos distintos y que ningún schema valida.
Cuando una regla falla, o puede fallar dentro de los rangos permitidos, devuelve el
**contraejemplo mínimo**: el punto más cercano a los valores actuales.

```bash
cargo install --locked --git https://github.com/federiconbaez/cortex9-config-invariants cx9-config-invariants
cx9-config-invariants check reglas.cx9          # salida para humanos
cx9-config-invariants check reglas.cx9 --json   # salida para máquinas
```

Códigos de salida: `0` todo bien · `1` alguna invariante `at-risk` o `violated` · `2` error de
uso, de reglas o de configuración. Así se puede usar directo como paso de CI.

## Ejemplo

`reglas.cx9`:

```text
file app = "app.yaml"
file pg  = "postgresql.json"
var app:database.pool.maxOpen in 3..60
invariant pool-total-entra-en-postgres:
    app:replicas * app:database.pool.maxOpen + pg:superuser_reserved_connections
      <= pg:max_connections
```

Con `replicas: 3`, `maxOpen: 33`, `superuser_reserved_connections: 5` y `max_connections: 100`
(caso `examples/cases/23-db-pool-v2`), la salida es la siguiente:

```text
[!!] violated  pool-total-entra-en-postgres (línea 4)
      app:replicas * app:database.pool.maxOpen + pg:superuser_reserved_connections <= pg:max_connections
      contraejemplo (distancia 0): valores actuales
        app:replicas = 3, app:database.pool.maxOpen = 33, pg:superuser_reserved_connections = 5, pg:max_connections = 100
        izquierda = 104, derecha = 100
      reparación mínima (distancia 2): app:database.pool.maxOpen 33 -> 31
```

## El lenguaje

- `file alias = "ruta"`: la ruta es relativa al archivo de reglas, y el formato sale de la
  extensión (`.yaml`/`.yml`, `.toml`, `.json`). Un YAML con varios documentos se ve como lista.
- `var alias:ruta in lo..hi`: ese valor puede tomar cualquier entero del rango. Es lo que el
  equipo puede cambiar sin avisar (réplicas, tamaños de pool, reintentos).
- `invariant nombre: cmp and cmp ...`, con `< <= > >= ==` y aritmética `+ - * /` sobre
  literales y rutas (`a:spec.containers[0].limits."cpu.max"`).
- `bytes(...)` convierte cantidades de Kubernetes (`768Mi`, `2G`, `500m`), y `ms(...)` convierte
  duraciones de Go (`1m30s`, `250ms`).
- Las líneas que empiezan con espacio continúan la anterior. `#` inicia un comentario.

## Mecanismo

Cada invariante se baja a una forma lineal exacta `Σ cᵢ·xᵢ + k ⋈ 0`, con aritmética racional en
`i128` y sin flotantes: las constantes se pliegan y las `var` quedan como incógnitas. Si una
cláusula multiplica dos `var`, el resultado es `NonLinear`. A cada cláusula le busca el punto
entero de la caja `∏[loᵢ, hiᵢ]` que la **rompe** y está más cerca, en norma L1, de los valores
actuales.

- **Solver exacto (greedy):** para romper `L(x) ⋈ 0` hay que cubrir un déficit `D`. Cada unidad
  de cambio en `xᵢ` cuesta 1 y gana `|cᵢ|`, así que el óptimo mueve primero las variables de
  mayor `|cᵢ|`. Esto es un intercambio estándar, y el desempate por nombre de variable lo hace
  determinista. El costo es `O(n log n)` por cláusula.
- **Estados:** `holds` si vale y no tiene `var`; `proven` si ningún punto de la caja la rompe;
  `at-risk` si vale hoy pero algún punto permitido la rompe (y muestra el más cercano);
  `violated` si falla con los valores actuales. Para `violated` con una sola cláusula de
  desigualdad, el mismo solver calcula la **reparación mínima**: el punto más cercano que la
  cumple.
- **Oráculo:** `BruteForceSolver` enumera la caja completa (hasta 2 000 000 de puntos) y
  `scripts/gen_cases.py` es un oráculo independiente en Python con `fractions`. Ninguno de los
  dos comparte código con el solver greedy.

## Puertos y adaptadores

```text
                 ┌──────────────────────── app (CLI: check, demo) ───────────────────────┐
                 │                                                                       │
  YAML/TOML/JSON │  ConfigSource ──► domain: parse_rules → lower → analyze ──► Report   │ texto / JSON
  ───────────────┼─► FsConfigSource                     │                      Human    ├──────────────►
  (tests)        │   MemConfigSource                    ▼                      Json     │
                 │                              Solver (puerto)                         │
                 │                      GreedyBoxSolver · BruteForceSolver              │
                 │                              Rng: SplitMix64 (demo)                  │
                 └───────────────────────────────────────────────────────────────────────┘
```

- `crates/domain`: número racional, valores, unidades, parser del DSL, linealización, solver y
  análisis. No hace I/O, no tiene dependencias de producción y no ve los adaptadores.
- `crates/ports`: los traits `ConfigSource`, `Solver`, `Report` y `Rng`.
- `crates/adapters`: los parsers de YAML, TOML y JSON normalizados a un solo `Value`, los dos
  solvers, los dos reportes y SplitMix64.
- `crates/app`: el binario `cx9-config-invariants`.
- `crates/arch`: tests que leen los `Cargo.toml` y los fuentes, y fallan si el dominio o los
  puertos dependen de algo prohibido o hacen I/O. Corren en CI con `cargo test`.

El contrato completo (invariantes I1–I6, errores y criterios) está en [CONTRACT.md](CONTRACT.md).

## Demo reproducible

```bash
make demo        # = cx9-config-invariants demo --seed 519
make cases       # regenera examples/cases con el oráculo Python (el CI verifica que no cambie nada)
```

La demo corre dos chequeos:

1. Los **30 casos** de `examples/cases/` (10 escenarios: cuota de k8s, presupuesto de reintentos,
   pool de base de datos, retención de logs, capacidad de borde, puertos, heap de JVM, Kafka,
   TTL de CDN y cuota de CPU; 3 variantes cada uno). Para cada uno compara el estado, el costo
   del contraejemplo, que el punto devuelto esté entre los puntos mínimos y el tipo de
   reparación contra `expected.json`.
2. **500 problemas lineales aleatorios** (semilla 519): el costo del greedy debe ser igual al
   de la fuerza bruta en todos.

## Números medidos

Corrida local del 04/12/2026 (ART), Rust 1.100.1. El CI repite todos estos chequeos.

| Qué | Resultado |
|---|---|
| Casos de aceptación (A1) | **30/30** correctos, 36 invariantes comparadas (8 proven, 4 holds, 13 at-risk, 11 violated) |
| Greedy vs fuerza bruta (A2) | **500/500** con el mismo costo, 353 con solución |
| Tests | 106 (dominio 65 con propiedades y fuzz del parser, contratos de puertos 7, adaptadores 12, app 14, capas 5, puertos 3) |
| Cobertura (cargo-llvm-cov 0.9.3) | 99.00 % de líneas y 97.01 % de regiones; el CI falla con menos de 95 % de líneas |
| Mutación del dominio (cargo-mutants 27.1.0) | 410 mutantes: 376 atrapados, 13 por timeout (cuentan como detectados), 21 inviables y 0 vivos. Eficacia del 100 %; el CI falla con menos de 98 % |

## Límites

- Las `var` son enteras. Un valor no entero solo puede aparecer como constante.
- Solo hay aritmética lineal en las `var`: `var * var` da `NonLinear`. No hay `min`, `max` ni
  condicionales.
- El contraejemplo es mínimo **por cláusula**. En una invariante con varias cláusulas (`and`),
  basta con romper una, y se informa la de menor costo. La reparación mínima solo se calcula
  con una cláusula de desigualdad; para `==` o para varias cláusulas se informa como no
  calculada, y si ningún valor de los rangos la cumple, como imposible.
- `bytes()` y `ms()` no se pueden aplicar a una ruta declarada como `var` (`UnitOnVar`).
- Las rutas son estáticas: no hay comodines (`containers[*]`).
- `BruteForceSolver` es exponencial y solo sirve como oráculo con cajas chicas.
