//! Mirror of `pietto.interop._pandas` (57 lines; Pietto 191f0eed): each field as
//! `pandas.ArrowDtype` of its exact Arrow type, a UUID, nested too, as its 16-byte storage.

use crate::interop::_common::{InteropError, Kind, pinned};
use crate::pyarrow::{DataType, Field, Schema};
use pyvalue::{PyStr, repr::repr_str};

/// The kinds to_pandas admits, nullable or not (D80.03, PL.47).
pub const ADMITS: &[Kind] = &[
    Kind::Int,
    Kind::Bool,
    Kind::Float,
    Kind::Text,
    Kind::Decimal,
    Kind::Decimal256,
    Kind::Date,
    Kind::Timestamp,
    Kind::Instant,
    Kind::Duration,
    Kind::UUID,
    Kind::Nested,
];

/// The type a field is cast to before `to_pandas`.
#[must_use]
pub fn _mapped(data_type: &DataType) -> DataType {
    // pandas cannot compare, group, sort or merge the UUID extension type, so a
    // UUID becomes its storage, the 16 big-endian bytes (PL.47).
    match data_type {
        DataType::Uuid => DataType::FixedSizeBinary(16),
        DataType::List(item) => {
            let DataType::Struct(fields) = &item.data_type else {
                unreachable!("admission leaves only lists of structs")
            };
            let fields = fields
                .iter()
                .map(|field| with_type(field, _mapped(&field.data_type)))
                .collect();
            DataType::List(Box::new(with_type(item, DataType::Struct(fields))))
        }
        other => other.clone(),
    }
}

fn with_type(field: &Field, data_type: DataType) -> Field {
    Field {
        name: field.name.clone(),
        data_type,
        nullable: field.nullable,
    }
}

/// The schema `data` is cast to: each field with its `_mapped` type.
#[must_use]
pub fn schema(schema: &Schema) -> Vec<Field> {
    schema
        .fields
        .iter()
        .map(|field| with_type(field, _mapped(&field.data_type)))
        .collect()
}

/// After the conversion: `type(frame.index) is pandas.RangeIndex` and its length.
///
/// # Errors
/// `ValueError` for another index.
pub fn check_index<E>(
    name: &str,
    range_index: bool,
    length: usize,
    num_rows: usize,
) -> Result<(), InteropError<E>> {
    if !range_index || length != num_rows {
        return Err(InteropError::Value(format!(
            "{name}: pandas built another index than a RangeIndex; {}",
            pinned("pandas")
        )));
    }
    Ok(())
}

/// After the conversion, per field of the cast schema in order: `dtype` is `str` of the
/// frame's dtype, `wanted` `str(pandas.ArrowDtype(item.type))`, `equal` their `==`.
///
/// # Errors
/// `ValueError` for a changed type, as after a pin drift.
pub fn check_dtype<E>(
    name: &str,
    ordinal: usize,
    item: &Field,
    dtype: &str,
    wanted: &str,
    equal: bool,
) -> Result<(), InteropError<E>> {
    if !equal {
        return Err(InteropError::Value(format!(
            "{name}: field {ordinal} ({}) became {dtype} instead of {wanted}; {name} never returns \
             a changed type; {}",
            repr_str(&PyStr::from(item.name.as_str())),
            pinned("pandas")
        )));
    }
    Ok(())
}
