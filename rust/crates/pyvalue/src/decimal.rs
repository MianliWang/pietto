//! `decimal.Decimal` as Pietto uses it: `Decimal(str)` ([`DecimalValue`],
//! the non-finite values included), and for finite values `format(d, "f")`,
//! `str(d)`, `d.normalize()` and `d.quantize(...)` under a context of given
//! precision (Pietto uses 66 with the default `ROUND_HALF_EVEN`), numeric
//! comparison, `d.as_tuple()` and `float(d)`.
//!
//! `normalize` results outside `Emin = -999999`/`Emax = 999999` are
//! `KitUnsupported`. Decimal arithmetic has no Pietto call site (191f0eed:
//! the eight modules that import `Decimal` only construct, compare, quantize,
//! normalize and format), so it is not modelled.

use std::cmp::Ordering;
use std::sync::Arc;

use crate::{PyError, PyErrorKind, PyStr, int::decimal_value, unicode};

/// libmpdec's `MPD_MAX_EMAX` and `MPD_MIN_ETINY` (64-bit): the exponent range
/// `Decimal(str)` accepts exactly.
const MAX_EMAX: i128 = 999_999_999_999_999_999;
const MIN_ETINY: i128 = -1_999_999_999_999_999_997;

fn invalid_operation(signal: &str) -> PyError {
    PyError::new(PyErrorKind::InvalidOperation, format!("[<class 'decimal.{signal}'>]"))
}

/// Any `Decimal` value: finite, an infinity or a (signaling) NaN.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DecimalValue {
    /// A finite value.
    Finite(PyDecimal),
    /// `Infinity` / `-Infinity`.
    Infinite {
        /// The sign.
        negative: bool,
    },
    /// `NaN` / `sNaN` with its diagnostic payload digits (no leading zeros; empty for none).
    NaN {
        /// The sign.
        negative: bool,
        /// `sNaN`.
        signaling: bool,
        /// The payload digits.
        payload: String,
    },
}

impl DecimalValue {
    /// `Decimal(s)` for a `str`: whitespace stripped at both ends, every `_`
    /// dropped, other decimal digits read as ASCII, then the General Decimal
    /// Arithmetic grammar, exact (no rounding).
    ///
    /// ```
    /// use pyvalue::decimal::DecimalValue;
    /// use pyvalue::PyStr;
    /// let d = DecimalValue::parse(&PyStr::from(" 1_000.50 ")).unwrap();
    /// assert_eq!(d.to_sci_string(), "1000.50");
    /// assert_eq!(DecimalValue::parse(&PyStr::from("-nan012")).unwrap().to_sci_string(), "-NaN12");
    /// let err = DecimalValue::parse(&PyStr::from("1 2")).unwrap_err();
    /// assert_eq!(err.message, "[<class 'decimal.ConversionSyntax'>]");
    /// ```
    ///
    /// # Errors
    /// `InvalidOperation`: `[<class 'decimal.ConversionSyntax'>]` for text
    /// outside the grammar, `[<class 'decimal.InvalidOperation'>]` for an
    /// exponent libmpdec cannot hold exactly.
    pub fn parse(s: &PyStr) -> Result<Self, PyError> {
        let syntax = || invalid_operation("ConversionSyntax");
        let cps: Vec<u32> = s.code_points().collect();
        let start = cps.iter().position(|&c| !unicode::is_space(c)).unwrap_or(cps.len());
        let end = cps.iter().rposition(|&c| !unicode::is_space(c)).map_or(start, |k| k + 1);
        let mut text = String::with_capacity(end - start);
        for &cp in &cps[start..end] {
            if cp == u32::from(b'_') {
                continue;
            }
            if (1..=127).contains(&cp) {
                text.push(char::from(cp as u8));
            } else if unicode::is_space(cp) {
                text.push(' ');
            } else {
                text.push(char::from(b'0' + decimal_value(cp).ok_or_else(syntax)?));
            }
        }
        let (negative, rest) = match text.as_bytes().first() {
            Some(b'-') => (true, &text[1..]),
            Some(b'+') => (false, &text[1..]),
            _ => (false, text.as_str()),
        };
        let lower = rest.to_ascii_lowercase();
        if lower == "inf" || lower == "infinity" {
            return Ok(Self::Infinite { negative });
        }
        let nan =
            lower.strip_prefix("snan").map(|p| (true, p)).or_else(|| lower.strip_prefix("nan").map(|p| (false, p)));
        if let Some((signaling, payload)) = nan {
            if !payload.bytes().all(|b| b.is_ascii_digit()) {
                return Err(syntax());
            }
            let payload = payload.trim_start_matches('0').to_owned();
            return Ok(Self::NaN { negative, signaling, payload });
        }
        let (mantissa, exp) = match lower.find('e') {
            Some(k) => (&lower[..k], Some(&lower[k + 1..])),
            None => (lower.as_str(), None),
        };
        let (int, frac) = mantissa.split_once('.').unwrap_or((mantissa, ""));
        if int.is_empty() && frac.is_empty() || !int.bytes().chain(frac.bytes()).all(|b| b.is_ascii_digit()) {
            return Err(syntax());
        }
        let mut exponent: i128 = 0;
        if let Some(e) = exp {
            let body = e.strip_prefix(['+', '-']).unwrap_or(e);
            if body.is_empty() || !body.bytes().all(|b| b.is_ascii_digit()) {
                return Err(syntax());
            }
            // strtoll saturates at the i64 range (ERANGE), which libmpdec accepts.
            let magnitude = body.trim_start_matches('0');
            let value: i128 = if magnitude.len() > 19 { i128::MAX } else { magnitude.parse().unwrap_or(0) };
            exponent = if e.starts_with('-') { (-value).max(i64::MIN.into()) } else { value.min(i64::MAX.into()) };
        }
        exponent -= frac.len() as i128;
        let digits = format!("{int}{frac}");
        let significant = digits.trim_start_matches('0').len().max(1) as i128;
        if exponent < MIN_ETINY || exponent + significant - 1 > MAX_EMAX {
            return Err(invalid_operation("InvalidOperation"));
        }
        let decimal = PyDecimal::from_tuple(negative, &digits, exponent as i64).ok_or_else(syntax)?;
        Ok(Self::Finite(decimal))
    }

    /// `d.is_finite()`.
    #[must_use]
    pub fn is_finite(&self) -> bool {
        matches!(self, Self::Finite(_))
    }

    /// `str(d)`.
    #[must_use]
    pub fn to_sci_string(&self) -> String {
        match self {
            Self::Finite(d) => d.to_sci_string(),
            Self::Infinite { negative } => format!("{}Infinity", if *negative { "-" } else { "" }),
            Self::NaN { negative, signaling, payload } => {
                format!("{}{}NaN{payload}", if *negative { "-" } else { "" }, if *signaling { "s" } else { "" })
            }
        }
    }
}

const EMAX: i64 = 999_999;
const EMIN: i64 = -999_999;

/// A finite `Decimal`: `(-1)**sign * coefficient * 10**exponent`, with the
/// coefficient's digits kept as written (trailing zeros included), as
/// `Decimal.as_tuple()` holds them. A copy shares the digits: a number literal is copied with every
/// call it is inlined into, and may have thousands of them.
///
/// ```
/// use pyvalue::decimal::PyDecimal;
/// let d = PyDecimal::from_literal("-12.500").unwrap();
/// assert_eq!(d.format_f(), "-12.500");
/// assert_eq!(d.normalize(66).unwrap().format_f(), "-12.5");
/// assert_eq!(PyDecimal::from_literal("1e3").unwrap().to_sci_string(), "1E+3");
/// assert_eq!(PyDecimal::from_literal("1e3").unwrap().format_f(), "1000");
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PyDecimal {
    negative: bool,
    /// Shared, as inlining copies a literal: a long number is held once.
    digits: Arc<str>,
    exponent: i64,
}

impl PyDecimal {
    /// `Decimal((sign, digits, exponent))` for ASCII digits; an empty digit
    /// string is `0`, and leading zeros drop as the constructor drops them.
    #[must_use]
    pub fn from_tuple(negative: bool, digits: &str, exponent: i64) -> Option<Self> {
        if !digits.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let trimmed = digits.trim_start_matches('0');
        let digits = if trimmed.is_empty() { "0" } else { trimmed };
        Some(Self { negative, digits: digits.into(), exponent })
    }

    /// `Decimal(text)` for the ASCII numeric-literal subset
    /// `[+-]?(d+(.d*)?|.d+)([eE][+-]?d+)?` (no spaces, underscores, specials
    /// or non-ASCII digits, which the full constructor would also take).
    #[must_use]
    pub fn from_literal(text: &str) -> Option<Self> {
        let (negative, rest) = match text.as_bytes().first() {
            Some(b'-') => (true, &text[1..]),
            Some(b'+') => (false, &text[1..]),
            _ => (false, text),
        };
        let (mantissa, exp) = match rest.find(['e', 'E']) {
            Some(i) => (&rest[..i], Some(&rest[i + 1..])),
            None => (rest, None),
        };
        let (int, frac) = mantissa.split_once('.').unwrap_or((mantissa, ""));
        if int.is_empty() && frac.is_empty() || !(int.bytes().chain(frac.bytes()).all(|b| b.is_ascii_digit())) {
            return None;
        }
        let mut exponent: i64 = 0;
        if let Some(e) = exp {
            let body = e.strip_prefix(['+', '-']).unwrap_or(e);
            if body.is_empty() || !body.bytes().all(|b| b.is_ascii_digit()) || body.len() > 17 {
                return None;
            }
            exponent = e.parse().ok()?;
        }
        Self::from_tuple(negative, &format!("{int}{frac}"), exponent - frac.len() as i64)
    }

    /// `d.as_tuple()`: `(sign, digits, exponent)`.
    #[must_use]
    pub fn as_tuple(&self) -> (u8, Vec<u8>, i64) {
        (u8::from(self.negative), self.digits.bytes().map(|b| b - b'0').collect(), self.exponent)
    }

    /// Whether it is 0, of either sign.
    #[must_use]
    pub fn is_zero(&self) -> bool {
        &*self.digits == "0"
    }

    /// `-d` without rounding to a context: a zero has no sign.
    #[must_use]
    pub fn negated(&self) -> Self {
        Self { negative: !self.negative && !self.is_zero(), ..self.clone() }
    }

    /// `format(d, "f")`: every digit, no exponent; `-0` keeps its sign.
    #[must_use]
    pub fn format_f(&self) -> String {
        let sign = if self.negative { "-" } else { "" };
        let n = self.digits.len() as i64;
        if self.exponent >= 0 {
            let zeros = if self.is_zero() { 0 } else { self.exponent };
            return format!("{sign}{}{}", self.digits, "0".repeat(zeros as usize));
        }
        let point = n + self.exponent;
        if point > 0 {
            let (a, b) = self.digits.split_at(point as usize);
            format!("{sign}{a}.{b}")
        } else {
            format!("{sign}0.{}{}", "0".repeat((-point) as usize), self.digits)
        }
    }

    /// `str(d)`: the General Decimal Arithmetic to-scientific-string.
    #[must_use]
    pub fn to_sci_string(&self) -> String {
        let sign = if self.negative { "-" } else { "" };
        let n = self.digits.len() as i64;
        let adjusted = self.exponent + n - 1;
        if self.exponent <= 0 && adjusted >= -6 {
            return format!("{sign}{}", self.format_f().trim_start_matches('-'));
        }
        let (a, b) = self.digits.split_at(1);
        let point = if b.is_empty() { String::new() } else { format!(".{b}") };
        let esign = if adjusted < 0 { '-' } else { '+' };
        format!("{sign}{a}{point}E{esign}{}", adjusted.unsigned_abs())
    }

    /// `d.normalize()` under a context of precision `prec`, `ROUND_HALF_EVEN`
    /// and the default exponent limits: round to `prec` digits, then strip
    /// trailing zeros; a zero becomes `(sign, 0, 0)`.
    ///
    /// # Errors
    /// `KitUnsupported` when the result would leave the default exponent range.
    pub fn normalize(&self, prec: usize) -> Result<Self, PyError> {
        let mut digits = self.digits.to_string();
        let mut exponent = self.exponent;
        if digits.len() > prec {
            let drop = digits.len() - prec;
            let (keep, rest) = digits.split_at(prec);
            let half = rest.as_bytes()[0].cmp(&b'5');
            let tail_nonzero = rest[1..].bytes().any(|b| b != b'0');
            let last_odd = keep.as_bytes().last().is_some_and(|&b| (b - b'0') % 2 == 1);
            let up = half.is_gt() || (half.is_eq() && (tail_nonzero || last_odd));
            let mut kept = keep.to_owned();
            if up {
                kept = increment(&kept);
            }
            exponent += drop as i64;
            if kept.len() > prec {
                kept.pop();
                exponent += 1;
            }
            digits = kept;
        }
        let adjusted = exponent + digits.len() as i64 - 1;
        if adjusted > EMAX || exponent < EMIN - prec as i64 + 1 {
            return Err(PyError::new(PyErrorKind::KitUnsupported, "Decimal outside the default exponent range"));
        }
        if digits.bytes().all(|b| b == b'0') {
            return Ok(Self { negative: self.negative, digits: "0".into(), exponent: 0 });
        }
        let trimmed = digits.trim_end_matches('0');
        let shift = ((digits.len() - trimmed.len()) as i64).min(EMAX - exponent);
        let keep = digits.len() - shift as usize;
        Ok(Self { negative: self.negative, digits: digits[..keep].into(), exponent: exponent + shift })
    }

    /// Numeric comparison (`<`, `==`, `>` between finite Decimals): `1.0 == 1`, `-0 == 0`.
    ///
    /// ```
    /// use pyvalue::decimal::PyDecimal;
    /// let d = |t| PyDecimal::from_literal(t).unwrap();
    /// assert!(d("1.0").num_cmp(&d("1")).is_eq());
    /// assert!(d("-0").num_cmp(&d("0.000")).is_eq());
    /// assert!(d("-2").num_cmp(&d("-10")).is_gt());
    /// ```
    #[must_use]
    pub fn num_cmp(&self, other: &Self) -> Ordering {
        let sign = |d: &Self| {
            if d.is_zero() {
                0
            } else if d.negative {
                -1
            } else {
                1
            }
        };
        let (a, b) = (sign(self), sign(other));
        if a != b || a == 0 {
            return a.cmp(&b);
        }
        let adjusted = |d: &Self| i128::from(d.exponent) + d.digits.len() as i128;
        let magnitude = adjusted(self).cmp(&adjusted(other)).then_with(|| {
            let (x, y) = (self.digits.as_bytes(), other.digits.as_bytes());
            (0..x.len().max(y.len()))
                .map(|k| x.get(k).unwrap_or(&b'0').cmp(y.get(k).unwrap_or(&b'0')))
                .find(|o| o.is_ne())
                .unwrap_or(Ordering::Equal)
        });
        if a < 0 { magnitude.reverse() } else { magnitude }
    }

    /// `d.quantize(Decimal((0, (1,), exponent)))` under a context of precision
    /// `prec`, `ROUND_HALF_EVEN` and the default `Emin`/`Emax` (Inexact and
    /// Rounded not trapped): the value rounded to `exponent`, sign kept.
    ///
    /// ```
    /// use pyvalue::decimal::PyDecimal;
    /// let q = |t, e| PyDecimal::from_literal(t).unwrap().quantize(e, 66).map(|d| d.to_sci_string());
    /// assert_eq!(q("1.25", -1).unwrap(), "1.2");
    /// assert_eq!(q("9.99", -1).unwrap(), "10.0");
    /// assert_eq!(q("123", -64).unwrap_err().message, "[<class 'decimal.InvalidOperation'>]");
    /// ```
    ///
    /// # Errors
    /// `InvalidOperation` when `exponent` is outside `Etiny..=Emax` or the
    /// result needs more than `prec` digits.
    pub fn quantize(&self, exponent: i64, prec: usize) -> Result<Self, PyError> {
        let invalid = || invalid_operation("InvalidOperation");
        let etiny = EMIN - prec as i64 + 1;
        if exponent > EMAX || exponent < etiny {
            return Err(invalid());
        }
        if self.is_zero() {
            return Ok(Self { negative: self.negative, digits: "0".into(), exponent });
        }
        let shift = i128::from(self.exponent) - i128::from(exponent);
        let digits = if shift >= 0 {
            if self.digits.len() as i128 + shift > prec as i128 {
                return Err(invalid());
            }
            format!("{}{}", self.digits, "0".repeat(shift as usize))
        } else {
            let drop = (-shift) as usize;
            let n = self.digits.len();
            let (keep, rest) = if drop > n { ("", "") } else { self.digits.split_at(n - drop) };
            let up = match rest.as_bytes().first() {
                None => false,
                Some(&first) => {
                    let tail_nonzero = rest[1..].bytes().any(|b| b != b'0');
                    let last_odd = keep.as_bytes().last().is_some_and(|&b| (b - b'0') % 2 == 1);
                    first > b'5' || (first == b'5' && (tail_nonzero || last_odd))
                }
            };
            let kept = if keep.is_empty() { "0" } else { keep };
            let rounded = if up { increment(kept) } else { kept.to_owned() };
            let trimmed = rounded.trim_start_matches('0');
            if trimmed.is_empty() { "0".to_owned() } else { trimmed.to_owned() }
        };
        let adjusted = exponent + digits.len() as i64 - 1;
        if digits.len() > prec || adjusted > EMAX || adjusted < etiny {
            return Err(invalid());
        }
        Ok(Self { negative: self.negative, digits: digits.into(), exponent })
    }

    /// `float(d)`: correctly rounded, as CPython converts through `str(d)`.
    #[must_use]
    pub fn to_f64(&self) -> f64 {
        self.to_sci_string().parse().unwrap_or(f64::NAN)
    }
}

/// Add one to a decimal digit string.
fn increment(digits: &str) -> String {
    let mut b = digits.as_bytes().to_vec();
    for i in (0..b.len()).rev() {
        if b[i] == b'9' {
            b[i] = b'0';
        } else {
            b[i] += 1;
            return String::from_utf8(b).unwrap_or_default();
        }
    }
    let mut out = String::from("1");
    out.push_str(&String::from_utf8(b).unwrap_or_default());
    out
}

#[cfg(test)]
mod tests {
    use super::PyDecimal;

    #[test]
    fn a_copy_shares_the_digits() {
        let number = PyDecimal::from_literal(&format!("0.5{}", "0".repeat(4088))).expect("a number");
        assert!(std::ptr::eq(&*number.digits, &*number.clone().digits));
    }
}
