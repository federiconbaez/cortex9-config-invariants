//! Puertos: lo único que el núcleo sabe del mundo exterior.

use std::fmt;
use std::path::Path;

use cfginv_domain::{Assignment, DomainError, Outcome, Problem, Value};

/// Error al cargar un archivo de configuración.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfigLoadError {
    /// Archivo.
    pub path: String,
    /// Motivo.
    pub msg: String,
}

impl fmt::Display for ConfigLoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.path, self.msg)
    }
}

impl std::error::Error for ConfigLoadError {}

/// Fuente de configuraciones (YAML, TOML, JSON).
pub trait ConfigSource {
    /// Lee y normaliza el archivo.
    ///
    /// # Errors
    ///
    /// `ConfigLoadError` si no existe, no se puede leer o tiene sintaxis inválida.
    fn load(&self, path: &Path) -> Result<Value, ConfigLoadError>;
}

/// Punto más cercano de una caja que cumple una desigualdad lineal.
pub trait Solver {
    /// Nombre estable.
    fn name(&self) -> &'static str;

    /// Resuelve `p`; `None` si no hay solución dentro de la caja.
    ///
    /// # Errors
    ///
    /// `DomainError::Overflow` si la aritmética excede `i128`.
    fn nearest(&self, p: &Problem) -> Result<Option<Assignment>, DomainError>;
}

/// Presentación de resultados (humana o JSON).
pub trait Report {
    /// Texto completo de la salida.
    fn render(&self, rules_path: &str, outcomes: &[Outcome]) -> String;
}

/// Azar determinista.
pub trait Rng {
    /// Siguiente valor.
    fn next_u64(&mut self) -> u64;

    /// Uniforme en `lo..=hi` (sin sesgo, por rechazo).
    fn range(&mut self, lo: i64, hi: i64) -> i64 {
        assert!(lo <= hi, "rango vacío");
        let span = u64::try_from(i128::from(hi) - i128::from(lo) + 1).unwrap_or(0);
        if span == 0 {
            // rango completo de i64
            return i64::from_ne_bytes(self.next_u64().to_ne_bytes());
        }
        let zone = u64::MAX - (u64::MAX % span);
        loop {
            let x = self.next_u64();
            if x < zone {
                let off = i128::from(x % span);
                return i64::try_from(i128::from(lo) + off).unwrap_or(lo);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Seq(Vec<u64>);
    impl Rng for Seq {
        fn next_u64(&mut self) -> u64 {
            self.0.remove(0)
        }
    }

    #[test]
    fn range_bounds_and_rejection() {
        let mut r = Seq(vec![u64::MAX, 7, 3]);
        assert_eq!(r.range(0, 9), 7);
        assert_eq!(r.range(-5, -5), -5);
        let mut r = Seq(vec![5]);
        assert_eq!(r.range(i64::MIN, i64::MAX), 5);
    }

    #[test]
    #[should_panic(expected = "rango vacío")]
    fn empty_range_panics() {
        let _ = Seq(vec![]).range(2, 1);
    }

    #[test]
    fn load_error_display() {
        let e = ConfigLoadError {
            path: "a.yaml".into(),
            msg: "x".into(),
        };
        assert_eq!(e.to_string(), "a.yaml: x");
    }
}
