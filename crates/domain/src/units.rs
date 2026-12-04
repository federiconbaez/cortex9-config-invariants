//! Conversión de cantidades con unidad a números exactos.
//!
//! - `bytes`: sufijos de Kubernetes, binarios `Ki Mi Gi Ti Pi Ei` y decimales
//!   `k M G T P E`; sin sufijo son bytes.
//! - `ms`: duraciones estilo Go, secuencia de número y unidad
//!   (`ns us µs ms s m h`), por ejemplo `1h30m` o `1.5s`; resultado en milisegundos.

use crate::error::DomainError;
use crate::num::Rational;

/// Bytes de una cantidad tipo Kubernetes.
///
/// # Errors
///
/// `NotANumber` si el texto no es una cantidad válida; `Overflow` si no cabe.
pub fn bytes(text: &str) -> Result<Rational, DomainError> {
    const SUFFIXES: [(&str, u32, u32); 12] = [
        ("Ki", 2, 10),
        ("Mi", 2, 20),
        ("Gi", 2, 30),
        ("Ti", 2, 40),
        ("Pi", 2, 50),
        ("Ei", 2, 60),
        ("k", 10, 3),
        ("M", 10, 6),
        ("G", 10, 9),
        ("T", 10, 12),
        ("P", 10, 15),
        ("E", 10, 18),
    ];
    let t = text.trim();
    for (suffix, base, exp) in SUFFIXES {
        if let Some(n) = t.strip_suffix(suffix) {
            if n.ends_with(['e', 'E']) {
                continue;
            }
            let mult = i128::from(base).pow(exp);
            return Rational::parse_decimal(n)
                .map_err(|e| match e {
                    DomainError::Overflow => e,
                    _ => DomainError::NotANumber(text.to_string()),
                })?
                .checked_mul(Rational::int(mult));
        }
    }
    Rational::parse_decimal(t).map_err(|e| match e {
        DomainError::Overflow => DomainError::Overflow,
        _ => DomainError::NotANumber(text.to_string()),
    })
}

/// Milisegundos de una duración tipo Go. Un número sin unidad se toma como ms.
///
/// # Errors
///
/// `NotANumber` si el texto no es una duración válida; `Overflow` si no cabe.
pub fn millis(text: &str) -> Result<Rational, DomainError> {
    let bad = || DomainError::NotANumber(text.to_string());
    let t = text.trim();
    if let Ok(n) = Rational::parse_decimal(t) {
        return Ok(n);
    }
    let (neg, mut rest) = match t.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, t.strip_prefix('+').unwrap_or(t)),
    };
    if rest.is_empty() {
        return Err(bad());
    }
    let mut total = Rational::ZERO;
    while !rest.is_empty() {
        let num_len = rest
            .find(|c: char| !(c.is_ascii_digit() || c == '.'))
            .ok_or_else(bad)?;
        if num_len == 0 {
            return Err(bad());
        }
        let n = Rational::parse_decimal(&rest[..num_len]).map_err(|_| bad())?;
        rest = &rest[num_len..];
        let unit_len = rest
            .find(|c: char| c.is_ascii_digit() || c == '.')
            .unwrap_or(rest.len());
        let factor = match &rest[..unit_len] {
            "ns" => Rational::new(1, 1_000_000)?,
            "us" | "\u{b5}s" | "\u{3bc}s" => Rational::new(1, 1000)?,
            "ms" => Rational::ONE,
            "s" => Rational::int(1000),
            "m" => Rational::int(60_000),
            "h" => Rational::int(3_600_000),
            _ => return Err(bad()),
        };
        total = total.checked_add(n.checked_mul(factor)?)?;
        rest = &rest[unit_len..];
    }
    if neg {
        total.checked_neg()
    } else {
        Ok(total)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn r(n: i128, d: i128) -> Rational {
        Rational::new(n, d).unwrap()
    }

    #[test]
    fn bytes_cases() {
        assert_eq!(bytes("512Mi").unwrap(), Rational::int(512 << 20));
        assert_eq!(bytes("1Gi").unwrap(), Rational::int(1 << 30));
        assert_eq!(bytes("1.5Gi").unwrap(), Rational::int(3 << 29));
        assert_eq!(bytes("2G").unwrap(), Rational::int(2_000_000_000));
        assert_eq!(bytes("100k").unwrap(), Rational::int(100_000));
        assert_eq!(bytes("3Ki").unwrap(), Rational::int(3072));
        assert_eq!(bytes("1Ti").unwrap(), Rational::int(1 << 40));
        assert_eq!(bytes("1Pi").unwrap(), Rational::int(1 << 50));
        assert_eq!(bytes("1Ei").unwrap(), Rational::int(1 << 60));
        assert_eq!(bytes("1T").unwrap(), Rational::int(1_000_000_000_000));
        assert_eq!(bytes("1P").unwrap(), Rational::int(1_000_000_000_000_000));
        assert_eq!(
            bytes("1E").unwrap(),
            Rational::int(1_000_000_000_000_000_000)
        );
        assert_eq!(bytes("7M").unwrap(), Rational::int(7_000_000));
        assert_eq!(bytes("4096").unwrap(), Rational::int(4096));
        assert_eq!(bytes("1e3").unwrap(), Rational::int(1000));
        assert_eq!(bytes(" 1Ki ").unwrap(), Rational::int(1024));
        for bad in ["", "Mi", "abc", "1Xi", "1 Mi x", "1ki"] {
            assert!(
                matches!(bytes(bad), Err(DomainError::NotANumber(_))),
                "{bad}"
            );
        }
        assert_eq!(bytes("1e300"), Err(DomainError::Overflow));
        assert_eq!(bytes("1e300Ki"), Err(DomainError::Overflow));
    }

    #[test]
    fn millis_cases() {
        assert_eq!(millis("250ms").unwrap(), Rational::int(250));
        assert_eq!(millis("30s").unwrap(), Rational::int(30_000));
        assert_eq!(millis("1m30s").unwrap(), Rational::int(90_000));
        assert_eq!(millis("1h").unwrap(), Rational::int(3_600_000));
        assert_eq!(millis("1.5s").unwrap(), Rational::int(1500));
        assert_eq!(millis("500us").unwrap(), r(1, 2));
        assert_eq!(millis("500\u{b5}s").unwrap(), r(1, 2));
        assert_eq!(millis("2ns").unwrap(), r(1, 500_000));
        assert_eq!(millis("-2s").unwrap(), Rational::int(-2000));
        assert_eq!(millis("+2s").unwrap(), Rational::int(2000));
        assert_eq!(millis("1200").unwrap(), Rational::int(1200));
        for bad in ["", "-", "s", "10x", "1h2", "ms5", "1..2s", "1 s"] {
            assert!(
                matches!(millis(bad), Err(DomainError::NotANumber(_))),
                "{bad}"
            );
        }
    }

    proptest! {
        #[test]
        fn never_panic(s in "\\PC{0,20}") {
            let _ = bytes(&s);
            let _ = millis(&s);
        }

        #[test]
        fn go_duration_sum(h in 0i128..50, m in 0i128..60, s in 0i128..60) {
            let text = format!("{h}h{m}m{s}s");
            prop_assert_eq!(millis(&text).unwrap(), Rational::int(((h * 60 + m) * 60 + s) * 1000));
        }

        #[test]
        fn binary_suffix_scales(n in 0i128..100_000) {
            prop_assert_eq!(bytes(&format!("{n}Mi")).unwrap(), Rational::int(n << 20));
            prop_assert_eq!(bytes(&format!("{n}Ki")).unwrap(), Rational::int(n << 10));
        }
    }
}
