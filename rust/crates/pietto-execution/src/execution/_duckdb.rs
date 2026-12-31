//! Mirror of `pietto.execution._duckdb` (`src/pietto/execution/_duckdb.py`, 674 lines; Pietto 191f0eed).
#![allow(
    clippy::too_many_arguments,
    clippy::type_complexity,
    clippy::new_without_default
)] // Python signatures kept (RS-6)
#![allow(
    clippy::should_implement_trait,
    clippy::wrong_self_convention,
    clippy::upper_case_acronyms,
    clippy::enum_variant_names
)] // Python names kept (RS-6)

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use arrow_array::builder::GenericByteBuilder;
use arrow_array::cast::AsArray;
use arrow_array::types::{
    ArrowPrimitiveType, BinaryType, ByteArrayType, Date32Type, Decimal128Type, Float64Type,
    Int64Type, LargeBinaryType, LargeUtf8Type, TimestampMicrosecondType, Utf8Type,
};
use arrow_array::{Array, ArrayRef, RecordBatch, RecordBatchOptions, make_array, new_empty_array};
use arrow_data::ArrayData;
use arrow_schema::{DataType, Field, Schema, SchemaRef};

use crate::execution::_access::{
    CallerTable, DuckDBArrowInput, DuckDBArrowResources, ExecutionLimits,
};
use crate::execution::_errors::{Failure, Raised, failure, request_failure};
#[cfg(feature = "duckdb")]
use crate::execution::_handle::{Asked, Facts, once, rule_failure};
use crate::execution::_query::Template;
#[cfg(feature = "duckdb")]
use crate::execution::_sqlite::patched;
use crate::execution::_sqlite::{CancelReply, execution_error, execution_failure};
use crate::py::Value;
use pietto_emit::_project::project_duckdb_contract::{
    FAMILY, INPUT_BYTES_CEILING, INPUT_BYTES_DEFAULT, MEMORY_BYTES_CEILING, MEMORY_BYTES_DEFAULT,
    THREADS_CEILING,
};
use pietto_emit::_project::project_duckdb_emission::{
    CountBounds, DuckDBExecutionFacts, DuckDBSource, DuckDBSourceField, execution_facts,
};
#[cfg(feature = "duckdb")]
use pietto_exec::_project::project_check_execution::sample;
use pietto_exec::_project::project_check_execution::{CheckRun, CheckedRule};
use pietto_exec::_project::project_duckdb_result::{
    self as duckdb_result, DuckDBBatch, DuckDBBatches,
};
use pietto_exec::_project::project_execution::{ExecutionFailure, ExecutionOutcome, pinned};
#[cfg(feature = "duckdb")]
use pietto_exec::_project::project_execution_reader::bind_duckdb_result;
use pietto_exec::_project::project_premise_verification::{FailedPremise, PremiseSubject};
use pietto_plan::_project::project_sql_emission_parameters::{parameter_text, parameter_valid};
use pietto_plan::_project::project_sql_plan::Raised as PlanRaised;
use pietto_project_base::_project::project_compiled_schema::Value as CompiledValue;
use pietto_project_core::ports::PyValue;
use pyvalue::{PyInt, PyStr};

/// `BindingError` (`project_execution_template`): value-free category words.
const BINDING_ERROR: (&str, &str) = ("pietto._project.project_execution_template", "BindingError");

/// `ExecutionError` (`project_execution`).
const EXECUTION_ERROR: (&str, &str) = ("pietto._project.project_execution", "ExecutionError");

/// py: `execution/_duckdb.py:42`
pub use pietto_results::_project::project_arrow_result::PYARROW;

/// py: `execution/_duckdb.py:44`
pub const ENGINE: &[&[&str]] = &[&["v2.0.1", "8d78114e90"]];

/// py: `execution/_duckdb.py:49`
pub const CIVIL_DAYS: &[i64] = &[-354285, 2932896];

/// py: `execution/_duckdb.py:50`
pub const CIVIL_MICROSECONDS: &[i64] = &[-30610224000000000, 253402300799499999];

/// The limits of one attempt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Resources {
    /// What the captured columns may measure.
    pub input_bytes: i64,
    /// DuckDB's `memory_limit`, whole GiB: the engine reads any other limit back rounded.
    pub memory_bytes: i64,
    /// DuckDB's `threads`.
    pub threads: i64,
}
impl Resources {
    /// The caller's `resources` with the default of each field not given (`threads` is the
    /// statement's), or `None` where a field is not an `int` from 1 to its ceiling or
    /// `memory_bytes` is no whole number of GiB.
    #[must_use]
    pub fn of(given: Option<&DuckDBArrowResources>, threads: i64) -> Option<Self> {
        let field = |value: Option<&Value>, default, ceiling| match value {
            None | Some(Value::None) => Some(default),
            Some(value) => value.small_int().filter(|n| (1..=ceiling).contains(n)),
        };
        let input_bytes = given.map(|g| &g.input_bytes);
        let memory_bytes = given.map(|g| &g.memory_bytes);
        Some(Self {
            input_bytes: field(input_bytes, INPUT_BYTES_DEFAULT, INPUT_BYTES_CEILING)?,
            memory_bytes: field(memory_bytes, MEMORY_BYTES_DEFAULT, MEMORY_BYTES_CEILING)
                .filter(|bytes| bytes % GIB == 0)?,
            threads: field(given.map(|g| &g.threads), threads, THREADS_CEILING)?,
        })
    }
    /// The session's settings of these limits: the names that read each back, the value to set
    /// and the value read back.
    #[cfg(feature = "duckdb")]
    fn settings(&self) -> [([&'static str; 2], String, String); 2] {
        let gib = self.memory_bytes / GIB;
        let threads = self.threads.to_string();
        [
            (
                ["memory_limit", "max_memory"],
                format!("'{gib}GiB'"),
                format!("{gib}.0 GiB"),
            ),
            (["threads", "worker_threads"], threads.clone(), threads),
        ]
    }
}

const GIB: i64 = 1 << 30;

/// DuckDB's `STANDARD_VECTOR_SIZE`: the rows that one thread holds at a time.
#[cfg(feature = "duckdb")]
const VECTOR_ROWS: i64 = 2048;

/// The most copies of a list that DuckDB and Arrow hold at one time (measured: 3.4).
#[cfg(feature = "duckdb")]
const LIST_COPIES: i64 = 4;

/// py: `execution/_duckdb.py:56`
pub const RESEND_SECONDS: f64 = 0.05;

/// py: `execution/_duckdb.py:63`
pub const PYARROW_REFUSALS: &[(&str, &[&str])] = &[
    (
        "EXECUTION_DEPENDENCY_MISSING",
        &["PIE-R2001", "ARROW_DEPENDENCY_MISSING"],
    ),
    (
        "ARROW_DEPENDENCY_VERSION",
        &["PIE-R2002", "ARROW_DEPENDENCY_VERSION"],
    ),
];

/// py: `execution/_duckdb.py:69`: after the settings of the attempt's [`Resources`].
pub const SETTINGS: &[&[&str]] = &[
    &["allow_community_extensions", "false", "false"],
    &["allow_extension_repositories", "'forbidden'", "forbidden"],
    &["allow_persistent_secrets", "false", "false"],
    &["allow_unsigned_extensions", "false", "false"],
    &["arrow_large_buffer_size", "false", "false"],
    &["arrow_lossless_conversion", "false", "false"],
    &["arrow_output_list_view", "false", "false"],
    &["arrow_output_version", "'1.0'", "1.0"],
    &["autoinstall_known_extensions", "false", "false"],
    &["autoload_known_extensions", "false", "false"],
    &["enable_progress_bar", "false", "false"],
    &["enable_progress_bar_print", "false", "false"],
    &["max_temp_directory_size", "'0B'", "0 bytes"],
    &["python_enable_replacements", "false", "false"],
    &["python_scan_all_frames", "false", "false"],
    &["temp_directory", "''", ""],
    // DuckDB labels a TIMESTAMPTZ result with this zone, which is the computer's own else.
    &["TimeZone", "'UTC'", "UTC"],
    &["enable_external_access", "false", "false"],
    &["lock_configuration", "true", "true"],
];

/// py: `execution/_duckdb.py:92`: read back too, at their 2.0.1 values, which no setting above
/// may change (`None` is a setting whose value reads as NULL).
pub const UNCHANGED: &[(&str, Option<&str>)] = &[
    ("allowed_configs", Some("[]")),
    ("allowed_directories", Some("[]")),
    ("allowed_paths", Some("[]")),
    ("extension_directories", Some("[]")),
    ("custom_extension_repository", Some("")),
    ("autoinstall_extension_repository", Some("")),
    ("log_query_path", Some("")),
    ("profiling_output", Some("")),
    ("disabled_filesystems", Some("")),
    ("enable_profiling", None),
    ("enable_logging", Some("0")),
    ("logging_sink", Some("memory")),
    ("access_mode", Some("automatic")),
    // Text compares in code point order under it; the SQL writes no COLLATE.
    ("default_collation", Some("")),
];

/// The bytes that DuckDB's hash table takes for each column of a key, beside the text itself, and
/// twice more for the rest of its row.
#[cfg(feature = "duckdb")]
const KEY_SLOT: usize = 16;

/// py: `execution/_duckdb.py:111`: each setting's read-back value, then `UNCHANGED`. A setting
/// missing from the read-back is `None` of the map lookup (py 112 `_ABSENT`), never `Some(None)`.
pub static READ_BACK: std::sync::LazyLock<Vec<(&'static str, Option<&'static str>)>> =
    std::sync::LazyLock::new(|| {
        SETTINGS
            .iter()
            .map(|setting| (setting[0], Some(setting[2])))
            .chain(UNCHANGED.iter().copied())
            .collect()
    });

/// py: `execution/_duckdb.py:115`: check 7's binding, the arguments in placeholder order; no
/// value slots and exactly the declared header parameters, each of its exact type (`BindingError`
/// words, PIE-R1006), a `Decimal` as its canonical text. `parameters` is execute()'s checked copy.
pub fn _bound(
    facts: &DuckDBExecutionFacts,
    values: &Value,
    parameters: Option<&[(Value, Value)]>,
) -> Result<Vec<PyValue>, Box<Raised>> {
    let declared = &facts.parameters;
    let arguments = _supplied(
        values,
        parameters,
        declared
            .iter()
            .map(|(name, tag, nullable, _)| (name.as_str(), tag.as_str(), *nullable)),
        |ordinal, tag, value| {
            parameter_valid(tag, value, FAMILY, declared[ordinal].3)
                && counts_hold(&facts.counts, ordinal, value)
        },
    )?
    .into_iter()
    .zip(declared)
    .map(|(value, (_, tag, _, _))| match value {
        PyValue::None => Ok(PyValue::None),
        value if tag == "Decimal" => parameter_text(tag, &value)
            .map(|text| PyValue::Str(PyStr::from(text)))
            .map_err(|error| Box::new(Raised::new(("builtins", error.class), &error.message))),
        value => Ok(value),
    })
    .collect::<Result<Vec<_>, _>>()?;
    _placed(&arguments, &facts.placeholders)
}

/// The supplied header parameters in declaration order, each `None` when `nullable` or else
/// `valid(ordinal, tag, value)`, after the checks both routes' `_bound` share: no value slots and
/// exactly the declared names (`_sqlite.py:241` too).
pub(crate) fn _supplied<'a>(
    values: &Value,
    parameters: Option<&[(Value, Value)]>,
    declared: impl Iterator<Item = (&'a str, &'a str, bool)> + Clone,
    valid: impl Fn(usize, &str, &PyValue) -> bool,
) -> Result<Vec<PyValue>, Box<Raised>> {
    let binding = |word: &str| Box::new(Raised::new(BINDING_ERROR, word));
    if matches!(values, Value::Tuple(items) if !items.is_empty()) {
        return Err(binding("BINDING_SLOTS"));
    }
    let supplied = parameters.unwrap_or_default();
    // A key with a lone surrogate equals no declared name.
    fn key(key: &Value) -> Option<&str> {
        match key {
            Value::Str(key) => key.as_str(),
            _ => None,
        }
    }
    let keys: BTreeSet<Option<&str>> = supplied.iter().map(|(name, _)| key(name)).collect();
    let names: BTreeSet<Option<&str>> = declared.clone().map(|(name, _, _)| Some(name)).collect();
    if keys != names {
        return Err(binding("BINDING_PARAMETERS"));
    }
    declared
        .enumerate()
        .map(|(ordinal, (name, tag, nullable))| {
            let value = supplied
                .iter()
                .find(|(supplied, _)| key(supplied) == Some(name))
                .map_or(PyValue::None, |(_, value)| value.py_value()); // found: the sets are equal
            let fits = match &value {
                PyValue::None => nullable,
                value => valid(ordinal, tag, value),
            };
            if fits {
                Ok(value)
            } else {
                Err(binding(&format!("BINDING_PARAMETER:{ordinal}:{tag}")))
            }
        })
        .collect()
}

/// Whether `value`, or a Text's number of characters, is within each interval that `counts` give
/// the parameter at `ordinal`.
pub(crate) fn counts_hold(counts: &[CountBounds], ordinal: usize, value: &PyValue) -> bool {
    let characters;
    let count = match value {
        PyValue::Int(n) => Some(n),
        PyValue::Str(text) => {
            characters = PyInt::from(text.len() as u64);
            Some(&characters)
        }
        _ => None,
    };
    (counts.iter())
        .filter(|(parameter, _)| usize::try_from(*parameter) == Ok(ordinal))
        .all(|(_, (least, most))| {
            count.is_some_and(|n| PyInt::from(*least) <= *n && *n <= PyInt::from(*most))
        })
}

/// `tuple(arguments[k] for k in places)`.
pub(crate) fn _placed(arguments: &[PyValue], places: &[i64]) -> Result<Vec<PyValue>, Box<Raised>> {
    places
        .iter()
        .map(|&k| {
            // shortcut: a negative index is IndexError here, where Python counts from the end; the
            // verified facts hold none (upgrade if a caller ever passes unverified facts).
            usize::try_from(k)
                .ok()
                .and_then(|k| arguments.get(k))
                .cloned()
                .ok_or_else(|| {
                    Box::new(Raised::new(
                        ("builtins", "IndexError"),
                        "list index out of range",
                    ))
                })
        })
        .collect()
}

/// The interpreter supplies a function, never a cached dependency verdict.
/// The check is per request, including queries with no caller tables.
pub static PYARROW_CHECK: std::sync::OnceLock<fn() -> Option<String>> = std::sync::OnceLock::new();

fn _pyarrow() -> Option<(&'static str, &'static str)> {
    let word = match PYARROW_CHECK.get() {
        Some(check) => check()?,
        None => "EXECUTION_DEPENDENCY_MISSING".to_owned(),
    };
    let refusal = |word: &str| PYARROW_REFUSALS.iter().find(|(w, _)| *w == word);
    let (_, found) = refusal(&word).or_else(|| refusal("ARROW_DEPENDENCY_VERSION"))?;
    Some((found[0], found[1]))
}

/// `project_duckdb_result.arrow_type(pa, tag, decimal)` with its error as Python's class.
fn arrow_type(tag: &str, decimal: Option<(i64, i64)>) -> Result<DataType, Box<Raised>> {
    duckdb_result::arrow_type(tag, decimal).map_err(|error| Box::new(Raised::from(&error)))
}

/// What PyArrow's `validate(full=True)` checks beyond the `validate()` of [`CallerTable::column`],
/// for the route's types: a string's offsets are in bounds and ascending and each valid value is
/// UTF-8; a decimal's valid values fit its precision.
fn _valid(array: &dyn Array) -> bool {
    match array.data_type() {
        DataType::Utf8 => {
            let Some(strings) = array.as_string_opt::<i32>() else {
                return false;
            };
            let (offsets, data) = (strings.value_offsets(), strings.values().as_slice());
            let ascending = offsets.windows(2).all(|pair| pair[0] <= pair[1]);
            let bounded = offsets
                .iter()
                .all(|&offset| usize::try_from(offset).is_ok_and(|o| o <= data.len()));
            ascending
                && bounded
                && (0..strings.len()).all(|i| {
                    strings.is_null(i)
                        || std::str::from_utf8(&data[offsets[i] as usize..offsets[i + 1] as usize])
                            .is_ok()
                })
        }
        DataType::Binary | DataType::FixedSizeBinary(16) => array.to_data().validate_full().is_ok(),
        DataType::Decimal128(precision, _) => {
            let bound = 10_i128.pow(u32::from(*precision));
            array
                .as_primitive_opt::<Decimal128Type>()
                .is_some_and(|values| values.iter().flatten().all(|v| -bound < v && v < bound))
        }
        _ => true,
    }
}

/// The valid values of a column's chunks of primitive type `T`.
fn _values<T: ArrowPrimitiveType>(column: &[ArrayRef]) -> impl Iterator<Item = T::Native> + '_ {
    (column.iter())
        .filter_map(|chunk| chunk.as_primitive_opt::<T>())
        .flat_map(|chunk| chunk.iter().flatten())
}

/// The valid values of a string column's chunks, or of its [`_long`] copy.
fn _texts(column: &[ArrayRef]) -> impl Iterator<Item = &str> {
    column.iter().flat_map(|chunk| {
        let short = chunk.as_string_opt::<i32>().into_iter().flatten();
        let long = chunk.as_string_opt::<i64>().into_iter().flatten();
        short.chain(long).flatten()
    })
}

/// Whether each chunk is valid data of the type `expected`, which one of another type is not.
fn _typed(expected: &DataType, column: &[ArrayRef]) -> bool {
    (column.iter()).all(|chunk| chunk.data_type() == expected && _valid(chunk.as_ref()))
}

/// py: `execution/_duckdb.py:173`: step 4 of the capture over one selected column (its chunks):
/// whether each value lies in the field's domain; the caller counts the NULLs.
pub fn _admitted(field: &DuckDBSourceField, column: &[ArrayRef]) -> Result<bool, Box<Raised>> {
    let expected = arrow_type(&field.tag, field.decimal)?;
    Ok(_typed(&expected, column) && _in_domain(field, column)?)
}

/// Whether each value of a column of [`_typed`] chunks, or of its copy, lies in the field's domain.
fn _in_domain(field: &DuckDBSourceField, column: &[ArrayRef]) -> Result<bool, Box<Raised>> {
    let within = |(low, high): (i64, i64), mut values: Box<dyn Iterator<Item = i64> + '_>| {
        values.all(|v| low <= v && v <= high)
    };
    Ok(match field.tag.as_str() {
        "Int" => {
            let bounds = field.bounds.ok_or_else(|| {
                Raised::new(
                    ("builtins", "TypeError"),
                    "cannot unpack non-iterable NoneType object",
                )
            })?;
            // The checked Arrow type already proves the full signed range.
            bounds == (i64::MIN, i64::MAX) || within(bounds, Box::new(_values::<Int64Type>(column)))
        }
        "Float" => _values::<Float64Type>(column).all(f64::is_finite),
        // A NUL is one code point like any other: it reaches DuckDB and the caller unchanged.
        "Json" => _texts(column).all(pyvalue::json_read::is_json_text),
        "Text" => {
            let longest = _texts(column).map(|text| text.chars().count()).max();
            match (longest, field.max_characters) {
                (None, _) => true,
                (Some(longest), Some(max)) => i64::try_from(longest).is_ok_and(|n| n <= max),
                (Some(_), None) => {
                    return Err(Box::new(Raised::new(
                        ("builtins", "TypeError"),
                        "'<=' not supported between instances of 'int' and 'NoneType'",
                    )));
                }
            }
        }
        "Date" => within(
            (CIVIL_DAYS[0], CIVIL_DAYS[1]),
            Box::new(_values::<Date32Type>(column).map(i64::from)),
        ),
        "Timestamp" | "Instant" => within(
            (CIVIL_MICROSECONDS[0], CIVIL_MICROSECONDS[1]),
            Box::new(_values::<TimestampMicrosecondType>(column)),
        ),
        // A Decimal's digits beyond its precision fail `_valid`.
        "Decimal" => {
            let (low, high) = field.decimal_bounds;
            low.is_none() && high.is_none()
                || _values::<Decimal128Type>(column)
                    .all(|v| low.is_none_or(|low| low <= v) && high.is_none_or(|high| v <= high))
        }
        _ => true,
    })
}

/// py: `execution/_duckdb.py:205`: the (start, end) address ranges of the arrays' non-empty
/// buffers.
pub fn _ranges(arrays: &[ArrayRef]) -> Vec<(usize, usize)> {
    fn buffers(data: &ArrayData, out: &mut Vec<(usize, usize)>) {
        let nulls = data.nulls().map(|nulls| nulls.buffer());
        for buffer in data.buffers().iter().chain(nulls) {
            if !buffer.is_empty() {
                let start = buffer.as_ptr() as usize;
                out.push((start, start + buffer.len()));
            }
        }
        for child in data.child_data() {
            buffers(child, out);
        }
    }
    let mut out = Vec::new();
    for array in arrays {
        buffers(&array.to_data(), &mut out);
    }
    out
}

/// A `Text`, `Json` or `Bytes` column of more than `most` bytes, which the 32-bit offsets of one
/// such array do not reach, copied with 64-bit offsets; DuckDB reads the two as one type.
fn _long(column: &[ArrayRef], most: usize) -> Result<Option<ArrayRef>, Box<Raised>> {
    fn copy<T: ByteArrayType<Offset = i32>, L: ByteArrayType<Offset = i64, Native = T::Native>>(
        column: &[ArrayRef],
        most: usize,
    ) -> Result<Option<ArrayRef>, Box<Raised>> {
        let chunks: Vec<_> = (column.iter())
            .filter_map(|chunk| chunk.as_bytes_opt::<T>())
            .collect();
        let bytes = (chunks.iter())
            .map(|chunk| {
                let offsets = chunk.value_offsets();
                offsets[chunk.len()].abs_diff(offsets[0]) as usize
            })
            .sum();
        if bytes <= most {
            return Ok(None);
        }
        let rows: usize = chunks.iter().map(|chunk| chunk.len()).sum();
        // The builder ends the process where there is no memory for its values and offsets, and
        // panics where there is none for its validity bits, which it takes at the first NULL. So
        // all of it is asked for first, and by one such copy at a time until the builder has it.
        // shortcut: whatever else asks can take that memory in between; upgrade once arrow-rs has
        // a builder that asks. Vectors filled here would cost another check of the whole text.
        static ASKING: Mutex<()> = Mutex::new(());
        let mut asking = Some(lock(&ASKING));
        let mut room = Vec::<u8>::new();
        (room.try_reserve_exact(bytes + 8 * (rows + 1) + rows.div_ceil(8)))
            .map_err(|_| execution_error("DUCKDB_ARROW_CAPTURE_COPY"))?;
        // Read here, or the compiler may leave it out.
        drop(std::hint::black_box(room));
        let mut copy = GenericByteBuilder::<L>::with_capacity(rows, bytes);
        if chunks.iter().all(|chunk| chunk.null_count() == 0) {
            drop(asking.take());
        }
        for value in chunks.iter().flat_map(|chunk| chunk.iter()) {
            copy.append_option(value);
            if value.is_none() {
                drop(asking.take());
            }
        }
        Ok(Some(Arc::new(copy.finish())))
    }
    match column.first().map(|chunk| chunk.data_type()) {
        Some(DataType::Utf8) => copy::<Utf8Type, LargeUtf8Type>(column, most),
        Some(DataType::Binary) => copy::<BinaryType, LargeBinaryType>(column, most),
        _ => Ok(None),
    }
}

/// py: `execution/_duckdb.py:214`: step 5 for one column: a new array of its referenced values
/// only, whose buffers are disjoint from the caller's (`DUCKDB_ARROW_CAPTURE_COPY`).
pub fn _copy(column: &[ArrayRef], data_type: &DataType) -> Result<ArrayRef, Box<Raised>> {
    let copy = if column.is_empty() {
        new_empty_array(data_type)
    } else if let Some(copy) = _long(column, i32::MAX as usize)? {
        copy
    } else {
        let chunks: Vec<ArrayData> = column.iter().map(|chunk| chunk.to_data()).collect();
        let rows = chunks.iter().map(ArrayData::len).sum();
        // No memory for the copy, or an offset overflow, which the byte limit keeps away.
        let failed = |_| Box::new(Raised::new(EXECUTION_ERROR, "DUCKDB_ARROW_CAPTURE_COPY"));
        let mut copy =
            duckdb_result::copy_of(chunks.iter().collect(), false, rows).map_err(failed)?;
        for (index, chunk) in chunks.iter().enumerate() {
            copy.try_extend(index, 0, chunk.len()).map_err(failed)?;
        }
        make_array(copy.freeze())
    };
    // Test seam (feature `forge-hooks`): `pa.concat_arrays` as a test replaces it.
    #[cfg(feature = "forge-hooks")]
    let copy = pietto_emit::_project::forge_hooks::hook::<fn(&[ArrayRef]) -> ArrayRef>(
        "_duckdb.pa.concat_arrays",
    )
    .map_or(copy, |concat| concat(column));
    let caller = _ranges(column);
    let overlaps = (_ranges(std::slice::from_ref(&copy)).iter())
        .any(|&(start, end)| caller.iter().any(|&(lo, hi)| lo < end && start < hi));
    if overlaps {
        return Err(Box::new(Raised::new(
            EXECUTION_ERROR,
            "DUCKDB_ARROW_CAPTURE_COPY",
        )));
    }
    Ok(copy)
}

/// The rows of a batch of a rule's statement as `check()` gives them. A date or a time stamp that
/// Python's calendar does not hold is its stored count of days or microseconds.
#[cfg(feature = "duckdb")]
fn sampled(batch: &RecordBatch, facts: &DuckDBExecutionFacts) -> Vec<Vec<pietto_drivers::Value>> {
    use pietto_drivers::Value as Sql;
    let stored = |column: &ArrayRef, row: usize| match column.data_type() {
        DataType::Date32 => i64::from(column.as_primitive::<Date32Type>().value(row)),
        _ => (column.as_primitive_opt::<TimestampMicrosecondType>())
            .map_or(0, |values| values.value(row)),
    };
    (0..batch.num_rows())
        .map(|row| {
            (batch.columns().iter().zip(&facts.result))
                .map(|(column, (_, tag, _, _))| {
                    pietto_drivers::duckdb::cell(column, row).map_or_else(
                        |_| Sql::Int(stored(column, row).into()),
                        |value| sample(tag, value),
                    )
                })
                .collect()
        })
        .collect()
}

/// How many statements check a key of a capture, so that what each one groups takes at most half
/// of `memory`: the threads of a statement do not share their tables at first.
#[cfg(feature = "duckdb")]
fn key_parts(table: &RecordBatch, key: &[i64], memory: i64) -> usize {
    let columns: Vec<_> = (key.iter())
        .filter_map(|number| table.column_by_name(&format!("c{number}")))
        .collect();
    let rows = (columns.iter())
        .map(|column| column.len() - column.null_count())
        .min()
        .unwrap_or_default();
    // Bools alone make few keys of any number of rows.
    let bools = (columns.iter()).all(|column| *column.data_type() == DataType::Boolean);
    let keys = match u32::try_from(columns.len()) {
        Ok(count) if bools => rows.min(1_usize.checked_shl(count).unwrap_or(rows)),
        _ => rows,
    };
    let texts: usize = (columns.iter())
        .map(|column| column.get_buffer_memory_size())
        .sum();
    let half = usize::try_from(memory / 2).unwrap_or(usize::MAX);
    let held = keys.saturating_mul(KEY_SLOT * (columns.len() + 2));
    held.saturating_add(texts).div_ceil(half).max(1)
}

/// The checks of one key of a captured relation in `parts` statements: each counts the values of
/// the key that more than one row holds. DuckDB groups by Pietto's `==`: a `Float` `-0.0` equals
/// `0.0` and `Text` compares by code point; a row with a NULL in the key is left out
/// (NULLS_DISTINCT). Each statement takes one part of the keys, and equal keys, which have one
/// hash, are in one part: the memory of a check does not grow with its rows.
#[cfg(feature = "duckdb")]
fn key_checks(relation: &str, key: &[i64], parts: usize) -> impl Iterator<Item = String> {
    let columns: Vec<String> = key.iter().map(|number| format!("\"c{number}\"")).collect();
    let present: Vec<String> = (columns.iter())
        .map(|column| format!("{column} IS NOT NULL"))
        .collect();
    let (columns, present) = (columns.join(", "), present.join(" AND "));
    let relation = relation.to_owned();
    (0..parts).map(move |part| {
        let part = if parts > 1 {
            format!(" AND hash({columns}) % {parts} = {part}")
        } else {
            String::new()
        };
        format!(
            "SELECT count(*) FROM (SELECT 1 FROM temp.main.\"{relation}\" WHERE {present}{part} \
             GROUP BY {columns} HAVING count(*) > 1) AS \"d\""
        )
    })
}

/// What of the relation `key` is at fault, and how many rows or key values break it.
fn broken(key: &str, subject: PremiseSubject, count: Option<i64>) -> FailedPremise {
    FailedPremise {
        count,
        ..FailedPremise::new("arrow", key, subject)
    }
}

/// Why the tables are refused: its detail and, where it is one relation's or column's, that.
type Refusal = (&'static str, Option<Arc<FailedPremise>>);

/// py: `execution/_duckdb.py:250`: check 13 (the spec's "Capture"): each source's owned copy of
/// the columns that its facts select, in FROM and JOIN order, each named by its field's number,
/// or its rows alone when they select none, or the refusal's detail and the declared fact that the
/// data broke. `tables` maps each input's
/// name to its table; sources that share a name share its input, whose columns are checked
/// against each and copied once. The columns may measure `input_bytes`.
pub fn capture(
    tables: &[(PyStr, Arc<dyn CallerTable>)],
    sources: &[Arc<DuckDBSource>],
    input_bytes: i64,
) -> Result<Result<Vec<RecordBatch>, Refusal>, Box<Raised>> {
    let found = capture_measured(tables, sources, false, input_bytes)?;
    Ok(found.map_err(|(refusal, _)| refusal))
}

/// [`capture`], or with `measured` the capture of `check()`, whose rules count the NULLs and the
/// values outside a domain: it refuses neither, and still refuses data that is not valid for its
/// Arrow type. A refusal names the place of the source at fault, where it is one's.
fn capture_measured(
    tables: &[(PyStr, Arc<dyn CallerTable>)],
    sources: &[Arc<DuckDBSource>],
    measured: bool,
    input_bytes: i64,
) -> Result<Result<Vec<RecordBatch>, (Refusal, Option<usize>)>, Box<Raised>> {
    let table = |key: &str| {
        (tables.iter())
            .find(|(name, _)| name.as_str() == Some(key))
            .map(|(_, table)| table.as_ref())
            .ok_or_else(|| Box::new(Raised::new(("builtins", "KeyError"), &format!("'{key}'"))))
    };
    // (source key, column) -> (its chunks and their bytes, its type), first seen first.
    type Selected<'t> = ((&'t str, &'t str), Option<(Vec<ArrayRef>, i64)>, DataType);
    let mut selected: Vec<Selected<'_>> = Vec::new();
    let mut layouts = Vec::with_capacity(sources.len());
    for (place, source) in sources.iter().enumerate() {
        let input = table(&source.key)?;
        let schema = input.fields();
        let mut slots = Vec::with_capacity(source.fields.len());
        for field in &source.fields {
            let found: Vec<usize> = (schema.iter().enumerate())
                .filter(|(_, (name, _))| name.as_deref() == Some(field.column.as_str()))
                .map(|(index, _)| index)
                .collect();
            let expected = arrow_type(&field.tag, field.decimal)?;
            let refused = |detail, types| {
                let subject = PremiseSubject::Field(field.column.clone());
                let mut premise = broken(&source.key, subject, None);
                premise.types = types;
                Ok(Err(((detail, Some(Arc::new(premise))), Some(place))))
            };
            let index = match found[..] {
                [index] => index,
                [] => return refused("DUCKDB_ARROW_COLUMN_MISSING", None),
                _ => return refused("DUCKDB_ARROW_SCHEMA", None),
            };
            if schema[index].1.as_ref() != Some(&expected) {
                let stated = duckdb_result::arrow_name(&expected);
                let types = (input.type_name(index), Some(stated));
                return refused("DUCKDB_ARROW_COLUMN_TYPE", Some(types));
            }
            let place = (source.key.as_str(), field.column.as_str());
            let slot = selected
                .iter()
                .position(|(seen, ..)| *seen == place)
                .unwrap_or_else(|| {
                    let slot = selected.len();
                    selected.push((place, input.column(index), expected));
                    slot
                });
            slots.push(slot);
        }
        layouts.push((source, slots, input.num_rows()));
    }
    let bytes: i128 = (selected.iter())
        .filter_map(|(_, column, _)| column.as_ref())
        .map(|(_, bytes)| i128::from(*bytes))
        .sum();
    if bytes > i128::from(input_bytes) {
        return Ok(Err((("DUCKDB_ARROW_CAPTURE_LIMIT", None), None)));
    }
    for (place, (source, slots, rows)) in layouts.iter().enumerate() {
        for (field, &slot) in source.fields.iter().zip(slots) {
            let refused = |detail, count| {
                let subject = PremiseSubject::Field(field.column.clone());
                let premise = broken(&source.key, subject, count);
                Ok(Err(((detail, Some(Arc::new(premise))), Some(place))))
            };
            let (_, Some((chunks, _)), expected) = &selected[slot] else {
                return refused("DUCKDB_ARROW_VALUES", None);
            };
            let nulls: usize = chunks.iter().map(|chunk| chunk.null_count()).sum();
            if !measured && !field.nullable && nulls > 0 {
                return refused("DUCKDB_ARROW_NULL", i64::try_from(nulls).ok());
            }
            // No statement counts a text that is no JSON.
            let admitted = if !measured || field.tag == "Json" {
                _admitted(field, chunks)?
            } else {
                _typed(expected, chunks)
            };
            if !admitted {
                return refused("DUCKDB_ARROW_VALUES", None);
            }
        }
        // A damaged stream can state -1 rows, which no column read above has.
        if *rows < 0 {
            let premise = broken(&source.key, PremiseSubject::Relation, None);
            let refused = ("DUCKDB_ARROW_VALUES", Some(Arc::new(premise)));
            return Ok(Err((refused, Some(place))));
        }
    }
    let copies = (selected.iter())
        .map(|(_, column, expected)| match column {
            Some((chunks, _)) => _copy(chunks, expected),
            // Refused above.
            None => Err(execution_error("DUCKDB_ARROW_CAPTURE_COPY")),
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut owned = Vec::with_capacity(layouts.len());
    for (source, slots, rows) in layouts {
        let value_error = |error: &dyn std::error::Error| {
            Raised::new(("builtins", "ValueError"), &error.to_string())
        };
        let rows = usize::try_from(rows).map_err(|e| Box::new(value_error(&e)))?;
        let (fields, columns): (Vec<Field>, Vec<ArrayRef>) = (source.fields.iter().zip(&slots))
            .map(|(field, &slot)| {
                let column = &copies[slot];
                let name = format!("c{}", field.number);
                (
                    Field::new(name, column.data_type().clone(), true),
                    column.clone(),
                )
            })
            .unzip();
        let options = RecordBatchOptions::new().with_row_count(Some(rows));
        let schema = Arc::new(Schema::new(fields));
        owned.push(
            RecordBatch::try_new_with_options(schema, columns, &options)
                .map_err(|e| Box::new(value_error(&e)))?,
        );
    }
    Ok(Ok(owned))
}

/// py: `execution/_duckdb.py:291`: checks 7 to 13, in order, after execute()'s shared checks 1 to
/// 6: an unopened attempt, or the first refusal's `Failure`. `inputs` are the one
/// `DuckDBArrowInput` or the tuple's.
pub fn prepare(
    template: &Template,
    inputs: &[Arc<DuckDBArrowInput>],
    limits: &ExecutionLimits,
    isolation: &Value,
    values: &Value,
    parameters: Option<&[(Value, Value)]>,
    resources: Option<&DuckDBArrowResources>,
    supported: &[CompiledValue],
) -> Result<DuckDBAttempt, Box<Failure>> {
    let refused = |error: &Raised| Box::new(request_failure(error, true));
    let refuse = |detail| refusal((detail, None));
    let Template::DuckDB(duckdb, ast) = template else {
        return Err(refused(&Raised::from(&PlanRaised::value_error(
            "BINDING_ARTIFACT",
        ))));
    };
    let facts = execution_facts(ast, duckdb).map_err(|e| refused(&Raised::from(&e)))?;
    let arguments = _bound(&facts, values, parameters).map_err(|e| refused(&e))?;
    if duckdb.compatibility != supported {
        return Err(refused(&Raised::new(
            BINDING_ERROR,
            "COMPILED_COMPATIBILITY",
        )));
    }
    let tables = _tables(inputs, &facts.sources).map_err(refusal)?;
    if isolation.text() != Some("stable") {
        return Err(refuse("EXECUTION_ISOLATION"));
    }
    let limits = limits.verified().map_err(|e| refused(&e))?;
    let resources =
        Resources::of(resources, facts.threads).ok_or_else(|| refuse("resources_out_of_range"))?;
    if let Some((code, detail)) = _pyarrow() {
        return Err(Box::new(failure(code, Some(detail), None, None, None)));
    }
    match capture(&tables, &facts.sources, resources.input_bytes).map_err(|e| refused(&e))? {
        Ok(owned) => Ok(DuckDBAttempt::new(
            facts, owned, arguments, limits, resources,
        )),
        Err(refused) => Err(refusal(refused)),
    }
}

/// The failure of refused tables.
fn refusal((detail, premise): Refusal) -> Box<Failure> {
    let mut failure = failure("PIE-R1002", Some(detail), None, None, None);
    failure.premise = premise;
    Box::new(failure)
}

/// A statement of a rule, and the places of its sources in the one capture of the attempt.
#[derive(Debug, Clone)]
pub(crate) struct CapturedStatement {
    pub facts: Arc<DuckDBExecutionFacts>,
    /// Whether it is a query, which relies on its sources' declarations.
    #[cfg_attr(not(feature = "duckdb"), allow(dead_code))]
    pub query: bool,
    pub places: std::ops::Range<usize>,
}

/// The rules of an attempt of `check()`.
pub(crate) type Rules = CheckRun<CapturedStatement, Failure>;

/// An unopened attempt of `check()` over one capture of the tables that its rules read, or the
/// first refusal's `Failure`, in [`prepare`]'s order.
pub(crate) fn prepare_checks(
    mut rules: Vec<CheckedRule<CapturedStatement>>,
    inputs: &[Arc<DuckDBArrowInput>],
    limits: &ExecutionLimits,
    samples: usize,
    resources: Option<&DuckDBArrowResources>,
) -> Result<DuckDBAttempt, Box<Failure>> {
    let refused = |error: &Raised| Box::new(request_failure(error, true));
    let mut sources = Vec::new();
    // The rule that reads each source.
    let mut readers = Vec::new();
    let mut threads = i64::MAX;
    for rule in &mut rules {
        let name = (rule.name.clone(), rule.kind.clone());
        let rows = (samples > 0).then_some(&mut rule.rows);
        for statement in [Some(&mut rule.count), rows].into_iter().flatten() {
            let first = sources.len();
            sources.extend(statement.facts.sources.iter().cloned());
            statement.places = first..sources.len();
            readers.resize(sources.len(), name.clone());
            threads = threads.min(statement.facts.threads);
        }
    }
    let tables = _tables(inputs, &sources).map_err(refusal)?;
    let limits = limits.verified().map_err(|e| refused(&e))?;
    let resources = Resources::of(resources, threads)
        .ok_or_else(|| refusal(("resources_out_of_range", None)))?;
    if let Some((code, detail)) = _pyarrow() {
        return Err(Box::new(failure(code, Some(detail), None, None, None)));
    }
    let captured = capture_measured(&tables, &sources, true, resources.input_bytes);
    let owned = captured
        .map_err(|e| refused(&e))?
        .map_err(|(refused, place)| {
            let mut failure = refusal(refused);
            failure.rule = place.and_then(|place| readers.get(place).cloned());
            failure
        })?;
    // An attempt of rules has no result of its own: its facts are of no statement.
    let facts = Arc::new(DuckDBExecutionFacts {
        sources: Vec::new(),
        sql: String::new(),
        result: Vec::new(),
        elements: Default::default(),
        list_sizes: Vec::new(),
        parameters: Vec::new(),
        placeholders: Vec::new(),
        counts: Vec::new(),
        threads: resources.threads,
    });
    let mut attempt = DuckDBAttempt::new(facts, owned, Vec::new(), limits, resources);
    attempt.checks = Some(Arc::new(CheckRun::new(rules, samples)));
    Ok(attempt)
}

/// The caller's tables by name: one input for each relation name that `sources` read, and no
/// other.
fn _tables(
    inputs: &[Arc<DuckDBArrowInput>],
    sources: &[Arc<DuckDBSource>],
) -> Result<Vec<(PyStr, Arc<dyn CallerTable>)>, Refusal> {
    let mut tables: Vec<(PyStr, Arc<dyn CallerTable>)> = Vec::new();
    for input in inputs {
        match (&input.name, &input.table) {
            (Value::Str(name), Value::Table(table)) if !name.is_empty() => {
                tables.push((name.clone(), table.0.clone()));
            }
            _ => return Err(("EXECUTION_ACCESS", None)),
        }
    }
    let named = |key: &str| tables.iter().any(|(name, _)| name.as_str() == Some(key));
    if let Some(source) = sources.iter().find(|source| !named(&source.key)) {
        let premise = broken(&source.key, PremiseSubject::Relation, None);
        return Err(("DUCKDB_ARROW_RELATION_MISSING", Some(Arc::new(premise))));
    }
    let other = tables.iter().enumerate().find(|(k, (name, _))| {
        tables[..*k].iter().any(|(earlier, _)| earlier == name)
            || !sources.iter().any(|s| name.as_str() == Some(&s.key))
    });
    if let Some((_, (name, _))) = other {
        let premise = name
            .as_str()
            .map(|name| broken(name, PremiseSubject::Relation, None));
        return Err(("DUCKDB_ARROW_SCHEMA", premise.map(Arc::new)));
    }
    Ok(tables)
}

/// The package's replacement-scan settings: off by construction, `_session` omits them (R-W9-32).
#[cfg(feature = "duckdb")]
const PACKAGE_SETTINGS: &[&str] = &["python_enable_replacements", "python_scan_all_frames"];

/// py: `execution/_duckdb.py:339`: step 1's driver check. The engine is the one this build
/// bundles (feature `duckdb`), whose identity `_session` checks against `ENGINE`, so no duckdb
/// distribution is checked, found or imported (ALPHA-COMPAT 5, lane l5depsdrop); a build without
/// the feature is Python without the duckdb package.
///
/// # Errors
/// `EXECUTION_DEPENDENCY_MISSING` without the feature.
pub fn _driver() -> Result<(), Box<Raised>> {
    if cfg!(feature = "duckdb") {
        Ok(())
    } else {
        Err(execution_error("EXECUTION_DEPENDENCY_MISSING"))
    }
}

/// An error as the duckdb package raises it: `_duckdb`'s classes, builtins for the rest.
#[cfg(feature = "duckdb")]
fn duck_raised(error: &pietto_drivers::duckdb::DuckError) -> Box<Raised> {
    let module = if matches!(error.class, "OSError" | "RuntimeError") {
        "builtins"
    } else {
        "_duckdb"
    };
    Box::new(Raised::new((module, error.class), &error.message))
}

/// The driver's batch with the buffers the package's reader gives (`duckdb_result::appended`):
/// arrow-rs's import of DuckDB's chunks dropped the bitmap of each column without NULL.
#[cfg(feature = "duckdb")]
fn appended(batch: &RecordBatch) -> Result<RecordBatch, Box<Raised>> {
    let os_error = |error: arrow_schema::ArrowError| {
        Box::new(Raised::new(("builtins", "OSError"), &error.to_string()))
    };
    let columns = (batch.columns().iter())
        .map(|column| duckdb_result::appended(&[&column.to_data()]).map(make_array))
        .collect::<Result<Vec<_>, _>>()
        .map_err(os_error)?;
    let options = RecordBatchOptions::new().with_row_count(Some(batch.num_rows()));
    RecordBatch::try_new_with_options(batch.schema(), columns, &options).map_err(os_error)
}

#[cfg(feature = "duckdb")]
/// `'NoneType' object has no attribute ...`: the connection or reader a concurrent `_finish` took.
fn finished(attribute: &str) -> Box<Raised> {
    Box::new(Raised::new(
        ("builtins", "AttributeError"),
        &format!("'NoneType' object has no attribute '{attribute}'"),
    ))
}

/// An argument as the package binds it (a `Decimal` is already its text; the verified values are
/// of the route's types: an int64 `int`, a finite `float`, a UTF-8 `str`, a civil `date`, a naive
/// `datetime` or a UUID).
#[cfg(feature = "duckdb")]
fn param(value: &PyValue) -> Result<pietto_drivers::duckdb::Param, Box<Raised>> {
    use pietto_drivers::duckdb::Param;
    // date(1970, 1, 1).toordinal() - 1
    const EPOCH: i64 = 719_162;
    let unbound = || {
        Box::new(Raised::new(
            ("builtins", "TypeError"),
            "not a duckdb_arrow argument",
        ))
    };
    Ok(match value {
        PyValue::None => Param::None,
        PyValue::Bool(flag) => Param::Bool(*flag),
        PyValue::Int(int) => Param::Int(int.decimal_unlimited().parse().map_err(|_| unbound())?),
        PyValue::Float(float) => Param::Float(*float),
        PyValue::Str(text) => Param::Text(text.as_str().ok_or_else(unbound)?.to_owned()),
        PyValue::Uuid(value) => Param::Uuid(value.to_be_bytes()),
        PyValue::Date(date) => {
            Param::Date(i32::try_from(date.ordinal() - EPOCH).map_err(|_| unbound())?)
        }
        PyValue::Datetime(stamp) if stamp.utcoffset.is_none() => Param::Timestamp(
            i64::try_from(stamp.naive_micros() - i128::from(EPOCH) * 86_400_000_000)
                .map_err(|_| unbound())?,
        ),
        _ => return Err(unbound()),
    })
}

/// The attempt's state: what Python keeps on the instance, read under `_gate` where it is.
pub struct DuckState {
    /// `self._connection.interrupt` while the connection is open.
    pub interrupt: Option<Arc<dyn Fn() + Send + Sync>>,
    /// `self._driver is not None` (its `InterruptException` is known).
    pub driver: bool,
    pub registered: usize,
    pub running: bool,
    /// `self._timer`: dropping it cancels the timer.
    pub timer: Option<std::sync::mpsc::Sender<()>>,
    /// Disconnects when the timer's thread ends; taken once by the shell, whose daemon Python
    /// thread holds the attempt until then, as the `threading.Timer` did.
    pub timer_end: Option<std::sync::mpsc::Receiver<()>>,
    /// `self._reader is not None`.
    pub reader: bool,
    pub started: Option<std::time::Instant>,
    pub closed: bool,
    pub finalizing: bool,
    pub source: &'static str,
    pub transaction: &'static str,
    pub delivery: &'static str,
    pub cleanup: &'static str,
    pub primary: Option<ExecutionFailure>,
    pub cleanup_errors: Vec<ExecutionFailure>,
    pub terminal: Option<&'static str>,
    pub deadline_expired: bool,
    pub cancel_requested: bool,
    pub cancel_sent: bool,
    pub cancel_observed: bool,
    pub session_id: Option<String>,
    /// The declared fact of the data that ended the attempt.
    pub failed_premise: Option<FailedPremise>,
}

type Shared = Arc<Mutex<DuckState>>;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// `cancel(deadline=...)` under the gate (the timer and `_checkpoint` call it too).
fn cancel_locked(s: &mut DuckState, state: &Shared, deadline: bool) -> CancelReply {
    if s.terminal.is_some() || s.closed || s.finalizing {
        return CancelReply {
            requested: false,
            sent: false,
            observed: false,
            late: true,
        };
    }
    s.terminal = Some(if deadline { "DEADLINE" } else { "CANCELLED" });
    s.deadline_expired = deadline;
    s.cancel_requested = true;
    if s.running
        && let Some(interrupt) = &s.interrupt
    {
        // Stops the running statement (InterruptException on 2.0.1).
        interrupt();
        s.cancel_sent = true;
        let state = Arc::clone(state);
        // shortcut: a resend thread that cannot start is dropped (Python's cancel() would raise
        // RuntimeError); the first interrupt was sent.
        let _ = std::thread::Builder::new().spawn(move || DuckDBAttempt::_resend(&state));
    }
    CancelReply {
        requested: true,
        sent: s.cancel_sent,
        observed: s.cancel_observed,
        late: false,
    }
}

/// `_checkpoint()` under the gate.
fn checkpoint_locked(s: &mut DuckState, state: &Shared, seconds: f64) -> Result<(), Box<Raised>> {
    if s.cancel_requested && !s.deadline_expired {
        return Err(execution_error("EXECUTION_CANCELED"));
    }
    let late = (s.started).is_some_and(|started| started.elapsed().as_secs_f64() >= seconds);
    if s.deadline_expired || late {
        cancel_locked(s, state, true);
        s.deadline_expired = true;
        return Err(Box::new(Raised::new(
            ("builtins", "TimeoutError"),
            "EXECUTION_DEADLINE",
        )));
    }
    Ok(())
}

/// Test seam (feature `forge-hooks`, L5 Q2 (b)): what Python's tests do to an attempt's driver
/// (`_recorded`: a connection that records its calls, and its hooks), reader and checkpoint.
/// Only dev-dependencies enable the feature.
#[cfg(feature = "forge-hooks")]
#[derive(Default)]
pub struct Forge {
    /// Each connection call as Python's `calls` holds it: `["connect", ":memory:"]`,
    /// `["register", name]`, `["interrupt"]`, `["unregister", name]`, `["close"]`.
    pub calls: Arc<Mutex<Vec<Vec<String>>>>,
    /// `hooks["register"]`: runs with the connection before each registration; `Err` fails it.
    #[cfg(feature = "duckdb")]
    pub register:
        Mutex<Option<Box<dyn FnMut(&pietto_drivers::duckdb::Connection) -> DuckResult + Send>>>,
    /// `hooks["statement"]`: runs before the statement, with the attempt's connection.
    #[cfg(feature = "duckdb")]
    pub statement:
        Mutex<Option<Box<dyn FnMut(&DuckDBAttempt, &pietto_drivers::duckdb::Connection) + Send>>>,
    /// `hooks["relation"]`'s reader: these batches come before the statement's own.
    pub extra: Mutex<std::collections::VecDeque<RecordBatch>>,
    /// A reader whose `read_next_batch` runs this first.
    pub read: Mutex<Option<Box<dyn FnMut(&DuckDBAttempt) + Send>>>,
    /// `owner._checkpoint` replaced by a function that runs this, then the checkpoint.
    pub checkpoint: Mutex<Option<Box<dyn FnMut(&DuckDBAttempt) + Send>>>,
    /// `_FailingClose` on the connection (`"close"`) or the reader (`"reader"`): it closes, then
    /// raises `RuntimeError("close failed")`.
    pub fail_close: Mutex<Option<&'static str>>,
}
#[cfg(all(feature = "forge-hooks", feature = "duckdb"))]
type DuckResult = Result<(), pietto_drivers::duckdb::DuckError>;
#[cfg(feature = "forge-hooks")]
impl Forge {
    #[cfg_attr(not(feature = "duckdb"), allow(dead_code))]
    fn call(&self, call: &[&str]) {
        lock(&self.calls).push(call.iter().map(|&part| part.to_owned()).collect());
    }
}

/// py: `execution/_duckdb.py:352`: one attempt: its own `:memory:` session, opened when the
/// handle is first entered, running the one compiled statement over the capture. Nothing is
/// pooled, cached or reused.
pub struct DuckDBAttempt {
    pub facts: Arc<DuckDBExecutionFacts>,
    /// The owned copies, one per source; `None` once finished.
    pub _capture: Mutex<Option<Vec<RecordBatch>>>,
    pub _arguments: Vec<PyValue>,
    pub limits: pietto_exec::_project::project_execution::ExecutionLimits,
    pub resources: Resources,
    /// The rules that an attempt of `check()` runs in place of its statement; `_capture` then has
    /// the sources of each rule's count, and of its rows where samples are asked.
    pub(crate) checks: Option<Arc<Rules>>,
    pub _sql: String,
    pub attempt: String,
    /// `_gate` and the instance state.
    pub state: Shared,
    /// The batches delivered so far, from `open`.
    pub _batches: Mutex<Option<DuckDBBatches>>,
    /// `self._connection`: `None` before the session and once finished.
    #[cfg(feature = "duckdb")]
    pub _connection: Mutex<Option<pietto_drivers::duckdb::Connection>>,
    #[cfg(feature = "forge-hooks")]
    pub forge: Forge,
}
impl std::fmt::Debug for DuckDBAttempt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DuckDBAttempt")
            .field("attempt", &self.attempt)
            .finish_non_exhaustive()
    }
}
pyvalue::identity_eq!(DuckDBAttempt);
impl DuckDBAttempt {
    /// py: line 358
    #[must_use]
    pub fn new(
        facts: Arc<DuckDBExecutionFacts>,
        capture: Vec<RecordBatch>,
        arguments: Vec<PyValue>,
        limits: pietto_exec::_project::project_execution::ExecutionLimits,
        resources: Resources,
    ) -> Self {
        Self {
            _sql: facts.sql.clone(),
            facts,
            _capture: Mutex::new(Some(capture)),
            _arguments: arguments,
            limits,
            resources,
            checks: None,
            attempt: pietto_jobs::_project::project_job_workspace::uuid4_hex(),
            state: Arc::new(Mutex::new(DuckState {
                interrupt: None,
                driver: false,
                registered: 0,
                running: false,
                timer: None,
                timer_end: None,
                reader: false,
                started: None,
                closed: false,
                finalizing: false,
                source: "NOT_STARTED",
                transaction: "NOT_STARTED",
                delivery: "NOT_STARTED",
                cleanup: "NOT_STARTED",
                primary: None,
                cleanup_errors: vec![],
                terminal: None,
                deadline_expired: false,
                cancel_requested: false,
                cancel_sent: false,
                cancel_observed: false,
                session_id: None,
                failed_premise: None,
            })),
            _batches: Mutex::new(None),
            #[cfg(feature = "duckdb")]
            _connection: Mutex::new(None),
            #[cfg(feature = "forge-hooks")]
            forge: Forge::default(),
        }
    }
    /// py: line 387: the schema of every batch, from the compiled result; no I/O.
    ///
    /// # Errors
    /// `project_duckdb_result.result_schema`'s.
    pub fn schema(&self) -> Result<SchemaRef, Box<Raised>> {
        pinned().map_err(|error| Box::new(Raised::from(&error)))?;
        duckdb_result::result_schema(&self.facts).map_err(|error| Box::new(Raised::from(&error)))
    }
    /// py: line 393
    pub fn _claim_terminal(&self, terminal: &'static str) -> bool {
        let mut s = lock(&self.state);
        if s.terminal.is_some() || s.closed || s.finalizing {
            return false;
        }
        s.terminal = Some(terminal);
        true
    }
    /// py: line 400
    ///
    /// # Errors
    /// `EXECUTION_CANCELED`, or `TimeoutError("EXECUTION_DEADLINE")`.
    pub fn _checkpoint(&self) -> Result<(), Box<Raised>> {
        #[cfg(feature = "forge-hooks")]
        if let Some(hook) = lock(&self.forge.checkpoint).as_mut() {
            hook(self);
        }
        checkpoint_locked(&mut lock(&self.state), &self.state, self.limits.seconds)
    }
    /// py: line 411: steps 1 (the engine's own profile) and 2, then the registration of each
    /// source's capture: any failure is `DUCKDB_DRIVER_PROFILE` or `DUCKDB_SESSION_CONTEXT`.
    #[cfg(feature = "duckdb")]
    fn _session(&self) -> Result<(), Box<Raised>> {
        use pietto_drivers::Value as Sql;
        use pietto_drivers::duckdb::Connection;
        let context = |_| execution_error("DUCKDB_SESSION_CONTEXT");
        let mut slot = lock(&self._connection);
        #[cfg(feature = "forge-hooks")]
        self.forge.call(&["connect", ":memory:"]);
        let connection = slot.insert(Connection::connect(":memory:").map_err(context)?);
        let interrupt = connection.interrupt_handle();
        #[cfg(feature = "forge-hooks")]
        let calls = Arc::clone(&self.forge.calls);
        lock(&self.state).interrupt = Some(Arc::new(move || {
            #[cfg(feature = "forge-hooks")]
            lock(&calls).push(vec!["interrupt".to_owned()]);
            interrupt.interrupt();
        }));
        let profile = (connection
            .fetchall("SELECT library_version, source_id FROM pragma_version()"))
        .map_err(context)?;
        let text = |value: &str| Sql::Str(PyStr::from(value));
        let engine: Vec<Vec<Sql>> = (patched("_duckdb.ENGINE", ENGINE).iter())
            .map(|row| row.iter().map(|value| text(value)).collect())
            .collect();
        if profile != engine {
            return Err(execution_error("DUCKDB_DRIVER_PROFILE"));
        }
        let sized = self.resources.settings();
        for ([name, _], value, _) in &sized {
            (connection.execute(&format!("SET {name} = {value}"))).map_err(context)?;
        }
        for setting in patched("_duckdb.SETTINGS", SETTINGS)
            .iter()
            .filter(|s| !PACKAGE_SETTINGS.contains(&s[0]))
        {
            let (name, value) = (setting[0], setting[1]);
            #[cfg(test)]
            if name == "enable_external_access" {
                tests::seam("prelock", connection);
            }
            (connection.execute(&format!("SET {name} = {value}"))).map_err(context)?;
        }
        let observed =
            (connection.fetchall("SELECT name, value FROM duckdb_settings()")).map_err(context)?;
        // dict(rows): the last row of a name wins.
        let found = |name: &str| observed.iter().rev().find(|row| row[0] == text(name));
        let differs = |(name, value): &(&str, Option<&str>)| {
            !PACKAGE_SETTINGS.contains(name)
                && found(name).is_none_or(|row| row[1] != value.map_or(Sql::None, text))
        };
        let read_back: &'static [(&str, Option<&str>)] = &READ_BACK;
        let resized = (sized.iter())
            .flat_map(|(names, _, value)| names.map(|name| (name, Some(value.as_str()))))
            .any(|setting| differs(&setting));
        if resized || patched("_duckdb.READ_BACK", read_back).iter().any(differs) {
            return Err(execution_error("DUCKDB_SESSION_CONTEXT"));
        }
        if self.checks.is_some() {
            return Ok(()); // each statement registers its own sources
        }
        let capture = lock(&self._capture).clone().unwrap_or_default();
        self._register(connection, &capture)
    }
    /// The captures of one statement as the relations that it reads.
    #[cfg(feature = "duckdb")]
    fn _register(
        &self,
        connection: &pietto_drivers::duckdb::Connection,
        capture: &[RecordBatch],
    ) -> Result<(), Box<Raised>> {
        let context = |_| execution_error("DUCKDB_SESSION_CONTEXT");
        for (position, table) in (0_i64..).zip(capture) {
            #[cfg(test)]
            tests::seam("register", connection);
            let name = pietto_emit::_project::project_duckdb_sql::relation(position);
            #[cfg(feature = "forge-hooks")]
            {
                self.forge.call(&["register", &name]);
                if let Some(hook) = lock(&self.forge.register).as_mut() {
                    hook(connection).map_err(context)?;
                }
            }
            (connection.register(&name, table.clone())).map_err(context)?;
            lock(&self.state).registered += 1;
        }
        Ok(())
    }
    /// The rules of `check()` in turn, each statement over its own part of the one capture.
    #[cfg(feature = "duckdb")]
    fn _checks(&self, run: &Rules) -> Result<(), Box<Raised>> {
        let capture = (lock(&self._capture).clone()).ok_or_else(|| finished("sql"))?;
        let slot = lock(&self._connection);
        let connection = slot.as_ref().ok_or_else(|| finished("sql"))?;
        let (mut known, mut bytes) = (Facts::new(), 0);
        run.run(
            &mut (),
            |(), _, statement, most| {
                self._checkpoint()?;
                let (facts, part) = (&*statement.facts, &capture[statement.places.clone()]);
                self._register(connection, part)?;
                if statement.query {
                    self._nulls(&facts.sources, part)?;
                    self._values(&facts.sources, part, &mut known)?;
                    self._keys(connection, &facts.sources, part, &mut known)?;
                }
                self._lists(connection, facts)?;
                let rows = self._sampled(connection, facts, most, &mut bytes)?;
                self._release(connection)?;
                Ok(rows)
            },
            || {
                Box::new(Raised::new(
                    crate::execution::_errors::RESULT_ERROR,
                    "DUCKDB_RESULT_CHECK",
                ))
            },
            |(), rule, _, error| {
                let failure = rule_failure(&error, false, rule);
                let resumed = self._release(connection).and_then(|()| self._checkpoint());
                match failure {
                    Some(mut failure) if resumed.is_ok() => {
                        failure.premise = lock(&self.state).failed_premise.take().map(Arc::new);
                        Ok(failure)
                    }
                    _ => Err(error),
                }
            },
        )
    }
    /// At most `most` rows of a rule's statement, whose sizes add up in `bytes`.
    #[cfg(feature = "duckdb")]
    fn _sampled(
        &self,
        connection: &pietto_drivers::duckdb::Connection,
        facts: &DuckDBExecutionFacts,
        most: usize,
        bytes: &mut i64,
    ) -> Result<Vec<Vec<pietto_drivers::Value>>, Box<Raised>> {
        let raised = |error| duck_raised(&error);
        let size = usize::try_from(self.limits.batch_rows).unwrap_or(most);
        (connection.open_reader(&facts.sql, &[], size.min(most))).map_err(raised)?;
        lock(&self.state).reader = true;
        let mut rows = Vec::new();
        while rows.len() < most
            && let Some(batch) = connection.read_next_batch().map_err(raised)?
        {
            self._checkpoint()?;
            *bytes += i64::try_from(duckdb_result::nbytes(&batch)).unwrap_or(i64::MAX);
            if *bytes > self.limits.max_bytes {
                return Err(execution_error("EXECUTION_RESOURCE_LIMIT"));
            }
            let batch = batch.slice(0, batch.num_rows().min(most - rows.len()));
            rows.extend(sampled(&batch, facts));
        }
        Ok(rows)
    }
    /// Closes the reader of a rule's statement and takes back the captures that it read.
    #[cfg(feature = "duckdb")]
    fn _release(&self, connection: &pietto_drivers::duckdb::Connection) -> Result<(), Box<Raised>> {
        let raised = |error| duck_raised(&error);
        connection.close_reader().map_err(raised)?;
        lock(&self.state).reader = false;
        let registered = lock(&self.state).registered;
        for position in (0_i64..).take(registered) {
            let name = pietto_emit::_project::project_duckdb_sql::relation(position);
            connection.unregister(&name).map_err(raised)?;
        }
        lock(&self.state).registered = 0;
        Ok(())
    }
    /// The fields without `None` on which a rule's statement relies: [`capture`] of `check()` lets
    /// their NULLs pass, for they are that rule's failure and no other's.
    #[cfg(feature = "duckdb")]
    fn _nulls(
        &self,
        sources: &[Arc<DuckDBSource>],
        capture: &[RecordBatch],
    ) -> Result<(), Box<Raised>> {
        for (source, table) in sources.iter().zip(capture) {
            for (field, column) in source.fields.iter().zip(table.columns()) {
                if field.nullable || column.null_count() == 0 {
                    continue;
                }
                let subject = PremiseSubject::Field(field.column.clone());
                let count = i64::try_from(column.null_count()).ok();
                lock(&self.state).failed_premise = Some(broken(&source.key, subject, count));
                return Err(execution_error("DUCKDB_SOURCE_NULL"));
            }
        }
        Ok(())
    }
    /// The domains of the columns that a rule's query reads: [`capture`] of `check()` lets each
    /// value pass, for the fixed statements count the values outside.
    #[cfg(feature = "duckdb")]
    fn _values(
        &self,
        sources: &[Arc<DuckDBSource>],
        capture: &[RecordBatch],
        known: &mut Facts<DuckDBSourceField>,
    ) -> Result<(), Box<Raised>> {
        let premise = |failed| std::mem::replace(&mut lock(&self.state).failed_premise, failed);
        for (source, table) in sources.iter().zip(capture) {
            for (field, column) in source.fields.iter().zip(table.columns()) {
                // Each source numbers the columns of its relation for itself.
                let asked = Asked::Values(DuckDBSourceField {
                    number: 0,
                    ..DuckDBSourceField::clone(field)
                });
                once(known, (source.key.clone(), asked), premise, || {
                    if _in_domain(field, std::slice::from_ref(column))? {
                        return Ok(());
                    }
                    let subject = PremiseSubject::Field(field.column.clone());
                    lock(&self.state).failed_premise = Some(broken(&source.key, subject, None));
                    Err(execution_error("DUCKDB_SOURCE_VALUES"))
                })?;
            }
        }
        Ok(())
    }
    /// Each key on which the statement relies, once for each input and its columns, before the
    /// statement reads the captures.
    #[cfg(feature = "duckdb")]
    fn _keys(
        &self,
        connection: &pietto_drivers::duckdb::Connection,
        sources: &[Arc<DuckDBSource>],
        capture: &[RecordBatch],
        known: &mut Facts<DuckDBSourceField>,
    ) -> Result<(), Box<Raised>> {
        use pietto_drivers::Value as Sql;
        let premise = |failed| std::mem::replace(&mut lock(&self.state).failed_premise, failed);
        for ((position, source), table) in (0_i64..).zip(sources).zip(capture) {
            for key in &source.unique {
                let fields: Vec<&DuckDBSourceField> = (key.iter())
                    .filter_map(|number| source.fields.iter().find(|f| f.number == *number))
                    .map(Arc::as_ref)
                    .collect();
                let columns: Vec<String> = fields.iter().map(|f| f.column.clone()).collect();
                let relation = pietto_emit::_project::project_duckdb_sql::relation(position);
                once(
                    known,
                    (source.key.clone(), Asked::Key(columns.clone())),
                    premise,
                    || {
                        let mut repeated = Some(0_i64);
                        let parts = key_parts(table, key, self.resources.memory_bytes);
                        for check in key_checks(&relation, key, parts) {
                            let found = connection.fetchall(&check).map_err(|e| duck_raised(&e))?;
                            let count = match found.first().and_then(|row| row.first()) {
                                Some(Sql::Int(count)) => {
                                    count.decimal_unlimited().parse::<i64>().ok()
                                }
                                _ => None,
                            };
                            repeated = (repeated.zip(count))
                                .and_then(|(sum, count)| sum.checked_add(count));
                        }
                        if repeated == Some(0) {
                            return Ok(());
                        }
                        let premise = broken(&source.key, PremiseSubject::Key(columns), repeated);
                        lock(&self.state).failed_premise = Some(premise);
                        Err(execution_error("DUCKDB_SOURCE_UNIQUE"))
                    },
                )?;
            }
        }
        Ok(())
    }
    /// Refuses a statement whose lists may take more memory than its `memory_bytes`, which do not
    /// count them: DuckDB copies the list of each row where it joins and returns the row, up to
    /// [`VECTOR_ROWS`] rows at a time on each thread, and Arrow copies them again.
    #[cfg(feature = "duckdb")]
    fn _lists(
        &self,
        connection: &pietto_drivers::duckdb::Connection,
        facts: &DuckDBExecutionFacts,
    ) -> Result<(), Box<Raised>> {
        let raised = |error| duck_raised(&error);
        let held = VECTOR_ROWS * self.resources.threads;
        let bound = self.resources.memory_bytes / LIST_COPIES;
        let mut most: i64 = 0;
        for (statement, parameters, carried) in &facts.list_sizes {
            // A stage that collects none mostly needs no statement: its lists are no larger than
            // the largest collected.
            if *carried > 0 && most.saturating_mul(held * carried) <= bound {
                continue;
            }
            self._checkpoint()?;
            let [sum, max] = ["sum", "max"].map(|total| {
                format!(
                    "CAST(least(coalesce({total}(\"n\"), 0), {}) AS BIGINT)",
                    i64::MAX
                )
            });
            // Without the OFFSET DuckDB drops the LIMIT over some JOINs (`NO_BOUND` in pietto-emit).
            let sql = format!("SELECT {sum}, {max} FROM ({statement} LIMIT {held} OFFSET 0)");
            let params = (parameters.iter())
                .map(|parameter| {
                    let place = facts.placeholders.iter().position(|p| p == parameter);
                    let value = place.and_then(|place| self._arguments.get(place));
                    param(value.ok_or_else(|| finished("sql"))?)
                })
                .collect::<Result<Vec<_>, _>>()?;
            connection.open_reader(&sql, &params, 1).map_err(raised)?;
            let batch = connection.read_next_batch().map_err(raised)?;
            connection.close_reader().map_err(raised)?;
            let read = |i: usize| {
                let sizes = batch.as_ref()?.column(i).as_primitive_opt::<Int64Type>()?;
                sizes.iter().next().flatten()
            };
            most = most.max(read(1).unwrap_or(i64::MAX));
            if read(0).is_none_or(|bytes| bytes > bound) {
                return Err(Box::new(Raised::new(
                    ("_duckdb", "OutOfMemoryException"),
                    "the lists of the rows held at one time",
                )));
            }
        }
        Ok(())
    }
    /// py: line 446: the session, the key checks, then the statement until its reader is ready.
    ///
    /// # Errors
    /// `EXECUTION_REUSE` (the attempt untouched), or what failed, after `_failed`.
    pub fn open(&self) -> Result<(), Box<Raised>> {
        let started = {
            let mut s = lock(&self.state);
            if s.started.is_some() || s.closed {
                return Err(execution_error("EXECUTION_REUSE"));
            }
            *s.started.insert(std::time::Instant::now())
        };
        let mut phase = "driver";
        let result = (|| -> Result<(), Box<Raised>> {
            self._checkpoint()?;
            _driver()?;
            lock(&self.state).driver = true;
            phase = "session";
            let remaining = (self.limits.seconds - started.elapsed().as_secs_f64()).max(0.0);
            let (timer, cancelled) = std::sync::mpsc::channel::<()>();
            let (end, ended) = std::sync::mpsc::channel::<()>();
            let state = Arc::clone(&self.state);
            std::thread::Builder::new()
                .spawn(move || {
                    let _end = end;
                    let wait = std::time::Duration::try_from_secs_f64(remaining);
                    let waited = cancelled.recv_timeout(wait.unwrap_or(std::time::Duration::MAX));
                    if waited == Err(std::sync::mpsc::RecvTimeoutError::Timeout) {
                        cancel_locked(&mut lock(&state), &state, true);
                    }
                })
                .map_err(|_| {
                    Box::new(Raised::new(
                        ("builtins", "RuntimeError"),
                        "can't start new thread",
                    ))
                })?;
            {
                let mut s = lock(&self.state);
                s.timer = Some(timer);
                s.timer_end = Some(ended);
            }
            #[cfg(feature = "duckdb")]
            {
                self._session()?;
                lock(&self.state).session_id = Some(self.attempt.clone());
                phase = "source";
                {
                    let mut s = lock(&self.state);
                    checkpoint_locked(&mut s, &self.state, self.limits.seconds)?;
                    s.running = true;
                }
                if let Some(run) = &self.checks {
                    phase = "query";
                    lock(&self.state).transaction = "UNKNOWN";
                    self._checks(run)?;
                    {
                        let mut s = lock(&self.state);
                        s.running = false;
                        s.transaction = "COMMIT_ACK";
                    }
                    return self._complete(&mut phase);
                }
                {
                    let capture = (lock(&self._capture).clone()).ok_or_else(|| finished("sql"))?;
                    let slot = lock(&self._connection);
                    let connection = slot.as_ref().ok_or_else(|| finished("sql"))?;
                    self._keys(connection, &self.facts.sources, &capture, &mut Facts::new())?;
                }
                phase = "query";
                self._checkpoint()?;
                lock(&self.state).transaction = "UNKNOWN";
                {
                    let slot = lock(&self._connection);
                    let connection = slot.as_ref().ok_or_else(|| finished("sql"))?;
                    self._lists(connection, &self.facts)?;
                }
                let params = (self._arguments.iter().map(param)).collect::<Result<Vec<_>, _>>()?;
                // The statement runs until its reader ends or is closed. A sort or a grouping
                // consumes its input here and a JOIN builds its hash table; the probe and the
                // projection run as batches are read.
                {
                    let slot = lock(&self._connection);
                    let connection = slot.as_ref().ok_or_else(|| finished("sql"))?;
                    let rows = usize::try_from(self.limits.batch_rows).unwrap_or(usize::MAX);
                    #[cfg(feature = "forge-hooks")]
                    if let Some(hook) = lock(&self.forge.statement).as_mut() {
                        hook(self, connection);
                    }
                    (connection.open_reader(&self._sql, &params, rows))
                        .map_err(|e| duck_raised(&e))?;
                }
                lock(&self.state).reader = true;
                self._checkpoint()?;
                *lock(&self._batches) = Some(DuckDBBatches::new(None, self.limits.clone()));
                lock(&self.state).delivery = "OPEN";
            }
            Ok(())
        })();
        result.inspect_err(|error| self._failed(error, phase))
    }
    /// py: line 490: the reader's next batch that has rows, or `None` at its end, when the
    /// statement's auto-commit transaction has ended.
    ///
    /// # Errors
    /// The reader's error.
    #[cfg(feature = "duckdb")]
    pub fn _read(&self) -> Result<Option<RecordBatch>, Box<Raised>> {
        loop {
            #[cfg(feature = "forge-hooks")]
            if let Some(hook) = lock(&self.forge.read).as_mut() {
                hook(self);
            }
            #[cfg(feature = "forge-hooks")]
            let extra = lock(&self.forge.extra).pop_front();
            #[cfg(not(feature = "forge-hooks"))]
            let extra = None;
            let batch = match extra {
                Some(batch) => Some(batch),
                None => {
                    let slot = lock(&self._connection);
                    let connection = slot.as_ref().ok_or_else(|| finished("read_next_batch"))?;
                    connection.read_next_batch().map_err(|e| duck_raised(&e))?
                }
            };
            match batch {
                None => {
                    let mut s = lock(&self.state);
                    s.running = false;
                    s.transaction = "COMMIT_ACK";
                    return Ok(None);
                }
                Some(batch) if batch.num_rows() > 0 => return appended(&batch).map(Some),
                Some(_) => {}
            }
        }
    }
    /// py: line 505
    ///
    /// # Errors
    /// As `open`.
    pub fn __enter__(&self) -> Result<&Self, Box<Raised>> {
        self.open().map(|()| self)
    }
    /// py: line 508
    #[must_use]
    pub fn __iter__(&self) -> &Self {
        self
    }
    /// py: line 511: the next delivered batch, or `None` where Python raises `StopIteration`.
    ///
    /// # Errors
    /// What failed, after `_failed`.
    pub fn __next__(&self) -> Result<Option<Arc<DuckDBBatch>>, Box<Raised>> {
        if lock(&self.state).closed {
            return Ok(None);
        }
        if lock(&self.state).started.is_none() {
            self.open()?;
        }
        let mut phase = "query";
        let result = (|| -> Result<_, Box<Raised>> {
            self._checkpoint()?;
            #[cfg(feature = "duckdb")]
            if let Some(batch) = self._read()? {
                phase = "result";
                if i64::try_from(batch.num_rows()).unwrap_or(i64::MAX) > self.limits.batch_rows {
                    return Err(Box::new(Raised::new(
                        crate::execution::_errors::RESULT_ERROR,
                        "DUCKDB_RESULT_CHECK",
                    )));
                }
                let bound = bind_duckdb_result(&batch, &self.facts)?;
                phase = "delivery";
                let mut batches = lock(&self._batches);
                let batches = batches.as_mut().ok_or_else(|| {
                    Box::new(Raised::new(
                        ("builtins", "AttributeError"),
                        "'NoneType' object has no attribute 'deliver'",
                    ))
                })?;
                return Ok(Some(Arc::new(batches.deliver(bound)?)));
            }
            self._complete(&mut phase)?;
            Ok(None)
        })();
        result.inspect_err(|error| self._failed(error, phase))
    }
    /// The end of an attempt whose statements were read to their end.
    fn _complete(&self, phase: &mut &'static str) -> Result<(), Box<Raised>> {
        self._checkpoint()?;
        if !self._claim_terminal("COMPLETE") {
            return Err(execution_error("EXECUTION_CANCELED"));
        }
        {
            let mut s = lock(&self.state);
            s.source = "EOF";
            s.delivery = "COMPLETE";
        }
        *phase = "finalization";
        self._finish();
        let s = lock(&self.state);
        if s.primary.is_some() || !s.cleanup_errors.is_empty() {
            return Err(execution_error("EXECUTION_FINALIZATION"));
        }
        Ok(())
    }
    /// py: line 544
    pub fn _failed(&self, error: &Raised, phase: &str) {
        self._claim_terminal("FAILED");
        {
            let mut s = lock(&self.state);
            if s.primary.is_none() {
                s.primary = Some(execution_failure(phase, &error.name));
            }
            let interrupted =
                s.driver && error.module == "_duckdb" && error.name == "InterruptException";
            if s.cancel_sent && interrupted {
                s.cancel_observed = true;
            }
            if s.source != "EOF" {
                s.source = "INCOMPLETE";
            }
            s.delivery = "FAILED";
        }
        self._finish();
    }
    /// py: line 560
    pub fn cancel(&self, deadline: bool) -> CancelReply {
        cancel_locked(&mut lock(&self.state), &self.state, deadline)
    }
    /// py: line 584: the sent interrupt again, every `RESEND_SECONDS` while the statement runs and
    /// the attempt is not finalizing, so one that reached the connection before the statement
    /// started is not lost; it stops when the statement ends (`running` falls with `_ended`).
    pub fn _resend(state: &Shared) {
        loop {
            std::thread::sleep(std::time::Duration::from_secs_f64(RESEND_SECONDS));
            let s = lock(state);
            if !s.running || s.finalizing || s.closed {
                return;
            }
            if let Some(interrupt) = &s.interrupt {
                interrupt();
            }
        }
    }
    /// py: line 595: step 5: close an open reader, unregister each registered capture, then
    /// close, whatever ended the attempt. shortcut: a close from another thread waits for the
    /// consumer's call on the connection (Python's runs beside it); upgrade with the handle's
    /// threads.
    pub fn _finish(&self) {
        let timer = {
            let mut s = lock(&self.state);
            if s.closed || s.finalizing {
                return;
            }
            s.finalizing = true;
            s.running = false;
            s.timer.take()
        };
        drop(timer);
        #[cfg(feature = "duckdb")]
        {
            let connection = lock(&self._connection).take();
            let (reader, registered) = {
                let s = lock(&self.state);
                (s.reader, s.registered)
            };
            let failed = |phase: &str, error: &pietto_drivers::duckdb::DuckError| {
                let failure = execution_failure(phase, &duck_raised(error).name);
                lock(&self.state).cleanup_errors.push(failure);
            };
            #[cfg(feature = "forge-hooks")]
            let failing = *lock(&self.forge.fail_close);
            #[cfg(not(feature = "forge-hooks"))]
            let failing: Option<&str> = None;
            let close_failed = || pietto_drivers::duckdb::DuckError {
                class: "RuntimeError",
                message: "close failed".to_owned(),
            };
            if let Some(mut connection) = connection {
                if reader {
                    if let Err(error) = connection.close_reader() {
                        failed("reader", &error);
                    } else if failing == Some("reader") {
                        failed("reader", &close_failed());
                    }
                }
                for position in (0_i64..).take(registered) {
                    #[cfg(test)]
                    tests::seam("unregister", &connection);
                    let name = pietto_emit::_project::project_duckdb_sql::relation(position);
                    #[cfg(feature = "forge-hooks")]
                    self.forge.call(&["unregister", &name]);
                    if let Err(error) = connection.unregister(&name) {
                        failed("unregister", &error);
                    }
                }
                #[cfg(feature = "forge-hooks")]
                self.forge.call(&["close"]);
                if let Err(error) = connection.close() {
                    failed("close", &error);
                } else if failing == Some("close") {
                    failed("close", &close_failed());
                }
            }
        }
        *lock(&self._capture) = None;
        let mut s = lock(&self.state);
        s.interrupt = None;
        s.reader = false;
        s.registered = 0;
        s.closed = true;
        s.finalizing = false;
        s.cleanup = if s.cleanup_errors.is_empty() {
            "LOCAL_CLOSED_REMOTE_UNOBSERVED"
        } else {
            "FAILED"
        };
    }
    /// py: line 638
    pub fn close(&self) {
        if lock(&self.state).closed {
            return;
        }
        let won = self._claim_terminal("STOPPED_EARLY");
        if !won && lock(&self.state).terminal != Some("STOPPED_EARLY") {
            self._finish();
            return;
        }
        {
            let mut s = lock(&self.state);
            if s.source != "EOF" {
                s.source = "EARLY_CLOSE";
            }
            if !matches!(s.delivery, "FAILED" | "COMPLETE") {
                s.delivery = "INCOMPLETE";
            }
        }
        self._finish();
    }
    /// py: line 650: `error` is the class name of the consumer's exception, if any.
    pub fn __exit__(&self, error: Option<&str>) -> bool {
        if let Some(kind) = error {
            let mut s = lock(&self.state);
            if s.primary.is_none() {
                s.primary = Some(execution_failure("consumer", kind));
                s.delivery = "FAILED";
            }
        }
        self.close();
        false
    }
    /// py: line 658
    pub fn outcome(&self) -> ExecutionOutcome {
        let s = lock(&self.state);
        let batches = lock(&self._batches);
        let counted = |count: fn(&DuckDBBatches) -> i64| batches.as_ref().map_or(0, count);
        ExecutionOutcome {
            attempt: self.attempt.clone(),
            source: s.source.to_owned(),
            transaction: s.transaction.to_owned(),
            delivery: s.delivery.to_owned(),
            cleanup: s.cleanup.to_owned(),
            rows: counted(|b| b.rows),
            batches: counted(|b| b.batches),
            bytes: counted(|b| b.bytes),
            primary: s.primary.clone(),
            cleanup_failures: s.cleanup_errors.clone(),
            cancel_requested: s.cancel_requested,
            cancel_sent: s.cancel_sent,
            cancel_observed: s.cancel_observed,
            notes: Vec::new(),
        }
    }
}

/// R-W9-59 (2): the 0.2.3 matrix's C10 i facts `E`, `settings` and `K` (preregistration v8,
/// `tests/_pietto_execution_duckdb_native_{cases,oracle,check}.py`), read on the route's own
/// connection at the probe's three points while an attempt runs to its end.
#[cfg(all(test, feature = "duckdb"))]
mod tests {
    use super::*;
    use arrow_array::{BooleanArray, Decimal128Array, Float64Array, Int64Array, StringArray};
    use pietto_drivers::Value as Sql;
    use pietto_drivers::duckdb::Connection;
    use std::cell::{Cell, RefCell};

    type Rows = Vec<Vec<Sql>>;

    thread_local! {
        /// Each point the attempt passed: (point, E or the settings, K).
        static SEEN: RefCell<Vec<(&'static str, Rows, Vec<Rows>)>> = const { RefCell::new(Vec::new()) };
        /// A statement that the next `prelock` runs in the session.
        static MEDDLED: Cell<Option<&'static str>> = const { Cell::new(None) };
    }

    #[test]
    fn a_decimal_value_outside_its_declared_bounds_is_not_admitted() {
        let admitted = |bounds, values: Vec<Option<i128>>| {
            let field = DuckDBSourceField {
                number: 0,
                column: "cost".to_owned(),
                tag: "Decimal".to_owned(),
                nullable: true,
                bounds: None,
                max_characters: None,
                decimal: Some((12, 2)),
                decimal_bounds: bounds,
            };
            let column = Decimal128Array::from(values)
                .with_precision_and_scale(12, 2)
                .unwrap();
            _admitted(&field, &[Arc::new(column)]).unwrap()
        };
        let all = vec![Some(-1), None, Some(0), Some(500)];
        assert!(admitted((None, None), all.clone()));
        assert!(admitted((Some(-1), Some(500)), all.clone()));
        assert!(!admitted((Some(0), None), all.clone()));
        assert!(!admitted((None, Some(499)), all));
        assert!(admitted((Some(0), Some(0)), vec![None, None]));
    }

    // `_pietto_execution_duckdb_native_cases.{E_SQL, SETTINGS_SQL, K_SQL}`.
    const E_SQL: &str = "SELECT extension_name FROM duckdb_extensions() WHERE loaded ORDER BY 1";
    const SETTINGS_SQL: &str = "SELECT name, value FROM duckdb_settings()";
    const K_SQL: [&str; 3] = [
        "SELECT database_name, schema_name, function_name, function_type, \
         CAST(parameter_types AS VARCHAR), return_type FROM duckdb_functions() ORDER BY ALL",
        "SELECT name FROM duckdb_settings() ORDER BY 1",
        "SELECT database_name, schema_name, type_name FROM duckdb_types() ORDER BY ALL",
    ];

    /// `_pietto_execution_duckdb_native_oracle.EXTENSIONS`.
    const EXTENSIONS: [&str; 4] = ["core_functions", "icu", "json", "parquet"];
    /// `pragma_collations()` has 144 rows in the duckdb 2.0.1 package (l3ddext's facts): the
    /// three core ones and icu's 141 locales.
    const COLLATIONS_SQL: &str = "SELECT CAST(count(*) AS VARCHAR) FROM pragma_collations()";
    const COLLATIONS: &str = "144";
    /// R-W9-32: settings the Python package registers; a Rust-owned engine has neither.
    const PACKAGE: [&str; 2] = ["python_enable_replacements", "python_scan_all_frames"];
    /// `_pietto_execution_duckdb_native_oracle.READ_BACK`: the 32 rows that every attempt reads
    /// back alike.
    const READ_BACK: [(&str, Option<&str>); 32] = [
        ("allow_community_extensions", Some("false")),
        ("allow_extension_repositories", Some("forbidden")),
        ("allow_persistent_secrets", Some("false")),
        ("allow_unsigned_extensions", Some("false")),
        ("arrow_large_buffer_size", Some("false")),
        ("arrow_lossless_conversion", Some("false")),
        ("arrow_output_list_view", Some("false")),
        ("arrow_output_version", Some("1.0")),
        ("autoinstall_known_extensions", Some("false")),
        ("autoload_known_extensions", Some("false")),
        ("enable_progress_bar", Some("false")),
        ("enable_progress_bar_print", Some("false")),
        ("max_temp_directory_size", Some("0 bytes")),
        ("python_enable_replacements", Some("false")),
        ("python_scan_all_frames", Some("false")),
        ("temp_directory", Some("")),
        ("enable_external_access", Some("false")),
        ("lock_configuration", Some("true")),
        ("allowed_configs", Some("[]")),
        ("allowed_directories", Some("[]")),
        ("allowed_paths", Some("[]")),
        ("extension_directories", Some("[]")),
        ("custom_extension_repository", Some("")),
        ("autoinstall_extension_repository", Some("")),
        ("log_query_path", Some("")),
        ("profiling_output", Some("")),
        ("disabled_filesystems", Some("")),
        ("enable_profiling", None),
        ("enable_logging", Some("0")),
        ("logging_sink", Some("memory")),
        ("access_mode", Some("automatic")),
        ("default_collation", Some("")),
    ];

    /// The probe's hooks: `prelock` (before `SET enable_external_access`) reads E and the
    /// collations, `register` (before each registration) the settings, and every point K.
    pub(super) fn seam(point: &'static str, connection: &Connection) {
        let read = |sql: &str| connection.fetchall(sql).expect(sql);
        let facts = match point {
            "prelock" => [read(E_SQL), read(COLLATIONS_SQL)].concat(),
            "register" => read(SETTINGS_SQL),
            _ => Vec::new(),
        };
        let k = K_SQL.iter().map(|sql| read(sql)).collect();
        SEEN.with(|seen| seen.borrow_mut().push((point, facts, k)));
        if let Some(sql) = MEDDLED.take() {
            connection.execute(sql).expect(sql);
        }
    }

    fn text(value: &str) -> Sql {
        Sql::Str(PyStr::from(value))
    }

    /// A capture of the columns of the declared key `"c5", "c7"`.
    fn keyed(rows: &[(Option<f64>, Option<&str>)]) -> RecordBatch {
        let first: Float64Array = rows.iter().map(|row| row.0).collect();
        let second: StringArray = rows.iter().map(|row| row.1).collect();
        RecordBatch::try_from_iter([
            ("c5", Arc::new(first) as ArrayRef),
            ("c7", Arc::new(second)),
        ])
        .expect("batch")
    }

    /// The key of `rows`, checked as if `count` of them had no NULL in it.
    fn repeats(rows: &[(Option<f64>, Option<&str>)], parts: usize) -> Vec<Vec<Vec<Sql>>> {
        let connection = Connection::connect(":memory:").expect("connect");
        (connection.register("pietto_arrow_1", keyed(rows))).expect("register");
        key_checks("pietto_arrow_1", &[5, 7], parts)
            .map(|check| connection.fetchall(&check).expect(&check))
            .collect()
    }

    #[test]
    fn a_key_check_counts_the_repeated_keys_of_the_rows_without_a_null() {
        let one: Vec<String> = key_checks("pietto_arrow_1", &[5, 7], 1).collect();
        assert_eq!(
            one,
            [
                "SELECT count(*) FROM (SELECT 1 FROM temp.main.\"pietto_arrow_1\" \
             WHERE \"c5\" IS NOT NULL AND \"c7\" IS NOT NULL GROUP BY \"c5\", \"c7\" \
             HAVING count(*) > 1) AS \"d\""
            ]
        );
    }

    /// 2 GiB of memory by default, of which each statement takes at most half.
    #[test]
    fn the_parts_of_a_key_follow_the_bytes_of_its_values() {
        const ROWS: usize = 8 * 1024 * 1024;
        let parts = |values: ArrayRef, columns: usize, memory: i64| {
            let names: Vec<String> = (0..columns).map(|n| format!("c{n}")).collect();
            let table = names.iter().map(|name| (name, Arc::clone(&values)));
            let table = RecordBatch::try_from_iter(table).expect("batch");
            let key: Vec<i64> = (0_i64..).take(columns).collect();
            key_parts(&table, &key, memory)
        };
        let ints = || Arc::new(Int64Array::from(vec![0; ROWS])) as ArrayRef;
        assert_eq!(parts(ints(), 1, 2 * GIB), 1);
        assert_eq!(parts(ints(), 5, 2 * GIB), 2);
        assert_eq!(parts(ints(), 5, GIB), 3);
        let nulls = arrow_array::new_null_array(&DataType::Int64, ROWS);
        assert_eq!(parts(nulls, 5, GIB), 1);
        // Two values of a Bool, whatever the rows; 2^24 of 24 of them.
        let bools = || Arc::new(BooleanArray::from(vec![true; ROWS])) as ArrayRef;
        assert_eq!(parts(bools(), 1, GIB), 1);
        assert_eq!(parts(bools(), 24, GIB), 7);
        assert_eq!(parts(ints().slice(0, 0), 1, GIB), 1);
    }

    #[test]
    fn a_key_of_more_rows_is_checked_in_parts_that_hold_every_row_of_a_key() {
        let texts: Vec<String> = (0..100).map(|i| format!("k{i}")).collect();
        let mut rows: Vec<_> = (texts.iter())
            .map(|text| (Some(0.0), Some(text.as_str())))
            .chain([(None, Some("k1")), (None, Some("k1")), (Some(1.0), None)])
            .collect();
        let zero = vec![vec![Sql::Int(0.into())]];
        assert_eq!(repeats(&rows, 5), vec![zero.clone(); 5]);
        // Whichever part a key is in, one part finds the key that repeats, `-0.0` as `0.0`.
        for text in &texts {
            rows.push((Some(-0.0), Some(text)));
            let found = repeats(&rows, 5);
            assert_eq!(
                found.iter().filter(|part| **part != zero).count(),
                1,
                "{text}"
            );
            rows.pop();
        }
        // The counts of the parts add up to the keys that repeat.
        rows.extend(texts.iter().map(|text| (Some(-0.0), Some(text.as_str()))));
        let counted = |part: &Vec<Vec<Sql>>| match &part[0][0] {
            Sql::Int(n) => n.decimal_unlimited().parse::<i64>().expect("a count"),
            other => panic!("{other:?}"),
        };
        assert_eq!(repeats(&rows, 5).iter().map(counted).sum::<i64>(), 100);
    }

    /// What the caller may ask for: the default of a statement's own thread count, and each
    /// value up to its ceiling, `memory_bytes` in whole GiB.
    #[test]
    fn resources_are_whole_numbers_up_to_the_ceilings() {
        let of = |input: Value, memory: Value, threads: Value| {
            let given = DuckDBArrowResources {
                input_bytes: input,
                memory_bytes: memory,
                threads,
            };
            Resources::of(Some(&given), 1).map(|r| (r.input_bytes, r.memory_bytes, r.threads))
        };
        let int = |n: i64| Value::Int(n.into());
        const NONE: Value = Value::None;
        let default = (GIB, 2 * GIB, 1);
        assert_eq!(of(NONE, NONE, NONE), Some(default));
        let absent = Resources::of(None, 4).unwrap();
        assert_eq!(
            (absent.input_bytes, absent.memory_bytes, absent.threads),
            (GIB, 2 * GIB, 4)
        );
        assert_eq!(
            of(
                int(INPUT_BYTES_CEILING),
                int(MEMORY_BYTES_CEILING),
                int(THREADS_CEILING)
            ),
            Some((INPUT_BYTES_CEILING, MEMORY_BYTES_CEILING, THREADS_CEILING))
        );
        assert_eq!(of(int(1), int(GIB), int(1)), Some((1, GIB, 1)));
        for bad in [int(0), int(-1), Value::Bool(true), Value::Float(4.0)] {
            assert_eq!(of(bad.clone(), NONE, NONE), None, "input_bytes {bad:?}");
            assert_eq!(of(NONE, bad.clone(), NONE), None, "memory_bytes {bad:?}");
            assert_eq!(of(NONE, NONE, bad.clone()), None, "threads {bad:?}");
        }
        assert_eq!(of(int(INPUT_BYTES_CEILING + 1), NONE, NONE), None);
        assert_eq!(of(NONE, int(MEMORY_BYTES_CEILING + GIB), NONE), None);
        assert_eq!(of(NONE, int(3 * GIB / 2), NONE), None);
        assert_eq!(of(NONE, NONE, int(THREADS_CEILING + 1)), None);
    }

    /// Columns that one 32-bit array cannot hold keep their values and NULLs in 64-bit offsets,
    /// and DuckDB reads them as the types it reads the short ones as.
    #[test]
    fn a_long_text_or_bytes_column_is_copied_with_64_bit_offsets() {
        use arrow_array::{BinaryArray, LargeBinaryArray, LargeStringArray, StringArray};
        let values = [Some("ab"), None, Some(""), Some("c\u{e9}")];
        let text_chunks: Vec<ArrayRef> = vec![
            Arc::new(StringArray::from(values.to_vec()).slice(1, 3)),
            Arc::new(StringArray::from(values.to_vec())),
        ];
        let bytes = values.map(|v| v.map(str::as_bytes));
        let byte_chunks: Vec<ArrayRef> = vec![Arc::new(BinaryArray::from(bytes.to_vec()))];
        let long = |column: &[ArrayRef], most| _long(column, most).expect("memory");
        assert!(long(&text_chunks, 8).is_none(), "8 bytes are not above 8");
        assert!(long(&byte_chunks, 5).is_none());
        let ints: Vec<ArrayRef> = vec![Arc::new(Int64Array::from(vec![1]))];
        assert!(long(&ints, 0).is_none(), "only variable-length columns");
        let long = [
            long(&text_chunks, 7).expect("long text"),
            long(&byte_chunks, 4).expect("long bytes"),
        ];
        let every: Vec<_> = values[1..].iter().chain(&values).copied().collect();
        assert_eq!(long[0].as_string::<i64>(), &LargeStringArray::from(every));
        assert_eq!(
            long[1].as_binary::<i64>(),
            &LargeBinaryArray::from(bytes.to_vec())
        );
        let connection = Connection::connect(":memory:").unwrap();
        for (k, column) in long.into_iter().enumerate() {
            let schema = Schema::new(vec![Field::new("c0", column.data_type().clone(), true)]);
            let batch = RecordBatch::try_new(Arc::new(schema), vec![column]).unwrap();
            connection.register(&format!("t{k}"), batch).unwrap();
        }
        assert_eq!(
            connection
                .fetchall(
                    "SELECT typeof(t0.c0), t0.c0 || '|' FROM t0 WHERE t0.c0 >= 'b' \
                     UNION ALL SELECT typeof(c0), CAST(octet_length(c0) AS VARCHAR) FROM t1 \
                     WHERE c0 = 'ab'::BLOB"
                )
                .unwrap(),
            [
                ["VARCHAR", "c\u{e9}|"],
                ["VARCHAR", "c\u{e9}|"],
                ["BLOB", "2"]
            ]
            .map(|row| row.map(text).to_vec())
        );
    }

    /// `check()` reads the values that a query relies on from its copies, also from a long one.
    #[test]
    fn a_long_copy_keeps_the_domain_of_its_field() {
        use arrow_array::BinaryArray;
        let attempt = three_rows(Resources::of(None, 1).unwrap());
        let holds = |tag: &str, column: ArrayRef| {
            let field = DuckDBSourceField {
                number: 0,
                column: "v".to_owned(),
                tag: tag.to_owned(),
                nullable: true,
                bounds: None,
                max_characters: (tag == "Text").then_some(2),
                decimal: None,
                decimal_bounds: (None, None),
            };
            let source = DuckDBSource {
                key: "t".to_owned(),
                fields: vec![Arc::new(field)],
                unique: Vec::new(),
            };
            let copy = _long(&[column], 0).expect("memory").expect("a long copy");
            let schema = Schema::new(vec![Field::new("c0", copy.data_type().clone(), true)]);
            let capture = [RecordBatch::try_new(Arc::new(schema), vec![copy]).unwrap()];
            let found = attempt._values(&[Arc::new(source)], &capture, &mut Facts::new());
            found.is_ok()
        };
        let texts = |last| Arc::new(StringArray::from(vec![Some("1"), None, last])) as ArrayRef;
        assert!(holds("Text", texts(Some("c\u{e9}"))));
        assert!(!holds("Text", texts(Some("abc"))), "past two characters");
        assert!(holds("Json", texts(Some("{\"a\": null}"))));
        assert!(!holds("Json", texts(Some("{"))));
        let bytes = BinaryArray::from(vec![Some(&b"\xff"[..]), None]);
        assert!(holds("Bytes", Arc::new(bytes)));
    }

    /// Every setting reads back at each value that `resources` may take, and the statement's own
    /// thread count is the default.
    #[test]
    fn the_session_reads_back_what_it_sets() {
        let whole = |gib: i64, threads: i64| DuckDBArrowResources {
            input_bytes: Value::None,
            memory_bytes: Value::Int((gib * GIB).into()),
            threads: Value::Int(threads.into()),
        };
        for (given, of_statement, memory, threads) in [
            (None, 1, "2.0 GiB", "1"),
            (None, 4, "2.0 GiB", "4"),
            (Some(whole(1, 4)), 1, "1.0 GiB", "4"),
            (Some(whole(3, 2)), 4, "3.0 GiB", "2"),
            (Some(whole(32, 16)), 4, "32.0 GiB", "16"),
        ] {
            let resources = Resources::of(given.as_ref(), of_statement).unwrap();
            read_back(resources, memory, threads);
        }
    }

    /// A limit that reads back as another than the attempt's own ends it before its statement.
    #[test]
    fn a_session_with_other_limits_is_refused() {
        for sql in [
            "SET memory_limit = '3GiB'",
            "SET max_memory = '1GiB'",
            "SET threads = 7",
            "SET worker_threads = 7",
        ] {
            MEDDLED.set(Some(sql));
            let attempt = three_rows(Resources::of(None, 4).unwrap());
            let raised = attempt.__next__().expect_err(sql);
            assert_eq!(raised.text, "DUCKDB_SESSION_CONTEXT", "{sql}");
            assert_eq!(attempt.outcome().transaction, "NOT_STARTED", "{sql}");
        }
    }

    /// An attempt over a source of three rows.
    fn three_rows(resources: Resources) -> DuckDBAttempt {
        let _ = pietto_exec::_project::project_execution::PIN_CHECK.set(|_, _, _| Ok(()));
        let facts = DuckDBExecutionFacts {
            sources: Vec::new(),
            sql: r#"SELECT "c0" AS "id" FROM temp.main."pietto_arrow_0""#.to_owned(),
            result: vec![("id".to_owned(), "Int".to_owned(), false, None)],
            elements: Default::default(),
            list_sizes: Vec::new(),
            parameters: Vec::new(),
            placeholders: Vec::new(),
            counts: Vec::new(),
            threads: 4,
        };
        let schema = Schema::new(vec![Field::new("c0", DataType::Int64, false)]);
        let table = Arc::new(Int64Array::from(vec![1, 2, 3])) as ArrayRef;
        let capture = vec![RecordBatch::try_new(Arc::new(schema), vec![table]).unwrap()];
        DuckDBAttempt::new(
            Arc::new(facts),
            capture,
            Vec::new(),
            Default::default(),
            resources,
        )
    }

    fn read_back(resources: Resources, memory: &str, threads: &str) {
        let attempt = three_rows(resources);
        while attempt.__next__().expect("the attempt delivers").is_some() {}
        let outcome = attempt.outcome();
        assert_eq!((outcome.rows, outcome.source.as_str()), (3, "EOF"));
        let seen = SEEN.with(RefCell::take);
        let points: Vec<_> = seen.iter().map(|(point, _, _)| *point).collect();
        assert_eq!(points, ["prelock", "register", "unregister"]);
        let loaded: Rows = (EXTENSIONS.iter().chain([&COLLATIONS]))
            .map(|name| vec![text(name)])
            .collect();
        assert_eq!(seen[0].1, loaded, "E and the collations");
        // `_settings`: dict(rows), then every row the session reads back.
        let settings = &seen[1].1;
        let found = |name: &str| {
            (settings.iter().rev())
                .find(|row| row[0] == text(name))
                .map(|row| row[1].clone())
        };
        let sized = [
            ("memory_limit", Some(memory)),
            ("max_memory", Some(memory)),
            ("threads", Some(threads)),
            ("worker_threads", Some(threads)),
        ];
        for (name, value) in READ_BACK.into_iter().chain(sized) {
            let want = (!PACKAGE.contains(&name)).then(|| value.map_or(Sql::None, text));
            assert_eq!(found(name), want, "setting {name}");
        }
        // `_same_k`: three non-empty catalogs, the same at every point.
        assert!(seen[0].2.iter().all(|rows| !rows.is_empty()), "K");
        assert!(seen.iter().all(|(_, _, k)| *k == seen[0].2), "K changed");
        // Matrix v9's native engine facts (l3ddext2): the package's 1,166 function names less its
        // three Python scans plus `pietto_capture`, and its 167 settings less its three.
        let mut names: Vec<&Sql> = Vec::new();
        for row in &seen[0].2[0] {
            if !names.contains(&&row[2]) {
                names.push(&row[2]);
            }
        }
        assert_eq!(names.len(), 1164, "duckdb_functions() names");
        assert!(names.contains(&&text("pietto_capture")), "pietto_capture");
        assert!(
            !names.contains(&&text("python_arrow_scan")),
            "python_arrow_scan"
        );
        assert_eq!(settings.len(), 164, "duckdb_settings() rows");
        assert_eq!(
            found("pandas_analyze_sample"),
            None,
            "pandas_analyze_sample"
        );
    }
}
