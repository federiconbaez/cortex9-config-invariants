#!/usr/bin/env python3
"""Genera los 30 casos de aceptación en examples/cases/ con su expected.json.

El resultado esperado lo calcula este script por su cuenta: modela cada
invariante con aritmética exacta (fractions.Fraction) y recorre la caja
completa de las `var` para encontrar el estado, el costo mínimo y todos los
puntos mínimos. No comparte código con la implementación en Rust, así que
sirve de oráculo independiente.

Uso: python3 scripts/gen_cases.py [--seed 519] [--out examples/cases]
"""

from __future__ import annotations

import argparse
import itertools
import json
import random
import shutil
from dataclasses import dataclass, field
from fractions import Fraction as F
from pathlib import Path
from typing import Callable

BIN = {"Ki": 2**10, "Mi": 2**20, "Gi": 2**30, "Ti": 2**40}
DEC = {"k": 10**3, "M": 10**6, "G": 10**9}


def b(text: str) -> F:
    """Bytes de una cantidad tipo Kubernetes."""
    for suf, mult in {**BIN, **DEC}.items():
        if text.endswith(suf):
            return F(text[: -len(suf)]) * mult
    return F(text)


def ms(text: str) -> F:
    """Milisegundos de una duración tipo Go (subconjunto usado por los casos)."""
    units = [("ms", F(1)), ("h", F(3_600_000)), ("m", F(60_000)), ("s", F(1000))]
    total, rest = F(0), text
    while rest:
        i = 0
        while i < len(rest) and (rest[i].isdigit() or rest[i] == "."):
            i += 1
        num, rest = F(rest[:i]), rest[i:]
        for u, f in units:
            if rest.startswith(u):
                total += num * f
                rest = rest[len(u):]
                break
        else:
            raise ValueError(text)
    return total


Vals = dict[str, int]


@dataclass
class Clause:
    fn: Callable[[Vals], tuple[F, F]]
    op: str
    refs: list[str]  # var que afectan a la comparación


@dataclass
class Inv:
    name: str
    clauses: list[Clause]
    vars: dict[str, tuple[int, int, int]] = field(default_factory=dict)  # ref -> (cur, lo, hi)


def holds(c: Clause, v: Vals) -> bool:
    lhs, rhs = c.fn(v)
    return {"<": lhs < rhs, "<=": lhs <= rhs, ">": lhs > rhs, ">=": lhs >= rhs, "==": lhs == rhs}[c.op]


def box(inv: Inv, refs: list[str]):
    cur = {r: t[0] for r, t in inv.vars.items()}
    ranges = [range(inv.vars[r][1], inv.vars[r][2] + 1) for r in refs]
    for combo in itertools.product(*ranges):
        v = dict(cur)
        v.update(zip(refs, combo))
        yield v, sum(abs(v[r] - cur[r]) for r in refs)


def best(inv: Inv, refs: list[str], pred: Callable[[Vals], bool]) -> dict | None:
    cost, pts = None, []
    for v, c in box(inv, refs):
        if pred(v):
            if cost is None or c < cost:
                cost, pts = c, [v]
            elif c == cost:
                pts.append(v)
    return None if cost is None else {"cost": cost, "points": pts}


def expected(inv: Inv) -> dict:
    cur = {r: t[0] for r, t in inv.vars.items()}
    out = {"name": inv.name, "current": cur, "counterexample": None, "repair": {"kind": "not-applicable"}}
    for c in inv.clauses:
        if not holds(c, cur):
            out["status"] = "violated"
            out["counterexample"] = {"cost": 0, "points": [cur]}
            if not c.refs:
                pass
            elif len(inv.clauses) > 1 or c.op == "==":
                out["repair"] = {"kind": "not-computed"}
            else:
                r = best(inv, c.refs, lambda v, c=c: holds(c, v))
                out["repair"] = {"kind": "found", **r} if r else {"kind": "impossible"}
            return out
    refs = sorted({r for c in inv.clauses for r in c.refs})
    if not refs:
        out["status"] = "holds"
        return out
    r = best(inv, refs, lambda v: not all(holds(c, v) for c in inv.clauses))
    if r is None:
        out["status"] = "proven"
    else:
        out["status"] = "at-risk"
        out["counterexample"] = r
    return out


# ---------------------------------------------------------------- plantillas
# Cada plantilla recibe (rng, variante) y devuelve (archivos, reglas, invariantes).


def k8s_quota(rng: random.Random, k: int):
    mem_mi = rng.choice([256, 384, 512, 768])
    quota_gi = rng.choice([4, 6, 8])
    cap = quota_gi * 1024 // mem_mi
    hi = [cap, cap + rng.randint(1, 6), cap + 4][k]
    cur = [rng.randint(1, cap), rng.randint(1, cap), min(hi, cap + rng.randint(1, 3))][k]
    files = {
        "deploy.yaml": f"apiVersion: autoscaling/v2\nkind: HorizontalPodAutoscaler\nspec:\n  minReplicas: 1\n  maxReplicas: {cur}\n"
        f"  template:\n    containers:\n      - name: api\n        resources:\n          limits:\n            memory: {mem_mi}Mi\n",
        "quota.toml": f'[spec.hard]\n"limits.memory" = "{quota_gi}Gi"\npods = 40\n',
    }
    rules = (
        'file hpa = "deploy.yaml"\nfile quota = "quota.toml"\n'
        f"var hpa:spec.maxReplicas in 1..{hi}\n"
        "invariant cabe-en-la-cuota:\n"
        "    hpa:spec.maxReplicas * bytes(hpa:spec.template.containers[0].resources.limits.memory)\n"
        '      <= bytes(quota:spec.hard."limits.memory")\n'
    )
    r = "hpa:spec.maxReplicas"
    inv = Inv("cabe-en-la-cuota", [Clause(lambda v: (v[r] * b(f"{mem_mi}Mi"), b(f"{quota_gi}Gi")), "<=", [r])], {r: (cur, 1, hi)})
    return files, rules, [inv]


def retry_budget(rng: random.Random, k: int):
    gw_s = rng.choice([15, 30, 60])
    per_try_s = rng.choice([2, 3, 5])
    safe = (gw_s * 1000 - 1) // (per_try_s * 1000 + 250)
    hi = [safe, safe + rng.randint(1, 4), safe + 3][k]
    cur = [rng.randint(0, safe), rng.randint(0, safe), min(hi, safe + 1)][k]
    files = {
        "gateway.yaml": f"route:\n  upstream:\n    timeout: {gw_s}s\n",
        "client.json": json.dumps({"http": {"retries": cur, "perTryTimeout": f"{per_try_s}s", "backoff": "250ms"}}, indent=2) + "\n",
    }
    rules = (
        'file gw = "gateway.yaml"\nfile cli = "client.json"\n'
        f"var cli:http.retries in 0..{hi}\n"
        "invariant reintentos-dentro-del-timeout:\n"
        "    cli:http.retries * (ms(cli:http.perTryTimeout) + ms(cli:http.backoff)) < ms(gw:route.upstream.timeout)\n"
    )
    r = "cli:http.retries"
    inv = Inv(
        "reintentos-dentro-del-timeout",
        [Clause(lambda v: (v[r] * (ms(f"{per_try_s}s") + ms("250ms")), ms(f"{gw_s}s")), "<", [r])],
        {r: (cur, 0, hi)},
    )
    return files, rules, [inv]


def db_pool(rng: random.Random, k: int):
    replicas = rng.choice([3, 4, 6])
    reserved = rng.choice([3, 5, 10])
    maxc = rng.choice([100, 150, 200])
    cap = (maxc - reserved) // replicas
    hi = [cap, cap + 10, cap + 5][k]
    cur = [rng.randint(5, cap), rng.randint(5, cap), min(hi, cap + 2)][k]
    files = {
        "app.yaml": f"replicas: {replicas}\ndatabase:\n  pool:\n    maxOpen: {cur}\n    maxIdle: 4\n",
        "postgres.toml": f"max_connections = {maxc}\nsuperuser_reserved_connections = {reserved}\n",
    }
    rules = (
        'file app = "app.yaml"\nfile pg = "postgres.toml"\n'
        f"var app:database.pool.maxOpen in 1..{hi}\n"
        "invariant pool-total-entra-en-postgres:\n"
        "    app:replicas * app:database.pool.maxOpen + pg:superuser_reserved_connections <= pg:max_connections\n"
        "invariant idle-menor-que-open: app:database.pool.maxIdle <= app:database.pool.maxOpen\n"
    )
    r = "app:database.pool.maxOpen"
    inv1 = Inv("pool-total-entra-en-postgres", [Clause(lambda v: (replicas * v[r] + reserved, F(maxc)), "<=", [r])], {r: (cur, 1, hi)})
    inv2 = Inv("idle-menor-que-open", [Clause(lambda v: (F(4), F(v[r])), "<=", [r])], {r: (cur, 1, hi)})
    return files, rules, [inv1, inv2]


def log_retention(rng: random.Random, k: int):
    daily_gb = rng.choice([12, 20, 35])
    vol_gi = rng.choice([500, 750, 1000])
    cap = vol_gi * (2**30) * 8 // 10 // (daily_gb * 10**9)
    hi = [cap, cap + 15, cap + 10][k]
    cur = [rng.randint(7, cap), rng.randint(7, cap), min(hi, cap + 3)][k]
    files = {
        "loki.yaml": f"limits_config:\n  retention_period_days: {cur}\n",
        "metrics.json": json.dumps({"ingest": {"daily": f"{daily_gb}G"}}) + "\n",
        "volume.toml": f'[pvc]\nsize = "{vol_gi}Gi"\n',
    }
    rules = (
        'file loki = "loki.yaml"\nfile m = "metrics.json"\nfile vol = "volume.toml"\n'
        f"var loki:limits_config.retention_period_days in 1..{hi}\n"
        "# Dejar 20 % libre del volumen.\n"
        "invariant retencion-entra-en-disco:\n"
        "    loki:limits_config.retention_period_days * bytes(m:ingest.daily) <= bytes(vol:pvc.size) * 0.8\n"
    )
    r = "loki:limits_config.retention_period_days"
    inv = Inv(
        "retencion-entra-en-disco",
        [Clause(lambda v: (v[r] * b(f"{daily_gb}G"), b(f"{vol_gi}Gi") * F(8, 10)), "<=", [r])],
        {r: (cur, 1, hi)},
    )
    return files, rules, [inv]


def edge_capacity(rng: random.Random, k: int):
    rps = rng.choice([1200, 2500, 4000])
    per_pod = rng.choice([150, 250, 400])
    need = -(-rps // per_pod)
    lo = [need, need - 3, need - 2][k]
    cur = [need + rng.randint(0, 4), need + rng.randint(0, 4), max(lo, need - 1)][k]
    hi = cur + 10
    files = {
        "edge.toml": f"[ratelimit]\nrequests_per_second = {rps}\n",
        "backend.yaml": f"capacity:\n  rps_per_pod: {per_pod}\nhpa:\n  minReplicas: {cur}\n",
    }
    rules = (
        'file edge = "edge.toml"\nfile be = "backend.yaml"\n'
        f"var be:hpa.minReplicas in {lo}..{hi}\n"
        "invariant el-minimo-aguanta-el-limite:\n"
        "    be:hpa.minReplicas * be:capacity.rps_per_pod >= edge:ratelimit.requests_per_second\n"
    )
    r = "be:hpa.minReplicas"
    inv = Inv("el-minimo-aguanta-el-limite", [Clause(lambda v: (F(v[r] * per_pod), F(rps)), ">=", [r])], {r: (cur, lo, hi)})
    return files, rules, [inv]


def ports(rng: random.Random, k: int):
    port = rng.choice([8080, 9090, 3000])
    target = [port, port, port + 1][k]
    probe = [port, port + 1, port][k]
    files = {
        "service.json": json.dumps({"spec": {"ports": [{"port": 80, "targetPort": target}]}}, indent=2) + "\n",
        "deployment.yaml": f"spec:\n  containers:\n    - name: web\n      ports:\n        - containerPort: {port}\n"
        f"      readinessProbe:\n        httpGet:\n          port: {probe}\n",
    }
    rules = (
        'file svc = "service.json"\nfile dep = "deployment.yaml"\n'
        "invariant service-apunta-al-contenedor: svc:spec.ports[0].targetPort == dep:spec.containers[0].ports[0].containerPort\n"
        "invariant probe-en-el-puerto: dep:spec.containers[0].readinessProbe.httpGet.port == dep:spec.containers[0].ports[0].containerPort\n"
    )
    inv1 = Inv("service-apunta-al-contenedor", [Clause(lambda v: (F(target), F(port)), "==", [])])
    inv2 = Inv("probe-en-el-puerto", [Clause(lambda v: (F(probe), F(port)), "==", [])])
    return files, rules, [inv1, inv2]


def jvm_heap(rng: random.Random, k: int):
    mem_mi = rng.choice([1024, 1536, 2048])
    cap = mem_mi * 3 // 4
    hi = [cap, cap + 256, cap + 128][k]
    cur = [rng.randint(256, cap), rng.randint(256, cap), min(hi, cap + rng.randint(1, 100))][k]
    files = {
        "jvm.toml": f"[heap]\nmax_mb = {cur}\n",
        "pod.yaml": f"resources:\n  limits:\n    memory: {mem_mi}Mi\n",
    }
    rules = (
        'file jvm = "jvm.toml"\nfile pod = "pod.yaml"\n'
        f"var jvm:heap.max_mb in 128..{hi}\n"
        "invariant heap-deja-25-por-ciento:\n"
        "    jvm:heap.max_mb <= bytes(pod:resources.limits.memory) / bytes(\"1Mi\") * 3 / 4\n"
    )
    r = "jvm:heap.max_mb"
    inv = Inv(
        "heap-deja-25-por-ciento",
        [Clause(lambda v: (F(v[r]), b(f"{mem_mi}Mi") / b("1Mi") * 3 / 4), "<=", [r])],
        {r: (cur, 128, hi)},
    )
    return files, rules, [inv]


def kafka(rng: random.Random, k: int):
    brokers = rng.choice([3, 5])
    rf_hi = [brokers, brokers + 1, brokers][k]
    rf = [brokers, rng.randint(2, brokers), 2][k]
    isr = [brokers - 1, 1, 2][k]
    isr_hi = [brokers - 1, rf, 3][k]
    files = {
        "cluster.yaml": f"brokers: {brokers}\n",
        "topic.json": json.dumps({"config": {"replication.factor": rf, "min.insync.replicas": isr}}, indent=2) + "\n",
    }
    rules = (
        'file c = "cluster.yaml"\nfile t = "topic.json"\n'
        f'var t:config."replication.factor" in 1..{rf_hi}\n'
        f'var t:config."min.insync.replicas" in 1..{isr_hi}\n'
        "invariant replicas-coherentes:\n"
        '    t:config."replication.factor" <= c:brokers\n'
        '    and t:config."min.insync.replicas" < t:config."replication.factor"\n'
    )
    a, s = 't:config."replication.factor"', 't:config."min.insync.replicas"'
    inv = Inv(
        "replicas-coherentes",
        [Clause(lambda v: (F(v[a]), F(brokers)), "<=", [a]), Clause(lambda v: (F(v[s]), F(v[a])), "<", [a, s])],
        {a: (rf, 1, rf_hi), s: (isr, 1, isr_hi)},
    )
    return files, rules, [inv]


def cdn_ttl(rng: random.Random, k: int):
    origin = rng.choice(["10m", "15m", "1h"])
    cap = int(ms(origin)) // 1000
    hi = [cap - 1, cap + 300, cap + 60][k]
    cur = [rng.randint(60, cap - 1), rng.randint(60, cap - 1), min(hi, cap + 30)][k]
    files = {
        "cdn.json": json.dumps({"cache": {"ttl_seconds": cur}}) + "\n",
        "origin.yaml": f"headers:\n  maxAge: {origin}\n",
    }
    rules = (
        'file cdn = "cdn.json"\nfile o = "origin.yaml"\n'
        f"var cdn:cache.ttl_seconds in 0..{hi}\n"
        "invariant cdn-no-sirve-viejo: cdn:cache.ttl_seconds * 1000 < ms(o:headers.maxAge)\n"
    )
    r = "cdn:cache.ttl_seconds"
    inv = Inv("cdn-no-sirve-viejo", [Clause(lambda v: (F(v[r] * 1000), ms(origin)), "<", [r])], {r: (cur, 0, hi)})
    return files, rules, [inv]


def cpu_quota(rng: random.Random, k: int):
    req = rng.choice(["0.25", "0.5", "0.75"])
    quota = rng.choice([4, 6, 8])
    cap = int(F(quota) / F(req))
    hi = [cap, cap + 4, cap + 2][k]
    cur = [rng.randint(1, cap), rng.randint(1, cap), min(hi, cap + 1)][k]
    files = {
        "workers.yaml": f"replicas: {cur}\nresources:\n  requests:\n    cpu: {req}\n",
        "namespace.toml": f"[quota]\ncpu = {quota}\n",
    }
    rules = (
        'file w = "workers.yaml"\nfile ns = "namespace.toml"\n'
        f"var w:replicas in 0..{hi}\n"
        "invariant cpu-dentro-de-la-cuota: w:replicas * w:resources.requests.cpu <= ns:quota.cpu\n"
    )
    r = "w:replicas"
    inv = Inv("cpu-dentro-de-la-cuota", [Clause(lambda v: (v[r] * F(req), F(quota)), "<=", [r])], {r: (cur, 0, hi)})
    return files, rules, [inv]


TEMPLATES = [
    ("k8s-quota", k8s_quota),
    ("retry-budget", retry_budget),
    ("db-pool", db_pool),
    ("log-retention", log_retention),
    ("edge-capacity", edge_capacity),
    ("ports", ports),
    ("jvm-heap", jvm_heap),
    ("kafka", kafka),
    ("cdn-ttl", cdn_ttl),
    ("cpu-quota", cpu_quota),
]


def main() -> None:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--seed", type=int, default=519)
    ap.add_argument("--out", type=Path, default=Path("examples/cases"))
    args = ap.parse_args()
    rng = random.Random(args.seed)
    if args.out.exists():
        shutil.rmtree(args.out)
    n = 0
    tally: dict[str, int] = {}
    for variant in range(3):
        for name, fn in TEMPLATES:
            n += 1
            files, rules, invs = fn(rng, variant)
            d = args.out / f"{n:02d}-{name}-v{variant}"
            d.mkdir(parents=True)
            for fname, body in files.items():
                (d / fname).write_text(body)
            (d / "invariants.cx9").write_text(rules)
            exp = {"case": d.name, "invariants": [expected(i) for i in invs]}
            for i in exp["invariants"]:
                tally[i["status"]] = tally.get(i["status"], 0) + 1
            (d / "expected.json").write_text(json.dumps(exp, indent=2, sort_keys=True) + "\n")
    print(f"{n} casos en {args.out}; estados esperados: {dict(sorted(tally.items()))}")


if __name__ == "__main__":
    main()
