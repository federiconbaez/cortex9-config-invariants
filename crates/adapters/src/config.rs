//! Adapters del puerto `ConfigSource`.
//!
//! YAML, TOML y JSON se normalizan al mismo `Value`: los números pasan por su
//! texto decimal para no perder exactitud, los mapas quedan con claves
//! ordenadas y un YAML con varios documentos se ve como una lista de documentos.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use cfginv_domain::{Rational, Value};
use cfginv_ports::{ConfigLoadError, ConfigSource};
use yaml_rust2::{Yaml, YamlLoader};

/// Lee archivos del disco y elige el formato por extensión.
#[derive(Clone, Copy, Debug, Default)]
pub struct FsConfigSource;

/// Configuraciones en memoria (para tests y para la demo de instancias).
#[derive(Clone, Debug, Default)]
pub struct MemConfigSource {
    files: BTreeMap<PathBuf, Value>,
}

impl MemConfigSource {
    /// Agrega o reemplaza un archivo.
    pub fn insert(&mut self, path: impl Into<PathBuf>, value: Value) {
        self.files.insert(path.into(), value);
    }
}

impl ConfigSource for MemConfigSource {
    fn load(&self, path: &Path) -> Result<Value, ConfigLoadError> {
        self.files
            .get(path)
            .cloned()
            .ok_or_else(|| ConfigLoadError {
                path: path.display().to_string(),
                msg: "no existe".into(),
            })
    }
}

impl ConfigSource for FsConfigSource {
    fn load(&self, path: &Path) -> Result<Value, ConfigLoadError> {
        let err = |msg: String| ConfigLoadError {
            path: path.display().to_string(),
            msg,
        };
        let text = std::fs::read_to_string(path).map_err(|e| err(e.to_string()))?;
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map_or_else(String::new, str::to_ascii_lowercase);
        match ext.as_str() {
            "json" => parse_json(&text),
            "toml" => parse_toml(&text),
            "yaml" | "yml" => parse_yaml(&text),
            other => Err(format!(
                "extensión no soportada '{other}' (yaml, yml, toml, json)"
            )),
        }
        .map_err(err)
    }
}

fn number(text: &str) -> Result<Value, String> {
    Rational::parse_decimal(text)
        .map(Value::Num)
        .map_err(|_| format!("número no representable '{text}'"))
}

/// JSON a `Value`.
///
/// # Errors
///
/// Texto con el motivo si el JSON es inválido.
pub fn parse_json(text: &str) -> Result<Value, String> {
    fn conv(v: &serde_json::Value) -> Result<Value, String> {
        Ok(match v {
            serde_json::Value::Null => Value::Null,
            serde_json::Value::Bool(b) => Value::Bool(*b),
            serde_json::Value::Number(n) => number(&n.to_string())?,
            serde_json::Value::String(s) => Value::Str(s.clone()),
            serde_json::Value::Array(a) => {
                Value::List(a.iter().map(conv).collect::<Result<_, _>>()?)
            }
            serde_json::Value::Object(o) => Value::Map(
                o.iter()
                    .map(|(k, v)| Ok((k.clone(), conv(v)?)))
                    .collect::<Result<_, String>>()?,
            ),
        })
    }
    let v: serde_json::Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    conv(&v)
}

/// TOML a `Value`.
///
/// # Errors
///
/// Texto con el motivo si el TOML es inválido o tiene flotantes no finitos.
pub fn parse_toml(text: &str) -> Result<Value, String> {
    fn conv(v: &toml::Value) -> Result<Value, String> {
        Ok(match v {
            toml::Value::String(s) => Value::Str(s.clone()),
            toml::Value::Integer(i) => Value::Num(Rational::int(i128::from(*i))),
            toml::Value::Float(f) => {
                if !f.is_finite() {
                    return Err(format!("flotante no finito {f}"));
                }
                number(&f.to_string())?
            }
            toml::Value::Boolean(b) => Value::Bool(*b),
            toml::Value::Datetime(d) => Value::Str(d.to_string()),
            toml::Value::Array(a) => Value::List(a.iter().map(conv).collect::<Result<_, _>>()?),
            toml::Value::Table(t) => Value::Map(
                t.iter()
                    .map(|(k, v)| Ok((k.clone(), conv(v)?)))
                    .collect::<Result<_, String>>()?,
            ),
        })
    }
    let v: toml::Table = text
        .parse()
        .map_err(|e: toml::de::Error| e.message().to_string())?;
    conv(&toml::Value::Table(v))
}

/// YAML a `Value`. Varios documentos dan una lista.
///
/// # Errors
///
/// Texto con el motivo si el YAML es inválido o usa claves no escalares.
pub fn parse_yaml(text: &str) -> Result<Value, String> {
    fn key(k: &Yaml) -> Result<String, String> {
        match k {
            Yaml::String(s) | Yaml::Real(s) => Ok(s.clone()),
            Yaml::Integer(i) => Ok(i.to_string()),
            Yaml::Boolean(b) => Ok(b.to_string()),
            Yaml::Null => Ok("null".into()),
            _ => Err("clave de mapa no escalar".into()),
        }
    }
    fn conv(v: &Yaml) -> Result<Value, String> {
        Ok(match v {
            Yaml::Null => Value::Null,
            Yaml::Boolean(b) => Value::Bool(*b),
            Yaml::Integer(i) => Value::Num(Rational::int(i128::from(*i))),
            Yaml::Real(s) => number(s).unwrap_or_else(|_| Value::Str(s.clone())),
            Yaml::String(s) => Value::Str(s.clone()),
            Yaml::Array(a) => Value::List(a.iter().map(conv).collect::<Result<_, _>>()?),
            Yaml::Hash(h) => {
                let mut m = BTreeMap::new();
                for (k, v) in h {
                    m.insert(key(k)?, conv(v)?);
                }
                Value::Map(m)
            }
            Yaml::Alias(_) | Yaml::BadValue => return Err("valor YAML inválido".into()),
        })
    }
    let docs = YamlLoader::load_from_str(text).map_err(|e| e.to_string())?;
    match docs.as_slice() {
        [] => Ok(Value::Null),
        [one] => conv(one),
        many => Ok(Value::List(
            many.iter().map(conv).collect::<Result<_, _>>()?,
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn n(x: i128) -> Value {
        Value::Num(Rational::int(x))
    }

    #[test]
    fn json_types() {
        let v = parse_json(r#"{"a":1,"b":2.5,"c":"x","d":true,"e":null,"f":[1]}"#).unwrap();
        let Value::Map(m) = v else { panic!() };
        assert_eq!(m["a"], n(1));
        assert_eq!(m["b"], Value::Num(Rational::new(5, 2).unwrap()));
        assert_eq!(m["c"], Value::Str("x".into()));
        assert_eq!(m["d"], Value::Bool(true));
        assert_eq!(m["e"], Value::Null);
        assert_eq!(m["f"], Value::List(vec![n(1)]));
        assert!(parse_json("{").is_err());
    }

    #[test]
    fn toml_types() {
        let v =
            parse_toml("a = 1\nb = 0.25\nc = \"x\"\nd = false\ne = 1979-05-27\n[t]\nk = [1, 2]\n")
                .unwrap();
        let Value::Map(m) = v else { panic!() };
        assert_eq!(m["a"], n(1));
        assert_eq!(m["b"], Value::Num(Rational::new(1, 4).unwrap()));
        assert_eq!(m["d"], Value::Bool(false));
        assert_eq!(m["e"], Value::Str("1979-05-27".into()));
        assert_eq!(
            m["t"],
            Value::Map([("k".to_string(), Value::List(vec![n(1), n(2)]))].into())
        );
        assert!(parse_toml("a = ").is_err());
        assert!(parse_toml("a = nan").is_err());
        assert!(parse_toml("a = inf").is_err());
    }

    #[test]
    fn yaml_types_and_documents() {
        let v = parse_yaml("a: 1\nb: 1.5\nc: x\nd: true\ne: ~\n1: k\ntrue: t\nf: .inf\n").unwrap();
        let Value::Map(m) = v else { panic!() };
        assert_eq!(m["a"], n(1));
        assert_eq!(m["b"], Value::Num(Rational::new(3, 2).unwrap()));
        assert_eq!(m["c"], Value::Str("x".into()));
        assert_eq!(m["d"], Value::Bool(true));
        assert_eq!(m["e"], Value::Null);
        assert_eq!(m["1"], Value::Str("k".into()));
        assert_eq!(m["true"], Value::Str("t".into()));
        assert_eq!(m["f"], Value::Str(".inf".into()));
        assert_eq!(parse_yaml("").unwrap(), Value::Null);
        assert_eq!(
            parse_yaml("---\na: 1\n---\na: 2\n").unwrap(),
            Value::List(vec![
                Value::Map([("a".to_string(), n(1))].into()),
                Value::Map([("a".to_string(), n(2))].into())
            ])
        );
        assert!(parse_yaml("a: [1").is_err());
        assert!(parse_yaml("? [1, 2]\n: x\n").is_err());
        assert!(parse_yaml("a: &x 1\nb: *x\n").is_ok());
        assert_eq!(
            parse_yaml("~: 1").unwrap(),
            Value::Map([("null".to_string(), n(1))].into())
        );
        assert_eq!(
            parse_yaml("1.5: 1").unwrap(),
            Value::Map([("1.5".to_string(), n(1))].into())
        );
    }

    #[test]
    fn same_tree_from_three_formats() {
        let y = parse_yaml("spec:\n  replicas: 3\n  mem: 512Mi\n  ratio: 0.5\n").unwrap();
        let t = parse_toml("[spec]\nreplicas = 3\nmem = \"512Mi\"\nratio = 0.5\n").unwrap();
        let j = parse_json(r#"{"spec":{"replicas":3,"mem":"512Mi","ratio":0.5}}"#).unwrap();
        assert_eq!(y, t);
        assert_eq!(t, j);
    }

    #[test]
    fn mem_source() {
        let mut m = MemConfigSource::default();
        m.insert("a.yaml", n(1));
        assert_eq!(m.load(Path::new("a.yaml")).unwrap(), n(1));
        let e = m.load(Path::new("b.yaml")).unwrap_err();
        assert_eq!(e.path, "b.yaml");
        assert_eq!(e.msg, "no existe");
    }

    proptest! {
        #[test]
        fn parsers_never_panic(s in "\\PC{0,64}") {
            let _ = parse_json(&s);
            let _ = parse_toml(&s);
            let _ = parse_yaml(&s);
        }

        #[test]
        fn integers_are_exact_in_all_formats(x in any::<i64>()) {
            let want = n(i128::from(x));
            prop_assert_eq!(parse_json(&x.to_string()).unwrap(), want.clone());
            prop_assert_eq!(parse_yaml(&x.to_string()).unwrap(), want.clone());
            prop_assert_eq!(parse_toml(&format!("v = {x}")).unwrap(), Value::Map([("v".to_string(), want)].into()));
        }
    }
}
