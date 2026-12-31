//! Mirror of `pietto._project.project_duckdb_result` (`src/pietto/_project/project_duckdb_result.py`, 113 lines; Pietto 191f0eed).
//!
//! The DuckDB storage kind of a `duckdb_arrow` result (D79.04). Python passes the PyArrow module
//! the route verified (`pa`); here the Arrow types are arrow-rs's (lead ruling R-W9-27), so that
//! argument is gone. A `pyarrow.Table` is [`Table`]: its schema and its chunks, in order.
#![allow(
    clippy::should_implement_trait,
    clippy::wrong_self_convention,
    clippy::upper_case_acronyms,
    clippy::enum_variant_names
)] // Python names kept (RS-6)

use std::sync::Arc;

use arrow_array::cast::AsArray;
use arrow_array::{Array, ArrayRef, RecordBatch, make_array};
use arrow_data::ArrayData;
use arrow_data::transform::{Capacities, MutableArrayData};
use arrow_schema::{ArrowError, DataType, Field, Schema, SchemaRef, TimeUnit};
use pietto_emit::_project::project_duckdb_emission::{DuckDBExecutionFacts, ResultField};
use pietto_plan::_project::project_sql_plan::Raised;
use pietto_results::_project::project_arrow_result::utc_timestamp;
use pietto_results::_project::project_result_binding::_storages;
use pietto_results::_project::project_result_contract::{Raise, fail};

use crate::_project::project_execution::ExecutionLimits;

/// py: `project_duckdb_contract.FAMILY`
const FAMILY: &str = "duckdb";

/// py: `_project/project_duckdb_result.py:25`
pub const ARROW: &[(&str, &[&str])] = &[
    ("arrow_int64", &["int64"]),
    ("arrow_string", &["string"]),
    ("arrow_binary", &["binary"]),
    ("arrow_uuid_fixed_size_binary_16", &["binary", "16"]),
    ("arrow_json_utf8", &["string"]),
    ("arrow_bool", &["bool_"]),
    ("arrow_float64", &["float64"]),
    ("arrow_date32", &["date32"]),
    ("arrow_timestamp_us", &["timestamp", "us"]),
    ("arrow_timestamp_us_utc", &["timestamp", "us", "UTC"]),
    ("arrow_decimal128", &["decimal128"]),
];

/// py: `_project/project_duckdb_result.py:36`
/// The Arrow type of one admitted logical type's DuckDB storage kind; a `Decimal` has its
/// (precision, scale), a `Timestamp` no time zone and an `Instant` UTC.
///
/// # Errors
/// Python's class for a tag outside the family (`KeyError`), arguments the type constructor does
/// not take (`TypeError`) or a precision outside 1..=38 (`ValueError`).
pub fn arrow_type(tag: &str, decimal: Option<(i64, i64)>) -> Result<DataType, Raised> {
    let storages = _storages(FAMILY, false);
    let Some((_, kinds)) = storages.iter().find(|(t, _)| *t == tag) else {
        return Err(Raised::new("KeyError", &format!("'{tag}'")));
    };
    let [kind] = kinds[..] else {
        return Err(Raised::value_error(
            "too many values to unpack (expected 1)",
        ));
    };
    Ok(match (kind, decimal) {
        // DuckDB computes with a BIGINT of microseconds.
        ("arrow_int64", None) if tag == "Duration" => DataType::Duration(TimeUnit::Microsecond),
        ("arrow_int64", None) => DataType::Int64,
        ("arrow_string" | "arrow_json_utf8", None) => DataType::Utf8,
        ("arrow_binary", None) => DataType::Binary,
        ("arrow_uuid_fixed_size_binary_16", None) => DataType::FixedSizeBinary(16),
        ("arrow_bool", None) => DataType::Boolean,
        ("arrow_float64", None) => DataType::Float64,
        ("arrow_date32", None) => DataType::Date32,
        ("arrow_timestamp_us", None) => DataType::Timestamp(TimeUnit::Microsecond, None),
        ("arrow_timestamp_us_utc", None) => utc_timestamp(),
        ("arrow_decimal128", Some((precision, scale))) => {
            let Ok(p @ 1..=38) = u8::try_from(precision) else {
                return Err(Raised::value_error("precision should be between 1 and 38"));
            };
            // shortcut: arrow-rs keeps an i8 scale (PyArrow an int32); a compiled Decimal's
            // scale is within 0..=precision, so a wider one is refused as a ValueError here.
            let Ok(s) = i8::try_from(scale) else {
                return Err(Raised::value_error("scale out of range"));
            };
            DataType::Decimal128(p, s)
        }
        _ => {
            return Err(Raised::new(
                "TypeError",
                &format!("{kind}: wrong arguments"),
            ));
        }
    })
}

/// `str()` of a type of [`arrow_type`] as PyArrow gives it.
#[must_use]
pub fn arrow_name(kind: &DataType) -> String {
    match kind {
        DataType::Int64 => "int64".to_owned(),
        DataType::Utf8 => "string".to_owned(),
        DataType::Binary => "binary".to_owned(),
        DataType::FixedSizeBinary(size) => format!("fixed_size_binary[{size}]"),
        DataType::Boolean => "bool".to_owned(),
        DataType::Float64 => "double".to_owned(),
        DataType::Date32 => "date32[day]".to_owned(),
        DataType::Timestamp(TimeUnit::Microsecond, None) => "timestamp[us]".to_owned(),
        DataType::Timestamp(TimeUnit::Microsecond, Some(zone)) => {
            format!("timestamp[us, tz={zone}]")
        }
        DataType::Duration(TimeUnit::Microsecond) => "duration[us]".to_owned(),
        DataType::Decimal128(p, s) => format!("decimal128({p}, {s})"),
        other => other.to_string(),
    }
}

/// py: `_project/project_duckdb_result.py:44`
/// The compiled result: its labels in result order, each with its logical type's Arrow type and
/// its nullability.
///
/// # Errors
/// [`arrow_type`]'s.
pub fn result_schema(facts: &DuckDBExecutionFacts) -> Result<SchemaRef, Raised> {
    let fields = (facts.result.iter().enumerate())
        .map(|(at, column)| result_field(column, facts.elements.get(&at)))
        .collect::<Result<Vec<_>, Raised>>()?;
    Ok(Arc::new(Schema::new(fields)))
}

/// A list is `list<item: struct<...> not null>`, as `postgres_rows` returns it.
fn result_field(
    (label, tag, nullable, decimal): &ResultField,
    element: Option<&Vec<ResultField>>,
) -> Result<Field, Raised> {
    if let Some(element) = element {
        let fields = (element.iter())
            .map(|field| result_field(field, None))
            .collect::<Result<Vec<_>, Raised>>()?;
        let item = Field::new("item", DataType::Struct(fields.into()), false);
        return Ok(Field::new(label, DataType::List(Arc::new(item)), *nullable));
    }
    let field = Field::new(label, arrow_type(tag, *decimal)?, *nullable);
    Ok(if tag == "UUID" {
        field.with_metadata(pietto_results::_project::project_arrow_result::uuid_metadata())
    } else {
        field
    })
}

/// A `pyarrow.Table`: one schema and its chunks (record batches of that schema), in order.
#[derive(Debug, Clone)]
pub struct Table {
    pub schema: SchemaRef,
    pub batches: Vec<RecordBatch>,
}
impl Table {
    /// Makes one chunk of the chunks from `first` on.
    ///
    /// # Errors
    /// arrow-rs's refusal of the copy.
    pub fn merge(&mut self, first: usize) -> Result<(), Raise> {
        let one = self.combined(first, 0, usize::MAX)?;
        self.batches.truncate(first);
        self.batches.push(one);
        Ok(())
    }

    /// `table.slice(offset, most)`, counted from the chunk `first`, with each column's
    /// `combine_chunks()`: one batch whose arrays are fresh copies at offset 0, with a validity
    /// bitmap only when the slice holds a NULL (Arrow C++ `Concatenate`; arrow-rs `concat` would
    /// keep a single input as it is).
    fn combined(&self, first: usize, offset: usize, most: usize) -> Result<RecordBatch, Raise> {
        let mut parts: Vec<Vec<ArrayData>> = vec![Vec::new(); self.schema.fields().len()];
        let (mut start, mut left) = (offset, most);
        for batch in self.batches.iter().skip(first) {
            if left == 0 {
                break;
            }
            if start >= batch.num_rows() {
                start -= batch.num_rows();
                continue;
            }
            let take = left.min(batch.num_rows() - start);
            for (part, column) in parts.iter_mut().zip(batch.columns()) {
                part.push(column.to_data().slice(start, take));
            }
            left -= take;
            start = 0;
        }
        let length = most - left;
        let invalid =
            |error: ArrowError| Raise::Other(Raised::new("ArrowInvalid", &error.to_string()));
        let columns = (parts.iter())
            .map(|chunks| {
                // arrow-rs needs a bitmap when an input carries one, even with no NULL in it.
                let bitmap = chunks.iter().any(|c| c.nulls().is_some());
                let mut out = copy_of(chunks.iter().collect(), bitmap, length)?;
                for (i, chunk) in chunks.iter().enumerate() {
                    out.try_extend(i, 0, chunk.len())?;
                }
                let data = out.freeze();
                let data = if data.null_count() == 0 && data.nulls().is_some() {
                    data.into_builder().nulls(None).build()?
                } else {
                    data
                };
                Ok(make_array(data))
            })
            .collect::<Result<Vec<_>, ArrowError>>()
            .map_err(invalid)?;
        RecordBatch::try_new(self.schema.clone(), columns).map_err(invalid)
    }
}

/// `RecordBatch.nbytes`: Arrow C++ `ReferencedBufferSize`, the bytes of the buffer ranges this
/// slice references (a bitmap's covering bytes of its bit offset and length, an offsets buffer as
/// `length` entries plus the value bytes those offsets span, a fixed-width buffer
/// `length * width`).
pub fn nbytes(batch: &RecordBatch) -> usize {
    batch.columns().iter().map(referenced).sum()
}

fn covering(offset: usize, length: usize) -> usize {
    (offset + length).div_ceil(8) - offset / 8
}

fn referenced(array: &ArrayRef) -> usize {
    let data = array.to_data();
    let length = data.len();
    // The array's own bitmap: `ArrayData` drops one that holds no NULL in its range, which
    // Arrow C++ still counts.
    let validity = array.nulls().map_or(0, |n| covering(n.offset(), length));
    let values = match data.data_type() {
        DataType::Null => 0,
        DataType::Boolean => covering(data.offset(), length),
        DataType::FixedSizeBinary(16) => 16 * length,
        DataType::Utf8 | DataType::Binary => {
            let offsets = data.buffer::<i32>(0);
            4 * length + (offsets[length] - offsets[0]) as usize
        }
        DataType::LargeUtf8 | DataType::LargeBinary => {
            let offsets = data.buffer::<i64>(0);
            8 * length + (offsets[length] - offsets[0]) as usize
        }
        DataType::List(_) => {
            let list = array.as_list::<i32>();
            let (first, last) = (list.offsets()[0], list.offsets()[length]);
            4 * length + referenced(&list.values().slice(first as usize, (last - first) as usize))
        }
        DataType::Struct(_) => array.as_struct().columns().iter().map(referenced).sum(),
        // shortcut: fixed-width types only (all else that result_schema and the SQLite route build).
        other => other.primitive_width().unwrap_or(0) * length,
    };
    validity + values
}

/// The copy that the rows of `chunks` are written to, with the room for `rows` of them and for
/// their text: arrow-rs panics where a buffer that has to grow finds no memory.
///
/// # Errors
/// arrow-rs's `MemoryError` where there is no such room.
pub fn copy_of(
    chunks: Vec<&ArrayData>,
    nulls: bool,
    rows: usize,
) -> Result<MutableArrayData<'_>, ArrowError> {
    let text = |chunk: &&ArrayData| match chunk.data_type() {
        DataType::Utf8 | DataType::Binary => {
            let offsets = chunk.buffer::<i32>(0);
            offsets
                .get(chunk.len())
                .map(|end| (end - offsets[0]) as usize)
        }
        _ => None,
    };
    let room = match chunks.iter().filter_map(text).sum() {
        0 => Capacities::Array(rows),
        bytes => Capacities::Binary(rows, Some(bytes)),
    };
    MutableArrayData::try_with_capacities(chunks, nulls, room)
}

/// The rows of `chunks` as one array laid out as DuckDB's Arrow appender writes a reader's batch:
/// fresh buffers from offset 0, and a validity bitmap even where no row is NULL (Arrow C++ keeps
/// it and `nbytes` counts it), the bits after the last row set, as are a boolean's values'.
/// `ArrayData` drops a bitmap that holds no NULL but a slice keeps its parent's, so the copy runs
/// to one NULL row past the bytes the rows use and is sliced back; its typed array (`make_array`)
/// keeps that bitmap too.
///
/// # Errors
/// arrow-rs's refusal of the copy (chunks of different types).
pub fn appended(chunks: &[&ArrayData]) -> Result<ArrayData, ArrowError> {
    let length: usize = chunks.iter().map(|chunk| chunk.len()).sum();
    let used = length.div_ceil(8);
    let kind = chunks.first().map(|chunk| chunk.data_type().clone());
    let masked = kind
        .as_ref()
        .is_some_and(|kind| arrow_data::layout(kind).can_contain_null_mask);
    let rows = if masked { 8 * used + 1 } else { length };
    let mut out = copy_of(chunks.to_vec(), masked, rows)?;
    for (i, chunk) in chunks.iter().enumerate() {
        out.try_extend(i, 0, chunk.len())?;
    }
    if !masked {
        return Ok(out.freeze());
    }
    out.try_extend_nulls(rows - length)?;
    let data = out.freeze();
    // The bits of `length` rows, the rest of their last byte set, then the NULL row's byte.
    let tail = |bits: &[u8]| {
        let mut bytes = bits[..used].to_vec();
        if let Some(last) = bytes.last_mut().filter(|_| !length.is_multiple_of(8)) {
            *last |= 0xff << (length % 8);
        }
        bytes.push(0);
        bytes
    };
    let validity = tail(data.nulls().map_or(&[][..], |nulls| nulls.validity()));
    let values = (kind == Some(DataType::Boolean)).then(|| tail(data.buffers()[0].as_slice()));
    let mut builder = data
        .into_builder()
        .nulls(None)
        .null_bit_buffer(Some(validity.into()));
    if let Some(values) = values {
        builder = builder.buffers(vec![values.into()]);
    }
    Ok(builder.build()?.slice(0, length))
}

/// `data` with a new array for each one without rows, itself or below it. PyArrow admits a list
/// without rows whose offsets buffer is empty, where a copy or an export would read an offset.
///
/// # Errors
/// arrow-rs's refusal of data that is not valid.
pub fn renewed(data: ArrayData) -> Result<ArrayData, ArrowError> {
    if data.is_empty() {
        return Ok(ArrayData::new_empty(data.data_type()));
    }
    if data.child_data().is_empty() {
        return Ok(data);
    }
    let children = data.child_data().iter().cloned().map(renewed);
    let children = children.collect::<Result<_, _>>()?;
    data.into_builder().child_data(children).build()
}

/// py: `_project/project_duckdb_result.py:55`
/// One delivered record batch; the caller imports it through the Arrow C data interface (the
/// PyCapsule methods are the native shell's export of [`DuckDBBatch::batch`]).
#[derive(Debug)]
pub struct DuckDBBatch {
    pub _batch: RecordBatch,
}
pyvalue::identity_eq!(DuckDBBatch);
impl DuckDBBatch {
    /// py: line 61
    pub fn new(batch: RecordBatch) -> Self {
        Self { _batch: batch }
    }
    /// py: lines 64, 67 (`__arrow_c_schema__`, `__arrow_c_array__`)
    pub fn batch(&self) -> &RecordBatch {
        &self._batch
    }
    /// py: line 70
    /// The batch holds no resource of the attempt; nothing to release.
    pub fn close(&self) {}
}

/// py: `_project/project_duckdb_result.py:74`
/// The batches delivered so far: the `duckdb_arrow` route delivers each batch it reads and binds
/// (no table), and the `sqlite_file` route cuts its checked `table` into batches of at most
/// `batch_rows` rows. A batch whose `nbytes` exceeds `batch_bytes` (LIMIT), or that would take the
/// delivered rows or bytes past `max_rows` or `max_bytes` (EXECUTION_RESOURCE_LIMIT), is refused
/// whole, never truncated.
#[derive(Debug)]
pub struct DuckDBBatches {
    pub _table: Option<Table>,
    pub _limits: ExecutionLimits,
    /// The next row: a chunk of the table, and how many rows after its start.
    pub _chunk: usize,
    pub _offset: usize,
    pub rows: i64,
    pub batches: i64,
    pub bytes: i64,
}
pyvalue::identity_eq!(DuckDBBatches);
impl DuckDBBatches {
    /// py: line 82
    pub fn new(table: Option<Table>, limits: ExecutionLimits) -> Self {
        Self {
            _table: table,
            _limits: limits,
            _chunk: 0,
            _offset: 0,
            rows: 0,
            batches: 0,
            bytes: 0,
        }
    }
    /// py: line 89
    /// The next batch of the table, or None at its end.
    ///
    /// # Errors
    /// [`DuckDBBatches::deliver`]'s; Python's `AttributeError` without a table.
    pub fn next(&mut self) -> Result<Option<DuckDBBatch>, Raise> {
        let Some(table) = &self._table else {
            return Err(Raise::Other(Raised::new(
                "AttributeError",
                "'NoneType' object has no attribute 'num_rows'",
            )));
        };
        // From the chunk of the last call on: from the first one, a table of many chunks would
        // take a time that grows with the square of their number.
        while let Some(chunk) = table.batches.get(self._chunk)
            && self._offset >= chunk.num_rows()
        {
            self._chunk += 1;
            self._offset -= chunk.num_rows();
        }
        if self._chunk == table.batches.len() {
            return Ok(None);
        }
        // `verify_execution_limits` admits only a positive `batch_rows`.
        let size = usize::try_from(self._limits.batch_rows).unwrap_or(0);
        let batch = table.combined(self._chunk, self._offset, size)?;
        let rows = batch.num_rows();
        let delivered = self.deliver(batch)?;
        self._offset += rows;
        Ok(Some(delivered))
    }
    /// py: line 101
    /// Charge one batch of at most `batch_rows` rows, then wrap it.
    ///
    /// # Errors
    /// LIMIT of `batch_bytes`, EXECUTION_RESOURCE_LIMIT of `max_rows` and `max_bytes`.
    pub fn deliver(&mut self, batch: RecordBatch) -> Result<DuckDBBatch, Raise> {
        let charge = nbytes(&batch) as i64;
        let rows = batch.num_rows() as i64;
        if charge > self._limits.batch_bytes {
            return fail("LIMIT");
        }
        if self.rows + rows > self._limits.max_rows || self.bytes + charge > self._limits.max_bytes
        {
            return fail("EXECUTION_RESOURCE_LIMIT");
        }
        self.rows += rows;
        self.batches += 1;
        self.bytes += charge;
        Ok(DuckDBBatch::new(batch))
    }
}
