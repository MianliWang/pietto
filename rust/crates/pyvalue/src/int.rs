//! [`PyInt`]: a Python `int` as the value layer writes it.

use crate::{PyError, PyErrorKind, PyStr, repr, unicode};

/// CPython's default `sys.get_int_max_str_digits()`.
pub const INT_MAX_STR_DIGITS: usize = 4300;

/// A Python `int` of any size, kept as its canonical decimal digits.
///
/// The value layer only writes ints (`str`, `repr`, `json.dumps`); it does not
/// compute with them, so a sign and digit string is the whole model.
///
/// ```
/// use pyvalue::PyInt;
/// assert_eq!(PyInt::from(-42i64).repr().unwrap(), "-42");
/// assert_eq!(PyInt::from_decimal(false, "007").unwrap().repr().unwrap(), "7");
/// assert_eq!(PyInt::from_decimal(true, "0").unwrap().repr().unwrap(), "0");
/// let big = PyInt::from_decimal(false, &"9".repeat(4301)).unwrap();
/// assert!(big.repr().is_err());
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct PyInt {
    negative: bool,
    digits: String,
}

impl PyInt {
    /// Build from a sign and ASCII decimal digits; leading zeros are dropped
    /// and `-0` is `0`. Returns `None` for an empty or non-digit string.
    #[must_use]
    pub fn from_decimal(negative: bool, digits: &str) -> Option<Self> {
        if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let trimmed = digits.trim_start_matches('0');
        let digits = if trimmed.is_empty() { "0" } else { trimmed };
        Some(Self { negative: negative && digits != "0", digits: digits.to_owned() })
    }

    /// `int(s)` for a `str` `s` (base 10): surrounding whitespace, a sign,
    /// single underscores between digits and any Unicode decimal digit, as
    /// `PyLong_FromUnicodeObject` reads them.
    ///
    /// ```
    /// use pyvalue::{PyInt, PyStr};
    /// assert_eq!(PyInt::parse(&PyStr::from(" -1_0\n")).unwrap().repr().unwrap(), "-10");
    /// assert_eq!(PyInt::parse(&PyStr::from("\u{0663}")).unwrap().repr().unwrap(), "3");
    /// let err = PyInt::parse(&PyStr::from("1__0")).unwrap_err();
    /// assert_eq!(err.message, "invalid literal for int() with base 10: '1__0'");
    /// ```
    ///
    /// # Errors
    /// `ValueError`: `invalid literal for int() with base 10: ` and the
    /// first 200 characters of `repr(s)`, or the 4300-digit limit message.
    pub fn parse(s: &PyStr) -> Result<Self, PyError> {
        let (negative, values) = parse_int_str(s, 10)?;
        let digits: String = values.iter().map(|&d| char::from(b'0' + d)).collect();
        Self::from_decimal(negative, &digits)
            .ok_or_else(|| PyError::new(PyErrorKind::ValueError, "int() read no digit"))
    }

    /// The number of decimal digits (sign excluded).
    #[must_use]
    pub fn digit_count(&self) -> usize {
        self.digits.len()
    }

    /// The decimal text with no digit limit, as `str(n)` gives it after
    /// `sys.set_int_max_str_digits(0)`.
    #[must_use]
    pub fn decimal_unlimited(&self) -> String {
        if self.negative { format!("-{}", self.digits) } else { self.digits.clone() }
    }

    /// `str(n)` / `repr(n)` / `int.__repr__` as `json.dumps` calls it.
    ///
    /// # Errors
    /// `ValueError` when the value has more than 4300 digits, CPython's
    /// default integer string conversion limit.
    pub fn repr(&self) -> Result<String, PyError> {
        if self.digits.len() > INT_MAX_STR_DIGITS {
            return Err(PyError::new(
                PyErrorKind::ValueError,
                format!(
                    "Exceeds the limit ({INT_MAX_STR_DIGITS} digits) for integer string conversion; \
                     use sys.set_int_max_str_digits() to increase the limit"
                ),
            ));
        }
        Ok(self.decimal_unlimited())
    }
}

/// Python's numeric `int` order: sign, then digit count, then digits (canonical, so no
/// leading zero).
///
/// ```
/// use pyvalue::PyInt;
/// let big = PyInt::from_decimal(false, "9223372036854775808").unwrap();
/// assert!(big > PyInt::from(i64::MAX) && PyInt::from(-10) < PyInt::from(-9));
/// assert!(PyInt::from(-1) < PyInt::from(0) && PyInt::from(10) > PyInt::from(9));
/// ```
impl Ord for PyInt {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        let magnitude = (self.digits.len(), &self.digits).cmp(&(other.digits.len(), &other.digits));
        match (self.negative, other.negative) {
            (false, false) => magnitude,
            (true, true) => magnitude.reverse(),
            (negative, _) => other.negative.cmp(&negative),
        }
    }
}

impl PartialOrd for PyInt {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

macro_rules! from_primitive {
    ($($t:ty),*) => {$(
        impl From<$t> for PyInt {
            fn from(v: $t) -> Self {
                #[allow(unused_comparisons)]
                let negative = v < 0;
                Self { negative, digits: v.unsigned_abs_string() }
            }
        }
    )*};
}

trait UnsignedAbsString {
    fn unsigned_abs_string(self) -> String;
}

macro_rules! abs_string {
    (signed $($t:ty),*) => {$(
        impl UnsignedAbsString for $t {
            fn unsigned_abs_string(self) -> String { self.unsigned_abs().to_string() }
        }
    )*};
    (unsigned $($t:ty),*) => {$(
        impl UnsignedAbsString for $t {
            fn unsigned_abs_string(self) -> String { self.to_string() }
        }
    )*};
}

abs_string!(signed i8, i16, i32, i64, i128, isize);
abs_string!(unsigned u8, u16, u32, u64, u128, usize);
from_primitive!(i8, i16, i32, i64, i128, isize, u8, u16, u32, u64, u128, usize);

/// `int(s, base)` for a `str` and base 10 or 16 (`PyLong_FromUnicodeObject`):
/// the sign and the digit values, leading zeros kept.
pub(crate) fn parse_int_str(s: &PyStr, base: u8) -> Result<(bool, Vec<u8>), PyError> {
    let invalid = || {
        let shown: String = repr::repr_str(s).chars().take(200).collect();
        PyError::new(PyErrorKind::ValueError, format!("invalid literal for int() with base {base}: {shown}"))
    };
    // _PyUnicode_TransformDecimalAndSpaceToASCII, then the C string up to its first NUL.
    let mut buffer = Vec::with_capacity(s.len());
    for cp in s.code_points() {
        if cp < 127 {
            buffer.push(cp as u8);
        } else if unicode::is_space(cp) {
            buffer.push(b' ');
        } else if let Some(d) = decimal_value(cp) {
            buffer.push(b'0' + d);
        } else {
            buffer.push(b'?');
            break;
        }
    }
    let c_len = buffer.iter().position(|&b| b == 0).unwrap_or(buffer.len());
    let (negative, values) = from_c_string(&buffer[..c_len], base).ok_or_else(invalid)?;
    // base 10 is the only non-binary base here: the only one with a digit limit.
    if base == 10 && values.len() > INT_MAX_STR_DIGITS {
        return Err(PyError::new(
            PyErrorKind::ValueError,
            format!(
                "Exceeds the limit ({INT_MAX_STR_DIGITS} digits) for integer string conversion: \
                 value has {} digits; use sys.set_int_max_str_digits() to increase the limit",
                values.len()
            ),
        ));
    }
    if c_len < buffer.len() {
        return Err(invalid());
    }
    Ok((negative, values))
}

/// `PyLong_FromString(text, &end, base)` and its `long_from_string_base`
/// syntax: `None` for a syntax error.
fn from_c_string(text: &[u8], base: u8) -> Option<(bool, Vec<u8>)> {
    let is_space = |b: &u8| matches!(b, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r');
    let digit = |b: u8| char::from(b).to_digit(u32::from(base)).map(|d| d as u8);
    let mut rest = &text[text.iter().take_while(|b| is_space(b)).count()..];
    let negative = rest.first() == Some(&b'-');
    if matches!(rest.first(), Some(b'+' | b'-')) {
        rest = &rest[1..];
    }
    let body_len = rest.iter().take_while(|&&b| digit(b).is_some() || b == b'_').count();
    let body = &rest[..body_len];
    if body.is_empty()
        || body[0] == b'_'
        || body[body_len - 1] == b'_'
        || body.windows(2).any(|w| w == b"__")
        || !rest[body_len..].iter().all(is_space)
    {
        return None;
    }
    Some((negative, body.iter().filter_map(|&b| digit(b)).collect()))
}

/// `Py_UNICODE_TODECIMAL`: Unicode keeps each decimal digit set in a run of
/// ten consecutive code points, 0 to 9.
pub(crate) fn decimal_value(cp: u32) -> Option<u8> {
    if !unicode::is_decimal(cp) {
        return None;
    }
    let run = (1..=cp).take_while(|k| unicode::is_decimal(cp - k)).count();
    Some((run % 10) as u8)
}
