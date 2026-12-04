//! Demo reproducible: casos con resultado esperado y comparación de solvers
//! sobre instancias aleatorias con semilla fija.

use std::collections::BTreeMap;
use std::path::Path;

use cfginv_domain::{analyze::Witness, Ineq, Outcome, Problem, Rational, Repair, VarBox};
use cfginv_ports::{ConfigSource, Rng, Solver};
use serde_json::Value as J;

use crate::check::check;

/// Resultado de un caso de `examples/cases`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CaseResult {
    /// Nombre del caso.
    pub name: String,
    /// Invariantes comparadas.
    pub invariants: usize,
    /// Diferencias encontradas (vacío = el caso pasa).
    pub mismatches: Vec<String>,
}

impl CaseResult {
    /// `true` si coincidió en todo.
    pub fn ok(&self) -> bool {
        self.mismatches.is_empty()
    }
}

fn point_of(w: &Witness, current: &BTreeMap<String, i128>) -> BTreeMap<String, i128> {
    let mut p = current.clone();
    for c in &w.changes {
        p.insert(c.reference.clone(), c.to);
    }
    p
}

fn points(v: &J) -> Vec<BTreeMap<String, i128>> {
    v.as_array().map_or_else(Vec::new, |a| {
        a.iter()
            .filter_map(|p| {
                p.as_object().map(|o| {
                    o.iter()
                        .filter_map(|(k, x)| x.as_i64().map(|n| (k.clone(), i128::from(n))))
                        .collect()
                })
            })
            .collect()
    })
}

fn compare_witness(
    what: &str,
    got: Option<&Witness>,
    want: &J,
    current: &BTreeMap<String, i128>,
    out: &mut Vec<String>,
) {
    let want_cost = want.get("cost").and_then(J::as_u64).map(u128::from);
    match (got, want_cost) {
        (None, None) => {}
        (Some(w), Some(c)) => {
            if w.cost != c {
                out.push(format!("{what}: costo {} (esperado {c})", w.cost));
            }
            let allowed = points(&want["points"]);
            let p = point_of(w, current);
            if !allowed.contains(&p) {
                out.push(format!(
                    "{what}: punto {p:?} no está entre los mínimos esperados"
                ));
            }
        }
        (g, w) => out.push(format!(
            "{what}: costo {:?} (esperado {w:?})",
            g.map(|x| x.cost)
        )),
    }
}

fn compare_outcome(o: &Outcome, want: &J, out: &mut Vec<String>) {
    let name = &o.name;
    let status = want["status"].as_str().unwrap_or("?");
    if o.status.as_str() != status {
        out.push(format!(
            "{name}: estado {} (esperado {status})",
            o.status.as_str()
        ));
        return;
    }
    let current: BTreeMap<String, i128> =
        want["current"].as_object().map_or_else(BTreeMap::new, |m| {
            m.iter()
                .filter_map(|(k, v)| v.as_i64().map(|n| (k.clone(), i128::from(n))))
                .collect()
        });
    compare_witness(
        &format!("{name}/contraejemplo"),
        o.witness.as_ref(),
        &want["counterexample"],
        &current,
        out,
    );
    let kind = want["repair"]["kind"].as_str().unwrap_or("not-applicable");
    match (&o.repair, kind) {
        (Repair::Found(w), "found") => {
            compare_witness(
                &format!("{name}/reparación"),
                Some(w),
                &want["repair"],
                &current,
                out,
            );
        }
        (Repair::Impossible, "impossible")
        | (Repair::NotComputed(_), "not-computed")
        | (Repair::NotApplicable, "not-applicable") => {}
        (got, _) => out.push(format!("{name}: reparación {got:?} (esperado {kind})")),
    }
}

/// Corre un caso y lo compara con su `expected.json`.
pub fn run_case(
    name: &str,
    rules_text: &str,
    expected_json: &str,
    base_dir: &Path,
    source: &dyn ConfigSource,
    solver: &dyn Solver,
) -> CaseResult {
    let mut mismatches = Vec::new();
    let expected: J = match serde_json::from_str(expected_json) {
        Ok(v) => v,
        Err(e) => {
            return CaseResult {
                name: name.into(),
                invariants: 0,
                mismatches: vec![format!("expected.json inválido: {e}")],
            };
        }
    };
    let want: Vec<J> = expected["invariants"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    match check(rules_text, base_dir, source, solver) {
        Err(e) => mismatches.push(format!("error: {e}")),
        Ok(outcomes) => {
            if outcomes.len() != want.len() {
                mismatches.push(format!(
                    "{} invariantes (esperadas {})",
                    outcomes.len(),
                    want.len()
                ));
            }
            for (o, w) in outcomes.iter().zip(&want) {
                if w["name"].as_str() != Some(o.name.as_str()) {
                    mismatches.push(format!("orden: {} vs {}", o.name, w["name"]));
                    continue;
                }
                compare_outcome(o, w, &mut mismatches);
            }
        }
    }
    CaseResult {
        name: name.into(),
        invariants: want.len(),
        mismatches,
    }
}

/// Resumen de la comparación de solvers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InstanceSummary {
    /// Instancias generadas.
    pub total: usize,
    /// Instancias donde ambos dieron el mismo costo (o ambos sin solución).
    pub agree: usize,
    /// Instancias con solución.
    pub feasible: usize,
    /// Detalle de las diferencias.
    pub mismatches: Vec<String>,
}

fn small_i(rng: &mut dyn Rng, lo: i64, hi: i64) -> i128 {
    i128::from(rng.range(lo, hi))
}

/// Instancia lineal chica y aleatoria.
///
/// # Panics
///
/// No entra en pánico: los denominadores generados nunca son cero.
pub fn random_problem(rng: &mut dyn Rng) -> Problem {
    let n = usize::try_from(rng.range(1, 3)).unwrap_or(1);
    let mut vars = Vec::with_capacity(n);
    let mut coeffs = Vec::with_capacity(n);
    for i in 0..n {
        let lo = small_i(rng, -6, 6);
        let hi = lo + small_i(rng, 0, 12);
        let current = lo + small_i(rng, 0, i64::try_from(hi - lo).unwrap_or(0));
        vars.push(VarBox {
            name: format!("v{i}"),
            current,
            lo,
            hi,
        });
        let num = small_i(rng, -9, 9);
        let den = small_i(rng, 1, 3);
        coeffs.push(Rational::new(num, den).unwrap_or(Rational::ZERO));
    }
    let constant =
        Rational::new(small_i(rng, -40, 40), small_i(rng, 1, 3)).unwrap_or(Rational::ZERO);
    Problem {
        vars,
        ineq: Ineq {
            coeffs,
            constant,
            strict: rng.range(0, 1) == 1,
        },
    }
}

/// Compara dos solvers sobre `n` instancias aleatorias.
pub fn compare_solvers(
    rng: &mut dyn Rng,
    n: usize,
    a: &dyn Solver,
    b: &dyn Solver,
) -> InstanceSummary {
    let mut s = InstanceSummary {
        total: n,
        ..InstanceSummary::default()
    };
    for i in 0..n {
        let p = random_problem(rng);
        let (ra, rb) = (a.nearest(&p), b.nearest(&p));
        match (&ra, &rb) {
            (Ok(x), Ok(y)) => {
                let (cx, cy) = (x.as_ref().map(|v| v.cost), y.as_ref().map(|v| v.cost));
                let valid = x.as_ref().is_none_or(|v| {
                    p.in_box(&v.values) && p.ineq.holds(&v.values).unwrap_or(false)
                });
                if cx == cy && valid {
                    s.agree += 1;
                } else {
                    s.mismatches.push(format!(
                        "instancia {i}: {} {cx:?} vs {} {cy:?}",
                        a.name(),
                        b.name()
                    ));
                }
                if cy.is_some() {
                    s.feasible += 1;
                }
            }
            _ => s
                .mismatches
                .push(format!("instancia {i}: error {ra:?} / {rb:?}")),
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use cfginv_adapters::{BruteForceSolver, GreedyBoxSolver, MemConfigSource, SplitMix64};
    use cfginv_domain::{Assignment, DomainError, Value};

    fn source() -> MemConfigSource {
        let mut m = MemConfigSource::default();
        m.insert(
            "c/a.json",
            Value::Map([("r".to_string(), Value::Num(Rational::int(2)))].into()),
        );
        m
    }

    const RULES: &str = "file a = \"a.json\"\nvar a:r in 1..10\ninvariant q: a:r * 512 <= 4096\ninvariant h: 1 < 2\n";

    fn expected(cost: u64, to: i64) -> String {
        format!(
            r#"{{"invariants":[
              {{"name":"q","status":"at-risk","current":{{"a:r":2}},
                "counterexample":{{"cost":{cost},"points":[{{"a:r":{to}}}]}},"repair":{{"kind":"not-applicable"}}}},
              {{"name":"h","status":"holds","current":{{}},"counterexample":null,"repair":{{"kind":"not-applicable"}}}}]}}"#
        )
    }

    #[test]
    fn case_passes_when_everything_matches() {
        let r = run_case(
            "x",
            RULES,
            &expected(7, 9),
            Path::new("c"),
            &source(),
            &GreedyBoxSolver,
        );
        assert!(r.ok(), "{:?}", r.mismatches);
        assert_eq!(r.invariants, 2);
    }

    #[test]
    fn case_reports_each_kind_of_mismatch() {
        let r = run_case(
            "x",
            RULES,
            &expected(6, 9),
            Path::new("c"),
            &source(),
            &GreedyBoxSolver,
        );
        assert_eq!(
            r.mismatches,
            vec!["q/contraejemplo: costo 7 (esperado 6)".to_string()]
        );
        let r = run_case(
            "x",
            RULES,
            &expected(7, 8),
            Path::new("c"),
            &source(),
            &GreedyBoxSolver,
        );
        assert_eq!(r.mismatches.len(), 1);
        assert!(r.mismatches[0].contains("no está entre los mínimos"));
        let r = run_case(
            "x",
            RULES,
            &expected(7, 9).replace("at-risk", "proven"),
            Path::new("c"),
            &source(),
            &GreedyBoxSolver,
        );
        assert_eq!(
            r.mismatches,
            vec!["q: estado at-risk (esperado proven)".to_string()]
        );
        let r = run_case(
            "x",
            RULES,
            &expected(7, 9).replacen("not-applicable", "found", 1),
            Path::new("c"),
            &source(),
            &GreedyBoxSolver,
        );
        assert!(r.mismatches[0].starts_with("q: reparación NotApplicable"));
        let r = run_case("x", RULES, "{", Path::new("c"), &source(), &GreedyBoxSolver);
        assert!(r.mismatches[0].starts_with("expected.json inválido"));
        let r = run_case(
            "x",
            RULES,
            &expected(7, 9),
            Path::new("otro"),
            &source(),
            &GreedyBoxSolver,
        );
        assert!(r.mismatches[0].starts_with("error: no se pudo cargar"));
        let r = run_case(
            "x",
            RULES,
            r#"{"invariants":[{"name":"zz"}]}"#,
            Path::new("c"),
            &source(),
            &GreedyBoxSolver,
        );
        assert_eq!(r.mismatches.len(), 2);
        let r = run_case(
            "x",
            RULES,
            &expected(7, 9).replace(
                "\"counterexample\":{\"cost\":7",
                "\"counterexample\":{\"c\":7",
            ),
            Path::new("c"),
            &source(),
            &GreedyBoxSolver,
        );
        assert_eq!(
            r.mismatches,
            vec!["q/contraejemplo: costo Some(7) (esperado None)".to_string()]
        );
    }

    #[test]
    fn violated_case_with_repair() {
        let rules = "file a = \"a.json\"\nvar a:r in 1..10\ninvariant q: a:r * 512 < 1024\n";
        let want = r#"{"invariants":[{"name":"q","status":"violated","current":{"a:r":2},
            "counterexample":{"cost":0,"points":[{"a:r":2}]},
            "repair":{"kind":"found","cost":1,"points":[{"a:r":1}]}}]}"#;
        let r = run_case(
            "v",
            rules,
            want,
            Path::new("c"),
            &source(),
            &GreedyBoxSolver,
        );
        assert!(r.ok(), "{:?}", r.mismatches);
    }

    #[test]
    fn solvers_agree_on_random_instances() {
        let mut rng = SplitMix64::new(519);
        let s = compare_solvers(
            &mut rng,
            300,
            &GreedyBoxSolver,
            &BruteForceSolver::default(),
        );
        assert_eq!(s.total, 300);
        assert_eq!(s.agree, 300, "{:?}", s.mismatches);
        assert!(s.feasible > 0 && s.feasible < 300);
    }

    struct Wrong;
    impl Solver for Wrong {
        fn name(&self) -> &'static str {
            "wrong"
        }
        fn nearest(&self, p: &Problem) -> Result<Option<Assignment>, DomainError> {
            Ok(Some(Assignment {
                values: p.current(),
                cost: 0,
            }))
        }
    }

    struct Broken;
    impl Solver for Broken {
        fn name(&self) -> &'static str {
            "broken"
        }
        fn nearest(&self, _: &Problem) -> Result<Option<Assignment>, DomainError> {
            Err(DomainError::Overflow)
        }
    }

    #[test]
    fn compare_detects_a_wrong_solver() {
        let mut rng = SplitMix64::new(1);
        let s = compare_solvers(&mut rng, 50, &Wrong, &BruteForceSolver::default());
        assert!(s.agree < 50);
        assert_eq!(s.mismatches.len(), 50 - s.agree);
        let s = compare_solvers(&mut rng, 3, &Broken, &GreedyBoxSolver);
        assert_eq!(s.agree, 0);
        assert!(s.mismatches[0].contains("error"));
    }

    #[test]
    fn random_problems_are_well_formed() {
        let mut rng = SplitMix64::new(7);
        for _ in 0..200 {
            let p = random_problem(&mut rng);
            assert!((1..=3).contains(&p.vars.len()));
            assert!(p.in_box(&p.current()));
            assert_eq!(p.ineq.coeffs.len(), p.vars.len());
        }
    }
}
