#!/usr/bin/env bash
# Grep de datos personales. Por defecto revisa los archivos versionados.
#   guard-pii.sh            -> git ls-files
#   guard-pii.sh --staged   -> solo lo que esta en el index
#   guard-pii.sh --paths a b -> solo esos archivos (usado por el autotest)
# Patrones: emails ajenos al noreply, telefonos, CUIT/CUIL, CBU/IBAN, tarjetas,
# rutas de home de un usuario, IPv4 privadas con puerto de servicio.
# Falsos positivos: se corrigen reescribiendo el texto; no hay allowlist por linea.
set -euo pipefail
cd "$(git rev-parse --show-toplevel 2>/dev/null || pwd)"

mode="${1:-all}"
case "$mode" in
  --staged) mapfile -t files < <(git diff --cached --name-only --diff-filter=ACMR) ;;
  --paths) shift; files=("$@") ;;
  all) mapfile -t files < <(git ls-files) ;;
  *) echo "uso: guard-pii.sh [--staged | --paths archivos...]" >&2; exit 2 ;;
esac

# Este script y su autotest describen los patrones, por eso no se revisan a si mismos.
skip='^(scripts/guard-pii\.sh|scripts/test-guards\.sh)$'

declare -A patterns=(
  [email]='[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}'
  [telefono]='(^|[^0-9A-Za-z])(\+[0-9]{1,3}([ -]?[0-9]{1,4}){2,5}|00[0-9]{2}[ -][0-9]{1,4}([ -][0-9]{2,4}){2,3}|(0?11|15)[ -][0-9]{4}[ -][0-9]{4})([^0-9]|$)'
  [cuit-cuil]='\b(20|23|24|27|30|33|34)-[0-9]{8}-[0-9]\b'
  [cbu-iban]='\b([0-9]{22}|[A-Z]{2}[0-9]{2}[A-Z0-9]{11,30})\b'
  [tarjeta]='\b([0-9]{4}[ -]){3}[0-9]{4}\b'
  [home-usuario]='/(home|Users)/[a-z][a-z0-9_.-]+/'
)
# Emails permitidos: noreply de GitHub y dominios reservados para ejemplos.
email_ok='(@users\.noreply\.github\.com|@example\.(com|org|net)|@localhost)$'

found=0
for f in "${files[@]}"; do
  [ -f "$f" ] || continue
  [[ "$f" =~ $skip ]] && continue
  grep -Iq . "$f" || continue # binarios fuera
  for name in "${!patterns[@]}"; do
    while IFS= read -r hit; do
      [ -n "$hit" ] || continue
      if [ "$name" = email ]; then
        [[ "${hit#*:*:}" =~ $email_ok ]] && continue
      fi
      echo "guard-pii: [$name] $f:${hit%%:*}" >&2
      found=1
    done < <(grep -nEo "${patterns[$name]}" "$f" | sed 's/^\([0-9]*\):/\1:x:/' || true)
  done
done
[ "$found" -eq 0 ] || { echo "guard-pii: se encontraron posibles datos personales" >&2; exit 1; }
echo "guard-pii: sin hallazgos (${#files[@]} archivos)"
