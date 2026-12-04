//! DSL de reglas (`.cx9`).
//!
//! ```text
//! # comentario
//! file api   = "deploy/api.yaml"
//! file quota = "deploy/quota.toml"
//! var api:spec.maxReplicas in 1..20
//! invariant cabe-en-la-cuota:
//!     api:spec.maxReplicas * bytes(api:resources.memory) <= bytes(quota:limits.memory)
//! invariant timeouts: ms(api:server.timeout) < ms(api:client.timeout) and api:retries >= 1
//! ```
//!
//! Una línea que empieza con espacios continúa la anterior. En las rutas, `-`
//! es parte de la clave: la resta va con espacios (`a:x - 1`).

use std::collections::BTreeSet;
use std::fmt;

use crate::error::DomainError;
use crate::num::Rational;
use crate::value::{Path, Seg};

/// Referencia `alias:ruta`.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Ref {
    /// Alias del archivo.
    pub alias: String,
    /// Ruta dentro del archivo.
    pub path: Path,
}

impl fmt::Display for Ref {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.alias, self.path)
    }
}

/// Función de unidad.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    /// `bytes(...)`.
    Bytes,
    /// `ms(...)`.
    Ms,
}

/// Argumento de una función de unidad.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UnitArg {
    /// Valor de la configuración.
    Ref(Ref),
    /// Literal entre comillas.
    Lit(String),
}

/// Operador aritmético.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinOp {
    /// `+`
    Add,
    /// `-`
    Sub,
    /// `*`
    Mul,
    /// `/`
    Div,
}

/// Expresión aritmética.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Expr {
    /// Literal.
    Num(Rational),
    /// Referencia a la configuración.
    Ref(Ref),
    /// Función de unidad.
    Unit(Unit, UnitArg),
    /// Opuesto.
    Neg(Box<Expr>),
    /// Operación binaria.
    Bin(BinOp, Box<Expr>, Box<Expr>),
}

impl fmt::Display for Expr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Num(n) => write!(f, "{n}"),
            Self::Ref(r) => write!(f, "{r}"),
            Self::Unit(u, arg) => {
                f.write_str(match u {
                    Unit::Bytes => "bytes(",
                    Unit::Ms => "ms(",
                })?;
                match arg {
                    UnitArg::Ref(r) => write!(f, "{r})"),
                    UnitArg::Lit(s) => write!(f, "{s:?})"),
                }
            }
            Self::Neg(x) => write!(f, "-({x})"),
            Self::Bin(op, a, b) => {
                let o = match op {
                    BinOp::Add => '+',
                    BinOp::Sub => '-',
                    BinOp::Mul => '*',
                    BinOp::Div => '/',
                };
                write!(f, "({a} {o} {b})")
            }
        }
    }
}

/// Comparador.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CmpOp {
    /// `<`
    Lt,
    /// `<=`
    Le,
    /// `>`
    Gt,
    /// `>=`
    Ge,
    /// `==`
    Eq,
}

/// Una comparación de la invariante.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Comparison {
    /// Lado izquierdo.
    pub lhs: Expr,
    /// Comparador.
    pub op: CmpOp,
    /// Lado derecho.
    pub rhs: Expr,
    /// Texto original, para los reportes.
    pub text: String,
}

/// `invariant nombre: c1 and c2 ...`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Invariant {
    /// Nombre único.
    pub name: String,
    /// Conjunción de comparaciones.
    pub clauses: Vec<Comparison>,
    /// Línea donde empieza.
    pub line: usize,
}

/// `var ref in lo..hi`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VarDecl {
    /// Valor ajustable.
    pub target: Ref,
    /// Mínimo (inclusive).
    pub lo: i128,
    /// Máximo (inclusive).
    pub hi: i128,
}

/// `file alias = "ruta"`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileDecl {
    /// Alias.
    pub alias: String,
    /// Ruta relativa al archivo de reglas.
    pub path: String,
}

/// Archivo de reglas completo.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rules {
    /// Archivos.
    pub files: Vec<FileDecl>,
    /// Valores ajustables.
    pub vars: Vec<VarDecl>,
    /// Invariantes.
    pub invariants: Vec<Invariant>,
}

struct Logical {
    chars: Vec<char>,
    pos: Vec<(usize, usize)>,
}

/// Quita comentarios fuera de comillas y une las continuaciones.
fn logical_lines(src: &str) -> Vec<Logical> {
    let mut out: Vec<Logical> = Vec::new();
    for (ln, raw) in src.lines().enumerate() {
        let mut chars = Vec::new();
        let mut pos = Vec::new();
        let mut in_str = false;
        let mut escaped = false;
        for (col, c) in raw.chars().enumerate() {
            if !in_str && c == '#' {
                break;
            }
            if in_str {
                if escaped {
                    escaped = false;
                } else if c == '\\' {
                    escaped = true;
                } else if c == '"' {
                    in_str = false;
                }
            } else if c == '"' {
                in_str = true;
            }
            chars.push(c);
            pos.push((ln + 1, col + 1));
        }
        let blank = chars.iter().all(|c| c.is_whitespace());
        let continuation = raw.starts_with([' ', '\t']);
        match out.last_mut() {
            Some(prev) if continuation && !blank => {
                prev.chars.push(' ');
                prev.pos.push((ln + 1, 1));
                prev.chars.extend(chars);
                prev.pos.extend(pos);
            }
            _ if blank => {}
            _ => out.push(Logical { chars, pos }),
        }
    }
    out
}

struct Cur<'a> {
    l: &'a Logical,
    i: usize,
}

impl Cur<'_> {
    fn peek(&self) -> Option<char> {
        self.l.chars.get(self.i).copied()
    }

    fn peek_at(&self, k: usize) -> Option<char> {
        self.l.chars.get(self.i + k).copied()
    }

    fn ws(&mut self) {
        while self.peek().is_some_and(char::is_whitespace) {
            self.i += 1;
        }
    }

    fn err(&self, msg: impl Into<String>) -> DomainError {
        let (line, col) = self
            .l
            .pos
            .get(self.i)
            .or_else(|| self.l.pos.last())
            .map_or((0, 0), |&(l, c)| {
                (l, if self.i >= self.l.pos.len() { c + 1 } else { c })
            });
        DomainError::RuleSyntax {
            line,
            col,
            msg: msg.into(),
        }
    }

    fn eat(&mut self, c: char) -> bool {
        if self.peek() == Some(c) {
            self.i += 1;
            true
        } else {
            false
        }
    }

    fn expect(&mut self, c: char) -> Result<(), DomainError> {
        self.ws();
        if self.eat(c) {
            Ok(())
        } else {
            Err(self.err(format!("se esperaba '{c}'")))
        }
    }

    fn ident(&mut self) -> Option<String> {
        let start = self.i;
        if !self
            .peek()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        {
            return None;
        }
        while self
            .peek()
            .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
        {
            self.i += 1;
        }
        Some(self.l.chars[start..self.i].iter().collect())
    }

    fn keyword(&mut self, kw: &str) -> bool {
        let save = self.i;
        self.ws();
        match self.ident() {
            Some(w) if w == kw => true,
            _ => {
                self.i = save;
                false
            }
        }
    }

    fn string(&mut self) -> Result<String, DomainError> {
        self.ws();
        if !self.eat('"') {
            return Err(self.err("se esperaba un texto entre comillas"));
        }
        let mut s = String::new();
        loop {
            match self.peek() {
                None => return Err(self.err("texto sin cerrar")),
                Some('"') => {
                    self.i += 1;
                    return Ok(s);
                }
                Some('\\') => {
                    self.i += 1;
                    match self.peek() {
                        Some(c @ ('"' | '\\')) => {
                            s.push(c);
                            self.i += 1;
                        }
                        _ => return Err(self.err("escape inválido")),
                    }
                }
                Some(c) => {
                    s.push(c);
                    self.i += 1;
                }
            }
        }
    }

    fn key(&mut self) -> Result<String, DomainError> {
        if self.peek() == Some('"') {
            return self.string();
        }
        let start = self.i;
        while self
            .peek()
            .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        {
            self.i += 1;
        }
        if start == self.i {
            return Err(self.err("se esperaba una clave"));
        }
        Ok(self.l.chars[start..self.i].iter().collect())
    }

    /// `alias:ruta`, con el alias ya leído.
    fn reference(&mut self, alias: String) -> Result<Ref, DomainError> {
        if !self.eat(':') {
            return Err(self.err("se esperaba ':' después del alias"));
        }
        let mut segs = vec![Seg::Key(self.key()?)];
        loop {
            if self.peek() == Some('.') && self.peek_at(1) != Some('.') {
                self.i += 1;
                segs.push(Seg::Key(self.key()?));
            } else if self.eat('[') {
                let start = self.i;
                while self.peek().is_some_and(|c| c.is_ascii_digit()) {
                    self.i += 1;
                }
                let digits: String = self.l.chars[start..self.i].iter().collect();
                let n = digits
                    .parse::<usize>()
                    .map_err(|_| self.err("índice inválido"))?;
                if !self.eat(']') {
                    return Err(self.err("se esperaba ']'"));
                }
                segs.push(Seg::Index(n));
            } else {
                break;
            }
        }
        Ok(Ref {
            alias,
            path: Path(segs),
        })
    }

    fn number(&mut self) -> Result<Rational, DomainError> {
        let start = self.i;
        while self
            .peek()
            .is_some_and(|c| c.is_ascii_digit() || c == '_' || c == '.')
        {
            if self.peek() == Some('.') && self.peek_at(1) == Some('.') {
                break;
            }
            self.i += 1;
        }
        if matches!(self.peek(), Some('e' | 'E'))
            && self
                .peek_at(1)
                .is_some_and(|c| c.is_ascii_digit() || c == '-' || c == '+')
        {
            self.i += 2;
            while self.peek().is_some_and(|c| c.is_ascii_digit()) {
                self.i += 1;
            }
        }
        let text: String = self.l.chars[start..self.i].iter().collect();
        Rational::parse_decimal(&text).map_err(|_| {
            self.i = start;
            self.err(format!("número inválido '{text}'"))
        })
    }

    fn integer(&mut self) -> Result<i128, DomainError> {
        self.ws();
        let neg = self.eat('-');
        let at = self.i;
        let n = self.number()?;
        if !n.is_integer() {
            self.i = at;
            return Err(self.err("se esperaba un entero"));
        }
        Ok(if neg { -n.numer() } else { n.numer() })
    }

    fn expr(&mut self) -> Result<Expr, DomainError> {
        let mut acc = self.term()?;
        loop {
            self.ws();
            let op = match self.peek() {
                Some('+') => BinOp::Add,
                Some('-') => BinOp::Sub,
                _ => return Ok(acc),
            };
            self.i += 1;
            let rhs = self.term()?;
            acc = Expr::Bin(op, Box::new(acc), Box::new(rhs));
        }
    }

    fn term(&mut self) -> Result<Expr, DomainError> {
        let mut acc = self.unary()?;
        loop {
            self.ws();
            let op = match self.peek() {
                Some('*') => BinOp::Mul,
                Some('/') => BinOp::Div,
                _ => return Ok(acc),
            };
            self.i += 1;
            let rhs = self.unary()?;
            acc = Expr::Bin(op, Box::new(acc), Box::new(rhs));
        }
    }

    fn unary(&mut self) -> Result<Expr, DomainError> {
        self.ws();
        if self.eat('-') {
            return Ok(Expr::Neg(Box::new(self.unary()?)));
        }
        self.atom()
    }

    fn atom(&mut self) -> Result<Expr, DomainError> {
        self.ws();
        match self.peek() {
            Some('(') => {
                self.i += 1;
                let e = self.expr()?;
                self.expect(')')?;
                Ok(e)
            }
            Some(c) if c.is_ascii_digit() || c == '.' => Ok(Expr::Num(self.number()?)),
            Some(c) if c.is_ascii_alphabetic() || c == '_' => {
                let at = self.i;
                let name = self.ident().unwrap_or_default();
                if self.peek() == Some(':') {
                    return Ok(Expr::Ref(self.reference(name)?));
                }
                let unit = match name.as_str() {
                    "bytes" => Unit::Bytes,
                    "ms" => Unit::Ms,
                    _ => {
                        self.i = at;
                        return Err(self.err(format!(
                            "'{name}' no es una referencia alias:ruta ni una función (bytes, ms)"
                        )));
                    }
                };
                self.expect('(')?;
                self.ws();
                let arg = if self.peek() == Some('"') {
                    UnitArg::Lit(self.string()?)
                } else {
                    let alias = self
                        .ident()
                        .ok_or_else(|| self.err("se esperaba una referencia o un texto"))?;
                    UnitArg::Ref(self.reference(alias)?)
                };
                self.expect(')')?;
                Ok(Expr::Unit(unit, arg))
            }
            Some(c) => Err(self.err(format!("carácter inesperado '{c}'"))),
            None => Err(self.err("falta una expresión")),
        }
    }

    fn comparison(&mut self) -> Result<Comparison, DomainError> {
        self.ws();
        let start = self.i;
        let lhs = self.expr()?;
        self.ws();
        let op = match (self.peek(), self.peek_at(1)) {
            (Some('<'), Some('=')) => CmpOp::Le,
            (Some('>'), Some('=')) => CmpOp::Ge,
            (Some('='), Some('=')) => CmpOp::Eq,
            (Some('<'), _) => CmpOp::Lt,
            (Some('>'), _) => CmpOp::Gt,
            _ => return Err(self.err("se esperaba un comparador (<, <=, >, >=, ==)")),
        };
        self.i += if matches!(op, CmpOp::Lt | CmpOp::Gt) {
            1
        } else {
            2
        };
        let rhs = self.expr()?;
        let text: String = self.l.chars[start..self.i].iter().collect();
        Ok(Comparison {
            lhs,
            op,
            rhs,
            text: text.split_whitespace().collect::<Vec<_>>().join(" "),
        })
    }

    fn end(&mut self) -> Result<(), DomainError> {
        self.ws();
        match self.peek() {
            None => Ok(()),
            Some(c) => Err(self.err(format!("sobra '{c}' al final de la línea"))),
        }
    }
}

/// Analiza un archivo de reglas completo.
///
/// # Errors
///
/// `RuleSyntax` con línea y columna, o `UnknownAlias` si se usa un alias sin `file`.
pub fn parse_rules(src: &str) -> Result<Rules, DomainError> {
    let mut rules = Rules::default();
    let mut aliases = BTreeSet::new();
    let mut names = BTreeSet::new();
    let mut targets = BTreeSet::new();
    for l in logical_lines(src) {
        let mut c = Cur { l: &l, i: 0 };
        c.ws();
        let at = c.i;
        let kw = c.ident().unwrap_or_default();
        match kw.as_str() {
            "file" => {
                c.ws();
                let alias = c.ident().ok_or_else(|| c.err("se esperaba un alias"))?;
                if !aliases.insert(alias.clone()) {
                    c.i = at;
                    return Err(c.err(format!("alias repetido '{alias}'")));
                }
                c.expect('=')?;
                let path = c.string()?;
                c.end()?;
                rules.files.push(FileDecl { alias, path });
            }
            "var" => {
                c.ws();
                let alias = c.ident().ok_or_else(|| c.err("se esperaba alias:ruta"))?;
                let target = c.reference(alias)?;
                if !c.keyword("in") {
                    c.ws();
                    return Err(c.err("se esperaba 'in'"));
                }
                let lo = c.integer()?;
                c.ws();
                if !(c.eat('.') && c.eat('.')) {
                    return Err(c.err("se esperaba '..'"));
                }
                let hi = c.integer()?;
                if lo > hi {
                    return Err(c.err(format!("rango vacío {lo}..{hi}")));
                }
                c.end()?;
                if !targets.insert(target.clone()) {
                    c.i = at;
                    return Err(c.err(format!("var repetida '{target}'")));
                }
                rules.vars.push(VarDecl { target, lo, hi });
            }
            "invariant" => {
                c.ws();
                let start = c.i;
                while c
                    .peek()
                    .is_some_and(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '.'))
                {
                    c.i += 1;
                }
                if start == c.i {
                    return Err(c.err("se esperaba el nombre de la invariante"));
                }
                let name: String = l.chars[start..c.i].iter().collect();
                if !names.insert(name.clone()) {
                    c.i = start;
                    return Err(c.err(format!("invariante repetida '{name}'")));
                }
                c.expect(':')?;
                let mut clauses = vec![c.comparison()?];
                while c.keyword("and") {
                    clauses.push(c.comparison()?);
                }
                c.end()?;
                rules.invariants.push(Invariant {
                    name,
                    clauses,
                    line: l.pos[0].0,
                });
            }
            _ => {
                c.i = at;
                return Err(c.err("se esperaba 'file', 'var' o 'invariant'"));
            }
        }
    }
    check_aliases(&rules, &aliases)?;
    Ok(rules)
}

fn check_aliases(rules: &Rules, aliases: &BTreeSet<String>) -> Result<(), DomainError> {
    fn walk(e: &Expr, aliases: &BTreeSet<String>) -> Result<(), DomainError> {
        let check = |r: &Ref| {
            if aliases.contains(&r.alias) {
                Ok(())
            } else {
                Err(DomainError::UnknownAlias(r.alias.clone()))
            }
        };
        match e {
            Expr::Num(_) | Expr::Unit(_, UnitArg::Lit(_)) => Ok(()),
            Expr::Ref(r) | Expr::Unit(_, UnitArg::Ref(r)) => check(r),
            Expr::Neg(x) => walk(x, aliases),
            Expr::Bin(_, a, b) => {
                walk(a, aliases)?;
                walk(b, aliases)
            }
        }
    }
    for v in &rules.vars {
        if !aliases.contains(&v.target.alias) {
            return Err(DomainError::UnknownAlias(v.target.alias.clone()));
        }
    }
    for inv in &rules.invariants {
        for cl in &inv.clauses {
            walk(&cl.lhs, aliases)?;
            walk(&cl.rhs, aliases)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn key(k: &str) -> Seg {
        Seg::Key(k.into())
    }

    fn syntax_at(src: &str) -> (usize, usize) {
        match parse_rules(src) {
            Err(DomainError::RuleSyntax { line, col, .. }) => (line, col),
            other => panic!("se esperaba RuleSyntax, vino {other:?}"),
        }
    }

    const FULL: &str = r#"
# reglas de ejemplo
file api = "deploy/api.yaml"
file quota = "quota.toml"   # comentario al final
var api:spec.maxReplicas in 1..20
var api:retries in -1..1_000
invariant cabe-en.cuota:
    api:spec.maxReplicas * bytes(api:resources.memory)
      <= bytes(quota:limits."mem.total")
invariant t: ms(api:server.timeout) < ms("30s") and api:retries >= 1
invariant arr: api:c[0].p + 2.5 == -(api:c[1].p - 1) / 2
"#;

    #[test]
    fn parses_full_example() {
        let r = parse_rules(FULL).unwrap();
        assert_eq!(r.files.len(), 2);
        assert_eq!(r.files[1].path, "quota.toml");
        assert_eq!(r.vars.len(), 2);
        assert_eq!(r.vars[0].lo, 1);
        assert_eq!(r.vars[0].hi, 20);
        assert_eq!(r.vars[1].lo, -1);
        assert_eq!(r.vars[1].hi, 1000);
        assert_eq!(
            r.vars[0].target.path,
            Path(vec![key("spec"), key("maxReplicas")])
        );
        assert_eq!(r.invariants.len(), 3);
        let inv = &r.invariants[0];
        assert_eq!(inv.name, "cabe-en.cuota");
        assert_eq!(inv.line, 7);
        assert_eq!(inv.clauses.len(), 1);
        assert_eq!(inv.clauses[0].op, CmpOp::Le);
        assert_eq!(
            inv.clauses[0].text,
            "api:spec.maxReplicas * bytes(api:resources.memory) <= bytes(quota:limits.\"mem.total\")"
        );
        match &inv.clauses[0].rhs {
            Expr::Unit(Unit::Bytes, UnitArg::Ref(r)) => {
                assert_eq!(r.path, Path(vec![key("limits"), key("mem.total")]));
            }
            other => panic!("{other:?}"),
        }
        let t = &r.invariants[1];
        assert_eq!(t.clauses.len(), 2);
        assert_eq!(t.clauses[0].op, CmpOp::Lt);
        assert_eq!(t.clauses[1].op, CmpOp::Ge);
        assert_eq!(
            t.clauses[0].rhs,
            Expr::Unit(Unit::Ms, UnitArg::Lit("30s".into()))
        );
        let a = &r.invariants[2].clauses[0];
        assert_eq!(a.op, CmpOp::Eq);
        assert!(matches!(a.rhs, Expr::Bin(BinOp::Div, _, _)));
        match &a.lhs {
            Expr::Bin(BinOp::Add, x, y) => {
                assert_eq!(
                    **x,
                    Expr::Ref(Ref {
                        alias: "api".into(),
                        path: Path(vec![key("c"), Seg::Index(0), key("p")])
                    })
                );
                assert_eq!(**y, Expr::Num(Rational::new(5, 2).unwrap()));
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn precedence_and_associativity() {
        let r = parse_rules("file a = \"x\"\ninvariant p: 1 - 2 - 3 * 4 / 2 > 0").unwrap();
        // ((1 - 2) - ((3 * 4) / 2))
        let lhs = &r.invariants[0].clauses[0].lhs;
        match lhs {
            Expr::Bin(BinOp::Sub, l, rr) => {
                assert!(matches!(**l, Expr::Bin(BinOp::Sub, _, _)));
                match &**rr {
                    Expr::Bin(BinOp::Div, m, _) => {
                        assert!(matches!(**m, Expr::Bin(BinOp::Mul, _, _)));
                    }
                    other => panic!("{other:?}"),
                }
            }
            other => panic!("{other:?}"),
        }
        let r = parse_rules("file a = \"x\"\ninvariant p: --1 > 0 and 1e2 > 5 and 2 > 1").unwrap();
        assert_eq!(r.invariants[0].clauses.len(), 3);
        assert_eq!(
            r.invariants[0].clauses[1].lhs,
            Expr::Num(Rational::int(100))
        );
    }

    #[test]
    fn expr_display() {
        let r = parse_rules(
            "file a = \"x\"\ninvariant p: -a:x * 2 / (1 + bytes(\"1Ki\")) - ms(a:t) > 0",
        )
        .unwrap();
        assert_eq!(
            r.invariants[0].clauses[0].lhs.to_string(),
            "(((-(a:x) * 2) / (1 + bytes(\"1Ki\"))) - ms(a:t))"
        );
    }

    #[test]
    fn ref_display_roundtrips_path() {
        let r = Ref {
            alias: "a".into(),
            path: Path(vec![key("x"), Seg::Index(2), key("y.z")]),
        };
        assert_eq!(r.to_string(), "a:x[2].\"y.z\"");
    }

    #[test]
    fn syntax_errors_have_positions() {
        let cases: [(&str, (usize, usize)); 29] = [
            ("bogus", (1, 1)),
            ("file a = x", (1, 10)),
            ("file a \"x\"", (1, 8)),
            ("file a = \"x\"\nfile a = \"y\"", (2, 1)),
            ("file a = \"x\"\nvar a:b in 5..1", (2, 16)),
            ("file a = \"x\"\nvar a:b 1..2", (2, 9)),
            ("file a = \"x\"\nvar a:b in 1.5..2", (2, 12)),
            ("file a = \"x\"\nvar a:b in 1-2", (2, 13)),
            ("file a = \"x\"\nvar a:b in 1..2\nvar a:b in 1..3", (3, 1)),
            ("file a = \"x\"\ninvariant p: a:x", (2, 17)),
            ("file a = \"x\"\ninvariant p: a:x = 1", (2, 18)),
            ("file a = \"x\"\ninvariant p: foo(a:x) > 1", (2, 14)),
            (
                "file a = \"x\"\ninvariant p: 1 > 0\ninvariant p: 2 > 1",
                (3, 11),
            ),
            ("file a = \"x\"\ninvariant : 1 > 0", (2, 11)),
            ("file a = \"x\"\ninvariant p: (1 > 0", (2, 17)),
            ("file a = \"x\"\ninvariant p: 1 > 0 extra", (2, 20)),
            ("file a = \"x\"\ninvariant p: a:x[q] > 0", (2, 18)),
            ("file a = \"x\"\ninvariant p: a:x[1 > 0", (2, 19)),
            ("file a = \"x\"\ninvariant p: a: > 0", (2, 16)),
            ("file a = \"x\"\ninvariant p: bytes(\"1Mi) > 0", (2, 29)),
            ("file a = \"x\"\ninvariant p: bytes(\"\\n\") > 0", (2, 22)),
            ("file a = \"x\"\ninvariant p: 1 >", (2, 17)),
            ("file a = \"x\"\ninvariant p: $ > 1", (2, 14)),
            ("file a = \"x\"\ninvariant p: 1.2.3 > 1", (2, 14)),
            ("file a = \"x\"\ninvariant p: bytes(1) > 1", (2, 20)),
            ("file = \"x\"", (1, 6)),
            ("var 1..2", (1, 5)),
            ("file a = \"x\"\nvar a 1..2", (2, 6)),
            ("file a = \"x\"\nvar a:b in 1.2", (2, 12)),
        ];
        let bad: Vec<String> = cases
            .iter()
            .filter(|(src, want)| syntax_at(src) != *want)
            .map(|(src, want)| format!("{src:?}: {:?} != {want:?}", syntax_at(src)))
            .collect();
        assert!(bad.is_empty(), "{bad:#?}");
    }

    #[test]
    fn unknown_alias() {
        assert_eq!(
            parse_rules("invariant p: z:x > 1"),
            Err(DomainError::UnknownAlias("z".into()))
        );
        assert_eq!(
            parse_rules("var z:x in 1..2"),
            Err(DomainError::UnknownAlias("z".into()))
        );
        assert_eq!(
            parse_rules("file a = \"x\"\ninvariant p: bytes(z:x) > -a:y"),
            Err(DomainError::UnknownAlias("z".into()))
        );
        assert_eq!(
            parse_rules("file a = \"x\"\ninvariant p: 1 > (a:y + z:q)"),
            Err(DomainError::UnknownAlias("z".into()))
        );
    }

    #[test]
    fn escapes_and_comments_in_strings() {
        let r = parse_rules("file a = \"di#r/\\\"q\\\\\" # real").unwrap();
        assert_eq!(r.files[0].path, "di#r/\"q\\");
    }

    #[test]
    fn empty_and_comment_only() {
        assert_eq!(parse_rules("").unwrap(), Rules::default());
        assert_eq!(parse_rules("# nada\n\n   \n").unwrap(), Rules::default());
    }

    proptest! {
        #[test]
        fn never_panics(s in "\\PC{0,80}") {
            let _ = parse_rules(&s);
        }

        #[test]
        fn never_panics_on_dsl_alphabet(s in "[a-z:.\\[\\]0-9 <>=()*/+\"\\-\n#]{0,60}") {
            let _ = parse_rules(&format!("file a = \"x\"\n{s}"));
        }

        #[test]
        fn var_range_roundtrip(lo in -10_000i64..10_000, span in 0i64..10_000) {
            let hi = lo + span;
            let r = parse_rules(&format!("file a = \"x\"\nvar a:k in {lo}..{hi}")).unwrap();
            prop_assert_eq!(r.vars[0].lo, i128::from(lo));
            prop_assert_eq!(r.vars[0].hi, i128::from(hi));
        }
    }
}

#[cfg(test)]
mod edge_tests {
    use super::*;

    fn lhs(src: &str) -> Expr {
        let r = parse_rules(&format!("file a = \"x\"\ninvariant p: {src} > 0")).unwrap();
        r.invariants[0].clauses[0].lhs.clone()
    }

    fn syntax_pos(src: &str) -> (usize, usize) {
        match parse_rules(src) {
            Err(DomainError::RuleSyntax { line, col, .. }) => (line, col),
            other => panic!("se esperaba error de sintaxis, hubo {other:?}"),
        }
    }

    #[test]
    fn keys_accept_dash_and_underscore() {
        for key in ["max-conn", "max_conn", "a-b_c9"] {
            match lhs(&format!("a:{key}")) {
                Expr::Ref(r) => assert_eq!(r.path, Path(vec![Seg::Key(key.into())])),
                e => panic!("{e:?}"),
            }
        }
    }

    #[test]
    fn exponent_literals() {
        let cases = [
            ("1e3", Rational::new(1000, 1)),
            ("2E2", Rational::new(200, 1)),
            ("1e+2", Rational::new(100, 1)),
            ("5e-1", Rational::new(1, 2)),
            ("12e1", Rational::new(120, 1)),
        ];
        for (text, want) in cases {
            assert_eq!(lhs(text), Expr::Num(want.unwrap()), "{text}");
        }
    }

    #[test]
    fn alias_may_start_with_underscore() {
        let r = parse_rules("file _a = \"x\"\ninvariant p: _a:k > 0").unwrap();
        match &r.invariants[0].clauses[0].lhs {
            Expr::Ref(r) => assert_eq!(r.alias, "_a"),
            e => panic!("{e:?}"),
        }
    }

    #[test]
    fn unexpected_symbol_is_reported_where_it_is() {
        assert_eq!(syntax_pos("invariant p: @ > 0"), (1, 14));
        assert_eq!(syntax_pos("invariant p: 1 > $"), (1, 18));
        match parse_rules("invariant p: @ > 0") {
            Err(DomainError::RuleSyntax { msg, .. }) => {
                assert_eq!(msg, "carácter inesperado '@'");
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn singleton_range_is_valid() {
        let r = parse_rules("file a = \"x\"\nvar a:k in 5..5").unwrap();
        assert_eq!((r.vars[0].lo, r.vars[0].hi), (5, 5));
    }

    #[test]
    fn error_on_continuation_join_points_to_second_line() {
        // `a:` + espacio sintético + `k`: la clave falta justo en la unión.
        assert_eq!(
            syntax_pos("file a = \"x\"\ninvariant p: a:\n  k > 0"),
            (3, 1)
        );
        assert_eq!(
            syntax_pos("file a = \"x\"\n\ninvariant p: a:\n k > 0"),
            (4, 1)
        );
    }
}
