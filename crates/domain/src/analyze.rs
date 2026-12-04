//! Análisis de cada invariante: estado, contraejemplo mínimo y reparación.

use std::collections::BTreeMap;

use crate::error::DomainError;
use crate::linear::{leaves, lower, Env, LinExpr};
use crate::num::Rational;
use crate::rules::{CmpOp, Comparison, Expr, Invariant, Rules};
use crate::solve::{Assignment, Ineq, Problem, VarBox};
use crate::value::Value;

/// Estado de una invariante.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Status {
    /// Vale para todos los valores permitidos de las `var`.
    Proven,
    /// Vale con los valores actuales y no hay `var` involucradas.
    Holds,
    /// Vale hoy pero puede romperse dentro de los rangos.
    AtRisk,
    /// Falla con los valores actuales.
    Violated,
}

impl Status {
    /// Nombre estable para la salida.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Proven => "proven",
            Self::Holds => "holds",
            Self::AtRisk => "at-risk",
            Self::Violated => "violated",
        }
    }

    /// `true` si debe hacer fallar el CI.
    pub fn is_failure(self) -> bool {
        matches!(self, Self::AtRisk | Self::Violated)
    }
}

/// Cambio de una `var` respecto de su valor actual.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    /// Referencia `alias:ruta`.
    pub reference: String,
    /// Valor actual.
    pub from: i128,
    /// Valor del contraejemplo o de la reparación.
    pub to: i128,
}

/// Punto concreto (contraejemplo o reparación) y lo que vale cada lado.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Witness {
    /// Texto de la comparación afectada.
    pub clause: String,
    /// Distancia L1 a los valores actuales.
    pub cost: u128,
    /// Solo las `var` que cambian.
    pub changes: Vec<Change>,
    /// Valor de cada hoja de la comparación en ese punto.
    pub values: Vec<(String, Rational)>,
    /// Lado izquierdo evaluado.
    pub lhs: Rational,
    /// Lado derecho evaluado.
    pub rhs: Rational,
}

/// Resultado del intento de reparación.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Repair {
    /// No corresponde (la invariante no falla o no hay `var`).
    NotApplicable,
    /// Menor cambio que la vuelve a cumplir.
    Found(Witness),
    /// Ningún valor dentro de los rangos la cumple.
    Impossible,
    /// Fuera de alcance (varias comparaciones o `==`).
    NotComputed(&'static str),
}

/// Resultado de una invariante.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    /// Nombre.
    pub name: String,
    /// Línea del archivo de reglas.
    pub line: usize,
    /// Estado.
    pub status: Status,
    /// Contraejemplo mínimo (`AtRisk` y `Violated`).
    pub witness: Option<Witness>,
    /// Reparación (`Violated`).
    pub repair: Repair,
}

struct Lowered<'a> {
    cmp: &'a Comparison,
    lhs: LinExpr,
    rhs: LinExpr,
    leaves: Vec<(String, LinExpr)>,
}

impl Lowered<'_> {
    fn diff(&self) -> Result<LinExpr, DomainError> {
        self.lhs.sub(&self.rhs)
    }

    fn holds_at(&self, x: &[i128]) -> Result<bool, DomainError> {
        let d = self.diff()?.eval(x)?.signum();
        Ok(match self.cmp.op {
            CmpOp::Lt => d < 0,
            CmpOp::Le => d <= 0,
            CmpOp::Gt => d > 0,
            CmpOp::Ge => d >= 0,
            CmpOp::Eq => d == 0,
        })
    }

    /// Desigualdades (`≥0` o `>0`) cuya satisfacción rompe la comparación.
    fn violations(&self) -> Result<Vec<(LinExpr, bool)>, DomainError> {
        let d = self.diff()?;
        let n = d.scale(Rational::int(-1))?;
        Ok(match self.cmp.op {
            CmpOp::Lt => vec![(d, false)],
            CmpOp::Le => vec![(d, true)],
            CmpOp::Gt => vec![(n, false)],
            CmpOp::Ge => vec![(n, true)],
            CmpOp::Eq => vec![(d, true), (n, true)],
        })
    }

    /// Desigualdad cuya satisfacción cumple la comparación (no `==`).
    fn satisfaction(&self) -> Result<Option<(LinExpr, bool)>, DomainError> {
        let d = self.diff()?;
        let n = d.scale(Rational::int(-1))?;
        Ok(match self.cmp.op {
            CmpOp::Lt => Some((n, true)),
            CmpOp::Le => Some((n, false)),
            CmpOp::Gt => Some((d, true)),
            CmpOp::Ge => Some((d, false)),
            CmpOp::Eq => None,
        })
    }

    fn witness(
        &self,
        x: &[i128],
        current: &[i128],
        names: &[String],
        cost: u128,
    ) -> Result<Witness, DomainError> {
        let changes = x
            .iter()
            .zip(current)
            .enumerate()
            .filter(|(_, (a, b))| a != b)
            .map(|(i, (&to, &from))| Change {
                reference: names[i].clone(),
                from,
                to,
            })
            .collect();
        let mut values = Vec::with_capacity(self.leaves.len());
        for (name, e) in &self.leaves {
            values.push((name.clone(), e.eval(x)?));
        }
        Ok(Witness {
            clause: self.cmp.text.clone(),
            cost,
            changes,
            values,
            lhs: self.lhs.eval(x)?,
            rhs: self.rhs.eval(x)?,
        })
    }
}

/// Arma la instancia del solver con solo las `var` que aparecen.
fn problem(form: &LinExpr, strict: bool, boxes: &[VarBox]) -> (Problem, Vec<usize>) {
    let idx: Vec<usize> = form.terms.keys().copied().collect();
    let vars = idx.iter().map(|&i| boxes[i].clone()).collect();
    let coeffs = idx.iter().map(|i| form.terms[i]).collect();
    (
        Problem {
            vars,
            ineq: Ineq {
                coeffs,
                constant: form.constant,
                strict,
            },
        },
        idx,
    )
}

fn expand(a: &Assignment, idx: &[usize], current: &[i128]) -> Vec<i128> {
    let mut x = current.to_vec();
    for (k, &i) in idx.iter().enumerate() {
        x[i] = a.values[k];
    }
    x
}

/// Analiza todas las invariantes.
///
/// `solve` es el puerto `Solver` inyectado: dado un problema devuelve el punto
/// de la caja más cercano que cumple su desigualdad, o `None`.
///
/// # Errors
///
/// Errores de búsqueda de valores, de linealidad, de rango de las `var`,
/// aritméticos o los que devuelva `solve`.
pub fn analyze<F>(
    rules: &Rules,
    configs: &BTreeMap<String, Value>,
    mut solve: F,
) -> Result<Vec<Outcome>, DomainError>
where
    F: FnMut(&Problem) -> Result<Option<Assignment>, DomainError>,
{
    let env = Env {
        configs,
        vars: &rules.vars,
    };
    let mut boxes = Vec::with_capacity(rules.vars.len());
    for v in &rules.vars {
        let name = v.target.to_string();
        let cur = env.number(&v.target)?;
        if !cur.is_integer() {
            return Err(DomainError::VarNotInteger(name));
        }
        let current = cur.numer();
        if current < v.lo || current > v.hi {
            return Err(DomainError::VarOutOfRange(name));
        }
        boxes.push(VarBox {
            name,
            current,
            lo: v.lo,
            hi: v.hi,
        });
    }
    let current: Vec<i128> = boxes.iter().map(|b| b.current).collect();
    let names: Vec<String> = boxes.iter().map(|b| b.name.clone()).collect();
    rules
        .invariants
        .iter()
        .map(|inv| analyze_one(inv, &env, &boxes, &current, &names, &mut solve))
        .collect()
}

fn analyze_one<F>(
    inv: &Invariant,
    env: &Env<'_>,
    boxes: &[VarBox],
    current: &[i128],
    names: &[String],
    solve: &mut F,
) -> Result<Outcome, DomainError>
where
    F: FnMut(&Problem) -> Result<Option<Assignment>, DomainError>,
{
    let mut lowered = Vec::with_capacity(inv.clauses.len());
    for cmp in &inv.clauses {
        let mut ls: Vec<Expr> = Vec::new();
        leaves(&cmp.lhs, &mut ls);
        leaves(&cmp.rhs, &mut ls);
        let mut leaf_forms = Vec::with_capacity(ls.len());
        for l in &ls {
            leaf_forms.push((l.to_string(), lower(l, env)?));
        }
        lowered.push(Lowered {
            cmp,
            lhs: lower(&cmp.lhs, env)?,
            rhs: lower(&cmp.rhs, env)?,
            leaves: leaf_forms,
        });
    }
    let base = Outcome {
        name: inv.name.clone(),
        line: inv.line,
        status: Status::Holds,
        witness: None,
        repair: Repair::NotApplicable,
    };
    for l in &lowered {
        if !l.holds_at(current)? {
            let witness = Some(l.witness(current, current, names, 0)?);
            let has_vars = !l.diff()?.is_constant();
            let repair = if lowered.len() > 1 {
                if has_vars {
                    Repair::NotComputed("la invariante tiene varias comparaciones")
                } else {
                    Repair::NotApplicable
                }
            } else if let Some((form, strict)) = l.satisfaction()? {
                if form.is_constant() {
                    Repair::NotApplicable
                } else {
                    let (p, idx) = problem(&form, strict, boxes);
                    match solve(&p)? {
                        Some(a) => {
                            let x = expand(&a, &idx, current);
                            Repair::Found(l.witness(&x, current, names, a.cost)?)
                        }
                        None => Repair::Impossible,
                    }
                }
            } else if has_vars {
                Repair::NotComputed("la reparación de '==' no está soportada")
            } else {
                Repair::NotApplicable
            };
            return Ok(Outcome {
                status: Status::Violated,
                witness,
                repair,
                ..base
            });
        }
    }
    let mut best: Option<(u128, Vec<i128>, &Lowered<'_>)> = None;
    let mut any_vars = false;
    for l in &lowered {
        for (form, strict) in l.violations()? {
            if form.is_constant() {
                continue;
            }
            any_vars = true;
            let (p, idx) = problem(&form, strict, boxes);
            if let Some(a) = solve(&p)? {
                if best.as_ref().is_none_or(|(c, ..)| a.cost < *c) {
                    best = Some((a.cost, expand(&a, &idx, current), l));
                }
            }
        }
    }
    Ok(match best {
        Some((cost, x, l)) => Outcome {
            status: Status::AtRisk,
            witness: Some(l.witness(&x, current, names, cost)?),
            ..base
        },
        None if any_vars => Outcome {
            status: Status::Proven,
            ..base
        },
        None => base,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::parse_rules;
    use crate::solve::nearest;

    fn cfg(pairs: &[(&str, Value)]) -> BTreeMap<String, Value> {
        let m = pairs
            .iter()
            .map(|(k, v)| ((*k).to_string(), v.clone()))
            .collect();
        let mut c = BTreeMap::new();
        c.insert("a".to_string(), Value::Map(m));
        c
    }

    fn n(x: i128) -> Value {
        Value::Num(Rational::int(x))
    }

    fn run(src: &str, pairs: &[(&str, Value)]) -> Result<Vec<Outcome>, DomainError> {
        let rules = parse_rules(&format!("file a = \"x\"\n{src}")).unwrap();
        analyze(&rules, &cfg(pairs), nearest)
    }

    fn one(src: &str, pairs: &[(&str, Value)]) -> Outcome {
        run(src, pairs).unwrap().remove(0)
    }

    #[test]
    fn holds_without_vars() {
        let o = one("invariant p: a:x < a:y", &[("x", n(1)), ("y", n(2))]);
        assert_eq!(o.status, Status::Holds);
        assert_eq!(o.witness, None);
        assert_eq!(o.repair, Repair::NotApplicable);
        assert_eq!(o.name, "p");
        assert_eq!(o.line, 2);
    }

    #[test]
    fn violated_without_vars_has_zero_cost_witness() {
        let o = one("invariant p: a:x < a:y", &[("x", n(3)), ("y", n(2))]);
        assert_eq!(o.status, Status::Violated);
        let w = o.witness.unwrap();
        assert_eq!(w.cost, 0);
        assert_eq!(w.changes, Vec::new());
        assert_eq!(w.lhs, Rational::int(3));
        assert_eq!(w.rhs, Rational::int(2));
        assert_eq!(
            w.values,
            vec![
                ("a:x".to_string(), Rational::int(3)),
                ("a:y".to_string(), Rational::int(2))
            ]
        );
        assert_eq!(w.clause, "a:x < a:y");
        assert_eq!(o.repair, Repair::NotApplicable);
    }

    #[test]
    fn at_risk_finds_nearest_breaking_point() {
        // r*512 <= 4096 con r en 1..10, hoy r=2: rompe en r=9.
        let o = one(
            "var a:r in 1..10\ninvariant q: a:r * 512 <= 4096",
            &[("r", n(2))],
        );
        assert_eq!(o.status, Status::AtRisk);
        let w = o.witness.unwrap();
        assert_eq!(w.cost, 7);
        assert_eq!(
            w.changes,
            vec![Change {
                reference: "a:r".into(),
                from: 2,
                to: 9
            }]
        );
        assert_eq!(w.lhs, Rational::int(4608));
        assert_eq!(w.rhs, Rational::int(4096));
        assert_eq!(w.values, vec![("a:r".to_string(), Rational::int(9))]);
    }

    #[test]
    fn proven_when_range_is_safe() {
        let o = one(
            "var a:r in 1..8\ninvariant q: a:r * 512 <= 4096",
            &[("r", n(2))],
        );
        assert_eq!(o.status, Status::Proven);
        assert_eq!(o.witness, None);
    }

    #[test]
    fn violated_with_repair() {
        let o = one(
            "var a:r in 1..10\ninvariant q: a:r * 512 <= 4096",
            &[("r", n(10))],
        );
        assert_eq!(o.status, Status::Violated);
        match o.repair {
            Repair::Found(w) => {
                assert_eq!(w.cost, 2);
                assert_eq!(
                    w.changes,
                    vec![Change {
                        reference: "a:r".into(),
                        from: 10,
                        to: 8
                    }]
                );
                assert_eq!(w.lhs, Rational::int(4096));
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn repair_impossible_inside_range() {
        let o = one(
            "var a:r in 9..10\ninvariant q: a:r * 512 < 4096",
            &[("r", n(10))],
        );
        assert_eq!(o.status, Status::Violated);
        assert_eq!(o.repair, Repair::Impossible);
    }

    #[test]
    fn repair_for_each_operator() {
        let cases = [
            ("a:r < 5", 5, 4),
            ("a:r <= 5", 6, 5),
            ("a:r > 5", 5, 6),
            ("a:r >= 5", 4, 5),
        ];
        for (rule, cur, fixed) in cases {
            let o = one(
                &format!("var a:r in 0..10\ninvariant q: {rule}"),
                &[("r", n(cur))],
            );
            assert_eq!(o.status, Status::Violated, "{rule}");
            match o.repair {
                Repair::Found(w) => assert_eq!(w.changes[0].to, fixed, "{rule}"),
                other => panic!("{rule}: {other:?}"),
            }
        }
    }

    #[test]
    fn at_risk_for_each_operator() {
        let cases = [
            ("a:r < 5", 2, 5),
            ("a:r <= 5", 2, 6),
            ("a:r > 5", 8, 5),
            ("a:r >= 5", 8, 4),
            ("a:r == 5", 5, 6),
        ];
        for (rule, cur, broken) in cases {
            let o = one(
                &format!("var a:r in 0..10\ninvariant q: {rule}"),
                &[("r", n(cur))],
            );
            assert_eq!(o.status, Status::AtRisk, "{rule}");
            let w = o.witness.unwrap();
            assert_eq!(w.changes[0].to, broken, "{rule}");
        }
    }

    #[test]
    fn equality_violated_is_not_repaired() {
        let o = one("var a:r in 0..10\ninvariant q: a:r == 5", &[("r", n(3))]);
        assert_eq!(o.status, Status::Violated);
        assert!(matches!(o.repair, Repair::NotComputed(_)));
        let o = one("invariant q: a:x == 5", &[("x", n(3))]);
        assert_eq!(o.repair, Repair::NotApplicable);
    }

    #[test]
    fn conjunction_picks_cheapest_clause() {
        let o = one(
            "var a:r in 0..100\ninvariant q: a:r < 50 and a:r > 10",
            &[("r", n(15))],
        );
        assert_eq!(o.status, Status::AtRisk);
        let w = o.witness.unwrap();
        assert_eq!(w.clause, "a:r > 10");
        assert_eq!(w.cost, 5);
        let o = one(
            "var a:r in 0..100\ninvariant q: a:r < 50 and a:r > 60",
            &[("r", n(15))],
        );
        assert_eq!(o.status, Status::Violated);
        assert!(matches!(o.repair, Repair::NotComputed(_)));
        let o = one("invariant q: a:x < 50 and a:x > 60", &[("x", n(15))]);
        assert_eq!(o.repair, Repair::NotApplicable);
        assert_eq!(o.witness.unwrap().clause, "a:x > 60");
    }

    #[test]
    fn mixed_constant_and_var_clauses() {
        let o = one(
            "var a:r in 0..3\ninvariant q: a:x > 1 and a:r < 9",
            &[("r", n(1)), ("x", n(2))],
        );
        assert_eq!(o.status, Status::Proven);
    }

    #[test]
    fn var_errors() {
        assert_eq!(
            run(
                "var a:r in 0..3\ninvariant q: a:r > 0",
                &[("r", Value::Num(Rational::new(3, 2).unwrap()))]
            ),
            Err(DomainError::VarNotInteger("a:r".into()))
        );
        assert_eq!(
            run("var a:r in 0..3\ninvariant q: a:r > 0", &[("r", n(7))]),
            Err(DomainError::VarOutOfRange("a:r".into()))
        );
        assert_eq!(
            run("var a:r in 0..3\ninvariant q: a:r > 0", &[("r", n(-1))]),
            Err(DomainError::VarOutOfRange("a:r".into()))
        );
        assert_eq!(
            run("var a:r in 0..3\ninvariant q: a:r > 0", &[]),
            Err(DomainError::MissingKey("a:r".into()))
        );
        assert!(run("var a:r in 0..3\ninvariant q: a:r > 0", &[("r", n(3))]).is_ok());
        assert!(run("var a:r in 0..3\ninvariant q: a:r > 0", &[("r", n(0))]).is_ok());
    }

    #[test]
    fn solver_errors_propagate() {
        let rules = parse_rules("file a = \"x\"\nvar a:r in 0..3\ninvariant q: a:r < 2").unwrap();
        let r = analyze(&rules, &cfg(&[("r", n(1))]), |_| Err(DomainError::Overflow));
        assert_eq!(r, Err(DomainError::Overflow));
    }

    #[test]
    fn status_names() {
        assert_eq!(Status::Proven.as_str(), "proven");
        assert_eq!(Status::Holds.as_str(), "holds");
        assert_eq!(Status::AtRisk.as_str(), "at-risk");
        assert_eq!(Status::Violated.as_str(), "violated");
        assert!(Status::AtRisk.is_failure());
        assert!(Status::Violated.is_failure());
        assert!(!Status::Proven.is_failure());
        assert!(!Status::Holds.is_failure());
    }

    #[test]
    fn two_vars_spill() {
        let o = one(
            "var a:r in 1..4\nvar a:m in 100..1000\ninvariant q: a:r * 1000 + a:m <= 4000",
            &[("r", n(2)), ("m", n(500))],
        );
        // falta superar 1500: r sube 2 (gana 2000, costo 2).
        assert_eq!(o.status, Status::AtRisk);
        let w = o.witness.unwrap();
        assert_eq!(w.cost, 2);
        assert_eq!(
            w.changes,
            vec![Change {
                reference: "a:r".into(),
                from: 2,
                to: 4
            }]
        );
    }
}
