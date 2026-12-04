//! Adapters del puerto `Solver`.

use cfginv_domain::{nearest, Assignment, DomainError, Problem};
use cfginv_ports::Solver;

/// Solver exacto por pasos de mayor ganancia (ver `cfginv_domain::solve`).
#[derive(Clone, Copy, Debug, Default)]
pub struct GreedyBoxSolver;

impl Solver for GreedyBoxSolver {
    fn name(&self) -> &'static str {
        "greedy-box"
    }

    fn nearest(&self, p: &Problem) -> Result<Option<Assignment>, DomainError> {
        nearest(p)
    }
}

/// Oráculo que enumera la caja completa. Exponencial: solo para cajas chicas.
#[derive(Clone, Copy, Debug)]
pub struct BruteForceSolver {
    /// Máximo de puntos a enumerar.
    pub max_points: u128,
}

impl Default for BruteForceSolver {
    fn default() -> Self {
        Self {
            max_points: 2_000_000,
        }
    }
}

impl Solver for BruteForceSolver {
    fn name(&self) -> &'static str {
        "brute-force"
    }

    fn nearest(&self, p: &Problem) -> Result<Option<Assignment>, DomainError> {
        let mut points: u128 = 1;
        for v in &p.vars {
            let width = u128::try_from(v.hi - v.lo + 1).map_err(|_| DomainError::Overflow)?;
            points = points.saturating_mul(width);
        }
        if points > self.max_points {
            return Err(DomainError::SearchLimit(self.max_points));
        }
        let mut x: Vec<i128> = p.vars.iter().map(|v| v.lo).collect();
        let mut best: Option<Assignment> = None;
        loop {
            if p.ineq.holds(&x)? {
                let cost = p.cost(&x);
                if best.as_ref().is_none_or(|b| cost < b.cost) {
                    best = Some(Assignment {
                        values: x.clone(),
                        cost,
                    });
                }
            }
            // Siguiente punto en orden lexicográfico.
            let mut k = 0;
            loop {
                if k == x.len() {
                    return Ok(best);
                }
                if x[k] < p.vars[k].hi {
                    x[k] += 1;
                    break;
                }
                x[k] = p.vars[k].lo;
                k += 1;
            }
        }
    }
}
