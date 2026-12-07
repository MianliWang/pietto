//! Mirror of `pietto.interop._numpy` (37 lines; Pietto 191f0eed): PyArrow's `to_numpy`, then
//! an owned copy of the field's exact dtype.

use crate::interop::_common::{InteropError, Kind, pinned};
use crate::pyarrow::{DataType, Field};
use pyvalue::{PyStr, repr::repr_str};

/// The kinds to_numpy admits, and those it admits nullable too (D80.03, PL.47): a Float null
/// becomes NaN, which no Pietto Float value is, while an Int or Bool null has no lossless form
/// in the field's dtype.
pub const ADMITS: &[Kind] = &[Kind::Int, Kind::Bool, Kind::Float];
pub const NULLABLE: &[Kind] = &[Kind::Float];

/// `DTYPES[str(type)]`: admission leaves only these Arrow types; each keeps its width.
#[must_use]
pub fn dtype(data_type: &DataType) -> &'static str {
    match data_type {
        DataType::Int16 => "int16",
        DataType::Int32 => "int32",
        DataType::Int64 => "int64",
        DataType::Bool => "bool",
        DataType::Float64 => "float64",
        other => unreachable!("admission refuses {other}"),
    }
}

/// After the copy: `found` is `str(array.dtype)`, `equal` whether it equals the wanted dtype.
///
/// # Errors
/// `ValueError` for a changed type.
pub fn check_dtype<E>(
    name: &str,
    column: usize,
    item: &Field,
    found: &str,
    equal: bool,
) -> Result<(), InteropError<E>> {
    if !equal {
        return Err(InteropError::Value(format!(
            "{name}: field {column} ({}) became {found} instead of {}; {name} never returns a \
             changed type; {}",
            repr_str(&PyStr::from(item.name.as_str())),
            dtype(&item.data_type),
            pinned("numpy")
        )));
    }
    Ok(())
}
