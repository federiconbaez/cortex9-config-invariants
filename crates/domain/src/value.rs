//! Árbol de configuración normalizado (igual para YAML, TOML y JSON) y rutas.

use std::collections::BTreeMap;
use std::fmt;

use crate::num::Rational;

/// Valor de configuración.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    /// Nulo.
    Null,
    /// Booleano.
    Bool(bool),
    /// Número exacto.
    Num(Rational),
    /// Texto.
    Str(String),
    /// Lista.
    List(Vec<Value>),
    /// Mapa con claves ordenadas.
    Map(BTreeMap<String, Value>),
}

/// Segmento de ruta.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Seg {
    /// Clave de mapa.
    Key(String),
    /// Índice de lista.
    Index(usize),
}

/// Ruta dentro de un archivo: `spec.containers[0].resources`.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub struct Path(pub Vec<Seg>);

fn plain_key(k: &str) -> bool {
    !k.is_empty()
        && k.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

impl fmt::Display for Path {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, s) in self.0.iter().enumerate() {
            match s {
                Seg::Key(k) => {
                    if i > 0 {
                        f.write_str(".")?;
                    }
                    if plain_key(k) {
                        f.write_str(k)?;
                    } else {
                        write!(f, "\"{}\"", k.replace('\\', "\\\\").replace('"', "\\\""))?;
                    }
                }
                Seg::Index(n) => write!(f, "[{n}]")?,
            }
        }
        Ok(())
    }
}

impl Value {
    /// Busca `path`; `None` si algún segmento no existe.
    pub fn get(&self, path: &Path) -> Option<&Value> {
        let mut cur = self;
        for seg in &path.0 {
            cur = match (seg, cur) {
                (Seg::Key(k), Value::Map(m)) => m.get(k)?,
                (Seg::Index(i), Value::List(l)) => l.get(*i)?,
                _ => return None,
            };
        }
        Some(cur)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Value {
        let mut inner = BTreeMap::new();
        inner.insert("memory".to_string(), Value::Str("512Mi".into()));
        inner.insert("cpu".to_string(), Value::Num(Rational::int(2)));
        let mut root = BTreeMap::new();
        root.insert(
            "containers".to_string(),
            Value::List(vec![Value::Map(inner), Value::Null]),
        );
        root.insert("a.b".to_string(), Value::Bool(true));
        Value::Map(root)
    }

    #[test]
    fn get_follows_keys_and_indexes() {
        let v = sample();
        let p = Path(vec![
            Seg::Key("containers".into()),
            Seg::Index(0),
            Seg::Key("memory".into()),
        ]);
        assert_eq!(v.get(&p), Some(&Value::Str("512Mi".into())));
        assert_eq!(
            v.get(&Path(vec![Seg::Key("a.b".into())])),
            Some(&Value::Bool(true))
        );
        assert_eq!(v.get(&Path::default()), Some(&v));
    }

    #[test]
    fn get_misses() {
        let v = sample();
        assert_eq!(v.get(&Path(vec![Seg::Key("nope".into())])), None);
        assert_eq!(
            v.get(&Path(vec![Seg::Key("containers".into()), Seg::Index(9)])),
            None
        );
        assert_eq!(v.get(&Path(vec![Seg::Index(0)])), None);
        assert_eq!(
            v.get(&Path(vec![
                Seg::Key("containers".into()),
                Seg::Key("x".into())
            ])),
            None
        );
    }

    #[test]
    fn display_quotes_odd_keys() {
        let p = Path(vec![
            Seg::Key("metadata".into()),
            Seg::Key("annotations".into()),
            Seg::Key("a.io/x\"y".into()),
            Seg::Index(3),
            Seg::Key("k_1-z".into()),
        ]);
        assert_eq!(
            p.to_string(),
            "metadata.annotations.\"a.io/x\\\"y\"[3].k_1-z"
        );
        assert_eq!(Path(vec![Seg::Key(String::new())]).to_string(), "\"\"");
    }
}
