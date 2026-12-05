//! Mirror of `pietto.interop._scipy` (64 lines; Pietto 191f0eed): a canonical `csr_array` from
//! the records' coordinate triplets. The coordinates are checked unique and inside the shape,
//! so building from triplets sums nothing and stores every record as given, zeros and -0.0
//! included; they lie below 4096, so the shell passes them as int32 (SciPy would keep int64
//! coordinates as int64 indices). The shell runs the four checks below in this order.

use crate::interop::_common::{InteropError, Kind, pinned};
use crate::pyarrow::DataType;

/// The kinds to_scipy_csr admits as coordinates and as values, never nullable (D80.03);
/// PL.47 adds Float values.
pub const COORDINATES: &[Kind] = &[Kind::Int];
pub const VALUES: &[Kind] = &[Kind::Int, Kind::Float];

/// `DATA[str(type)]`: the data dtype each admitted value type keeps.
#[must_use]
pub fn data_dtype(data_type: &DataType) -> &'static str {
    match data_type {
        DataType::Int16 => "int16",
        DataType::Int32 => "int32",
        DataType::Int64 => "int64",
        DataType::Float64 => "float64",
        other => unreachable!("admission refuses {other}"),
    }
}

/// `type(matrix) is sparse.csr_array`; `class` is `type(matrix).__name__`.
///
/// # Errors
/// `ValueError` for another class.
pub fn check_class<E>(name: &str, class: &str, exact: bool) -> Result<(), InteropError<E>> {
    if !exact {
        return Err(InteropError::Value(format!(
            "{name}: scipy built a {class} instead of a csr_array; {}",
            pinned("scipy")
        )));
    }
    Ok(())
}

/// `tuple(int(size) for size in matrix.shape)` against the requested shape.
///
/// # Errors
/// `ValueError` for another shape.
pub fn check_shape<E>(
    name: &str,
    built: &[i64],
    shape: (usize, usize),
) -> Result<(), InteropError<E>> {
    if built != [shape.0 as i64, shape.1 as i64] {
        let built = match built {
            [one] => format!("({one},)"),
            _ => format!(
                "({})",
                built
                    .iter()
                    .map(i64::to_string)
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        };
        return Err(InteropError::Value(format!(
            "{name}: scipy built the shape {built} instead of ({}, {}); {}",
            shape.0,
            shape.1,
            pinned("scipy")
        )));
    }
    Ok(())
}

/// `str` of the dtypes of `matrix.indices`, `matrix.indptr` and `matrix.data`.
///
/// # Errors
/// `ValueError` for a changed type.
pub fn check_dtypes<E>(
    name: &str,
    found: [&str; 3],
    value: &DataType,
) -> Result<(), InteropError<E>> {
    let wanted = ["int32", "int32", data_dtype(value)];
    if found != wanted {
        return Err(InteropError::Value(format!(
            "{name}: scipy built {} indices, {} index pointers and {} data instead of {}, {} and \
             {}; {name} never returns a changed type; {}",
            found[0],
            found[1],
            found[2],
            wanted[0],
            wanted[1],
            wanted[2],
            pinned("scipy")
        )));
    }
    Ok(())
}

/// `matrix.nnz` and `matrix.has_canonical_format` (read only when `nnz` matches).
///
/// # Errors
/// `ValueError` unless each record is stored once, in canonical order.
pub fn check_canonical<E>(
    name: &str,
    nnz: usize,
    canonical: impl FnOnce() -> bool,
    num_rows: usize,
) -> Result<(), InteropError<E>> {
    if nnz != num_rows || !canonical() {
        return Err(InteropError::Value(format!(
            "{name}: scipy did not store the {num_rows} records once each in canonical order; {}",
            pinned("scipy")
        )));
    }
    Ok(())
}
