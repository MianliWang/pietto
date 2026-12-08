//! Mirror of `pietto._project.capability_availability` (`src/pietto/_project/capability_availability.py`, 370 lines; Pietto 191f0eed).
//!
//! Only the crate's `ValueError` helper is left: the declared profile availability and package
//! requirement ownership records served the package explain document, which no command writes
//! since PC2.09.

use pyvalue::{PyError, PyErrorKind};

pub(crate) fn value_error(message: impl Into<String>) -> PyError {
    PyError {
        kind: PyErrorKind::ValueError,
        message: message.into(),
    }
}
