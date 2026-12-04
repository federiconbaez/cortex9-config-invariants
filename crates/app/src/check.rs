//! Caso de uso `check`: reglas + configuraciones -> resultados.

use std::collections::BTreeMap;
use std::fmt;
use std::path::Path;

use cfginv_domain::{analyze, parse_rules, DomainError, Outcome};
use cfginv_ports::{ConfigLoadError, ConfigSource, Solver};

/// Error del caso de uso.
#[derive(Debug, PartialEq, Eq)]
pub enum AppError {
    /// Reglas inválidas o problema al evaluar.
    Domain(DomainError),
    /// Un archivo de configuración no se pudo cargar.
    Config {
        /// Alias del archivo.
        alias: String,
        /// Detalle.
        source: ConfigLoadError,
    },
}

impl fmt::Display for AppError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Domain(e) => write!(f, "{e}"),
            Self::Config { alias, source } => write!(f, "no se pudo cargar '{alias}': {source}"),
        }
    }
}

impl std::error::Error for AppError {}

impl From<DomainError> for AppError {
    fn from(e: DomainError) -> Self {
        Self::Domain(e)
    }
}

/// Analiza `rules_text`; las rutas de `file` son relativas a `base_dir`.
///
/// # Errors
///
/// `AppError::Domain` si las reglas no parsean o no se pueden evaluar;
/// `AppError::Config` si falla la carga de un archivo.
pub fn check(
    rules_text: &str,
    base_dir: &Path,
    source: &dyn ConfigSource,
    solver: &dyn Solver,
) -> Result<Vec<Outcome>, AppError> {
    let rules = parse_rules(rules_text)?;
    let mut configs = BTreeMap::new();
    for f in &rules.files {
        let value = source
            .load(&base_dir.join(&f.path))
            .map_err(|source| AppError::Config {
                alias: f.alias.clone(),
                source,
            })?;
        configs.insert(f.alias.clone(), value);
    }
    Ok(analyze(&rules, &configs, |p| solver.nearest(p))?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use cfginv_adapters::{GreedyBoxSolver, MemConfigSource};
    use cfginv_domain::{Rational, Status, Value};

    fn src() -> MemConfigSource {
        let mut m = MemConfigSource::default();
        let mut spec = BTreeMap::new();
        spec.insert("replicas".to_string(), Value::Num(Rational::int(2)));
        spec.insert("memory".to_string(), Value::Str("512Mi".into()));
        m.insert(
            "base/app.yaml",
            Value::Map([("spec".to_string(), Value::Map(spec))].into()),
        );
        m.insert(
            "base/quota.toml",
            Value::Map([("limit".to_string(), Value::Str("4Gi".into()))].into()),
        );
        m
    }

    const RULES: &str = "file app = \"app.yaml\"\nfile q = \"quota.toml\"\nvar app:spec.replicas in 1..10\ninvariant fit: app:spec.replicas * bytes(app:spec.memory) <= bytes(q:limit)\n";

    #[test]
    fn end_to_end_with_fakes() {
        let out = check(RULES, Path::new("base"), &src(), &GreedyBoxSolver).unwrap();
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].status, Status::AtRisk);
        assert_eq!(out[0].witness.as_ref().unwrap().changes[0].to, 9);
    }

    #[test]
    fn config_errors_name_the_alias() {
        let e = check(RULES, Path::new("otro"), &src(), &GreedyBoxSolver).unwrap_err();
        match &e {
            AppError::Config { alias, source } => {
                assert_eq!(alias, "app");
                assert_eq!(source.path, "otro/app.yaml");
            }
            AppError::Domain(d) => panic!("{d}"),
        }
        assert_eq!(
            e.to_string(),
            "no se pudo cargar 'app': otro/app.yaml: no existe"
        );
    }

    #[test]
    fn domain_errors_pass_through() {
        let e = check("nada", Path::new("base"), &src(), &GreedyBoxSolver).unwrap_err();
        assert!(matches!(
            e,
            AppError::Domain(DomainError::RuleSyntax { line: 1, .. })
        ));
        assert_eq!(
            e.to_string(),
            "reglas:1:1: se esperaba 'file', 'var' o 'invariant'"
        );
    }
}
