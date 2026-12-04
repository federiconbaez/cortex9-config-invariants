//! Traducción de expresiones a formas lineales sobre las `var`.

use std::collections::BTreeMap;

use crate::error::DomainError;
use crate::num::Rational;
use crate::rules::{BinOp, Expr, Ref, Unit, UnitArg, VarDecl};
use crate::units;
use crate::value::Value;

/// `constant + Σ terms[i]·x[i]`, con `i` índice de la `var`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LinExpr {
    /// Coeficientes no nulos.
    pub terms: BTreeMap<usize, Rational>,
    /// Término independiente.
    pub constant: Rational,
}

impl LinExpr {
    /// Constante.
    pub fn constant(c: Rational) -> Self {
        Self {
            terms: BTreeMap::new(),
            constant: c,
        }
    }

    /// Variable `i`.
    pub fn var(i: usize) -> Self {
        let mut terms = BTreeMap::new();
        terms.insert(i, Rational::ONE);
        Self {
            terms,
            constant: Rational::ZERO,
        }
    }

    /// `true` si no depende de ninguna `var`.
    pub fn is_constant(&self) -> bool {
        self.terms.is_empty()
    }

    /// Suma.
    ///
    /// # Errors
    ///
    /// `Overflow`.
    pub fn add(&self, o: &Self) -> Result<Self, DomainError> {
        let mut terms = self.terms.clone();
        for (&i, &c) in &o.terms {
            let v = terms
                .get(&i)
                .copied()
                .unwrap_or(Rational::ZERO)
                .checked_add(c)?;
            if v.signum() == 0 {
                terms.remove(&i);
            } else {
                terms.insert(i, v);
            }
        }
        Ok(Self {
            terms,
            constant: self.constant.checked_add(o.constant)?,
        })
    }

    /// Producto por una constante.
    ///
    /// # Errors
    ///
    /// `Overflow`.
    pub fn scale(&self, k: Rational) -> Result<Self, DomainError> {
        if k.signum() == 0 {
            return Ok(Self::constant(Rational::ZERO));
        }
        let mut terms = BTreeMap::new();
        for (&i, &c) in &self.terms {
            terms.insert(i, c.checked_mul(k)?);
        }
        Ok(Self {
            terms,
            constant: self.constant.checked_mul(k)?,
        })
    }

    /// Resta.
    ///
    /// # Errors
    ///
    /// `Overflow`.
    pub fn sub(&self, o: &Self) -> Result<Self, DomainError> {
        self.add(&o.scale(Rational::int(-1))?)
    }

    /// Valor con `x[i]` para cada `var`.
    ///
    /// # Errors
    ///
    /// `Overflow`.
    pub fn eval(&self, x: &[i128]) -> Result<Rational, DomainError> {
        let mut acc = self.constant;
        for (&i, &c) in &self.terms {
            acc = acc.checked_add(c.checked_mul(Rational::int(x[i]))?)?;
        }
        Ok(acc)
    }
}

/// Entorno de evaluación: configuraciones por alias y `var` declaradas.
pub struct Env<'a> {
    /// Configuración de cada alias.
    pub configs: &'a BTreeMap<String, Value>,
    /// `var` declaradas, en orden.
    pub vars: &'a [VarDecl],
}

impl Env<'_> {
    /// Valor crudo de una referencia.
    ///
    /// # Errors
    ///
    /// `UnknownAlias` o `MissingKey`.
    pub fn lookup(&self, r: &Ref) -> Result<&Value, DomainError> {
        self.configs
            .get(&r.alias)
            .ok_or_else(|| DomainError::UnknownAlias(r.alias.clone()))?
            .get(&r.path)
            .ok_or_else(|| DomainError::MissingKey(r.to_string()))
    }

    /// Índice de la `var` que declara `r`, si hay.
    pub fn var_index(&self, r: &Ref) -> Option<usize> {
        self.vars.iter().position(|v| v.target == *r)
    }

    /// Valor numérico de una referencia (acepta textos numéricos).
    ///
    /// # Errors
    ///
    /// `UnknownAlias`, `MissingKey` o `NotANumber`.
    pub fn number(&self, r: &Ref) -> Result<Rational, DomainError> {
        match self.lookup(r)? {
            Value::Num(n) => Ok(*n),
            Value::Str(s) => {
                Rational::parse_decimal(s).map_err(|_| DomainError::NotANumber(r.to_string()))
            }
            _ => Err(DomainError::NotANumber(r.to_string())),
        }
    }

    fn unit(&self, u: Unit, arg: &UnitArg) -> Result<Rational, DomainError> {
        let conv = |s: &str| match u {
            Unit::Bytes => units::bytes(s),
            Unit::Ms => units::millis(s),
        };
        match arg {
            UnitArg::Lit(s) => conv(s),
            UnitArg::Ref(r) => {
                if self.var_index(r).is_some() {
                    return Err(DomainError::UnitOnVar(r.to_string()));
                }
                match self.lookup(r)? {
                    Value::Num(n) => Ok(*n),
                    Value::Str(s) => conv(s).map_err(|e| match e {
                        DomainError::Overflow => e,
                        _ => DomainError::NotANumber(r.to_string()),
                    }),
                    _ => Err(DomainError::NotANumber(r.to_string())),
                }
            }
        }
    }
}

/// Forma lineal de `e`.
///
/// # Errors
///
/// `NonLinear` si multiplica o divide términos con `var`; además los errores de
/// búsqueda de valores y aritméticos.
pub fn lower(e: &Expr, env: &Env<'_>) -> Result<LinExpr, DomainError> {
    match e {
        Expr::Num(n) => Ok(LinExpr::constant(*n)),
        Expr::Ref(r) => match env.var_index(r) {
            Some(i) => Ok(LinExpr::var(i)),
            None => Ok(LinExpr::constant(env.number(r)?)),
        },
        Expr::Unit(u, arg) => Ok(LinExpr::constant(env.unit(*u, arg)?)),
        Expr::Neg(x) => lower(x, env)?.scale(Rational::int(-1)),
        Expr::Bin(op, a, b) => {
            let (l, r) = (lower(a, env)?, lower(b, env)?);
            match op {
                BinOp::Add => l.add(&r),
                BinOp::Sub => l.sub(&r),
                BinOp::Mul => {
                    if l.is_constant() {
                        r.scale(l.constant)
                    } else if r.is_constant() {
                        l.scale(r.constant)
                    } else {
                        Err(DomainError::NonLinear(e.to_string()))
                    }
                }
                BinOp::Div => {
                    if !r.is_constant() {
                        Err(DomainError::NonLinear(e.to_string()))
                    } else if r.constant.signum() == 0 {
                        Err(DomainError::DivisionByZero)
                    } else {
                        l.scale(Rational::ONE.checked_div(r.constant)?)
                    }
                }
            }
        }
    }
}

/// Subexpresiones hoja (referencias y unidades) en orden de aparición, sin repetir.
pub fn leaves(e: &Expr, out: &mut Vec<Expr>) {
    match e {
        Expr::Num(_) => {}
        Expr::Ref(_) | Expr::Unit(..) => {
            if !out.contains(e) {
                out.push(e.clone());
            }
        }
        Expr::Neg(x) => leaves(x, out),
        Expr::Bin(_, a, b) => {
            leaves(a, out);
            leaves(b, out);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::parse_rules;
    use crate::value::{Path, Seg};

    fn cfg() -> BTreeMap<String, Value> {
        let mut m = BTreeMap::new();
        m.insert("r".to_string(), Value::Num(Rational::int(3)));
        m.insert("mem".to_string(), Value::Str("1Ki".into()));
        m.insert("port".to_string(), Value::Str("8080".into()));
        m.insert("flag".to_string(), Value::Bool(true));
        m.insert("t".to_string(), Value::Str("1.5s".into()));
        m.insert("big".to_string(), Value::Str("1e300Ki".into()));
        let mut c = BTreeMap::new();
        c.insert("a".to_string(), Value::Map(m));
        c
    }

    fn lower_src(src: &str, vars: &str) -> Result<LinExpr, DomainError> {
        let rules =
            parse_rules(&format!("file a = \"x\"\n{vars}\ninvariant p: {src} > 0")).unwrap();
        let configs = cfg();
        let env = Env {
            configs: &configs,
            vars: &rules.vars,
        };
        lower(&rules.invariants[0].clauses[0].lhs, &env)
    }

    fn c(n: i128) -> LinExpr {
        LinExpr::constant(Rational::int(n))
    }

    #[test]
    fn constants_fold() {
        assert_eq!(lower_src("a:r * 2 + 1", "").unwrap(), c(7));
        assert_eq!(lower_src("bytes(a:mem) / 2", "").unwrap(), c(512));
        assert_eq!(lower_src("a:port - 80", "").unwrap(), c(8000));
        assert_eq!(lower_src("ms(a:t)", "").unwrap(), c(1500));
        assert_eq!(lower_src("ms(a:r)", "").unwrap(), c(3));
        assert_eq!(lower_src("-(a:r)", "").unwrap(), c(-3));
    }

    #[test]
    fn vars_stay_symbolic() {
        let e = lower_src("2 * a:r + a:r * 3 - 1", "var a:r in 0..9").unwrap();
        assert_eq!(e.terms.get(&0), Some(&Rational::int(5)));
        assert_eq!(e.constant, Rational::int(-1));
        assert_eq!(e.eval(&[4]).unwrap(), Rational::int(19));
        let z = lower_src("a:r - a:r", "var a:r in 0..9").unwrap();
        assert!(z.is_constant());
        assert_eq!(lower_src("a:r * 0", "var a:r in 0..9").unwrap(), c(0));
        let d = lower_src("a:r / 4", "var a:r in 0..9").unwrap();
        assert_eq!(d.terms.get(&0), Some(&Rational::new(1, 4).unwrap()));
    }

    #[test]
    fn errors() {
        assert!(matches!(
            lower_src("a:r * a:r", "var a:r in 0..9"),
            Err(DomainError::NonLinear(_))
        ));
        assert!(matches!(
            lower_src("1 / a:r", "var a:r in 0..9"),
            Err(DomainError::NonLinear(_))
        ));
        assert_eq!(
            lower_src("1 / (a:r - 3)", ""),
            Err(DomainError::DivisionByZero)
        );
        assert_eq!(
            lower_src("a:nope", ""),
            Err(DomainError::MissingKey("a:nope".into()))
        );
        assert_eq!(
            lower_src("a:flag", ""),
            Err(DomainError::NotANumber("a:flag".into()))
        );
        assert_eq!(
            lower_src("a:mem", ""),
            Err(DomainError::NotANumber("a:mem".into()))
        );
        assert_eq!(
            lower_src("bytes(a:flag)", ""),
            Err(DomainError::NotANumber("a:flag".into()))
        );
        assert_eq!(
            lower_src("bytes(a:t)", ""),
            Err(DomainError::NotANumber("a:t".into()))
        );
        assert_eq!(lower_src("bytes(a:big)", ""), Err(DomainError::Overflow));
        assert_eq!(
            lower_src("ms(\"zz\")", ""),
            Err(DomainError::NotANumber("zz".into()))
        );
        assert_eq!(
            lower_src("bytes(a:r)", "var a:r in 0..9"),
            Err(DomainError::UnitOnVar("a:r".into()))
        );
    }

    #[test]
    fn unknown_alias_at_lookup() {
        let configs = BTreeMap::new();
        let env = Env {
            configs: &configs,
            vars: &[],
        };
        let r = Ref {
            alias: "q".into(),
            path: Path(vec![Seg::Key("x".into())]),
        };
        assert_eq!(env.lookup(&r), Err(DomainError::UnknownAlias("q".into())));
    }

    #[test]
    fn leaves_in_order_without_duplicates() {
        let rules = parse_rules("file a = \"x\"\ninvariant p: a:r + 2 * a:r - bytes(a:mem) > -a:t")
            .unwrap();
        let cl = &rules.invariants[0].clauses[0];
        let mut out = Vec::new();
        leaves(&cl.lhs, &mut out);
        leaves(&cl.rhs, &mut out);
        let shown: Vec<String> = out.iter().map(ToString::to_string).collect();
        assert_eq!(shown, vec!["a:r", "bytes(a:mem)", "a:t"]);
    }
}
