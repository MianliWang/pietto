//! [`PyStr`]: a Python `str`, lone surrogates included.

use std::fmt;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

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
    bytes: Bytes,
}

/// The bytes of a [`PyStr`], compared as such. A text literal's are shared with its AST node: a
/// `def` that holds a long one may be called many times.
#[derive(Clone)]
enum Bytes {
    Own(Vec<u8>),
    Shared(Arc<str>),
}

impl Bytes {
    /// The bytes to append to: copied first when they are shared.
    fn own(&mut self) -> &mut Vec<u8> {
        if let Self::Shared(text) = self {
            *self = Self::Own(text.as_bytes().to_vec());
        }
        match self {
            Self::Own(bytes) => bytes,
            Self::Shared(_) => unreachable!("owned above"),
        }
    }
}

impl std::ops::Deref for Bytes {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        match self {
            Self::Own(bytes) => bytes,
            Self::Shared(text) => text.as_bytes(),
        }
    }
}

impl Default for Bytes {
    fn default() -> Self {
        Self::Own(Vec::new())
    }
}

impl PartialEq for Bytes {
    fn eq(&self, other: &Self) -> bool {
        **self == **other
    }
}

impl Eq for Bytes {}

impl PartialOrd for Bytes {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Bytes {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        (**self).cmp(&**other)
    }
}

impl Hash for Bytes {
    fn hash<H: Hasher>(&self, state: &mut H) {
        (**self).hash(state);
    }
}

impl From<Vec<u8>> for Bytes {
    fn from(bytes: Vec<u8>) -> Self {
        Self::Own(bytes)
    }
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
        Ok(Self { bytes: bytes.to_vec().into() })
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
        let b = self.bytes.own();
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
        self.bytes.own().extend_from_slice(s.as_bytes());
    }

    /// `needle in self`: generalized UTF-8 is self-synchronizing, so a byte search finds
    /// exactly the code-point substrings (a surrogate pair never matches the scalar it would
    /// join to).
    #[must_use]
    pub fn contains(&self, needle: &PyStr) -> bool {
        needle.bytes.is_empty() || self.bytes.windows(needle.bytes.len()).any(|w| w == &*needle.bytes)
    }

    /// `self.startswith(prefix)` (a byte test, exact on generalized UTF-8).
    #[must_use]
    pub fn starts_with(&self, prefix: &str) -> bool {
        self.bytes.starts_with(prefix.as_bytes())
    }

    /// `self.endswith(suffix)`.
    #[must_use]
    pub fn ends_with(&self, suffix: &str) -> bool {
        self.bytes.ends_with(suffix.as_bytes())
    }

    /// `self.removesuffix(suffix)` when `self` ends with it.
    #[must_use]
    pub fn strip_suffix(&self, suffix: &str) -> Option<PyStr> {
        self.bytes.strip_suffix(suffix.as_bytes()).map(|bytes| Self { bytes: bytes.to_vec().into() })
    }

    /// `self.removeprefix(prefix)` when `self` starts with it.
    #[must_use]
    pub fn strip_prefix(&self, prefix: &str) -> Option<PyStr> {
        self.bytes.strip_prefix(prefix.as_bytes()).map(|bytes| Self { bytes: bytes.to_vec().into() })
    }

    /// `self.split(sep, 1)` when `sep` occurs: the text before and after its first occurrence.
    #[must_use]
    pub fn split_once(&self, sep: &str) -> Option<(PyStr, PyStr)> {
        let sep = sep.as_bytes();
        let at = self.bytes.windows(sep.len()).position(|w| w == sep)?;
        Some((
            Self { bytes: self.bytes[..at].to_vec().into() },
            Self { bytes: self.bytes[at + sep.len()..].to_vec().into() },
        ))
    }

    /// `self.split(sep)` for an ASCII `sep`: a byte split, exact because no ASCII byte occurs
    /// inside a longer generalized UTF-8 sequence.
    ///
    /// ```
    /// use pyvalue::PyStr;
    /// let path = PyStr::from_code_points([0x61, 0x2F, 0xDCFF]).unwrap();
    /// let parts: Vec<PyStr> = path.split_ascii(b'/').collect();
    /// assert_eq!(parts[0], "a");
    /// assert_eq!(parts[1].code_points().collect::<Vec<_>>(), [0xDCFF]);
    /// ```
    pub fn split_ascii(&self, sep: u8) -> impl Iterator<Item = PyStr> + '_ {
        assert!(sep.is_ascii(), "an ASCII separator");
        self.bytes.split(move |&byte| byte == sep).map(|part| Self { bytes: part.to_vec().into() })
    }

    /// `sep.join(items)`.
    #[must_use]
    pub fn join<'a>(sep: &str, items: impl IntoIterator<Item = &'a PyStr>) -> PyStr {
        let mut out = Self::new();
        for (index, item) in items.into_iter().enumerate() {
            if index > 0 {
                out.push_str(sep);
            }
            out.push_pystr(item);
        }
        out
    }

    /// Append another `PyStr`.
    pub fn push_pystr(&mut self, s: &PyStr) {
        self.bytes.own().extend_from_slice(&s.bytes);
    }
}

impl From<&str> for PyStr {
    /// The same text, byte for byte: every code point of `s`, U+10D800..=U+10DFFF included.
    ///
    /// ```
    /// use pyvalue::PyStr;
    /// assert_eq!(PyStr::from("\u{10dc80}").as_str(), Some("\u{10dc80}"));
    /// assert!(PyStr::from_code_points([0xDC80]).unwrap() != "\u{10dc80}");
    /// ```
    fn from(s: &str) -> Self {
        Self { bytes: s.as_bytes().to_vec().into() }
    }
}

impl From<&PyStr> for PyStr {
    fn from(s: &PyStr) -> Self {
        s.clone()
    }
}

impl From<&String> for PyStr {
    fn from(s: &String) -> Self {
        Self::from(s.as_str())
    }
}

impl From<String> for PyStr {
    fn from(s: String) -> Self {
        Self { bytes: s.into_bytes().into() }
    }
}

impl From<&Arc<str>> for PyStr {
    /// The same text, shared until one of its holders appends to it.
    ///
    /// ```
    /// use std::sync::Arc;
    /// let text: Arc<str> = "ab".into();
    /// let mut longer = pyvalue::PyStr::from(&text);
    /// let same = longer.clone();
    /// assert_eq!(Arc::strong_count(&text), 3);
    /// longer.push_str("c");
    /// assert_eq!((longer.as_str(), same.as_str()), (Some("abc"), Some("ab")));
    /// assert!(same == pyvalue::PyStr::from("ab") && same < longer);
    /// ```
    fn from(s: &Arc<str>) -> Self {
        Self { bytes: Bytes::Shared(s.clone()) }
    }
}

/// Equal when the bytes are: a `PyStr` holding a surrogate equals no `&str`.
impl PartialEq<str> for PyStr {
    fn eq(&self, other: &str) -> bool {
        *self.bytes == *other.as_bytes()
    }
}

impl PartialEq<&str> for PyStr {
    fn eq(&self, other: &&str) -> bool {
        *self.bytes == *other.as_bytes()
    }
}

impl PartialEq<String> for PyStr {
    fn eq(&self, other: &String) -> bool {
        *self.bytes == *other.as_bytes()
    }
}

impl PartialEq<PyStr> for String {
    fn eq(&self, other: &PyStr) -> bool {
        *self.as_bytes() == *other.bytes
    }
}

impl PartialEq<PyStr> for str {
    fn eq(&self, other: &PyStr) -> bool {
        *self.as_bytes() == *other.bytes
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

/// A piece of [`pycat!`]: text or a [`PyStr`], appended as it is.
pub trait PyPiece {
    /// Append `self` to `out`.
    fn push_to(&self, out: &mut PyStr);
}

impl PyPiece for str {
    fn push_to(&self, out: &mut PyStr) {
        out.push_str(self);
    }
}

impl PyPiece for String {
    fn push_to(&self, out: &mut PyStr) {
        out.push_str(self);
    }
}

impl PyPiece for PyStr {
    fn push_to(&self, out: &mut PyStr) {
        out.push_pystr(self);
    }
}

impl<T: PyPiece + ?Sized> PyPiece for &T {
    fn push_to(&self, out: &mut PyStr) {
        (**self).push_to(out);
    }
}

/// Python's `a + b + ...` over text and [`PyStr`]s, a lone surrogate kept:
///
/// ```
/// use pyvalue::{pycat, PyStr};
/// let path = PyStr::from_code_points([0x61, 0xDCFF]).unwrap();
/// let message = pycat!("module ", path, format!(" at line {}", 3));
/// let mut want: Vec<u32> = "module a".chars().map(u32::from).collect();
/// want.push(0xDCFF);
/// want.extend(" at line 3".chars().map(u32::from));
/// assert_eq!(message.code_points().collect::<Vec<_>>(), want);
/// ```
#[macro_export]
macro_rules! pycat {
    ($($piece:expr),* $(,)?) => {{
        let mut out = $crate::PyStr::new();
        $($crate::PyPiece::push_to(&$piece, &mut out);)*
        out
    }};
}
