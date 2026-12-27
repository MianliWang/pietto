//! pyarrow 26.0.1's view of a batch the driver returned: `nbytes`,
//! `get_total_buffer_size()` and `as_py()` per cell, over the Arrow arrays
//! imported from the driver's stream (copied out of the driver's buffers).

use arrow_array::cast::AsArray;
use arrow_array::types::{
    Date32Type, Float32Type, Float64Type, Int16Type, Int32Type, Int64Type,
    IntervalMonthDayNanoType, Time64MicrosecondType, TimestampMicrosecondType,
};
use arrow_array::{Array, ArrayRef, OffsetSizeTrait};
use pyvalue::datetime::Datetime;
use pyvalue::{PyInt, PyStr};

use super::types::{DataType, Extension, Field};
use crate::postgres::adapt::from_ordinal;
use crate::value::{Tz, Value};

const UNIX_EPOCH_ORDINAL: i64 = 719_162; // date(1970, 1, 1).toordinal() - 1

/// The values of one column.
#[derive(Clone, Debug, PartialEq)]
enum Data {
    Bool(Vec<bool>),
    I16(Vec<i16>),
    I32(Vec<i32>),
    I64(Vec<i64>),
    F32(Vec<f32>),
    F64(Vec<f64>),
    /// utf8 / binary: offsets (starting with 0) and bytes.
    Var {
        offsets: Vec<i32>,
        bytes: Vec<u8>,
    },
    Fixed16(Vec<[u8; 16]>),
    /// (months, days, nanoseconds).
    MonthDayNano(Vec<(i32, i32, i64)>),
    List {
        offsets: Vec<i32>,
        child: Box<Column>,
    },
    Struct(Vec<Column>),
    /// A type the driver never produces (no values read).
    Other,
}

/// One imported Arrow column.
#[derive(Clone, Debug, PartialEq)]
pub struct Column {
    field: Field,
    len: usize,
    /// pyarrow keeps the validity bitmap only when the null count is not 0.
    validity: Option<Vec<bool>>,
    data: Data,
}

/// Offsets rebased to 0 and the bytes they span.
fn var<O: OffsetSizeTrait>(offsets: &[O], values: &[u8]) -> Data {
    let first = offsets.first().map_or(0, |o| o.as_usize());
    let last = offsets.last().map_or(0, |o| o.as_usize());
    Data::Var {
        offsets: (offsets.iter())
            .map(|o| i32::try_from(o.as_usize() - first).unwrap_or(i32::MAX))
            .collect(),
        bytes: values[first..last].to_vec(),
    }
}

impl Column {
    /// `field`'s column from the imported `array`.
    pub(crate) fn from_arrow(field: &Field, array: &ArrayRef) -> Self {
        let n = array.len();
        let validity =
            (array.null_count() > 0).then(|| (0..n).map(|i| array.is_valid(i)).collect());
        let data = match &field.data_type {
            DataType::Bool => Data::Bool(
                array
                    .as_boolean()
                    .iter()
                    .map(|v| v.unwrap_or(false))
                    .collect(),
            ),
            DataType::Int16 => Data::I16(array.as_primitive::<Int16Type>().values().to_vec()),
            DataType::Int32 => Data::I32(array.as_primitive::<Int32Type>().values().to_vec()),
            DataType::Date32 => Data::I32(array.as_primitive::<Date32Type>().values().to_vec()),
            DataType::Int64 => Data::I64(array.as_primitive::<Int64Type>().values().to_vec()),
            DataType::Time64 => Data::I64(
                array
                    .as_primitive::<Time64MicrosecondType>()
                    .values()
                    .to_vec(),
            ),
            DataType::Timestamp { .. } => Data::I64(
                array
                    .as_primitive::<TimestampMicrosecondType>()
                    .values()
                    .to_vec(),
            ),
            DataType::Float32 => Data::F32(array.as_primitive::<Float32Type>().values().to_vec()),
            DataType::Float64 => Data::F64(array.as_primitive::<Float64Type>().values().to_vec()),
            DataType::Utf8 => {
                let a = array.as_string::<i32>();
                var(a.value_offsets(), a.value_data())
            }
            DataType::Binary => {
                let a = array.as_binary::<i32>();
                var(a.value_offsets(), a.value_data())
            }
            DataType::FixedSizeBinary16 => {
                let a = array.as_fixed_size_binary();
                Data::Fixed16(
                    (0..n)
                        .map(|i| a.value(i).try_into().unwrap_or([0; 16]))
                        .collect(),
                )
            }
            DataType::MonthDayNano => Data::MonthDayNano(
                (array
                    .as_primitive::<IntervalMonthDayNanoType>()
                    .values()
                    .iter())
                .map(|v| (v.months, v.days, v.nanoseconds))
                .collect(),
            ),
            DataType::List(item) => {
                let a = array.as_list::<i32>();
                let offsets = a.value_offsets();
                let first = offsets.first().map_or(0, |o| *o);
                Data::List {
                    offsets: offsets.iter().map(|o| o - first).collect(),
                    child: Box::new(Column::from_arrow(
                        item,
                        &a.values().slice(
                            first as usize,
                            (offsets.last().map_or(0, |o| *o) - first) as usize,
                        ),
                    )),
                }
            }
            DataType::Struct(fields) => {
                let a = array.as_struct();
                Data::Struct(
                    (fields.iter().zip(a.columns()))
                        .map(|(f, c)| Column::from_arrow(f, c))
                        .collect(),
                )
            }
            DataType::Other(_) => Data::Other,
        };
        Column {
            field: field.clone(),
            len: n,
            validity,
            data,
        }
    }

    /// The column's field.
    #[must_use]
    pub fn field(&self) -> &Field {
        &self.field
    }

    /// `len(array)`.
    #[must_use]
    pub fn len(&self) -> usize {
        self.len
    }

    /// No rows.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// The bytes `RecordBatch.nbytes` counts (`ReferencedBufferSize`: offset
    /// buffers as `length * 4`) and `get_total_buffer_size()` counts (the
    /// imported buffers: offsets `(length + 1) * 4`).
    fn sizes(&self) -> (usize, usize) {
        let n = self.len;
        let bitmap = self.validity.as_ref().map_or(0, |_| n.div_ceil(8));
        let (referenced, total) = match &self.data {
            Data::Bool(_) => (n.div_ceil(8), n.div_ceil(8)),
            Data::I16(_) => (2 * n, 2 * n),
            Data::I32(_) | Data::F32(_) => (4 * n, 4 * n),
            Data::I64(_) | Data::F64(_) => (8 * n, 8 * n),
            Data::Fixed16(_) | Data::MonthDayNano(_) => (16 * n, 16 * n),
            Data::Var { bytes, .. } => (4 * n + bytes.len(), 4 * (n + 1) + bytes.len()),
            Data::List { child, .. } => {
                let (r, t) = child.sizes();
                (4 * n + r, 4 * (n + 1) + t)
            }
            // shortcut: pyarrow counts a type the driver never produces; upgrade if one appears.
            Data::Other => (0, 0),
            Data::Struct(children) => children
                .iter()
                .map(Column::sizes)
                .fold((0, 0), |(a, b), (r, t)| (a + r, b + t)),
        };
        (bitmap + referenced, bitmap + total)
    }

    fn is_null(&self, i: usize) -> bool {
        self.validity.as_ref().is_some_and(|v| !v[i])
    }

    /// `array[i].as_py()`; `Err(class)` is the Python exception it raises.
    ///
    /// # Errors
    /// `OverflowError` for a date or timestamp outside Python's range,
    /// `UnicodeDecodeError` for a string that is not UTF-8.
    pub fn as_py(&self, i: usize) -> Result<Value, &'static str> {
        if self.is_null(i) {
            return Ok(Value::None);
        }
        Ok(match &self.data {
            Data::Bool(v) => Value::Bool(v[i]),
            Data::I16(v) => Value::Int(PyInt::from(i64::from(v[i]))),
            Data::I32(v) if matches!(self.field.data_type, DataType::Date32) => {
                // date(1970, 1, 1) + timedelta(days=v)
                let days = i64::from(v[i]);
                if days.abs() > 999_999_999 {
                    return Err("OverflowError");
                }
                Value::Date(from_ordinal(UNIX_EPOCH_ORDINAL + days).ok_or("OverflowError")?)
            }
            Data::I32(v) => Value::Int(PyInt::from(i64::from(v[i]))),
            Data::I64(v) => match &self.field.data_type {
                DataType::Timestamp { utc } => {
                    // datetime(1970, 1, 1) + timedelta(microseconds=v), then fromutc
                    let us = v[i];
                    let days = us.div_euclid(86_400_000_000);
                    let rest = us.rem_euclid(86_400_000_000);
                    let date = from_ordinal(UNIX_EPOCH_ORDINAL + days).ok_or("OverflowError")?;
                    let secs = rest / 1_000_000;
                    let t = Datetime {
                        date,
                        hour: (secs / 3600) as u32,
                        minute: (secs / 60 % 60) as u32,
                        second: (secs % 60) as u32,
                        microsecond: (rest % 1_000_000) as u32,
                        utcoffset: utc.then_some(0),
                    };
                    Value::Datetime(t, utc.then(|| Tz::Zone("UTC".to_owned())))
                }
                // shortcut: time64 (datetime.time) has no Value yet; Pietto's
                // postgres_adbc result types never include it (EXECUTION_METADATA first).
                DataType::Time64 => return Err("NotImplementedError"),
                _ => Value::Int(PyInt::from(v[i])),
            },
            Data::F32(v) => Value::Float(f64::from(v[i])),
            Data::F64(v) => Value::Float(v[i]),
            Data::Var { offsets, bytes } => {
                let s = &bytes[offsets[i] as usize..offsets[i + 1] as usize];
                if matches!(self.field.data_type, DataType::Binary) {
                    Value::Bytes(s.to_vec())
                } else {
                    let text = std::str::from_utf8(s).map_err(|_| "UnicodeDecodeError")?;
                    Value::Str(PyStr::from(text))
                }
            }
            Data::Fixed16(v) if self.field.extension == Some(Extension::Uuid) => {
                Value::Uuid(u128::from_be_bytes(v[i]))
            }
            Data::Fixed16(v) => Value::Bytes(v[i].to_vec()),
            Data::List { offsets, child } => Value::List(
                (offsets[i] as usize..offsets[i + 1] as usize)
                    .map(|j| child.as_py(j))
                    .collect::<Result<_, _>>()?,
            ),
            // shortcut: MonthDayNano and struct (dict) values have no Value yet;
            // Pietto's postgres_adbc result types never include them.
            Data::MonthDayNano(_) | Data::Struct(_) | Data::Other => {
                return Err("NotImplementedError");
            }
        })
    }
}

/// A record batch (`pyarrow.RecordBatch`) the reader returned.
#[derive(Clone, Debug, PartialEq)]
pub struct Batch {
    /// The columns, in field order.
    pub columns: Vec<Column>,
    /// `num_rows`.
    pub num_rows: usize,
}

impl Batch {
    /// `batch.nbytes`.
    #[must_use]
    pub fn nbytes(&self) -> usize {
        self.columns.iter().map(|c| c.sizes().0).sum()
    }

    /// `batch.get_total_buffer_size()`.
    #[must_use]
    pub fn total_buffer_size(&self) -> usize {
        self.columns.iter().map(|c| c.sizes().1).sum()
    }

    /// `tuple(batch.column(i)[j].as_py() for i in range(batch.num_columns))`.
    ///
    /// # Errors
    /// The Python exception class of the first cell that fails.
    pub fn row(&self, j: usize) -> Result<Vec<Value>, &'static str> {
        self.columns.iter().map(|c| c.as_py(j)).collect()
    }

    /// [`Self::row`], with the stored count of days or microseconds for a date or a timestamp
    /// outside Python's range.
    ///
    /// # Errors
    /// As [`Self::row`]'s, but for such a value.
    pub fn stored_row(&self, j: usize) -> Result<Vec<Value>, &'static str> {
        (self.columns.iter())
            .map(|column| match (column.as_py(j), &column.data) {
                (Err("OverflowError"), Data::I32(v)) => Ok(Value::Int(i64::from(v[j]).into())),
                (Err("OverflowError"), Data::I64(v)) => Ok(Value::Int(v[j].into())),
                (value, _) => value,
            })
            .collect()
    }
}
