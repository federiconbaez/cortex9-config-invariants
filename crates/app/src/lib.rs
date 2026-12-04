//! Composición: casos de uso que conectan el dominio con los adapters.

pub mod check;
pub mod demo;

pub use check::{check, AppError};
