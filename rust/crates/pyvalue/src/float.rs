//! `repr(float)`, `float.hex()` and `float.fromhex()` as CPython 3.13 does them.
//!
//! `repr` is CPython's `float_repr`: the shortest digit string that reads back
//! to the same double (David Gay's mode 0), written in fixed notation when the
//! decimal point position `decpt` satisfies `-4 < decpt <= 16` and in
//! exponent notation otherwise, with a signed exponent of at least two digits.
//! Rust's `{:e}` gives the same shortest-and-closest digits (both treat the
//! rounding interval as closed exactly when the significand is even).

use crate::{PyError, PyErrorKind, PyStr};

/// `repr(x)` (equal to `str(x)` since Python 3.2).
///
/// ```
/// use pyvalue::float::repr;
/// assert_eq!(repr(0.1), "0.1");
/// assert_eq!(repr(1e15), "1000000000000000.0");
/// assert_eq!(repr(1e16), "1e+16");
/// assert_eq!(repr(0.0001), "0.0001");
/// assert_eq!(repr(0.00001), "1e-05");
/// assert_eq!(repr(-0.0), "-0.0");
/// assert_eq!(repr(5e-324), "5e-324");
/// assert_eq!(repr(f64::NAN), "nan");
/// assert_eq!(repr(f64::NEG_INFINITY), "-inf");
/// ```
#[must_use]
pub fn repr(x: f64) -> String {
    if x.is_nan() {
        return "nan".to_owned();
    }
    if x.is_infinite() {
        return if x > 0.0 { "inf" } else { "-inf" }.to_owned();
    }
    let (digits, decpt) = shortest_digits(x.abs());
    let mut out = String::with_capacity(digits.len() + 8);
    if x.is_sign_negative() {
        out.push('-');
    }
    let n = i32::try_from(digits.len()).unwrap_or(i32::MAX);
    if decpt <= -4 || decpt > 16 {
        out.push_str(&digits[..1]);
        if digits.len() > 1 {
            out.push('.');
            out.push_str(&digits[1..]);
        }
        let e = decpt - 1;
        out.push('e');
        out.push(if e < 0 { '-' } else { '+' });
        let a = e.unsigned_abs();
        if a < 10 {
            out.push('0');
        }
        out.push_str(&a.to_string());
    } else if decpt <= 0 {
        out.push_str("0.");
        out.extend(std::iter::repeat_n('0', decpt.unsigned_abs() as usize));
        out.push_str(&digits);
    } else if decpt >= n {
        out.push_str(&digits);
        out.extend(std::iter::repeat_n('0', (decpt - n) as usize));
        out.push_str(".0");
    } else {
        let (int, frac) = digits.split_at(decpt as usize);
        out.push_str(int);
        out.push('.');
        out.push_str(frac);
    }
    out
}

/// Shortest round-trip digits of a finite `x >= 0` and the decimal point
/// position: `x = 0.d1 d2 ... * 10**decpt`. Zero gives `("0", 1)`.
fn shortest_digits(x: f64) -> (String, i32) {
    let sci = format!("{x:e}");
    let (mant, exp) = sci.split_once('e').unwrap_or((&sci, "0"));
    let mut digits: String = mant.chars().filter(char::is_ascii_digit).collect();
    let exp: i32 = exp.parse().unwrap_or(0);
    if let Some(even) = tie_to_even(x, &digits, exp) {
        digits = even;
    }
    (digits, exp + 1)
}

/// When `x` lies exactly halfway between two shortest candidates, Gay's
/// `dtoa` (mode 0, as CPython builds it) rounds the last digit half to even,
/// while Rust's shortest formatter rounds it up. For example `2**-25` is
/// exactly `2.98023223876953125e-08`: CPython prints `...312e-08`, Rust
/// `...313e-08`. Returns the even candidate in that case, if it reads back.
fn tie_to_even(x: f64, digits: &str, exp: i32) -> Option<String> {
    let n = digits.len();
    if x == 0.0 || n >= 19 {
        return None;
    }
    // x = a * 2**b with a odd.
    let bits = x.to_bits();
    let biased = ((bits >> 52) & 0x7FF) as i32;
    let frac = bits & ((1 << 52) - 1);
    let (mut a, mut b) = if biased == 0 { (frac, -1074) } else { (frac | (1 << 52), biased - 1075) };
    let tz = a.trailing_zeros();
    a >>= tz;
    b += tz as i32;
    // A tie needs x = M * 10**b with M odd, ending in 5, of n + 1 digits.
    let m: u128 = if b >= 0 {
        let p = 5u128.checked_pow(b.unsigned_abs())?;
        if u128::from(a) % p != 0 {
            return None;
        }
        u128::from(a) / p
    } else {
        u128::from(a).checked_mul(5u128.checked_pow(b.unsigned_abs())?)?
    };
    if m % 10 != 5 || m.to_string().len() != n + 1 {
        return None;
    }
    let low = m / 10;
    let even = if low.is_multiple_of(2) { low } else { low + 1 };
    let text = even.to_string();
    if text.len() != n || text == digits {
        return None;
    }
    let spelled = if n == 1 { format!("{text}e{exp}") } else { format!("{}.{}e{exp}", &text[..1], &text[1..]) };
    let back: f64 = spelled.parse().ok()?;
    (back == x).then_some(text)
}

/// `x.hex()`.
///
/// ```
/// use pyvalue::float::hex;
/// assert_eq!(hex(1.0), "0x1.0000000000000p+0");
/// assert_eq!(hex(-0.0), "-0x0.0p+0");
/// assert_eq!(hex(5e-324), "0x0.0000000000001p-1022");
/// assert_eq!(hex(f64::INFINITY), "inf");
/// ```
#[must_use]
pub fn hex(x: f64) -> String {
    if !x.is_finite() {
        return repr(x);
    }
    if x == 0.0 {
        return if x.is_sign_negative() { "-0x0.0p+0" } else { "0x0.0p+0" }.to_owned();
    }
    let bits = x.to_bits();
    let biased = ((bits >> 52) & 0x7FF) as i32;
    let frac = bits & ((1 << 52) - 1);
    let (lead, e) = if biased == 0 { (0, -1022) } else { (1, biased - 1023) };
    let sign = if x < 0.0 { "-" } else { "" };
    let esign = if e < 0 { '-' } else { '+' };
    format!("{sign}0x{lead}.{frac:013x}p{esign}{}", e.unsigned_abs())
}

const DBL_MANT_DIG: i64 = 53;
const DBL_MIN_EXP: i64 = -1021;
const DBL_MAX_EXP: i64 = 1024;

fn invalid() -> PyError {
    PyError::new(PyErrorKind::ValueError, "invalid hexadecimal floating-point string")
}

fn overflow() -> PyError {
    PyError::new(PyErrorKind::OverflowError, "hexadecimal value too large to represent as a float")
}

/// `float.fromhex(s)`, CPython's `float_fromhex` step for step.
///
/// # Errors
/// `ValueError` (invalid or too long), `OverflowError` (too large), or the
/// `UnicodeEncodeError` that converting a string with a surrogate to UTF-8
/// raises.
///
/// ```
/// use pyvalue::{float::fromhex, PyStr};
/// assert_eq!(fromhex(&PyStr::from(" 0x1.8p1 ")).unwrap(), 3.0);
/// assert_eq!(fromhex(&PyStr::from("-Infinity")).unwrap(), f64::NEG_INFINITY);
/// assert!(fromhex(&PyStr::from("0x1p10000")).is_err());
/// ```
pub fn fromhex(s: &PyStr) -> Result<f64, PyError> {
    let b = crate::codec::encode_utf8(s, crate::codec::Errors::Strict)?;
    let at = |i: usize| b.get(i).copied().unwrap_or(0);
    let mut i = 0;
    while is_c_space(at(i)) {
        i += 1;
    }
    let x;
    let mut negate = false;
    if let Some((v, n)) = parse_inf_or_nan(&b[i..]) {
        x = v;
        i += n;
    } else {
        if at(i) == b'-' {
            negate = true;
            i += 1;
        } else if at(i) == b'+' {
            i += 1;
        }
        if at(i) == b'0' && matches!(at(i + 1), b'x' | b'X') {
            i += 2;
        }
        let coeff_start = i;
        while hex_value(at(i)).is_some() {
            i += 1;
        }
        let int_end = i;
        let coeff_end = if at(i) == b'.' {
            i += 1;
            while hex_value(at(i)).is_some() {
                i += 1;
            }
            i - 1
        } else {
            i
        };
        let total = (coeff_end - coeff_start) as i64;
        let fdigits = (coeff_end - int_end) as i64;
        if total == 0 {
            return Err(invalid());
        }
        let limit = ((DBL_MIN_EXP - DBL_MANT_DIG - i64::MIN / 2).min(i64::MAX / 2 + 1 - DBL_MAX_EXP)) / 4;
        if total > limit {
            return Err(PyError::new(PyErrorKind::ValueError, "hexadecimal string too long to convert"));
        }
        let mut exp: i64 = 0;
        if matches!(at(i), b'p' | b'P') {
            i += 1;
            let exp_start = i;
            if matches!(at(i), b'-' | b'+') {
                i += 1;
            }
            if !at(i).is_ascii_digit() {
                return Err(invalid());
            }
            while at(i).is_ascii_digit() {
                i += 1;
            }
            exp = strtol(&b[exp_start..i]);
        }
        // HEX_DIGIT(j): the j-th least significant digit of the coefficient.
        let digit = |j: i64| -> u32 {
            let pos = if j < fdigits { coeff_end as i64 - j } else { coeff_end as i64 - 1 - j };
            hex_value(at(pos as usize)).unwrap_or(0)
        };
        x = scale_hex(&digit, total, fdigits, exp)?;
    }
    while is_c_space(at(i)) {
        i += 1;
    }
    if i != b.len() {
        return Err(invalid());
    }
    Ok(if negate { -x } else { x })
}

/// The rounding core of `float_fromhex` once the digits are located.
fn scale_hex(digit: &dyn Fn(i64) -> u32, total: i64, fdigits: i64, exp: i64) -> Result<f64, PyError> {
    let mut ndigits = total;
    while ndigits > 0 && digit(ndigits - 1) == 0 {
        ndigits -= 1;
    }
    if ndigits == 0 || exp < i64::MIN / 2 {
        return Ok(0.0);
    }
    if exp > i64::MAX / 2 {
        return Err(overflow());
    }
    let exp = exp - 4 * fdigits;
    let mut top_exp = exp + 4 * (ndigits - 1);
    let mut d = digit(ndigits - 1);
    while d != 0 {
        top_exp += 1;
        d /= 2;
    }
    if top_exp < DBL_MIN_EXP - DBL_MANT_DIG {
        return Ok(0.0);
    }
    if top_exp > DBL_MAX_EXP {
        return Err(overflow());
    }
    let lsb = top_exp.max(DBL_MIN_EXP) - DBL_MANT_DIG;
    let mut x = 0.0f64;
    if exp >= lsb {
        for j in (0..ndigits).rev() {
            x = 16.0 * x + f64::from(digit(j));
        }
        return Ok(ldexp_exact(x, exp));
    }
    let half_eps: u32 = 1 << ((lsb - exp - 1) % 4);
    let key_digit = (lsb - exp - 1) / 4;
    for j in ((key_digit + 1)..ndigits).rev() {
        x = 16.0 * x + f64::from(digit(j));
    }
    let kd = digit(key_digit);
    x = 16.0 * x + f64::from(kd & (16 - 2 * half_eps));
    if kd & half_eps != 0 {
        let mut round_up =
            kd & (3 * half_eps - 1) != 0 || (half_eps == 8 && key_digit + 1 < ndigits && digit(key_digit + 1) & 1 != 0);
        if !round_up {
            round_up = (0..key_digit).rev().any(|j| digit(j) != 0);
        }
        if round_up {
            x += f64::from(2 * half_eps);
            if top_exp == DBL_MAX_EXP && x == ldexp_exact(f64::from(2 * half_eps), DBL_MANT_DIG) {
                return Err(overflow());
            }
        }
    }
    Ok(ldexp_exact(x, exp + 4 * key_digit))
}

/// `x * 2**e` for an integer-valued `x < 2**55` whose product is exactly
/// representable (as `float_fromhex` guarantees before it calls `ldexp`).
fn ldexp_exact(mut x: f64, mut e: i64) -> f64 {
    let pow2 = |k: i64| f64::from_bits(((k + 1023) as u64) << 52);
    while e > 0 {
        let k = e.min(1000);
        x *= pow2(k);
        e -= k;
    }
    while e < 0 {
        let k = (-e).min(1000);
        x *= pow2(-k);
        e += k;
    }
    x
}

/// C `strtol(s, NULL, 10)` on `[+-]digits`: saturates at `LONG_MIN`/`LONG_MAX`.
fn strtol(s: &[u8]) -> i64 {
    let (neg, digits) = match s.first() {
        Some(b'-') => (true, &s[1..]),
        Some(b'+') => (false, &s[1..]),
        _ => (false, s),
    };
    let mut v: i64 = 0;
    for &c in digits {
        let d = i64::from(c - b'0');
        v = if neg { v.saturating_mul(10).saturating_sub(d) } else { v.saturating_mul(10).saturating_add(d) };
    }
    v
}

/// `Py_ISSPACE`: ASCII space, `\t`, `\n`, `\v`, `\f`, `\r`.
fn is_c_space(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | 0x0B | 0x0C | b'\r')
}

fn hex_value(c: u8) -> Option<u32> {
    char::from(c).to_digit(16)
}

/// `_Py_parse_inf_or_nan`: `[+-](inf|infinity|nan)`, case-insensitively.
fn parse_inf_or_nan(s: &[u8]) -> Option<(f64, usize)> {
    let (neg, start) = match s.first() {
        Some(b'-') => (true, 1),
        Some(b'+') => (false, 1),
        _ => (false, 0),
    };
    let rest = &s[start..];
    let lower = |n: usize| rest.get(..n).map(<[u8]>::to_ascii_lowercase);
    let sign = if neg { -1.0 } else { 1.0 };
    if lower(8).as_deref() == Some(b"infinity") {
        return Some((sign * f64::INFINITY, start + 8));
    }
    if lower(3).as_deref() == Some(b"inf") {
        return Some((sign * f64::INFINITY, start + 3));
    }
    if lower(3).as_deref() == Some(b"nan") {
        return Some((if neg { -f64::NAN.abs() } else { f64::NAN.abs() }, start + 3));
    }
    None
}

/// `json.dumps` of a float: `float.__repr__`, or `NaN`/`Infinity`/`-Infinity`.
///
/// # Errors
/// `ValueError` for a non-finite value when `allow_nan` is false.
pub fn json_float(x: f64, allow_nan: bool) -> Result<String, PyError> {
    if x.is_finite() {
        return Ok(repr(x));
    }
    if !allow_nan {
        return Err(PyError::new(
            PyErrorKind::ValueError,
            format!("Out of range float values are not JSON compliant: {}", repr(x)),
        ));
    }
    Ok(if x.is_nan() {
        "NaN"
    } else if x > 0.0 {
        "Infinity"
    } else {
        "-Infinity"
    }
    .to_owned())
}
