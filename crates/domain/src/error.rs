//! Errores tipados del dominio.

use std::fmt;

/// Error del dominio. Quien llama los distingue por variante, no por texto.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DomainError {
    /// El archivo de reglas no parsea.
    RuleSyntax {
        /// Línea (desde 1).
        line: usize,
        /// Columna (desde 1, en caracteres).
        col: usize,
        /// Descripción.
        msg: String,
    },
    /// Alias sin `file`.
    UnknownAlias(String),
    /// La ruta no existe.
    MissingKey(String),
    /// El valor no es numérico o no se pudo convertir.
    NotANumber(String),
    /// Producto o división entre términos con `var`.
    NonLinear(String),
    /// Función de unidad aplicada a una `var`.
    UnitOnVar(String),
    /// El valor actual de una `var` no es entero.
    VarNotInteger(String),
    /// El valor actual de una `var` está fuera de su rango.
    VarOutOfRange(String),
    /// División por cero.
    DivisionByZero,
    /// Un cálculo excede `i128`.
    Overflow,
    /// El solver se negó a enumerar una caja más grande que su límite.
    SearchLimit(u128),
}

impl fmt::Display for DomainError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::RuleSyntax { line, col, msg } => {
                write!(f, "reglas:{line}:{col}: {msg}")
            }
            Self::UnknownAlias(a) => write!(f, "alias sin declarar: {a}"),
            Self::MissingKey(p) => write!(f, "no existe la clave {p}"),
            Self::NotANumber(p) => write!(f, "{p} no es un número"),
            Self::NonLinear(e) => write!(f, "expresión no lineal en las var: {e}"),
            Self::UnitOnVar(p) => write!(f, "no se puede aplicar una unidad a la var {p}"),
            Self::VarNotInteger(p) => write!(f, "la var {p} no tiene un valor entero"),
            Self::VarOutOfRange(p) => write!(f, "el valor actual de {p} está fuera de su rango"),
            Self::DivisionByZero => f.write_str("división por cero"),
            Self::Overflow => f.write_str("desbordamiento aritmético (i128)"),
            Self::SearchLimit(n) => write!(f, "la caja tiene más de {n} puntos para enumerar"),
        }
    }
}

impl std::error::Error for DomainError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_are_stable() {
        let cases = [
            (
                DomainError::RuleSyntax {
                    line: 2,
                    col: 5,
                    msg: "x".into(),
                },
                "reglas:2:5: x",
            ),
            (
                DomainError::UnknownAlias("a".into()),
                "alias sin declarar: a",
            ),
            (
                DomainError::MissingKey("a:b".into()),
                "no existe la clave a:b",
            ),
            (DomainError::NotANumber("a:b".into()), "a:b no es un número"),
            (
                DomainError::NonLinear("x*y".into()),
                "expresión no lineal en las var: x*y",
            ),
            (
                DomainError::UnitOnVar("a:b".into()),
                "no se puede aplicar una unidad a la var a:b",
            ),
            (
                DomainError::VarNotInteger("a:b".into()),
                "la var a:b no tiene un valor entero",
            ),
            (
                DomainError::VarOutOfRange("a:b".into()),
                "el valor actual de a:b está fuera de su rango",
            ),
            (DomainError::DivisionByZero, "división por cero"),
            (DomainError::Overflow, "desbordamiento aritmético (i128)"),
            (
                DomainError::SearchLimit(9),
                "la caja tiene más de 9 puntos para enumerar",
            ),
        ];
        for (e, s) in cases {
            assert_eq!(e.to_string(), s);
        }
    }
}
