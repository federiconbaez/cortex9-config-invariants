//! Racionales exactos sobre `i128` con operaciones verificadas.

use std::cmp::Ordering;
use std::fmt;

use crate::error::DomainError;

/// Número racional reducido con denominador positivo.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Rational {
    num: i128,
    den: i128,
}

fn gcd(a: i128, b: i128) -> i128 {
    let (mut a, mut b) = (a.unsigned_abs(), b.unsigned_abs());
    while b != 0 {
        let t = a % b;
        a = b;
        b = t;
    }
    // Solo con i128::MIN el resultado no cabe; esos valores se rechazan antes.
    i128::try_from(a).unwrap_or(1)
}

impl Rational {
    /// Cero.
    pub const ZERO: Self = Self { num: 0, den: 1 };
    /// Uno.
    pub const ONE: Self = Self { num: 1, den: 1 };

    /// Entero.
    pub const fn int(n: i128) -> Self {
        Self { num: n, den: 1 }
    }

    /// `num/den` reducido.
    ///
    /// # Errors
    ///
    /// `DivisionByZero` si `den == 0`; `Overflow` si no se puede normalizar el signo.
    pub fn new(num: i128, den: i128) -> Result<Self, DomainError> {
        if den == 0 {
            return Err(DomainError::DivisionByZero);
        }
        if num == i128::MIN || den == i128::MIN {
            return Err(DomainError::Overflow);
        }
        let g = gcd(num, den);
        let (mut n, mut d) = (num / g, den / g);
        if d < 0 {
            n = n.checked_neg().ok_or(DomainError::Overflow)?;
            d = d.checked_neg().ok_or(DomainError::Overflow)?;
        }
        Ok(Self { num: n, den: d })
    }

    /// Numerador.
    pub const fn numer(self) -> i128 {
        self.num
    }

    /// Denominador (siempre positivo).
    pub const fn denom(self) -> i128 {
        self.den
    }

    /// `true` si es entero.
    pub const fn is_integer(self) -> bool {
        self.den == 1
    }

    /// Signo: -1, 0 o 1.
    pub const fn signum(self) -> i128 {
        self.num.signum()
    }

    /// Valor absoluto.
    ///
    /// # Errors
    ///
    /// `Overflow` con `i128::MIN`.
    pub fn abs(self) -> Result<Self, DomainError> {
        Ok(Self {
            num: self.num.checked_abs().ok_or(DomainError::Overflow)?,
            den: self.den,
        })
    }

    /// Opuesto.
    ///
    /// # Errors
    ///
    /// `Overflow` con `i128::MIN`.
    pub fn checked_neg(self) -> Result<Self, DomainError> {
        Ok(Self {
            num: self.num.checked_neg().ok_or(DomainError::Overflow)?,
            den: self.den,
        })
    }

    /// Suma.
    ///
    /// # Errors
    ///
    /// `Overflow` si algún producto intermedio excede `i128`.
    pub fn checked_add(self, o: Self) -> Result<Self, DomainError> {
        let g = gcd(self.den, o.den);
        let l = self.den / g;
        let r = o.den / g;
        let num = self
            .num
            .checked_mul(r)
            .and_then(|a| o.num.checked_mul(l).and_then(|b| a.checked_add(b)))
            .ok_or(DomainError::Overflow)?;
        let den = self.den.checked_mul(r).ok_or(DomainError::Overflow)?;
        Self::new(num, den)
    }

    /// Resta.
    ///
    /// # Errors
    ///
    /// `Overflow`.
    pub fn checked_sub(self, o: Self) -> Result<Self, DomainError> {
        self.checked_add(o.checked_neg()?)
    }

    /// Producto.
    ///
    /// # Errors
    ///
    /// `Overflow`.
    pub fn checked_mul(self, o: Self) -> Result<Self, DomainError> {
        let g1 = gcd(self.num, o.den).max(1);
        let g2 = gcd(o.num, self.den).max(1);
        let num = (self.num / g1)
            .checked_mul(o.num / g2)
            .ok_or(DomainError::Overflow)?;
        let den = (self.den / g2)
            .checked_mul(o.den / g1)
            .ok_or(DomainError::Overflow)?;
        Self::new(num, den)
    }

    /// Cociente.
    ///
    /// # Errors
    ///
    /// `DivisionByZero` u `Overflow`.
    pub fn checked_div(self, o: Self) -> Result<Self, DomainError> {
        if o.num == 0 {
            return Err(DomainError::DivisionByZero);
        }
        self.checked_mul(Self::new(o.den, o.num)?)
    }

    /// Comparación exacta.
    ///
    /// # Errors
    ///
    /// `Overflow` si la diferencia no cabe en `i128`.
    pub fn cmp_exact(self, o: Self) -> Result<Ordering, DomainError> {
        Ok(self.checked_sub(o)?.num.cmp(&0))
    }

    /// Mayor entero `<=` al número.
    pub fn floor(self) -> i128 {
        self.num.div_euclid(self.den)
    }

    /// Menor entero `>=` al número.
    pub fn ceil(self) -> i128 {
        -((-self.num).div_euclid(self.den))
    }

    /// Analiza un decimal: `-12`, `3.25`, `1_000`, `+7`, `1e3`, `2.5E-2`.
    ///
    /// # Errors
    ///
    /// `NotANumber` si el texto no es un decimal válido; `Overflow` si no cabe.
    pub fn parse_decimal(text: &str) -> Result<Self, DomainError> {
        let bad = || DomainError::NotANumber(text.to_string());
        let t = text.trim();
        let (mantissa, exp) = match t.find(['e', 'E']) {
            Some(i) => {
                let e: i32 = t[i + 1..].parse().map_err(|_| bad())?;
                (&t[..i], e)
            }
            None => (t, 0),
        };
        let (neg, digits) = match mantissa.as_bytes().first() {
            Some(b'-') => (true, &mantissa[1..]),
            Some(b'+') => (false, &mantissa[1..]),
            _ => (false, mantissa),
        };
        let digits: String = digits.chars().filter(|&c| c != '_').collect();
        let (int_part, frac_part) = match digits.split_once('.') {
            Some((i, f)) => (i, f),
            None => (digits.as_str(), ""),
        };
        if int_part.is_empty() && frac_part.is_empty() {
            return Err(bad());
        }
        if !int_part
            .bytes()
            .chain(frac_part.bytes())
            .all(|b| b.is_ascii_digit())
        {
            return Err(bad());
        }
        let mut num: i128 = 0;
        for b in int_part.bytes().chain(frac_part.bytes()) {
            num = num
                .checked_mul(10)
                .and_then(|n| n.checked_add(i128::from(b - b'0')))
                .ok_or(DomainError::Overflow)?;
        }
        let scale = i32::try_from(frac_part.len()).map_err(|_| DomainError::Overflow)? - exp;
        if neg {
            num = -num;
        }
        let ten = |k: i32| -> Result<i128, DomainError> {
            10i128
                .checked_pow(u32::try_from(k).map_err(|_| DomainError::Overflow)?)
                .ok_or(DomainError::Overflow)
        };
        if scale >= 0 {
            Self::new(num, ten(scale)?)
        } else {
            Ok(Self::int(
                num.checked_mul(ten(-scale)?).ok_or(DomainError::Overflow)?,
            ))
        }
    }
}

impl Default for Rational {
    fn default() -> Self {
        Self::ZERO
    }
}

impl fmt::Display for Rational {
    /// Decimal exacto si el denominador solo tiene factores 2 y 5; si no, `n/d`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.den == 1 {
            return write!(f, "{}", self.num);
        }
        let mut d = self.den;
        let (mut twos, mut fives) = (0u32, 0u32);
        while d % 2 == 0 {
            d /= 2;
            twos += 1;
        }
        while d % 5 == 0 {
            d /= 5;
            fives += 1;
        }
        let k = twos.max(fives);
        let scaled = 10i128
            .checked_pow(k)
            .and_then(|p| self.num.checked_mul(p / self.den));
        match (d, scaled) {
            (1, Some(s)) => {
                let sign = if s.is_negative() { "-" } else { "" };
                let s = s.unsigned_abs();
                let p = 10u128.pow(k);
                let frac = format!("{:0width$}", s % p, width = k as usize);
                write!(f, "{sign}{}.{}", s / p, frac.trim_end_matches('0'))
            }
            _ => write!(f, "{}/{}", self.num, self.den),
        }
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
    fn normalizes_sign_and_gcd() {
        assert_eq!(r(2, -4), r(-1, 2));
        assert_eq!(r(-6, -9), r(2, 3));
        assert_eq!(r(0, -5), Rational::ZERO);
        assert_eq!(r(4, 2).numer(), 2);
        assert_eq!(r(4, 6).denom(), 3);
        assert_eq!(Rational::new(1, 0), Err(DomainError::DivisionByZero));
        assert_eq!(Rational::new(i128::MIN, -1), Err(DomainError::Overflow));
        assert_eq!(Rational::new(1, i128::MIN), Err(DomainError::Overflow));
    }

    #[test]
    fn arithmetic() {
        assert_eq!(r(1, 2).checked_add(r(1, 3)).unwrap(), r(5, 6));
        assert_eq!(r(1, 2).checked_sub(r(1, 3)).unwrap(), r(1, 6));
        assert_eq!(r(2, 3).checked_mul(r(9, 4)).unwrap(), r(3, 2));
        assert_eq!(r(2, 3).checked_div(r(4, 9)).unwrap(), r(3, 2));
        assert_eq!(
            r(1, 2).checked_div(Rational::ZERO),
            Err(DomainError::DivisionByZero)
        );
        assert_eq!(
            Rational::int(i128::MAX).checked_add(Rational::ONE),
            Err(DomainError::Overflow)
        );
        assert_eq!(
            Rational::int(i128::MAX).checked_mul(Rational::int(2)),
            Err(DomainError::Overflow)
        );
        assert_eq!(
            Rational::int(i128::MIN).checked_neg(),
            Err(DomainError::Overflow)
        );
        assert_eq!(Rational::int(i128::MIN).abs(), Err(DomainError::Overflow));
        assert_eq!(r(-3, 4).abs().unwrap(), r(3, 4));
        assert_eq!(r(-3, 4).signum(), -1);
        assert_eq!(Rational::ZERO.signum(), 0);
        assert!(Rational::int(3).is_integer());
        assert!(!r(3, 2).is_integer());
    }

    #[test]
    fn floor_and_ceil() {
        assert_eq!(r(7, 2).floor(), 3);
        assert_eq!(r(7, 2).ceil(), 4);
        assert_eq!(r(-7, 2).floor(), -4);
        assert_eq!(r(-7, 2).ceil(), -3);
        assert_eq!(Rational::int(5).floor(), 5);
        assert_eq!(Rational::int(5).ceil(), 5);
    }

    #[test]
    fn compare() {
        assert_eq!(r(1, 3).cmp_exact(r(1, 2)).unwrap(), Ordering::Less);
        assert_eq!(r(2, 4).cmp_exact(r(1, 2)).unwrap(), Ordering::Equal);
        assert_eq!(r(-1, 3).cmp_exact(r(-1, 2)).unwrap(), Ordering::Greater);
    }

    #[test]
    fn parse_decimal_cases() {
        let ok = |s: &str| Rational::parse_decimal(s).unwrap();
        assert_eq!(ok("12"), Rational::int(12));
        assert_eq!(ok("-3.25"), r(-13, 4));
        assert_eq!(ok("+7"), Rational::int(7));
        assert_eq!(ok("1_000"), Rational::int(1000));
        assert_eq!(ok("1e3"), Rational::int(1000));
        assert_eq!(ok("2.5E-2"), r(1, 40));
        assert_eq!(ok(".5"), r(1, 2));
        assert_eq!(ok("5."), Rational::int(5));
        assert_eq!(ok(" 4 "), Rational::int(4));
        for bad in ["", "-", ".", "1.2.3", "abc", "1e", "1ex", "--1", "1 2"] {
            assert!(Rational::parse_decimal(bad).is_err(), "{bad}");
        }
        assert_eq!(Rational::parse_decimal("1e400"), Err(DomainError::Overflow));
        assert_eq!(
            Rational::parse_decimal("999999999999999999999999999999999999999999"),
            Err(DomainError::Overflow)
        );
    }

    #[test]
    fn display() {
        assert_eq!(Rational::int(-5).to_string(), "-5");
        assert_eq!(r(1, 4).to_string(), "0.25");
        assert_eq!(r(-13, 4).to_string(), "-3.25");
        assert_eq!(r(1, 40).to_string(), "0.025");
        assert_eq!(r(1, 3).to_string(), "1/3");
        assert_eq!(r(5, 2).to_string(), "2.5");
    }

    proptest! {
        #[test]
        fn display_parse_roundtrip(n in -1_000_000i128..1_000_000, k in 0u32..7) {
            let x = r(n, 10i128.pow(k));
            prop_assert_eq!(Rational::parse_decimal(&x.to_string()).unwrap(), x);
        }

        #[test]
        fn field_laws(a in -1000i128..1000, b in 1i128..50, c in -1000i128..1000, d in 1i128..50) {
            let (x, y) = (r(a, b), r(c, d));
            prop_assert_eq!(x.checked_add(y).unwrap(), y.checked_add(x).unwrap());
            prop_assert_eq!(x.checked_add(y).unwrap().checked_sub(y).unwrap(), x);
            prop_assert_eq!(x.checked_mul(y).unwrap(), y.checked_mul(x).unwrap());
            if c != 0 {
                prop_assert_eq!(x.checked_mul(y).unwrap().checked_div(y).unwrap(), x);
            }
            prop_assert!(Rational::int(x.floor()).cmp_exact(x).unwrap() != Ordering::Greater);
            prop_assert!(Rational::int(x.ceil()).cmp_exact(x).unwrap() != Ordering::Less);
            prop_assert!(x.ceil() - x.floor() <= 1);
        }

        #[test]
        fn parse_never_panics(s in "\\PC{0,24}") {
            let _ = Rational::parse_decimal(&s);
        }
    }
}
