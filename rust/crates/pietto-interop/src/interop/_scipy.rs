//! Mirror of `pietto.interop._scipy` (64 lines; Pietto 191f0eed): a canonical `csr_array` from
//! the records' coordinate triplets, and (PL.161 (4)) a canonical `coo_array` of the records in
//! row-major order. The coordinates are checked unique and inside the shape, so building from
//! triplets sums nothing and stores every record as given, zeros and -0.0 included; they lie
//! below each function's shape bound, so the shell passes them as int32 (SciPy would keep int64
//! coordinates as int64 indices). The shell runs the four checks below in this order, and for a
//! `coo_array` checks the order on the built coordinates with [`row_major`].

use crate::interop::_common::{InteropError, Kind, pinned};
use crate::pyarrow::DataType;

/// The kinds to_scipy_csr and to_scipy_coo admit as coordinates and as values, never nullable
/// (D80.03); PL.47 adds Float values.
pub const COORDINATES: &[Kind] = &[Kind::Int];
pub const VALUES: &[Kind] = &[Kind::Int, Kind::Float];
/// The names of the two index arrays whose dtypes [`check_dtypes`] reads, before the data's.
pub const CSR_ARRAYS: [&str; 2] = ["indices", "index pointers"];
pub const COO_ARRAYS: [&str; 2] = ["row coordinates", "column coordinates"];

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

/// The records in row-major order, by row and then by column: the order of a `coo_array`'s
/// entries. The coordinates are unique, so the order is total and no record ties another.
#[must_use]
pub fn order(rows: &[Option<i64>], columns: &[Option<i64>]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..rows.len()).collect();
    order.sort_unstable_by_key(|&record| (rows[record], columns[record]));
    order
}

/// Whether built coordinates strictly increase in row-major order: each entry's `(row, column)`
/// comes after the one before it, so no coordinate repeats.
#[must_use]
pub fn row_major(rows: &[i64], columns: &[i64]) -> bool {
    let entries: Vec<(i64, i64)> = rows.iter().copied().zip(columns.iter().copied()).collect();
    rows.len() == columns.len() && entries.windows(2).all(|pair| pair[0] < pair[1])
}

/// `type(matrix) is sparse.<wanted>`; `class` is `type(matrix).__name__`.
///
/// # Errors
/// `ValueError` for another class.
pub fn check_class<E>(
    name: &str,
    class: &str,
    wanted: &str,
    exact: bool,
) -> Result<(), InteropError<E>> {
    if !exact {
        return Err(InteropError::Value(format!(
            "{name}: scipy built a {class} instead of a {wanted}; {}",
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

/// `str` of the dtypes of the two index arrays named by `arrays` ([`CSR_ARRAYS`]: `indices` and
/// `indptr`; [`COO_ARRAYS`]: `row` and `col`) and of `matrix.data`.
///
/// # Errors
/// `ValueError` for a changed type.
pub fn check_dtypes<E>(
    name: &str,
    arrays: [&str; 2],
    found: [&str; 3],
    value: &DataType,
) -> Result<(), InteropError<E>> {
    let wanted = ["int32", "int32", data_dtype(value)];
    if found != wanted {
        return Err(InteropError::Value(format!(
            "{name}: scipy built {} {}, {} {} and {} data instead of {}, {} and {}; {name} never \
             returns a changed type; {}",
            found[0],
            arrays[0],
            found[1],
            arrays[1],
            found[2],
            wanted[0],
            wanted[1],
            wanted[2],
            pinned("scipy")
        )));
    }
    Ok(())
}

/// `matrix.nnz`, and (read only when `nnz` matches) `matrix.has_canonical_format` of a
/// `csr_array`, or [`row_major`] of a `coo_array`'s built coordinates.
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
