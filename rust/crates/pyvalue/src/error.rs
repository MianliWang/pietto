//! The Python exception a primitive raises, as type name and `str(exc)`.

use std::fmt;

/// The Python exception class a value-layer primitive raises.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PyErrorKind {
    /// `ValueError`.
    ValueError,
    /// `OverflowError`.
    OverflowError,
    /// `TypeError`.
    TypeError,
    /// `RecursionError`.
    RecursionError,
    /// `UnicodeEncodeError` (a `ValueError` subclass in Python).
    UnicodeEncodeError,
    /// `UnicodeDecodeError` (a `ValueError` subclass in Python).
    UnicodeDecodeError,
    /// `json.JSONDecodeError` (a `ValueError` subclass in Python).
    JSONDecodeError,
    /// `decimal.InvalidOperation` (an `ArithmeticError` subclass in Python).
    InvalidOperation,
    /// Not a Python exception: an input this kit does not model yet.
    KitUnsupported,
}

impl PyErrorKind {
    /// The Python class name, as `type(exc).__name__` prints it.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::ValueError => "ValueError",
            Self::OverflowError => "OverflowError",
            Self::TypeError => "TypeError",
            Self::RecursionError => "RecursionError",
            Self::UnicodeEncodeError => "UnicodeEncodeError",
            Self::UnicodeDecodeError => "UnicodeDecodeError",
            Self::JSONDecodeError => "JSONDecodeError",
            Self::InvalidOperation => "InvalidOperation",
            Self::KitUnsupported => "KitUnsupported",
        }
    }
}

/// A Python exception: its class and the exact text of `str(exc)`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PyError {
    /// The exception class.
    pub kind: PyErrorKind,
    /// `str(exc)`, byte for byte.
    pub message: String,
}

impl PyError {
    pub(crate) fn new(kind: PyErrorKind, message: impl Into<String>) -> Self {
        Self { kind, message: message.into() }
    }
}

impl fmt::Display for PyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.kind.name(), self.message)
    }
}

impl std::error::Error for PyError {}
