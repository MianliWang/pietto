//! [`PyStr`]: a Python `str`, lone surrogates included.

use std::fmt;

/// A Python `str`: a sequence of code points U+0000..=U+10FFFF, surrogates
/// included (Pietto gets them from `surrogateescape` argv and paths, and from
/// `\udXXX` escapes in JSON).
///
/// The bytes are "generalized UTF-8": every code point on its own, a
/// surrogate as its three-byte form and never joined with a neighbour. That is
/// exactly `s.encode("utf-8", "surrogatepass")`, so `"😀"` (two code
/// points) and `"\U0001f600"` (one) stay distinct, as they are in Python. Byte
/// order equals code point order, so the derived `Ord` is Python's `str`
/// ordering.
///
/// ```
/// use pyvalue::PyStr;
/// let s = PyStr::from_code_points([0x61, 0xDC80]).unwrap();
/// assert_eq!(s.len(), 2);
/// assert_eq!(s.as_str(), None);
/// assert_eq!(s.as_surrogatepass_bytes(), b"a\xed\xb2\x80");
/// assert!(PyStr::from("\u{e000}") < PyStr::from("\u{10000}"));
/// ```
#[derive(Clone, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PyStr {
    bytes: Vec<u8>,
}

/// A code point outside U+0000..=U+10FFFF, or bytes that are not generalized
/// UTF-8.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InvalidCodePoint;

impl PyStr {
    /// The empty string.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Build from code points; fails on anything above U+10FFFF.
    ///
    /// # Errors
    /// [`InvalidCodePoint`] for a value above `0x10FFFF`.
    pub fn from_code_points<I: IntoIterator<Item = u32>>(cps: I) -> Result<Self, InvalidCodePoint> {
        let mut s = Self::new();
        for cp in cps {
            if cp > 0x10FFFF {
                return Err(InvalidCodePoint);
            }
            s.push(cp);
        }
        Ok(s)
    }

    /// Adopt `s.encode("utf-8", "surrogatepass")` bytes, validating them.
    ///
    /// # Errors
    /// [`InvalidCodePoint`] when the bytes are not generalized UTF-8.
    pub fn from_surrogatepass_bytes(bytes: &[u8]) -> Result<Self, InvalidCodePoint> {
        let mut i = 0;
        while i < bytes.len() {
            i += sequence_len(&bytes[i..]).ok_or(InvalidCodePoint)?;
        }
        Ok(Self { bytes: bytes.to_vec() })
    }

    /// The bytes `s.encode("utf-8", "surrogatepass")` would give.
    #[must_use]
    pub fn as_surrogatepass_bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// The text as `&str` when it holds no surrogate.
    #[must_use]
    pub fn as_str(&self) -> Option<&str> {
        std::str::from_utf8(&self.bytes).ok()
    }

    /// Whether any code point is a surrogate (U+D800..=U+DFFF).
    #[must_use]
    pub fn has_surrogates(&self) -> bool {
        self.as_str().is_none()
    }

    /// The code points, in order.
    #[must_use]
    pub fn code_points(&self) -> CodePoints<'_> {
        CodePoints { bytes: &self.bytes }
    }

    /// `len(s)`: the number of code points.
    #[must_use]
    pub fn len(&self) -> usize {
        self.bytes.iter().filter(|&&b| b & 0xC0 != 0x80).count()
    }

    /// `not s`.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    /// Append one code point.
    ///
    /// # Panics
    /// When `cp` is above U+10FFFF.
    pub fn push(&mut self, cp: u32) {
        assert!(cp <= 0x10FFFF, "code point out of range");
        let b = &mut self.bytes;
        match cp {
            0..=0x7F => b.push(cp as u8),
            0x80..=0x7FF => b.extend_from_slice(&[0xC0 | (cp >> 6) as u8, 0x80 | (cp & 0x3F) as u8]),
            0x800..=0xFFFF => b.extend_from_slice(&[
                0xE0 | (cp >> 12) as u8,
                0x80 | ((cp >> 6) & 0x3F) as u8,
                0x80 | (cp & 0x3F) as u8,
            ]),
            _ => b.extend_from_slice(&[
                0xF0 | (cp >> 18) as u8,
                0x80 | ((cp >> 12) & 0x3F) as u8,
                0x80 | ((cp >> 6) & 0x3F) as u8,
                0x80 | (cp & 0x3F) as u8,
            ]),
        }
    }

    /// Append a Rust string.
    pub fn push_str(&mut self, s: &str) {
        self.bytes.extend_from_slice(s.as_bytes());
    }

    /// Append another `PyStr`.
    pub fn push_pystr(&mut self, s: &PyStr) {
        self.bytes.extend_from_slice(&s.bytes);
    }
}

impl From<&str> for PyStr {
    fn from(s: &str) -> Self {
        Self { bytes: s.as_bytes().to_vec() }
    }
}

impl From<String> for PyStr {
    fn from(s: String) -> Self {
        Self { bytes: s.into_bytes() }
    }
}

impl FromIterator<u32> for PyStr {
    /// # Panics
    /// When a code point is above U+10FFFF.
    fn from_iter<I: IntoIterator<Item = u32>>(iter: I) -> Self {
        let mut s = Self::new();
        for cp in iter {
            s.push(cp);
        }
        s
    }
}

impl fmt::Debug for PyStr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&crate::repr::repr_str(self))
    }
}

/// The code points of a [`PyStr`].
#[derive(Clone)]
pub struct CodePoints<'a> {
    bytes: &'a [u8],
}

impl Iterator for CodePoints<'_> {
    type Item = u32;

    fn next(&mut self) -> Option<u32> {
        let (&b0, rest) = self.bytes.split_first()?;
        let (n, init) = match b0 {
            0..=0x7F => (1, u32::from(b0)),
            0xC0..=0xDF => (2, u32::from(b0 & 0x1F)),
            0xE0..=0xEF => (3, u32::from(b0 & 0x0F)),
            _ => (4, u32::from(b0 & 0x07)),
        };
        let cp = rest[..n - 1].iter().fold(init, |acc, &b| (acc << 6) | u32::from(b & 0x3F));
        self.bytes = &self.bytes[n..];
        Some(cp)
    }
}

/// Length of the generalized UTF-8 sequence at the start of `b`, if valid:
/// UTF-8 with the surrogate range ED A0..BF allowed.
fn sequence_len(b: &[u8]) -> Option<usize> {
    let cont = |i: usize, lo: u8, hi: u8| b.get(i).is_some_and(|&x| (lo..=hi).contains(&x));
    let n = match b[0] {
        0x00..=0x7F => return Some(1),
        0xC2..=0xDF => 2,
        0xE0 => return (cont(1, 0xA0, 0xBF) && cont(2, 0x80, 0xBF)).then_some(3),
        0xE1..=0xEF => 3,
        0xF0 => return (cont(1, 0x90, 0xBF) && cont(2, 0x80, 0xBF) && cont(3, 0x80, 0xBF)).then_some(4),
        0xF1..=0xF3 => 4,
        0xF4 => return (cont(1, 0x80, 0x8F) && cont(2, 0x80, 0xBF) && cont(3, 0x80, 0xBF)).then_some(4),
        _ => return None,
    };
    (1..n).all(|i| cont(i, 0x80, 0xBF)).then_some(n)
}
