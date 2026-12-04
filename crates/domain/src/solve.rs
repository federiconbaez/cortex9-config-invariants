//! Punto entero más cercano (L1) dentro de una caja que cumple una desigualdad
//! lineal.
//!
//! Cada paso unitario sobre la variable `i` cuesta 1 y mueve el lado izquierdo
//! en `|c_i|`. Llegar al umbral con la menor cantidad de pasos es tomar los
//! pasos de mayor ganancia primero: el resultado del recorrido voraz es óptimo,
//! no una aproximación (cualquier conjunto de `k` pasos gana a lo sumo lo que
//! ganan los `k` mejores).

use std::cmp::Ordering;

use crate::error::DomainError;
use crate::num::Rational;

/// Variable entera acotada.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VarBox {
    /// Nombre (para desempatar y para reportar).
    pub name: String,
    /// Valor actual.
    pub current: i128,
    /// Mínimo.
    pub lo: i128,
    /// Máximo.
    pub hi: i128,
}

/// `Σ coeffs[i]·x[i] + constant ≥ 0` (o `> 0` si `strict`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ineq {
    /// Coeficientes, alineados con `Problem::vars`.
    pub coeffs: Vec<Rational>,
    /// Término independiente.
    pub constant: Rational,
    /// Desigualdad estricta.
    pub strict: bool,
}

impl Ineq {
    /// Valor del lado izquierdo en `x`.
    ///
    /// # Errors
    ///
    /// `Overflow`.
    pub fn lhs(&self, x: &[i128]) -> Result<Rational, DomainError> {
        let mut acc = self.constant;
        for (c, &v) in self.coeffs.iter().zip(x) {
            acc = acc.checked_add(c.checked_mul(Rational::int(v))?)?;
        }
        Ok(acc)
    }

    /// `true` si `x` cumple la desigualdad.
    ///
    /// # Errors
    ///
    /// `Overflow`.
    pub fn holds(&self, x: &[i128]) -> Result<bool, DomainError> {
        let s = self.lhs(x)?.signum();
        Ok(if self.strict { s > 0 } else { s >= 0 })
    }
}

/// Instancia: variables y la desigualdad a cumplir.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    /// Variables.
    pub vars: Vec<VarBox>,
    /// Desigualdad.
    pub ineq: Ineq,
}

impl Problem {
    /// Valores actuales.
    pub fn current(&self) -> Vec<i128> {
        self.vars.iter().map(|v| v.current).collect()
    }

    /// Distancia L1 de `x` a los valores actuales.
    pub fn cost(&self, x: &[i128]) -> u128 {
        self.vars
            .iter()
            .zip(x)
            .map(|(v, &xi)| v.current.abs_diff(xi))
            .sum()
    }

    /// `true` si `x` respeta todas las cotas.
    pub fn in_box(&self, x: &[i128]) -> bool {
        x.len() == self.vars.len()
            && self
                .vars
                .iter()
                .zip(x)
                .all(|(v, &xi)| v.lo <= xi && xi <= v.hi)
    }
}

/// Solución: valores y distancia.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Assignment {
    /// Valor de cada variable.
    pub values: Vec<i128>,
    /// Distancia L1 a los valores actuales.
    pub cost: u128,
}

/// Punto de la caja más cercano a los valores actuales que cumple la
/// desigualdad; `None` si ninguno la cumple.
///
/// # Errors
///
/// `Overflow` si algún cálculo excede `i128`.
pub fn nearest(p: &Problem) -> Result<Option<Assignment>, DomainError> {
    let mut x = p.current();
    let v0 = p.ineq.lhs(&x)?;
    // Déficit a cubrir: hace falta ganar >= deficit (o > si es estricta).
    let mut deficit = v0.checked_neg()?;
    let satisfied = match deficit.signum() {
        -1 => true,
        0 => !p.ineq.strict,
        _ => false,
    };
    if satisfied {
        return Ok(Some(Assignment { values: x, cost: 0 }));
    }
    let mut moves: Vec<(Rational, usize)> = Vec::new();
    for (i, c) in p.ineq.coeffs.iter().enumerate() {
        if c.signum() != 0 {
            moves.push((c.abs()?, i));
        }
    }
    let mut order_err = None;
    moves.sort_by(|(ga, ia), (gb, ib)| match gb.cmp_exact(*ga) {
        Ok(Ordering::Equal) => p.vars[*ia].name.cmp(&p.vars[*ib].name).then(ia.cmp(ib)),
        Ok(o) => o,
        Err(e) => {
            order_err = Some(e);
            Ordering::Equal
        }
    });
    if let Some(e) = order_err {
        return Err(e);
    }
    for (gain, i) in moves {
        let up = p.ineq.coeffs[i].signum() == 1;
        let v = &p.vars[i];
        let avail = if up { v.hi - x[i] } else { x[i] - v.lo };
        if avail <= 0 {
            continue;
        }
        let ratio = deficit.checked_div(gain)?;
        let need = if p.ineq.strict {
            ratio.floor() + 1
        } else {
            ratio.ceil()
        };
        let take = need.min(avail);
        x[i] = if up { x[i] + take } else { x[i] - take };
        if take == need {
            let cost = p.cost(&x);
            return Ok(Some(Assignment { values: x, cost }));
        }
        deficit = deficit.checked_sub(gain.checked_mul(Rational::int(take))?)?;
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn var(name: &str, current: i128, lo: i128, hi: i128) -> VarBox {
        VarBox {
            name: name.into(),
            current,
            lo,
            hi,
        }
    }

    fn ints(v: &[i128]) -> Vec<Rational> {
        v.iter().map(|&n| Rational::int(n)).collect()
    }

    fn problem(vars: Vec<VarBox>, coeffs: &[i128], constant: i128, strict: bool) -> Problem {
        Problem {
            vars,
            ineq: Ineq {
                coeffs: ints(coeffs),
                constant: Rational::int(constant),
                strict,
            },
        }
    }

    /// Oráculo: recorre la caja entera.
    fn brute(p: &Problem) -> Option<u128> {
        fn rec(p: &Problem, i: usize, x: &mut Vec<i128>, best: &mut Option<u128>) {
            if i == p.vars.len() {
                if p.ineq.holds(x).unwrap() {
                    let c = p.cost(x);
                    if best.is_none_or(|b| c < b) {
                        *best = Some(c);
                    }
                }
                return;
            }
            for v in p.vars[i].lo..=p.vars[i].hi {
                x.push(v);
                rec(p, i + 1, x, best);
                x.pop();
            }
        }
        let mut best = None;
        rec(p, 0, &mut Vec::new(), &mut best);
        best
    }

    #[test]
    fn already_satisfied_costs_zero() {
        let p = problem(vec![var("a", 3, 0, 10)], &[1], -3, false);
        assert_eq!(
            nearest(&p).unwrap(),
            Some(Assignment {
                values: vec![3],
                cost: 0
            })
        );
    }

    #[test]
    fn strict_at_boundary_needs_one_step() {
        let p = problem(vec![var("a", 3, 0, 10)], &[1], -3, true);
        assert_eq!(
            nearest(&p).unwrap(),
            Some(Assignment {
                values: vec![4],
                cost: 1
            })
        );
        let p = problem(vec![var("a", 3, 0, 10)], &[-2], 6, true);
        assert_eq!(
            nearest(&p).unwrap(),
            Some(Assignment {
                values: vec![2],
                cost: 1
            })
        );
    }

    #[test]
    fn prefers_largest_gain() {
        // 512·r ≥ 4096 + 1 desde r=2 con r ≤ 10, o 1·m: conviene r.
        let p = problem(
            vec![var("m", 0, 0, 100_000), var("r", 2, 1, 10)],
            &[1, 512],
            -4097,
            false,
        );
        let a = nearest(&p).unwrap().unwrap();
        assert_eq!(a.values, vec![0, 9]);
        assert_eq!(a.cost, 7);
    }

    #[test]
    fn spills_to_next_variable_when_capped() {
        let p = problem(
            vec![var("a", 0, 0, 2), var("b", 0, 0, 100)],
            &[10, 1],
            -25,
            false,
        );
        let a = nearest(&p).unwrap().unwrap();
        assert_eq!(a.values, vec![2, 5]);
        assert_eq!(a.cost, 7);
    }

    #[test]
    fn negative_coefficient_moves_down() {
        // -a - 4 >= 0  =>  a <= -4, pero el mínimo es -3: imposible.
        let p = problem(vec![var("a", 5, -3, 5)], &[-1], -4, false);
        assert_eq!(nearest(&p).unwrap(), None);
        // -a + 1 >= 0  =>  a <= 1: bajar 4 pasos.
        let p = problem(vec![var("a", 5, -3, 5)], &[-1], 1, false);
        assert_eq!(
            nearest(&p).unwrap(),
            Some(Assignment {
                values: vec![1],
                cost: 4
            })
        );
    }

    #[test]
    fn infeasible_returns_none() {
        let p = problem(vec![var("a", 0, 0, 3)], &[1], -10, false);
        assert_eq!(nearest(&p).unwrap(), None);
        let p = problem(vec![var("a", 0, 0, 3)], &[0], -1, false);
        assert_eq!(nearest(&p).unwrap(), None);
        let p = problem(vec![], &[], -1, false);
        assert_eq!(nearest(&p).unwrap(), None);
    }

    #[test]
    fn ties_break_by_name() {
        let p = problem(
            vec![var("z", 0, 0, 5), var("a", 0, 0, 5)],
            &[1, 1],
            -1,
            false,
        );
        assert_eq!(nearest(&p).unwrap().unwrap().values, vec![0, 1]);
    }

    #[test]
    fn fractional_coefficients() {
        let p = Problem {
            vars: vec![var("a", 0, 0, 10)],
            ineq: Ineq {
                coeffs: vec![Rational::new(1, 3).unwrap()],
                constant: Rational::int(-1),
                strict: true,
            },
        };
        assert_eq!(nearest(&p).unwrap().unwrap().values, vec![4]);
    }

    #[test]
    fn helpers() {
        let p = problem(
            vec![var("a", 1, 0, 3), var("b", -1, -2, 0)],
            &[1, 1],
            0,
            false,
        );
        assert_eq!(p.current(), vec![1, -1]);
        assert_eq!(p.cost(&[3, -2]), 3);
        assert!(p.in_box(&[0, 0]));
        assert!(!p.in_box(&[4, 0]));
        assert!(!p.in_box(&[0, 1]));
        assert!(!p.in_box(&[0]));
        assert_eq!(p.ineq.lhs(&[2, -2]).unwrap(), Rational::ZERO);
        assert!(p.ineq.holds(&[2, -2]).unwrap());
    }

    fn arb_problem() -> impl Strategy<Value = Problem> {
        prop::collection::vec((-6i128..6, -4i128..4, 0i128..6, -3i128..4), 1..4)
            .prop_flat_map(|spec| {
                let n = spec.len();
                (
                    Just(spec),
                    -20i128..20,
                    any::<bool>(),
                    1i128..4,
                    prop::collection::vec(0usize..2, n),
                )
            })
            .prop_map(|(spec, k, strict, den, pick)| {
                let vars: Vec<VarBox> = spec
                    .iter()
                    .enumerate()
                    .map(|(i, &(_, lo, span, off))| {
                        let hi = lo + span;
                        let cur = (lo + off.rem_euclid(span + 1)).min(hi);
                        var(&format!("v{i}"), cur, lo, hi)
                    })
                    .collect();
                let coeffs = spec
                    .iter()
                    .zip(&pick)
                    .map(|(&(c, ..), &p)| Rational::new(c, if p == 0 { 1 } else { den }).unwrap())
                    .collect();
                Problem {
                    vars,
                    ineq: Ineq {
                        coeffs,
                        constant: Rational::new(k, den).unwrap(),
                        strict,
                    },
                }
            })
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(2000))]

        #[test]
        fn matches_brute_force(p in arb_problem()) {
            let got = nearest(&p).unwrap();
            let want = brute(&p);
            prop_assert_eq!(got.as_ref().map(|a| a.cost), want);
            if let Some(a) = got {
                prop_assert!(p.in_box(&a.values));
                prop_assert!(p.ineq.holds(&a.values).unwrap());
                prop_assert_eq!(p.cost(&a.values), a.cost);
            }
        }
    }
}
