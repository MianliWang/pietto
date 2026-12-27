//! Mirror of `pietto.interop._polars` (65 lines; Pietto 191f0eed): `polars.from_arrow`, then
//! each dtype compared with its mapping.

use crate::interop::_common::{InteropError, Kind, pinned};
use crate::pyarrow::{DataType, Field};
use pyvalue::{PyStr, repr::repr_str};

/// The kinds to_polars admits, nullable or not (D80.03, PL.47). Polars cannot read
/// decimal256, alone or inside a nested field, so admission refuses it.
pub const ADMITS: &[Kind] = &[
    Kind::Int,
    Kind::Bool,
    Kind::Float,
    Kind::Text,
    Kind::Decimal,
    Kind::Date,
    Kind::Timestamp,
    Kind::Instant,
    Kind::Duration,
    Kind::UUID,
    Kind::Nested,
];

/// The Polars dtype an admitted Arrow type maps to; the shell builds the `polars` object.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PolarsType {
    Int16,
    Int32,
    Int64,
    Boolean,
    Float64,
    String,
    Date,
    /// `polars.Datetime("us")`.
    Datetime,
    /// `polars.Datetime("us", "UTC")`.
    DatetimeUtc,
    /// `polars.Duration("us")`.
    Duration,
    Binary,
    /// `polars.Decimal(precision, scale)`.
    Decimal(i32, i32),
    /// `polars.List(inner)`.
    List(Box<PolarsType>),
    /// `polars.Struct([polars.Field(name, dtype), ...])`.
    Struct(Vec<(String, PolarsType)>),
}

/// The Polars dtype of an admitted Arrow type.
#[must_use]
pub fn _mapped(data_type: &DataType) -> PolarsType {
    match data_type {
        DataType::Int16 => PolarsType::Int16,
        DataType::Int32 => PolarsType::Int32,
        DataType::Int64 => PolarsType::Int64,
        DataType::Bool => PolarsType::Boolean,
        DataType::Float64 => PolarsType::Float64,
        DataType::Utf8 | DataType::LargeUtf8 => PolarsType::String,
        DataType::Date32 => PolarsType::Date,
        DataType::Timestamp(unit, None) if unit == "us" => PolarsType::Datetime,
        DataType::Timestamp(unit, Some(zone)) if unit == "us" && zone == "UTC" => {
            PolarsType::DatetimeUtc
        }
        DataType::Duration(unit) if unit == "us" => PolarsType::Duration,
        // A UUID is its 16 bytes, unchanged.
        DataType::Uuid => PolarsType::Binary,
        DataType::List(item) => {
            let DataType::Struct(fields) = &item.data_type else {
                unreachable!("admission leaves only lists of structs")
            };
            PolarsType::List(Box::new(PolarsType::Struct(
                fields
                    .iter()
                    .map(|field| (field.name.clone(), _mapped(&field.data_type)))
                    .collect(),
            )))
        }
        // Admission leaves only decimal128 here.
        DataType::Decimal128(precision, scale) => PolarsType::Decimal(*precision, *scale),
        other => unreachable!("admission refuses {other}"),
    }
}

/// After the conversion, per field in order: `dtype` is `str` of the frame's dtype, `mapped`
/// `str` of the mapping, `equal` whether `type(dtype) is type(mapped) and dtype == mapped`.
///
/// # Errors
/// `ValueError` for any other output dtype than the mapped one (never cast).
pub fn check_dtype<E>(
    name: &str,
    ordinal: usize,
    item: &Field,
    dtype: &str,
    mapped: &str,
    equal: bool,
) -> Result<(), InteropError<E>> {
    if !equal {
        return Err(InteropError::Value(format!(
            "{name}: field {ordinal} ({}) became {dtype} instead of {mapped}; {name} never returns \
             a changed type; {}",
            repr_str(&PyStr::from(item.name.as_str())),
            pinned("polars")
        )));
    }
    Ok(())
}
