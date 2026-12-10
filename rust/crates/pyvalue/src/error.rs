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

/// Runs `body` under Python's `except (TypeError, ValueError)`. A port raises such an exception
/// that it does not return as a panic whose payload is `"<class>: <message>"`; that panic comes
/// back here as `Err`, and any other panic keeps unwinding.
///
/// # Errors
/// What `body` returned, or the `TypeError` or `ValueError` it raised.
pub fn catch_type_or_value_error<T>(body: impl FnOnce() -> Result<T, PyError>) -> Result<T, PyError> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(body)).unwrap_or_else(|payload| {
        let text =
            (payload.downcast_ref::<String>().map(String::as_str)).or_else(|| payload.downcast_ref::<&str>().copied());
        let raised = [PyErrorKind::TypeError, PyErrorKind::ValueError].into_iter().find_map(|kind| {
            let message = text?.strip_prefix(kind.name())?.strip_prefix(": ")?;
            Some(PyError::new(kind, message))
        });
        Err(raised.unwrap_or_else(|| std::panic::resume_unwind(payload)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catches_a_raised_type_or_value_error_and_nothing_else() {
        let caught = catch_type_or_value_error::<()>(|| panic!("ValueError: no authority."));
        assert_eq!(caught, Err(PyError::new(PyErrorKind::ValueError, "no authority.")));
        let message = "x";
        let caught = catch_type_or_value_error::<()>(|| panic!("TypeError: {message}"));
        assert_eq!(caught, Err(PyError::new(PyErrorKind::TypeError, "x")));
        assert_eq!(catch_type_or_value_error(|| Ok(7)), Ok(7));
        let returned = PyError::new(PyErrorKind::RecursionError, "deep");
        assert_eq!(catch_type_or_value_error::<()>(|| Err(returned.clone())), Err(returned));
        for other in ["KeyError: 'k'", "ValueErrorX: y", "boom"] {
            let resumed = std::panic::catch_unwind(|| {
                let _ = catch_type_or_value_error::<()>(|| panic!("{other}"));
            });
            assert_eq!(resumed.unwrap_err().downcast_ref::<String>().unwrap(), other);
        }
    }
}
