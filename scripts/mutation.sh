#!/usr/bin/env bash
# Gate de mutación: corre cargo-mutants sobre el dominio y falla si la
# eficacia (atrapados + timeouts) / (atrapados + vivos + timeouts) queda por
# debajo de MIN_EFFICACY. Los mutantes que no compilan no cuentan.
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"
min="${MIN_EFFICACY:?falta MIN_EFFICACY}"
jobs="${JOBS:-2}"
cargo mutants -p cfginv-domain --no-shuffle -j "$jobs" --timeout 120 || true
python3 - "$min" <<'PY'
import json, sys
o = json.load(open("mutants.out/outcomes.json"))
c = {k: o.get(k, 0) for k in ("caught", "missed", "timeout", "unviable")}
den = c["caught"] + c["missed"] + c["timeout"]
eff = 100.0 * (c["caught"] + c["timeout"]) / den if den else 0.0
print(f"mutantes: {c} eficacia={eff:.1f}% minimo={sys.argv[1]}%")
if eff < float(sys.argv[1]):
    print("missed:")
    print(open("mutants.out/missed.txt").read())
    sys.exit(1)
PY
