//! `uuid.UUID`: `str(u)` and `UUID(text)`.

use crate::{PyError, PyErrorKind, PyStr, int::parse_int_str};

/// `str(UUID(int=value))`: `8-4-4-4-12` lowercase hex groups.
///
/// ```
/// assert_eq!(pyvalue::uuid::to_text(0xff), "00000000-0000-0000-0000-0000000000ff");
/// ```
#[must_use]
pub fn to_text(value: u128) -> String {
    let h = format!("{value:032x}");
    format!("{}-{}-{}-{}-{}", &h[..8], &h[8..12], &h[12..16], &h[16..20], &h[20..])
}

/// `uuid.uuid4().hex`: `os.urandom(16)` with the version 4 and RFC 4122 variant bits.
///
/// ```
/// let hex = pyvalue::uuid::uuid4_hex();
/// assert_eq!((hex.len(), &hex[12..13]), (32, "4"));
/// assert!("89ab".contains(&hex[16..17]));
/// assert_ne!(hex, pyvalue::uuid::uuid4_hex());
/// ```
///
/// # Panics
/// `OSError: os.urandom: ...` when the OS CSPRNG fails (Python raises it out of `uuid4()`).
#[must_use]
pub fn uuid4_hex() -> String {
    let mut bytes = crate::os::urandom(16).unwrap_or_else(|error| panic!("OSError: os.urandom: {error}"));
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// `UUID(text).int`: `urn:` and `uuid:` removed, `{}` stripped from both
/// ends, `-` removed, then exactly 32 characters read by `int(hex, 16)`
/// (which also takes whitespace, a sign, underscores and Unicode digits).
///
/// ```
/// use pyvalue::{uuid, PyStr};
/// let v = uuid::parse(&PyStr::from("{urn:uuid:00000000-0000-0000-0000-0000000000FF}")).unwrap();
/// assert_eq!(v, 0xff);
/// assert_eq!(uuid::parse(&PyStr::from("12")).unwrap_err().message, "badly formed hexadecimal UUID string");
/// ```
///
/// # Errors
/// `ValueError` with `UUID`'s or `int()`'s message.
pub fn parse(text: &PyStr) -> Result<u128, PyError> {
    let replaced = replace_all(&replace_all(text.as_surrogatepass_bytes(), b"urn:"), b"uuid:");
    let start = replaced.iter().position(|b| !b"{}".contains(b)).unwrap_or(replaced.len());
    let end = replaced.iter().rposition(|b| !b"{}".contains(b)).map_or(start, |k| k + 1);
    let hex: Vec<u8> = replaced[start..end].iter().copied().filter(|&b| b != b'-').collect();
    let hex = PyStr::from_surrogatepass_bytes(&hex).unwrap_or_default();
    if hex.len() != 32 {
        return Err(PyError::new(PyErrorKind::ValueError, "badly formed hexadecimal UUID string"));
    }
    let (negative, digits) = parse_int_str(&hex, 16)?;
    let value = digits.iter().fold(0u128, |v, &d| (v << 4) | u128::from(d));
    if negative && value != 0 {
        return Err(PyError::new(PyErrorKind::ValueError, "int is out of range (need a 128-bit value)"));
    }
    Ok(value)
}

/// `bytes.replace(needle, b"")` over the surrogatepass bytes: the needles are
/// ASCII, so a byte match is a code-point match.
fn replace_all(haystack: &[u8], needle: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(haystack.len());
    let mut k = 0;
    while k < haystack.len() {
        if haystack[k..].starts_with(needle) {
            k += needle.len();
        } else {
            out.push(haystack[k]);
            k += 1;
        }
    }
    out
}
