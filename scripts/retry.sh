#!/usr/bin/env bash
# Reintenta un comando hasta N veces con espera creciente (para descargas de Maven).
# Uso: retry.sh <intentos> <comando...>
set -uo pipefail
tries="${1:?uso: retry.sh <intentos> <comando...>}"; shift
for ((i = 1; i <= tries; i++)); do
  "$@" && exit 0
  code=$?
  echo "retry: intento $i/$tries fallo con codigo $code" >&2
  [ "$i" -lt "$tries" ] && sleep $((i * 10))
done
exit 1
