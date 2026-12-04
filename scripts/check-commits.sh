#!/usr/bin/env bash
# Verifica identidad y formato de los commits de un rango (BASE..HEAD).
set -euo pipefail
range="${1:?uso: check-commits.sh BASE..HEAD}"
want="Federico Nicolas Baez Rizzo|43962066+federiconbaez@users.noreply.github.com"
status=0
for sha in $(git rev-list --reverse "$range"); do
  ident="$(git log -1 --format='%an|%ae' "$sha")"
  committer="$(git log -1 --format='%cn|%ce' "$sha")"
  msg="$(git log -1 --format=%B "$sha")"
  [[ "$ident" == "$want" && "$committer" == "$want" ]] || { echo "::error::$sha identidad $ident / $committer"; status=1; }
  head -1 <<<"$msg" | grep -Eq '^(feat|fix|docs|test|refactor|chore|ci|perf|build)(\([a-z0-9-]+\))?: .{3,72}$' || { echo "::error::$sha título inválido"; status=1; }
  for k in 'Cambios:' 'Problemas detectados:' 'Ref: CX9-'; do
    grep -q "^$k" <<<"$msg" || { echo "::error::$sha falta '$k'"; status=1; }
  done
  grep -Eiq 'co-authored-by|signed-off-by' <<<"$msg" && { echo "::error::$sha trailer prohibido"; status=1; }
done
exit $status
