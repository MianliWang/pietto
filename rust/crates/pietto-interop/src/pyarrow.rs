//! The part of PyArrow's type model `pietto.interop` reads: a batch's fields, their exact
//! Arrow types and `str(type)` as Arrow C++ `DataType::ToString` writes it.

use std::fmt;

/// `pyarrow.Field`: label, exact type and nullability.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Field {
    pub name: String,
    pub data_type: DataType,
    pub nullable: bool,
}

/// An exact Arrow type. The variants are the types a Pietto producer writes
/// (`project_arrow_result._arrow_type`) and the ones admission inspects; the shell
/// passes any other type as [`DataType::Other`] with its `str(type)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DataType {
    Int16,
    Int32,
    Int64,
    Bool,
    Float64,
    /// `pa.string()`.
    Utf8,
    /// `pa.large_string()`.
    LargeUtf8,
    /// `pa.decimal128(precision, scale)`.
    Decimal128(i32, i32),
    /// `pa.decimal256(precision, scale)`.
    Decimal256(i32, i32),
    Date32,
    /// `pa.timestamp(unit, tz)`.
    Timestamp(String, Option<String>),
    /// `pa.duration(unit)`.
    Duration(String),
    /// `pa.uuid()`, the `arrow.uuid` extension type.
    Uuid,
    /// `pa.binary(width)`.
    FixedSizeBinary(i32),
    /// `pa.list_(value_field)`, 32-bit offsets (a `large_list` is [`DataType::Other`]).
    List(Box<Field>),
    /// `pa.struct(fields)`.
    Struct(Vec<Field>),
    /// Any other type, by its `str(type)`.
    Other(String),
}

/// A batch as `pyarrow.record_batch(batch)` imported it: `data.schema` and `data.num_rows`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Schema {
    pub fields: Vec<Field>,
    pub num_rows: usize,
}

impl fmt::Display for Field {
    /// Arrow C++ `Field::ToString`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.name, self.data_type)?;
        if !self.nullable {
            f.write_str(" not null")?;
        }
        Ok(())
    }
}

impl fmt::Display for DataType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Int16 => f.write_str("int16"),
            Self::Int32 => f.write_str("int32"),
            Self::Int64 => f.write_str("int64"),
            Self::Bool => f.write_str("bool"),
            Self::Float64 => f.write_str("double"),
            Self::Utf8 => f.write_str("string"),
            Self::LargeUtf8 => f.write_str("large_string"),
            Self::Decimal128(precision, scale) => write!(f, "decimal128({precision}, {scale})"),
            Self::Decimal256(precision, scale) => write!(f, "decimal256({precision}, {scale})"),
            Self::Date32 => f.write_str("date32[day]"),
            Self::Timestamp(unit, None) => write!(f, "timestamp[{unit}]"),
            Self::Timestamp(unit, Some(tz)) => write!(f, "timestamp[{unit}, tz={tz}]"),
            Self::Duration(unit) => write!(f, "duration[{unit}]"),
            Self::Uuid => f.write_str("extension<arrow.uuid>"),
            Self::FixedSizeBinary(width) => write!(f, "fixed_size_binary[{width}]"),
            Self::List(item) => write!(f, "list<{item}>"),
            Self::Struct(fields) => {
                f.write_str("struct<")?;
                for (index, field) in fields.iter().enumerate() {
                    if index > 0 {
                        f.write_str(", ")?;
                    }
                    write!(f, "{field}")?;
                }
                f.write_str(">")
            }
            Self::Other(text) => f.write_str(text),
        }
    }
}
