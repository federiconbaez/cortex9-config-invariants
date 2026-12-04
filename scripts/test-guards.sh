#!/usr/bin/env bash
# Autotest de los guards: aceptan lo correcto y rechazan lo incorrecto.
# Los valores sensibles de prueba se arman en tiempo de ejecucion.
set -uo pipefail
cd "$(git rev-parse --show-toplevel)"
tmp="$(mktemp -d)"; trap 'rm -rf "$tmp"' EXIT
pass=0; fail=0
ok()  { pass=$((pass + 1)); }
bad() { fail=$((fail + 1)); echo "FALLO: $1" >&2; }

msg() {
  local title="${1:-feat(core): agrega algo}" cambios="${2:-- cambio uno}" prob="${3:-- problema uno}" ref="${4:-Ref: CX9-519}"
  printf '%s\n\nCuerpo libre.\n\nCambios:\n%s\nProblemas detectados:\n%s\n%s\n' "$title" "$cambios" "$prob" "$ref"
}
expect_commit() {
  printf '%s' "$3" > "$tmp/m"
  scripts/check-commit-msg.sh "$tmp/m" >/dev/null 2>&1; local rc=$?
  { [ "$rc" -eq "$1" ] && ok; } || bad "commit-msg '$2' devolvio $rc, esperado $1"
}
expect_commit 0 "mensaje valido" "$(msg)"
expect_commit 0 "scope con guion" "$(msg 'fix(cli-json): corrige la salida')"
expect_commit 1 "tipo invalido" "$(msg 'feature(core): algo')"
expect_commit 1 "sin scope" "$(msg 'feat: algo')"
expect_commit 1 "scope con barra" "$(msg 'feat(a/b): algo')"
expect_commit 1 "Ref mal formada" "$(msg '' '' '' 'Ref: CX9-')"
expect_commit 1 "Ref que no es la ultima linea" "$(msg)
License: Apache-2.0"
expect_commit 1 "Cambios sin items" "$(msg '' 'sin guion')"
expect_commit 1 "Problemas sin items" "$(msg '' '' 'sin guion')"
expect_commit 1 "secciones invertidas" "$(printf 'feat(core): algo\n\nProblemas detectados:\n- a\nCambios:\n- b\nRef: CX9-1\n')"
expect_commit 1 "trailer" "$(msg '' '- ok
Signed-off-by: X Y <x@y.z>')"
expect_commit 1 "mencion de IA" "$(msg '' '- escrito con AI')"
expect_commit 1 "mencion de modelo" "$(msg '' '- generado por ChatGPT')"
expect_commit 1 "titulo largo" "$(msg "feat(core): $(printf 'x%.0s' $(seq 1 70))")"
expect_commit 0 "palabras con 'ai'" "$(msg '' '- maintain paid said')"

pii_case() {
  printf '%s\n' "$3" > "$tmp/f.txt"
  scripts/guard-pii.sh --paths "$tmp/f.txt" >/dev/null 2>&1; local rc=$?
  { [ "$rc" -eq "$1" ] && ok; } || bad "guard-pii '$2' devolvio $rc, esperado $1"
}
at='@'
pii_case 1 "email personal" "contacto: persona${at}empresa.com.ar"
pii_case 0 "email noreply" "autor: 1234+user${at}users.noreply.github.com"
pii_case 0 "email de ejemplo" "contacto: nombre${at}example.com"
pii_case 1 "telefono" "tel: +54 9 11 5555 1234"
pii_case 1 "CUIT" "cuit 20-12345678-9"
pii_case 1 "tarjeta" "tarjeta 4111 1111 1111 1111"
pii_case 1 "ruta home" "ruta /home/usuario/proyecto/x"
pii_case 0 "texto inocuo" "Ref: CX9-519, version 1.2.3"

if command -v gitleaks >/dev/null 2>&1; then
  mkdir "$tmp/leak"
  printf 'password = "%s"\n' "$(printf 'aZ9%.0s' $(seq 1 6))" > "$tmp/leak/cfg.txt"
  gitleaks dir "$tmp/leak" --no-banner -c .gitleaks.toml >/dev/null 2>&1; rc=$?
  { [ "$rc" -ne 0 ] && ok; } || bad "gitleaks no detecto un secreto literal"
else
  bad "gitleaks no esta instalado"
fi
echo "guards: $pass casos ok, $fail fallos"
[ "$fail" -eq 0 ]
