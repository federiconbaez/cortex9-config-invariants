#!/usr/bin/env bash
# Activa los hooks versionados de .githooks/ en este clon.
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"
git config core.hooksPath .githooks
chmod +x .githooks/* scripts/*.sh
echo "hooks activados: core.hooksPath=.githooks"
