# CONTRACT — cortex9-config-invariants

Ref: CX9-519 · Rust estable (edición 2021) · binario `cx9-config-invariants`

## 1. Propósito

Verificar restricciones numéricas **entre** archivos de configuración
(`timeout del cliente < timeout del servidor`, `réplicas × memoria ≤ cuota`)
que hoy no chequea nadie, y cuando fallan o pueden fallar, devolver un
**contraejemplo mínimo**: la asignación más cercana a los valores actuales que
rompe la regla.

## 2. Alcance

- Archivos YAML, TOML y JSON, referenciados con un alias desde un archivo de
  reglas (`.cx9`).
- DSL de reglas: `file`, `var` (rango entero de un valor ajustable, por ejemplo
  el máximo del HPA o un override por variable de entorno) e `invariant`
  (conjunción con `and` de comparaciones `< <= > >= ==` entre expresiones
  aritméticas `+ - * /`).
- Unidades: `bytes(...)` entiende cantidades estilo Kubernetes (`512Mi`, `2G`)
  y `ms(...)` duraciones estilo Go (`1m30s`, `250ms`).
- Aritmética racional exacta: no hay redondeo de punto flotante.
- Para cada invariante un estado:
  - `proven`: vale para todos los valores permitidos de las `var`.
  - `holds`: vale con los valores actuales y no hay `var` involucradas.
  - `at-risk`: vale hoy, pero existe una asignación permitida que la rompe; se
    devuelve la de menor distancia L1 a los valores actuales.
  - `violated`: falla con los valores actuales (contraejemplo de distancia 0).
    Si la invariante tiene una sola comparación de desigualdad y hay `var`, se
    agrega la **reparación mínima**: el menor cambio L1 que la vuelve a cumplir.
- Salida humana o `--json`; códigos de salida 0 (todo `proven`/`holds`),
  1 (algún `at-risk` o `violated`), 2 (error de uso, de reglas o de configuración).

## 3. No-objetivos

- Restricciones no lineales en las `var` (producto de dos `var`, división por
  una `var`): se rechazan con `NonLinear`, no se aproximan.
- Disyunciones (`or`) y `!=`.
- Reparación de invariantes con varias comparaciones o con `==`: se informa que
  no se calculó, no se inventa.
- Plantillas (Helm, Jsonnet): se verifican los archivos ya renderizados.

## 4. Invariantes del sistema

- **I1 Correctitud:** todo contraejemplo informado rompe la invariante al
  evaluarla con aritmética exacta, y respeta los rangos de las `var`.
- **I2 Minimalidad:** ningún punto permitido más cercano (L1) a los valores
  actuales rompe la invariante.
- **I3 Completitud:** `proven` solo si ningún punto del rango la rompe.
- **I4 Reparación:** la reparación cumple la invariante, respeta los rangos y
  es de distancia mínima.
- **I5 Determinismo:** mismas entradas, misma salida byte a byte (desempate por
  coeficiente y luego por nombre de la referencia).
- **I6 Dominio puro:** el crate `domain` no hace I/O ni depende de otras capas;
  lo verifica `crates/arch`.

## 5. Errores

| Error | Cuándo ocurre | Qué hace quien llama |
|-------|---------------|----------------------|
| `RuleSyntax{line, col, msg}` | el archivo de reglas no parsea | corregir la línea indicada |
| `UnknownAlias` | se usa un alias sin `file` | declarar el archivo |
| `MissingKey{path}` | la ruta no existe en la configuración | corregir la ruta o la config |
| `NotANumber{path}` | el valor no es número (o no se pudo convertir con `bytes`/`ms`) | usar la función de unidad correcta |
| `NonLinear` | producto o división entre términos con `var` | reescribir la regla |
| `VarNotInteger` / `VarOutOfRange` | el valor actual de una `var` no es entero o está fuera del rango | corregir la config o el rango |
| `UnitOnVar` | `bytes()`/`ms()` aplicado a una ruta declarada como `var` | sacar la unidad de la regla o usar un valor sin unidad |
| `SearchLimit(n)` | el oráculo de fuerza bruta superaría `n` puntos | achicar los rangos (solo afecta a `BruteForceSolver`) |
| `DivisionByZero`, `Overflow` | aritmética imposible o fuera de `i128` | revisar la regla |
| `ConfigLoad{alias, msg}` | archivo ilegible o con sintaxis inválida | revisar el archivo |

## 6. Puertos

| Puerto | Firma | Garantías | Adapters |
|--------|-------|-----------|----------|
| `ConfigSource` | `load(path) -> Result<Value, ConfigLoadError>` | árbol normalizado igual para YAML, TOML y JSON | `FsConfigSource` (YAML/TOML/JSON por extensión), `MemConfigSource` |
| `Solver` | `min_violation(&Problem) -> Option<Assignment>` | I1–I3 | `GreedyBoxSolver` (exacto), `BruteForceSolver` (oráculo para cajas chicas) |
| `Report` | `render(&[Outcome]) -> String` | determinista | `HumanReport`, `JsonReport` |
| `Rng` | `next_u64()` | determinista por semilla | `SplitMix64` (instancias aleatorias de la demo) |

Los adapters de un mismo puerto pasan la misma suite de contrato.

## 7. Criterios de aceptación

- [ ] **A1** 30 casos en `examples/cases/`: estado y costo del contraejemplo
  coinciden con `expected.json`, calculado por un oráculo independiente en
  Python que enumera la caja completa — `make demo`.
- [ ] **A2** 500 instancias lineales aleatorias (semilla 519): el costo del
  `GreedyBoxSolver` es igual al del `BruteForceSolver` en todas — `make demo`.
- [ ] **A3** I1–I4 como propiedades (proptest) — `cargo test`.
- [ ] **A4** Dominio puro — test `crates/arch`.
- [ ] **A5** El parser del DSL y los de unidades no entran en pánico con
  ninguna entrada — fuzz con proptest.

## 8. Límites conocidos

- Las `var` son enteras; los valores no enteros solo pueden ser constantes.
- `BruteForceSolver` es exponencial: solo sirve como oráculo con cajas chicas.
