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

use arrow_array::cast::AsArray;
use arrow_array::types::{
    ArrowPrimitiveType, Date32Type, Decimal128Type, Float64Type, Int64Type,
    TimestampMicrosecondType,
};
use arrow_array::{Array, ArrayRef, RecordBatch, RecordBatchOptions, make_array, new_empty_array};
use arrow_data::ArrayData;
use arrow_data::transform::MutableArrayData;
use arrow_schema::{DataType, Field, Schema, SchemaRef};

use crate::execution::_access::{CallerTable, DuckDBArrowInput, ExecutionLimits};
use crate::execution::_errors::{Failure, Raised, failure, request_failure};
use crate::execution::_query::{Template, json};
use crate::execution::_sqlite::{CancelReply, execution_error, execution_failure, patched};
use crate::py::Value;
use pietto_emit::_project::project_duckdb_contract::FAMILY;
use pietto_emit::_project::project_duckdb_emission::{
    CountBounds, DuckDBExecutionFacts, DuckDBSource, DuckDBSourceField, execution_facts,
};
use pietto_exec::_project::project_duckdb_result::{
    self as duckdb_result, DuckDBBatch, DuckDBBatches,
};
use pietto_exec::_project::project_execution::{ExecutionFailure, ExecutionOutcome, pinned};
#[cfg(feature = "duckdb")]
use pietto_exec::_project::project_execution_reader::bind_duckdb_result;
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
pub const PYARROW: (&str, &str, Option<&str>) = ("pyarrow", "26.0.1", Some("pyarrow"));

/// py: `execution/_duckdb.py:44`
pub const ENGINE: &[&[&str]] = &[&["v2.0.1", "8d78114e90"]];

/// py: `execution/_duckdb.py:46`
pub const MAX_ROWS: i64 = 1048576;

/// py: `execution/_duckdb.py:49`
pub const CIVIL_DAYS: &[i64] = &[-354285, 2932896];

/// py: `execution/_duckdb.py:50`
pub const CIVIL_MICROSECONDS: &[i64] = &[-30610224000000000, 253402300799499999];

/// py: `execution/_duckdb.py:52`
pub const MAX_BYTES: i64 = 256 * 1024 * 1024;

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

/// py: `execution/_duckdb.py:69`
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
    &["memory_limit", "'1GiB'", "1.0 GiB"],
    &["python_enable_replacements", "false", "false"],
    &["python_scan_all_frames", "false", "false"],
    &["temp_directory", "''", ""],
    &["threads", "1", "1"],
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
    ("worker_threads", Some("1")),
    ("max_memory", Some("1.0 GiB")),
];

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

/// `array.validate(full=True)` of PyArrow for the route's types: a string's offsets are in bounds
/// and ascending and each valid value is UTF-8; a decimal's valid values fit its precision.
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

/// py: `execution/_duckdb.py:173`: step 4 of the capture over one selected column (its chunks):
/// whether each value lies in the field's domain; the caller counts the NULLs.
pub fn _admitted(field: &DuckDBSourceField, column: &[ArrayRef]) -> Result<bool, Box<Raised>> {
    // A chunk of another type than its field's is not valid data of that type.
    let expected = arrow_type(&field.tag, field.decimal)?;
    if !(column.iter()).all(|chunk| *chunk.data_type() == expected && _valid(chunk.as_ref())) {
        return Ok(false);
    }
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
        "Json" => column.iter().all(|chunk| {
            chunk
                .as_string::<i32>()
                .iter()
                .flatten()
                .all(pyvalue::json_read::is_json_text)
        }),
        "Text" => {
            let longest = (column.iter())
                .filter_map(|chunk| chunk.as_string_opt::<i32>())
                .flat_map(|chunk| chunk.iter().flatten())
                .map(|text| text.chars().count())
                .max();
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
        "Timestamp" => within(
            (CIVIL_MICROSECONDS[0], CIVIL_MICROSECONDS[1]),
            Box::new(_values::<TimestampMicrosecondType>(column)),
        ),
        // A Decimal's digits beyond its precision fail the full validation above.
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

/// py: `execution/_duckdb.py:214`: step 5 for one column: a new array of its referenced values
/// only, whose buffers are disjoint from the caller's (`DUCKDB_ARROW_CAPTURE_COPY`).
pub fn _copy(column: &[ArrayRef], data_type: &DataType) -> Result<ArrayRef, Box<Raised>> {
    let copy = if column.is_empty() {
        new_empty_array(data_type)
    } else {
        let chunks: Vec<ArrayData> = column.iter().map(|chunk| chunk.to_data()).collect();
        let rows = chunks.iter().map(ArrayData::len).sum();
        let mut copy = MutableArrayData::new(chunks.iter().collect(), false, rows);
        for (index, chunk) in chunks.iter().enumerate() {
            // An offset overflow is PyArrow's `ArrowInvalid` (the byte limit keeps it away).
            copy.try_extend(index, 0, chunk.len()).map_err(|error| {
                Box::new(Raised::new(
                    ("pyarrow.lib", "ArrowInvalid"),
                    &error.to_string(),
                ))
            })?;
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

/// py: `execution/_duckdb.py:227`: D79.24 over the owned copies of one declared key's columns:
/// no two rows are equal under Pietto's `==`, where a `Float` `-0.0` equals `0.0` and `Text`
/// compares by code point; a row with a NULL in the key is left out (NULLS_DISTINCT).
pub fn _unique(columns: &[&ArrayRef]) -> bool {
    let rows = columns.first().map_or(0, |column| column.len());
    let mut seen = std::collections::HashSet::new();
    for row in 0..rows {
        if columns.iter().any(|column| column.is_null(row)) {
            continue;
        }
        let mut key = Vec::new();
        for column in columns {
            let any = column.as_ref();
            match column.data_type() {
                DataType::Float64 => {
                    let v = any.as_primitive::<Float64Type>().value(row);
                    key.extend((if v == 0.0 { 0.0 } else { v }).to_bits().to_le_bytes());
                }
                DataType::Utf8 => {
                    let text = any.as_string::<i32>().value(row).as_bytes();
                    key.extend(text.len().to_le_bytes());
                    key.extend(text);
                }
                DataType::Binary => {
                    let bytes = any.as_binary::<i32>().value(row);
                    key.extend(bytes.len().to_le_bytes());
                    key.extend(bytes);
                }
                DataType::FixedSizeBinary(16) => key.extend(any.as_fixed_size_binary().value(row)),
                DataType::Boolean => key.push(u8::from(any.as_boolean().value(row))),
                DataType::Date32 => {
                    key.extend(any.as_primitive::<Date32Type>().value(row).to_le_bytes())
                }
                DataType::Decimal128(..) => {
                    key.extend(
                        any.as_primitive::<Decimal128Type>()
                            .value(row)
                            .to_le_bytes(),
                    );
                }
                DataType::Timestamp(..) => {
                    key.extend(
                        any.as_primitive::<TimestampMicrosecondType>()
                            .value(row)
                            .to_le_bytes(),
                    );
                }
                _ => key.extend(any.as_primitive::<Int64Type>().value(row).to_le_bytes()),
            }
        }
        if !seen.insert(key) {
            return false;
        }
    }
    true
}

/// `list[k]` of a position the verified facts hold.
fn _at<T>(items: &[T], k: i64) -> Result<&T, Box<Raised>> {
    usize::try_from(k)
        .ok()
        .and_then(|k| items.get(k))
        .ok_or_else(|| {
            Box::new(Raised::new(
                ("builtins", "IndexError"),
                "list index out of range",
            ))
        })
}

/// py: `execution/_duckdb.py:250`: check 13 (the spec's "Capture"): each source's owned copy of
/// its selected columns, in FROM and JOIN order, named on from c0 across the sources, or the
/// refusal's detail. `tables` maps each input's name to its table; sources that share a name
/// share its input, whose columns are checked against each and copied once.
pub fn capture(
    tables: &[(PyStr, Arc<dyn CallerTable>)],
    sources: &[Arc<DuckDBSource>],
) -> Result<Result<Vec<RecordBatch>, &'static str>, Box<Raised>> {
    const SCHEMA: &str = "DUCKDB_ARROW_SCHEMA";
    let max_rows = patched("_duckdb.MAX_ROWS", MAX_ROWS);
    if tables.iter().any(|(_, table)| table.num_rows() > max_rows) {
        return Ok(Err("DUCKDB_ARROW_CAPTURE_LIMIT"));
    }
    let table = |key: &str| {
        (tables.iter())
            .find(|(name, _)| name.as_str() == Some(key))
            .map(|(_, table)| table.as_ref())
            .ok_or_else(|| Box::new(Raised::new(("builtins", "KeyError"), &format!("'{key}'"))))
    };
    // (source key, column) -> (its table, its index there, its chunks, its type), first seen first.
    type Selected<'t> = (
        (&'t str, &'t str),
        &'t dyn CallerTable,
        usize,
        Vec<ArrayRef>,
        DataType,
    );
    let mut selected: Vec<Selected<'_>> = Vec::new();
    let mut layouts = Vec::with_capacity(sources.len());
    for source in sources {
        let input = table(&source.key)?;
        let schema = input.fields();
        let mut slots = Vec::with_capacity(source.fields.len());
        for field in &source.fields {
            let found: Vec<usize> = (schema.iter().enumerate())
                .filter(|(_, (name, _))| name.as_deref() == Some(field.column.as_str()))
                .map(|(index, _)| index)
                .collect();
            let expected = arrow_type(&field.tag, field.decimal)?;
            let [index] = found[..] else {
                return Ok(Err(SCHEMA));
            };
            if schema[index].1.as_ref() != Some(&expected) {
                return Ok(Err(SCHEMA));
            }
            let place = (source.key.as_str(), field.column.as_str());
            let slot = selected
                .iter()
                .position(|(seen, ..)| *seen == place)
                .unwrap_or_else(|| {
                    let slot = selected.len();
                    selected.push((place, input, index, input.chunks(index), expected));
                    slot
                });
            slots.push(slot);
        }
        layouts.push((source, slots));
    }
    let bytes: i128 = (selected.iter())
        .map(|(_, input, index, ..)| i128::from(input.nbytes(*index)))
        .sum();
    if bytes > i128::from(patched("_duckdb.MAX_BYTES", MAX_BYTES)) {
        return Ok(Err("DUCKDB_ARROW_CAPTURE_LIMIT"));
    }
    for (source, slots) in &layouts {
        for (field, &slot) in source.fields.iter().zip(slots) {
            let (_, _, _, chunks, _) = &selected[slot];
            if !field.nullable && chunks.iter().any(|chunk| chunk.null_count() > 0) {
                return Ok(Err("DUCKDB_ARROW_NULL"));
            }
            if !_admitted(field, chunks)? {
                return Ok(Err("DUCKDB_ARROW_VALUES"));
            }
        }
    }
    let copies = (selected.iter())
        .map(|(_, _, _, chunks, expected)| _copy(chunks, expected))
        .collect::<Result<Vec<_>, _>>()?;
    // A slot identifies one owned copy of (input key, physical column) in this capture.
    // Keep key order and repetitions. Each declaration still passed its own domain checks.
    let mut verified = std::collections::HashSet::new();
    let mut owned = Vec::new();
    for (source, slots) in layouts {
        for key in &source.unique {
            let physical = key
                .iter()
                .map(|&k| _at(&slots, k).copied())
                .collect::<Result<Vec<_>, _>>()?;
            if verified.contains(&physical) {
                continue;
            }
            let keyed: Vec<_> = physical.iter().map(|&i| &copies[i]).collect();
            if !_unique(&keyed) {
                return Ok(Err("DUCKDB_ARROW_UNIQUE"));
            }
            verified.insert(physical);
        }
        let columns: Vec<ArrayRef> = slots.into_iter().map(|i| copies[i].clone()).collect();
        let start: usize = sources[..owned.len()]
            .iter()
            .map(|item| item.fields.len())
            .sum();
        let schema = Schema::new(
            (columns.iter().enumerate())
                .map(|(k, column)| {
                    Field::new(format!("c{}", start + k), column.data_type().clone(), true)
                })
                .collect::<Vec<_>>(),
        );
        // A source of no column is PyArrow's table of no column: zero rows.
        let rows = columns.first().map_or(0, |column| column.len());
        let batch = RecordBatch::try_new_with_options(
            Arc::new(schema),
            columns,
            &RecordBatchOptions::new().with_row_count(Some(rows)),
        )
        .map_err(|error| Box::new(Raised::new(("builtins", "ValueError"), &error.to_string())))?;
        owned.push(batch);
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
    supported: &[CompiledValue],
) -> Result<DuckDBAttempt, Box<Failure>> {
    let refused = |error: &Raised| Box::new(request_failure(error, true));
    let refuse = |detail: &str| Box::new(failure("PIE-R1002", Some(detail), None, None, None));
    let Template::DuckDB(duckdb, ast) = template else {
        return Err(refused(&Raised::from(&PlanRaised::value_error(
            "BINDING_ARTIFACT",
        ))));
    };
    let facts = execution_facts(ast, duckdb).map_err(|e| refused(&Raised::from(&e)))?;
    let arguments = _bound(&facts, values, parameters).map_err(|e| refused(&e))?;
    if duckdb.compatibility != supported.iter().map(json).collect::<Vec<_>>() {
        return Err(refused(&Raised::new(
            BINDING_ERROR,
            "COMPILED_COMPATIBILITY",
        )));
    }
    let mut tables: Vec<(PyStr, Arc<dyn CallerTable>)> = Vec::new();
    for input in inputs {
        match (&input.name, &input.table) {
            (Value::Str(name), Value::Table(table)) if !name.is_empty() => {
                tables.push((name.clone(), table.0.clone()));
            }
            _ => return Err(refuse("EXECUTION_ACCESS")),
        }
    }
    // One input per relation name that the statement reads, matched by name.
    let repeated = (tables.iter().enumerate())
        .any(|(k, (name, _))| tables[..k].iter().any(|(other, _)| other == name));
    let named = |key: &str| tables.iter().any(|(name, _)| name.as_str() == Some(key));
    let keys = |name: &PyStr| facts.sources.iter().any(|s| name.as_str() == Some(&s.key));
    if repeated
        || !tables.iter().all(|(name, _)| keys(name))
        || !facts.sources.iter().all(|source| named(&source.key))
    {
        return Err(refuse("DUCKDB_ARROW_SCHEMA"));
    }
    if isolation.text() != Some("stable") {
        return Err(refuse("EXECUTION_ISOLATION"));
    }
    let limits = limits.verified().map_err(|e| refused(&e))?;
    if let Some((code, detail)) = _pyarrow() {
        return Err(Box::new(failure(code, Some(detail), None, None, None)));
    }
    match capture(&tables, &facts.sources).map_err(|e| refused(&e))? {
        Ok(owned) => Ok(DuckDBAttempt::new(facts, owned, arguments, limits)),
        Err(detail) => Err(refuse(detail)),
    }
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
impl PartialEq for DuckDBAttempt {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for DuckDBAttempt {}
impl std::hash::Hash for DuckDBAttempt {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl DuckDBAttempt {
    /// py: line 358
    #[must_use]
    pub fn new(
        facts: Arc<DuckDBExecutionFacts>,
        capture: Vec<RecordBatch>,
        arguments: Vec<PyValue>,
        limits: pietto_exec::_project::project_execution::ExecutionLimits,
    ) -> Self {
        Self {
            _sql: facts.sql.clone(),
            facts,
            _capture: Mutex::new(Some(capture)),
            _arguments: arguments,
            limits,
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
        if patched("_duckdb.READ_BACK", read_back).iter().any(differs) {
            return Err(execution_error("DUCKDB_SESSION_CONTEXT"));
        }
        let capture = lock(&self._capture).clone().unwrap_or_default();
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
            (connection.register(&name, table)).map_err(context)?;
            lock(&self.state).registered += 1;
        }
        Ok(())
    }
    /// py: line 446: the session, then the statement until its reader is ready.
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
                phase = "query";
                {
                    let mut s = lock(&self.state);
                    checkpoint_locked(&mut s, &self.state, self.limits.seconds)?;
                    s.running = true;
                    s.transaction = "UNKNOWN";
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
    /// The reader's error (`OSError`).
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
        let result = (|| {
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
            self._checkpoint()?;
            if !self._claim_terminal("COMPLETE") {
                return Err(execution_error("EXECUTION_CANCELED"));
            }
            {
                let mut s = lock(&self.state);
                s.source = "EOF";
                s.delivery = "COMPLETE";
            }
            phase = "finalization";
            self._finish();
            let s = lock(&self.state);
            if s.primary.is_some() || !s.cleanup_errors.is_empty() {
                return Err(execution_error("EXECUTION_FINALIZATION"));
            }
            Ok(None)
        })();
        result.inspect_err(|error| self._failed(error, phase))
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
            // A batch read raises every DuckDB error as OSError, an interrupt too.
            let read = error.module == "builtins" && error.name == "OSError" && phase == "query";
            if s.cancel_sent && (interrupted || read) {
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
        }
    }
}

/// R-W9-59 (2): the 0.2.3 matrix's C10 i facts `E`, `settings` and `K` (preregistration v8,
/// `tests/_pietto_execution_duckdb_native_{cases,oracle,check}.py`), read on the route's own
/// connection at the probe's three points while an attempt runs to its end.
#[cfg(all(test, feature = "duckdb"))]
mod tests {
    use super::*;
    use arrow_array::Int64Array;
    use pietto_drivers::Value as Sql;
    use pietto_drivers::duckdb::Connection;
    use std::cell::RefCell;

    type Rows = Vec<Vec<Sql>>;

    thread_local! {
        /// Each point the attempt passed: (point, E or the settings, K).
        static SEEN: RefCell<Vec<(&'static str, Rows, Vec<Rows>)>> = const { RefCell::new(Vec::new()) };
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
    /// `_pietto_execution_duckdb_native_oracle.READ_BACK`: the 36 rows 0.2.3 reads back.
    const READ_BACK: [(&str, Option<&str>); 36] = [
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
        ("memory_limit", Some("1.0 GiB")),
        ("python_enable_replacements", Some("false")),
        ("python_scan_all_frames", Some("false")),
        ("temp_directory", Some("")),
        ("threads", Some("1")),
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
        ("worker_threads", Some("1")),
        ("max_memory", Some("1.0 GiB")),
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
    }

    fn text(value: &str) -> Sql {
        Sql::Str(PyStr::from(value))
    }

    #[test]
    fn the_session_reads_back_what_0_2_3_sets() {
        let _ = pietto_exec::_project::project_execution::PIN_CHECK.set(|_, _, _| Ok(()));
        let facts = DuckDBExecutionFacts {
            sources: Vec::new(),
            sql: r#"SELECT "c0" AS "id" FROM temp.main."pietto_arrow_0""#.to_owned(),
            result: vec![("id".to_owned(), "Int".to_owned(), false, None)],
            parameters: Vec::new(),
            placeholders: Vec::new(),
            counts: Vec::new(),
        };
        let schema = Schema::new(vec![Field::new("c0", DataType::Int64, false)]);
        let table = Arc::new(Int64Array::from(vec![1, 2, 3])) as ArrayRef;
        let capture = vec![RecordBatch::try_new(Arc::new(schema), vec![table]).unwrap()];
        let attempt = DuckDBAttempt::new(Arc::new(facts), capture, Vec::new(), Default::default());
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
        // `_settings`: dict(rows), then every row 0.2.3 reads back.
        let settings = &seen[1].1;
        let found = |name: &str| {
            (settings.iter().rev())
                .find(|row| row[0] == text(name))
                .map(|row| row[1].clone())
        };
        for (name, value) in READ_BACK {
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
