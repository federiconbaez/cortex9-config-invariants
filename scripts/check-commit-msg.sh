#!/usr/bin/env bash
# Valida el formato de mensaje de commit (REGLAS #3 del lote).
# Uso: check-commit-msg.sh <archivo-con-el-mensaje>. Sale con 0 si cumple.
#
#   type(scope): titulo            <- a lo sumo 72 caracteres
#   <linea en blanco>
#   [cuerpo libre opcional]
#   Cambios:
#   - item (al menos uno)
#   Problemas detectados:
#   - item (al menos uno)
#   Ref: CX9-<n>                   <- ultima linea no vacia
set -euo pipefail
file="${1:?uso: check-commit-msg.sh <archivo>}"
types='feat|fix|docs|test|refactor|chore|ci|perf|build'
fail() { echo "commit-msg: $*" >&2; exit 1; }

mapfile -t lines < <(grep -v '^#' "$file" | sed -e 's/[[:space:]]*$//')
while [ "${#lines[@]}" -gt 0 ] && [ -z "${lines[${#lines[@]}-1]}" ]; do
  unset 'lines[${#lines[@]}-1]'
done
n="${#lines[@]}"
[ "$n" -ge 6 ] || fail "mensaje demasiado corto: faltan secciones"

[[ "${lines[0]}" =~ ^($types)\([a-z0-9-]+\):\ [^[:space:]].*$ ]] \
  || fail "la primera linea debe ser 'type(scope): titulo' con type en {$types}"
[ "${#lines[0]}" -le 72 ] || fail "el titulo supera 72 caracteres"
[ -z "${lines[1]}" ] || fail "la segunda linea debe estar en blanco"
[[ "${lines[n-1]}" =~ ^Ref:\ CX9-[0-9]+$ ]] || fail "la ultima linea debe ser 'Ref: CX9-<n>'"

idx_c=-1; idx_p=-1
for i in "${!lines[@]}"; do
  [ "$i" -ge 2 ] || continue
  if [ "${lines[i]}" = "Cambios:" ] && [ "$idx_c" -lt 0 ]; then idx_c=$i; fi
  if [ "${lines[i]}" = "Problemas detectados:" ] && [ "$idx_p" -lt 0 ]; then idx_p=$i; fi
done
[ "$idx_c" -ge 0 ] || fail "falta la seccion 'Cambios:'"
[ "$idx_p" -ge 0 ] || fail "falta la seccion 'Problemas detectados:'"
[ "$idx_c" -lt "$idx_p" ] || fail "'Cambios:' debe ir antes que 'Problemas detectados:'"

has_bullet() {
  local k
  for ((k = $1 + 1; k < $2; k++)); do
    [[ "${lines[k]}" =~ ^-\ [^[:space:]] ]] && return 0
  done
  return 1
}
has_bullet "$idx_c" "$idx_p" || fail "'Cambios:' necesita al menos un item '- ...'"
has_bullet "$idx_p" $((n-1)) || fail "'Problemas detectados:' necesita al menos un item '- ...'"

body="$(printf '%s\n' "${lines[@]}")"
if grep -Eiq '(claude|anthropic|chatgpt|openai|gpt-?[0-9]|copilot|gemini|grok|cursor|language model|llm|chatbot|\bbot\b|ai[- ]generated|ai[- ]assisted|generated (by|with)|made with)' <<<"$body" \
   || grep -Eq '(^|[^[:alnum:]])(AI|IA)([^[:alnum:]]|$)' <<<"$body"; then
  fail "el mensaje menciona IA o bots, no esta permitido"
fi
if grep -Eiq '^(co-authored-by|signed-off-by|generated-by|reviewed-by|change-id|license)[[:space:]]*:' <<<"$body"; then
  fail "no se permiten trailers ni lineas de licencia"
fi
exit 0
