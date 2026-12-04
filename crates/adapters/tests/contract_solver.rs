//! Suite de contrato del puerto `Solver`, corrida contra los dos adapters.

use cfginv_adapters::{BruteForceSolver, GreedyBoxSolver};
use cfginv_domain::{DomainError, Ineq, Problem, Rational, VarBox};
use cfginv_ports::Solver;
use proptest::prelude::*;

fn var(name: &str, current: i128, lo: i128, hi: i128) -> VarBox {
    VarBox {
        name: name.into(),
        current,
        lo,
        hi,
    }
}

fn prob(vars: Vec<VarBox>, coeffs: &[(i128, i128)], k: i128, strict: bool) -> Problem {
    Problem {
        vars,
        ineq: Ineq {
            coeffs: coeffs
                .iter()
                .map(|&(n, d)| Rational::new(n, d).unwrap())
                .collect(),
            constant: Rational::int(k),
            strict,
        },
    }
}

/// Casos fijos con el costo óptimo conocido (`None` = sin solución).
fn fixed_cases() -> Vec<(Problem, Option<u128>)> {
    vec![
        (
            prob(vec![var("r", 2, 1, 10)], &[(512, 1)], -4097, false),
            Some(7),
        ),
        (
            prob(vec![var("r", 2, 1, 10)], &[(512, 1)], -4096, true),
            Some(7),
        ),
        (
            prob(vec![var("r", 2, 1, 8)], &[(512, 1)], -4097, false),
            None,
        ),
        (
            prob(
                vec![var("a", 0, 0, 2), var("b", 0, 0, 100)],
                &[(10, 1), (1, 1)],
                -25,
                false,
            ),
            Some(7),
        ),
        (
            prob(vec![var("a", 5, -3, 5)], &[(-1, 1)], 1, false),
            Some(4),
        ),
        (prob(vec![var("a", 0, 0, 10)], &[(1, 3)], -1, true), Some(4)),
        (
            prob(vec![var("a", 3, 0, 10)], &[(1, 1)], -3, false),
            Some(0),
        ),
        (prob(vec![], &[], 1, false), Some(0)),
        (prob(vec![], &[], 0, true), None),
    ]
}

fn contract(s: &dyn Solver) {
    for (p, want) in fixed_cases() {
        let got = s.nearest(&p).unwrap();
        assert_eq!(got.as_ref().map(|a| a.cost), want, "{} {p:?}", s.name());
        if let Some(a) = got {
            assert!(p.in_box(&a.values), "{}: fuera de la caja", s.name());
            assert!(p.ineq.holds(&a.values).unwrap(), "{}: no cumple", s.name());
            assert_eq!(p.cost(&a.values), a.cost);
        }
    }
}

#[test]
fn greedy_passes_contract() {
    contract(&GreedyBoxSolver);
    assert_eq!(GreedyBoxSolver.name(), "greedy-box");
}

#[test]
fn brute_force_passes_contract() {
    contract(&BruteForceSolver::default());
    assert_eq!(BruteForceSolver::default().name(), "brute-force");
}

#[test]
fn brute_force_refuses_huge_boxes() {
    let p = prob(
        vec![var("a", 0, 0, 1_000_000), var("b", 0, 0, 1_000_000)],
        &[(1, 1), (1, 1)],
        -5,
        false,
    );
    assert_eq!(
        BruteForceSolver { max_points: 1000 }.nearest(&p),
        Err(DomainError::SearchLimit(1000))
    );
    assert_eq!(GreedyBoxSolver.nearest(&p).unwrap().unwrap().cost, 5);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1000))]

    #[test]
    fn both_adapters_agree(
        spec in prop::collection::vec((-9i128..9, 1i128..4, -5i128..5, 0i128..7), 1..4),
        k in -30i128..30,
        strict in any::<bool>(),
        pick in 0usize..7,
    ) {
        let vars: Vec<VarBox> = spec.iter().enumerate().map(|(i, &(_, _, lo, span))| var(&format!("v{i}"), lo + (span * (pick as i128 + 1) / 8), lo, lo + span)).collect();
        let coeffs: Vec<(i128, i128)> = spec.iter().map(|&(c, d, ..)| (c, d)).collect();
        let p = prob(vars, &coeffs, k, strict);
        let g = GreedyBoxSolver.nearest(&p).unwrap();
        let b = BruteForceSolver::default().nearest(&p).unwrap();
        prop_assert_eq!(g.as_ref().map(|a| a.cost), b.as_ref().map(|a| a.cost));
    }
}
