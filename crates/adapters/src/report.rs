//! Adapters del puerto `Report`: texto para personas y JSON para máquinas.

use std::fmt::Write as _;

use cfginv_domain::{analyze::Change, Outcome, Repair, Status, Witness};
use cfginv_ports::Report;
use serde_json::{json, Map, Value as J};

fn counts(outcomes: &[Outcome]) -> [usize; 4] {
    let mut c = [0; 4];
    for o in outcomes {
        c[match o.status {
            Status::Proven => 0,
            Status::Holds => 1,
            Status::AtRisk => 2,
            Status::Violated => 3,
        }] += 1;
    }
    c
}

/// Salida legible en la terminal o en el log del CI.
#[derive(Clone, Copy, Debug, Default)]
pub struct HumanReport;

fn human_changes(changes: &[Change]) -> String {
    if changes.is_empty() {
        return "valores actuales".into();
    }
    changes
        .iter()
        .map(|c| format!("{} {} -> {}", c.reference, c.from, c.to))
        .collect::<Vec<_>>()
        .join(", ")
}

fn human_witness(out: &mut String, title: &str, w: &Witness) {
    let _ = writeln!(
        out,
        "      {title} (distancia {}): {}",
        w.cost,
        human_changes(&w.changes)
    );
    let vals = w
        .values
        .iter()
        .map(|(k, v)| format!("{k} = {v}"))
        .collect::<Vec<_>>()
        .join(", ");
    if !vals.is_empty() {
        let _ = writeln!(out, "        {vals}");
    }
    let _ = writeln!(out, "        izquierda = {}, derecha = {}", w.lhs, w.rhs);
}

impl Report for HumanReport {
    fn render(&self, rules_path: &str, outcomes: &[Outcome]) -> String {
        let mut out = String::new();
        let _ = writeln!(out, "reglas: {rules_path}");
        for o in outcomes {
            let mark = if o.status.is_failure() {
                "[!!]"
            } else {
                "[ok]"
            };
            let _ = writeln!(
                out,
                "{mark} {:<9} {} (línea {})",
                o.status.as_str(),
                o.name,
                o.line
            );
            if let Some(w) = &o.witness {
                let _ = writeln!(out, "      {}", w.clause);
                human_witness(&mut out, "contraejemplo", w);
            }
            match &o.repair {
                Repair::Found(w) => human_witness(&mut out, "reparación mínima", w),
                Repair::Impossible => {
                    let _ = writeln!(
                        out,
                        "      reparación: imposible dentro de los rangos declarados"
                    );
                }
                Repair::NotComputed(why) => {
                    let _ = writeln!(out, "      reparación: no calculada ({why})");
                }
                Repair::NotApplicable => {}
            }
        }
        let [p, h, r, v] = counts(outcomes);
        let _ = writeln!(
            out,
            "resumen: {} invariantes, {p} proven, {h} holds, {r} at-risk, {v} violated",
            outcomes.len()
        );
        out
    }
}

/// Salida JSON estable (claves ordenadas).
#[derive(Clone, Copy, Debug, Default)]
pub struct JsonReport;

fn int(n: i128) -> J {
    i64::try_from(n).map_or_else(|_| J::String(n.to_string()), J::from)
}

fn json_witness(w: &Witness) -> J {
    let values: Map<String, J> = w
        .values
        .iter()
        .map(|(k, v)| (k.clone(), J::String(v.to_string())))
        .collect();
    json!({
        "clause": w.clause,
        "cost": int(i128::try_from(w.cost).unwrap_or(i128::MAX)),
        "changes": w.changes.iter().map(|c| json!({"ref": c.reference, "from": int(c.from), "to": int(c.to)})).collect::<Vec<_>>(),
        "values": values,
        "lhs": w.lhs.to_string(),
        "rhs": w.rhs.to_string(),
    })
}

impl Report for JsonReport {
    fn render(&self, rules_path: &str, outcomes: &[Outcome]) -> String {
        let [p, h, r, v] = counts(outcomes);
        let items: Vec<J> = outcomes
            .iter()
            .map(|o| {
                let repair = match &o.repair {
                    Repair::NotApplicable => json!({"kind": "not-applicable"}),
                    Repair::Found(w) => json!({"kind": "found", "witness": json_witness(w)}),
                    Repair::Impossible => json!({"kind": "impossible"}),
                    Repair::NotComputed(why) => json!({"kind": "not-computed", "reason": why}),
                };
                json!({
                    "name": o.name,
                    "line": o.line,
                    "status": o.status.as_str(),
                    "counterexample": o.witness.as_ref().map(json_witness),
                    "repair": repair,
                })
            })
            .collect();
        let doc = json!({
            "rules": rules_path,
            "summary": {"total": outcomes.len(), "proven": p, "holds": h, "at_risk": r, "violated": v, "failures": r + v},
            "invariants": items,
        });
        let mut s = serde_json::to_string_pretty(&doc).unwrap_or_default();
        s.push('\n');
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cfginv_domain::Rational;

    fn witness(cost: u128, changes: Vec<Change>) -> Witness {
        Witness {
            clause: "a:r < 5".into(),
            cost,
            changes,
            values: vec![("a:r".into(), Rational::int(5))],
            lhs: Rational::int(5),
            rhs: Rational::new(9, 2).unwrap(),
        }
    }

    fn outcomes() -> Vec<Outcome> {
        let ch = vec![Change {
            reference: "a:r".into(),
            from: 3,
            to: 5,
        }];
        vec![
            Outcome {
                name: "p".into(),
                line: 2,
                status: Status::Proven,
                witness: None,
                repair: Repair::NotApplicable,
            },
            Outcome {
                name: "h".into(),
                line: 3,
                status: Status::Holds,
                witness: None,
                repair: Repair::NotApplicable,
            },
            Outcome {
                name: "r".into(),
                line: 4,
                status: Status::AtRisk,
                witness: Some(witness(2, ch.clone())),
                repair: Repair::NotApplicable,
            },
            Outcome {
                name: "v".into(),
                line: 5,
                status: Status::Violated,
                witness: Some(witness(0, vec![])),
                repair: Repair::Found(witness(1, ch)),
            },
            Outcome {
                name: "i".into(),
                line: 6,
                status: Status::Violated,
                witness: Some(witness(0, vec![])),
                repair: Repair::Impossible,
            },
            Outcome {
                name: "n".into(),
                line: 7,
                status: Status::Violated,
                witness: Some(witness(0, vec![])),
                repair: Repair::NotComputed("motivo"),
            },
        ]
    }

    #[test]
    fn human_output() {
        let s = HumanReport.render("r.cx9", &outcomes());
        assert!(s.starts_with("reglas: r.cx9\n[ok] proven    p (línea 2)\n[ok] holds     h (línea 3)\n[!!] at-risk   r (línea 4)\n"));
        assert!(s.contains("      contraejemplo (distancia 2): a:r 3 -> 5\n        a:r = 5\n        izquierda = 5, derecha = 4.5\n"));
        assert!(s.contains("contraejemplo (distancia 0): valores actuales"));
        assert!(s.contains("reparación mínima (distancia 1): a:r 3 -> 5"));
        assert!(s.contains("reparación: imposible dentro de los rangos declarados"));
        assert!(s.contains("reparación: no calculada (motivo)"));
        assert!(s.ends_with("resumen: 6 invariantes, 1 proven, 1 holds, 1 at-risk, 3 violated\n"));
        let mut empty_vals = outcomes();
        if let Some(w) = empty_vals[2].witness.as_mut() {
            w.values.clear();
        }
        let s = HumanReport.render("r.cx9", &empty_vals[2..3]);
        assert!(s.contains("a:r 3 -> 5\n        izquierda"));
    }

    #[test]
    fn json_output() {
        let s = JsonReport.render("r.cx9", &outcomes());
        let v: J = serde_json::from_str(&s).unwrap();
        assert_eq!(v["rules"], "r.cx9");
        assert_eq!(v["summary"]["total"], 6);
        assert_eq!(v["summary"]["proven"], 1);
        assert_eq!(v["summary"]["holds"], 1);
        assert_eq!(v["summary"]["at_risk"], 1);
        assert_eq!(v["summary"]["violated"], 3);
        assert_eq!(v["summary"]["failures"], 4);
        let inv = &v["invariants"];
        assert_eq!(inv[0]["status"], "proven");
        assert_eq!(inv[0]["counterexample"], J::Null);
        assert_eq!(inv[2]["counterexample"]["cost"], 2);
        assert_eq!(inv[2]["counterexample"]["changes"][0]["to"], 5);
        assert_eq!(inv[2]["counterexample"]["values"]["a:r"], "5");
        assert_eq!(inv[2]["counterexample"]["rhs"], "4.5");
        assert_eq!(inv[3]["repair"]["kind"], "found");
        assert_eq!(inv[3]["repair"]["witness"]["cost"], 1);
        assert_eq!(inv[4]["repair"]["kind"], "impossible");
        assert_eq!(inv[5]["repair"]["kind"], "not-computed");
        assert_eq!(inv[5]["repair"]["reason"], "motivo");
        assert_eq!(inv[0]["repair"]["kind"], "not-applicable");
        assert!(s.ends_with("}\n"));
    }

    #[test]
    fn big_integers_become_strings() {
        assert_eq!(int(5), J::from(5));
        assert_eq!(
            int(i128::from(i64::MAX) + 1),
            J::String("9223372036854775808".into())
        );
    }
}
