//! Dominio de `cortex9-config-invariants`.
//!
//! Puro: no lee archivos, no consulta reloj, entorno ni azar. El solver entra
//! como función inyectada para que el dominio no dependa de ningún adapter.

pub mod analyze;
pub mod error;
pub mod linear;
pub mod num;
pub mod rules;
pub mod solve;
pub mod units;
pub mod value;

pub use analyze::{analyze, Outcome, Repair, Status, Witness};
pub use error::DomainError;
pub use num::Rational;
pub use rules::{parse_rules, Rules};
pub use solve::{nearest, Assignment, Ineq, Problem, VarBox};
pub use value::{Path, Value};
