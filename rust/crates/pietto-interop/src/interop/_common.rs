//! Mirror of `pietto.interop._common` (311 lines; Pietto 191f0eed): the checks every adapter
//! runs, in their fixed order. First `TypeError` for a wrong argument type (`ax` only when
//! Matplotlib is installed); then the one read of the batch, which raises `HandleMisuse`
//! PIE-R4002 for a closed batch; then `ValueError` for ordinal, admission, shape, coordinate
//! and envelope failures, schema checks before value checks; then `ModuleNotFoundError` when
//! the target library is missing.

use std::collections::HashMap;

use pyvalue::{PyInt, PyStr, repr::repr_str};

use crate::interop::{_pandas, _polars};
use crate::pyarrow::{DataType, Field, Schema};

/// D67.10's per-batch row ceiling also bounds each dimension of a CSR shape, whose index
/// pointers grow with it.
pub const SHAPE_LIMIT: usize = 4096;
/// Each dimension of a COO shape, whose space follows the records: int32's largest value, so
/// int32 coordinates hold every coordinate (PL.161 (4); SciPy turns to int64 indices above it).
pub const COO_SHAPE_LIMIT: usize = 2_147_483_647;
/// Every integer of this magnitude or less is exact in float64.
pub const ENVELOPE: i64 = 1 << 53;
/// These two convert whole batches, so a fix for a refused field can name them.
pub const FRAMES: [&str; 2] = ["to_pandas", "to_polars"];
pub const EXTRAS: [(&str, &str); 5] = [
    ("pandas", "interop-pandas"),
    ("polars", "interop-polars"),
    ("numpy", "interop-numpy"),
    ("scipy", "interop-scipy"),
    ("matplotlib", "interop-matplotlib"),
];

/// What a `pietto.interop` function raises.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InteropError<E> {
    /// `TypeError(message)`.
    Type(String),
    /// `ValueError(message)`.
    Value(String),
    /// `ModuleNotFoundError(message, name=name)`: the target's extra is not installed.
    ModuleNotFound { message: String, name: String },
    /// An exception the host raised, passed through unwrapped: `HandleMisuse` from the read,
    /// a missing PyArrow, another import failure, the target library's own failures.
    Host(E),
}

/// The host's own exception, passed through unwrapped (`?` on a host call).
impl<E> From<E> for InteropError<E> {
    fn from(error: E) -> Self {
        Self::Host(error)
    }
}

/// A Python argument as these functions check it. The shell maps an object whose exact type
/// is `pietto.execution.ResultBatch`, `int` or `tuple` to that variant (a `bool` or a
/// subclass is [`Object::Other`]) and any other object to its `type(x).__name__`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Object {
    ResultBatch,
    Int(PyInt),
    Tuple(Vec<Object>),
    Other(String),
}

impl Object {
    /// `type(x).__name__`.
    #[must_use]
    pub fn type_name(&self) -> &str {
        match self {
            Self::ResultBatch => "ResultBatch",
            Self::Int(_) => "int",
            Self::Tuple(_) => "tuple",
            Self::Other(name) => name,
        }
    }
}

/// A failed `importlib.import_module`: `missing` is the `name` of a `ModuleNotFoundError`
/// (`None` for its absent name and for any other exception).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Import<E> {
    pub missing: Option<String>,
    pub error: E,
}

/// The conversion a function hands the shell once every check passed, with what the shell
/// needs beyond the batch; the shell then makes the library call and runs that target's
/// post-conversion checks (`_pandas`, `_polars`, `_numpy`, `_scipy`) in their order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Conversion {
    /// `data.cast(schema).to_pandas(types_mapper=pandas.ArrowDtype, ignore_metadata=True)`
    /// with this schema (`_pandas._mapped` of each field).
    Pandas { schema: Vec<Field> },
    /// `polars.from_arrow(data)`, each dtype compared with this mapping (`_polars._mapped`).
    Polars { mapped: Vec<_polars::PolarsType> },
    /// `numpy.array(column.to_numpy(zero_copy_only=False), copy=True)`, compared with
    /// `numpy.dtype(dtype)`.
    Numpy { column: usize, dtype: &'static str },
    /// `sparse.csr_array((values, (rows, columns)), shape=shape)`, int32 coordinates.
    ScipyCsr {
        row: usize,
        column: usize,
        value: usize,
        shape: (usize, usize),
    },
    /// `sparse.coo_array((values, (rows, columns)), shape=shape, copy=True)` of the records in
    /// `order` (row-major, [`super::_scipy::order`]), int32 coordinates; the shell checks the
    /// built order with [`super::_scipy::row_major`] before it sets `has_canonical_format`.
    ScipyCoo {
        row: usize,
        column: usize,
        value: usize,
        shape: (usize, usize),
        order: Vec<usize>,
    },
    /// `ax.plot` of the two fields as float64.
    Line { x: usize, y: usize },
    /// `ax.scatter` of the two fields as float64.
    Scatter { x: usize, y: usize },
}

/// What only the interpreter can do for these functions: the PyO3 shell implements it for
/// the call's `batch` (and `ax`).
pub trait Host {
    /// The one imported batch, `pyarrow.record_batch(batch)`.
    type Data;
    /// An imported target module.
    type Module;
    /// What a function returns.
    type Object;
    /// An exception raised by Python code, passed through unwrapped.
    type Error;

    /// `importlib.import_module("pyarrow")`, then `pa.record_batch(batch)` (a closed batch
    /// raises `HandleMisuse` PIE-R4002), and the schema the imported batch holds.
    fn read(&mut self) -> Result<(Self::Data, Schema), Self::Error>;
    /// `data.column(ordinal).to_pylist()` of an Int field.
    fn ints(&mut self, data: &Self::Data, ordinal: usize) -> Vec<Option<i64>>;
    /// `importlib.import_module(module)`.
    fn import(&mut self, module: &str) -> Result<Self::Module, Import<Self::Error>>;
    /// Whether `ax` is a `matplotlib.axes.Axes`: with `matplotlib.axes` in `sys.modules`,
    /// `isinstance(ax, Axes)`; else, when `importlib.util.find_spec("matplotlib")` finds
    /// Matplotlib, `Some(false)` (every Axes object has already imported `matplotlib.axes`);
    /// else `None`, no Axes exists.
    fn axes(&mut self) -> Result<Option<bool>, Self::Error>;
    /// The library call of one function, then its post-conversion checks. For every library but
    /// Polars it is an `ImportError` where the process imported PyArrow before NumPy was installed.
    fn convert(
        &mut self,
        name: &str,
        module: Self::Module,
        data: Self::Data,
        schema: &Schema,
        conversion: Conversion,
    ) -> Result<Self::Object, InteropError<Self::Error>>;
}

/// The kinds of `kind`: D80.03's flat rows, PL.47's UUID and decimal256, and one level of
/// nesting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    Int,
    Bool,
    Float,
    Text,
    Decimal,
    Decimal256,
    Date,
    Timestamp,
    Instant,
    Duration,
    UUID,
    Nested,
}

impl Kind {
    /// The Python string of the kind.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Int => "Int",
            Self::Bool => "Bool",
            Self::Float => "Float",
            Self::Text => "Text",
            Self::Decimal => "Decimal",
            Self::Decimal256 => "Decimal256",
            Self::Date => "Date",
            Self::Timestamp => "Timestamp",
            Self::Instant => "Instant",
            Self::Duration => "Duration",
            Self::UUID => "UUID",
            Self::Nested => "nested",
        }
    }
}

fn label(field: &Field) -> String {
    repr_str(&PyStr::from(field.name.as_str()))
}

/// `str(n)` of a Python int in a message (a `ValueError` past 4300 digits).
fn int_text<E>(value: &PyInt) -> Result<String, InteropError<E>> {
    value
        .repr()
        .map_err(|error| InteropError::Value(error.message))
}

/// The value of an int that fits a `usize` (a negative or a huge one does not).
fn small(value: &PyInt) -> Option<usize> {
    value.decimal_unlimited().parse().ok()
}

/// # Errors
/// `TypeError` unless the batch is a `pietto.execution.ResultBatch`.
pub fn check_batch<E>(name: &str, batch: &Object) -> Result<(), InteropError<E>> {
    if *batch != Object::ResultBatch {
        return Err(InteropError::Type(format!(
            "{name}: batch must be a pietto.execution.ResultBatch, not {}",
            batch.type_name()
        )));
    }
    Ok(())
}

/// # Errors
/// `TypeError` unless the value is an exact `int`.
pub fn check_ordinal<'a, E>(
    name: &str,
    parameter: &str,
    value: &'a Object,
) -> Result<&'a PyInt, InteropError<E>> {
    match value {
        Object::Int(ordinal) => Ok(ordinal),
        other => Err(InteropError::Type(format!(
            "{name}: {parameter} must be an int field ordinal, not {}",
            other.type_name()
        ))),
    }
}

/// # Errors
/// `TypeError` unless the shape is an exact tuple of two exact ints.
pub fn check_shape<'a, E>(
    name: &str,
    shape: &'a Object,
) -> Result<(&'a PyInt, &'a PyInt), InteropError<E>> {
    if let Object::Tuple(items) = shape
        && let [Object::Int(rows), Object::Int(columns)] = items.as_slice()
    {
        return Ok((rows, columns));
    }
    Err(InteropError::Type(format!(
        "{name}: shape must be a tuple of two ints"
    )))
}

/// # Errors
/// `TypeError` when an Axes class exists and `ax` is not one; the host's own failure.
pub fn check_axes<H: Host>(
    host: &mut H,
    name: &str,
    ax: &Object,
) -> Result<(), InteropError<H::Error>> {
    // Without Matplotlib no Axes exists: the target import reports the extra.
    if host.axes().map_err(InteropError::Host)? == Some(false) {
        return Err(InteropError::Type(format!(
            "{name}: ax must be a matplotlib.axes.Axes, not {}",
            ax.type_name()
        )));
    }
    Ok(())
}

/// PyArrow and the one imported batch; a closed batch raises PIE-R4002.
///
/// # Errors
/// The host's failure, unwrapped.
pub fn read<H: Host>(host: &mut H) -> Result<(H::Data, Schema), InteropError<H::Error>> {
    host.read().map_err(InteropError::Host)
}

/// The index of a field ordinal.
///
/// # Errors
/// `ValueError` for an ordinal outside the batch's fields.
pub fn field<E>(
    name: &str,
    schema: &Schema,
    parameter: &str,
    ordinal: &PyInt,
) -> Result<usize, InteropError<E>> {
    let count = schema.fields.len();
    match small(ordinal) {
        Some(index) if index < count => Ok(index),
        _ => Err(InteropError::Value(format!(
            "{name}: {parameter} {} is not a field ordinal of this batch (0 <= ordinal < {count})",
            int_text(ordinal)?
        ))),
    }
}

/// # Errors
/// `ValueError` when two ordinals name the same field.
pub fn distinct<E>(
    name: &str,
    ordinals: &[usize],
    parameters: &str,
) -> Result<(), InteropError<E>> {
    let mut seen = std::collections::HashSet::new();
    if ordinals.iter().all(|ordinal| seen.insert(ordinal)) {
        return Ok(());
    }
    let (last, rest) = ordinals.split_last().expect("ordinals");
    let given = rest
        .iter()
        .map(usize::to_string)
        .collect::<Vec<_>>()
        .join(", ");
    Err(InteropError::Value(format!(
        "{name}: {parameters} must name distinct fields, not fields {given} and {last}"
    )))
}

/// The admission row of an exact Arrow type: D80.03's flat rows, PL.47's UUID and
/// decimal256, and `Nested` for exactly one level of nesting, a list of non-null structs of
/// flat fields; `None` for any other type.
#[must_use]
pub fn kind(data_type: &DataType) -> Option<Kind> {
    match data_type {
        DataType::Int16 | DataType::Int32 | DataType::Int64 => Some(Kind::Int),
        DataType::Bool => Some(Kind::Bool),
        DataType::Float64 => Some(Kind::Float),
        DataType::Utf8 | DataType::LargeUtf8 => Some(Kind::Text),
        DataType::Decimal128(..) => Some(Kind::Decimal),
        DataType::Decimal256(..) => Some(Kind::Decimal256),
        DataType::Date32 => Some(Kind::Date),
        DataType::Timestamp(unit, None) if unit == "us" => Some(Kind::Timestamp),
        DataType::Timestamp(unit, Some(zone)) if unit == "us" && zone == "UTC" => {
            Some(Kind::Instant)
        }
        DataType::Duration(unit) if unit == "us" => Some(Kind::Duration),
        DataType::Uuid => Some(Kind::UUID),
        DataType::List(item)
            if item.name == "item"
                && !item.nullable
                && matches!(&item.data_type, DataType::Struct(fields)
                    if !fields.is_empty()
                        && fields
                            .iter()
                            .all(|child| !matches!(kind(&child.data_type), None | Some(Kind::Nested)))) =>
        {
            Some(Kind::Nested)
        }
        _ => None,
    }
}

/// Whether a function that admits these kinds admits the type; a nested field also needs
/// each of its fields' kinds.
#[must_use]
pub fn admits(data_type: &DataType, kinds: &[Kind]) -> bool {
    match kind(data_type) {
        Some(Kind::Nested) => {
            let DataType::List(item) = data_type else {
                unreachable!("nested is a list")
            };
            let DataType::Struct(fields) = &item.data_type else {
                unreachable!("of structs")
            };
            kinds.contains(&Kind::Nested)
                && fields
                    .iter()
                    .all(|child| kind(&child.data_type).is_some_and(|found| kinds.contains(&found)))
        }
        Some(found) => kinds.contains(&found),
        None => false,
    }
}

fn _listed(kinds: &[&str]) -> String {
    match kinds {
        [only] => (*only).to_owned(),
        [rest @ .., last] => format!("{} or {last}", rest.join(", ")),
        [] => unreachable!("a function admits a kind"),
    }
}

fn _rule(kinds: &[Kind]) -> String {
    let mut notes = Vec::new();
    if kinds.contains(&Kind::Decimal) && !kinds.contains(&Kind::Decimal256) {
        notes.push("Decimal up to precision 38");
    }
    if kinds.contains(&Kind::Nested) {
        notes.push("a nested field is a list of non-null structs of the other types");
    }
    let shown: Vec<&str> = kinds
        .iter()
        .filter(|k| **k != Kind::Decimal256)
        .map(|k| k.name())
        .collect();
    let mut rule = format!("{} fields", _listed(&shown));
    if !notes.is_empty() {
        rule.push_str(&format!(" ({})", notes.join("; ")));
    }
    rule
}

/// The fix that names the other functions admitting the type, if any.
fn _frames(data_type: &DataType, name: &str) -> Option<String> {
    let others: Vec<&str> = FRAMES
        .into_iter()
        .filter(|frame| {
            let kinds = if *frame == "to_pandas" {
                _pandas::ADMITS
            } else {
                _polars::ADMITS
            };
            *frame != name && admits(data_type, kinds)
        })
        .collect();
    if others.is_empty() {
        return None;
    }
    Some(format!(
        "{} admit{} it",
        others.join(" and "),
        if others.len() == 1 { "s" } else { "" }
    ))
}

fn extra(top: &str) -> &'static str {
    EXTRAS
        .iter()
        .find(|(module, _)| *module == top)
        .expect("a target of EXTRAS")
        .1
}

/// The fix for a target result of another type: the qualified pins.
#[must_use]
pub fn pinned(top: &str) -> String {
    format!(
        "install the versions that \"pietto[arrow,{}]\" pins",
        extra(top)
    )
}

/// # Errors
/// `ValueError` for the first field the function does not admit.
pub fn admit_frame<E>(name: &str, schema: &Schema, kinds: &[Kind]) -> Result<(), InteropError<E>> {
    for (ordinal, item) in schema.fields.iter().enumerate() {
        if !admits(&item.data_type, kinds) {
            let instead = _frames(&item.data_type, name)
                .unwrap_or_else(|| "leave it out of the query".to_owned());
            return Err(InteropError::Value(format!(
                "{name}: field {ordinal} ({}) has Arrow type {}; {name} admits only {}; {instead}",
                label(item),
                item.data_type,
                _rule(kinds)
            )));
        }
    }
    Ok(())
}

/// # Errors
/// `ValueError` for the first field that repeats an earlier label.
pub fn distinct_labels<E>(name: &str, schema: &Schema) -> Result<(), InteropError<E>> {
    // PyArrow gives repeated labels one pandas type, or fails casting them;
    // Polars refuses them without naming either field's ordinal or a fix.
    let mut first: HashMap<&str, usize> = HashMap::new();
    for (ordinal, item) in schema.fields.iter().enumerate() {
        let earlier = *first.entry(item.name.as_str()).or_insert(ordinal);
        if earlier != ordinal {
            return Err(InteropError::Value(format!(
                "{name}: field {ordinal} ({}) repeats the label of field {earlier}; {name} admits \
                 only distinct labels, so give each field its own label in the query",
                label(item)
            )));
        }
    }
    Ok(())
}

/// The kind of an admitted column.
///
/// # Errors
/// `ValueError` for a kind the function does not admit, or a nullable field it admits only
/// non-nullable.
pub fn admit_column<E>(
    name: &str,
    schema: &Schema,
    parameter: &str,
    ordinal: usize,
    kinds: &[Kind],
    nullable: &[Kind],
) -> Result<Kind, InteropError<E>> {
    let item = &schema.fields[ordinal];
    let Some(found) = kind(&item.data_type).filter(|found| kinds.contains(found)) else {
        let instead = if kind(&item.data_type) == Some(Kind::Bool) {
            "make it an Int in the query, for example 1 if flag else 0".to_owned()
        } else {
            _frames(&item.data_type, name).unwrap_or_else(|| {
                "no pietto.interop function admits it; leave it out of the query".to_owned()
            })
        };
        return Err(InteropError::Value(format!(
            "{name}: {parameter} field {ordinal} ({}) has Arrow type {}; {name} admits only {}; {instead}",
            label(item),
            item.data_type,
            _rule(kinds)
        )));
    };
    if item.nullable && !nullable.contains(&found) {
        return Err(InteropError::Value(format!(
            "{name}: {parameter} field {ordinal} ({}) is nullable in the schema; make it \
             non-nullable in Pietto first, for example with coalesce",
            label(item)
        )));
    }
    Ok(found)
}

/// The shape as two sizes.
///
/// # Errors
/// `ValueError` for a dimension outside 0..=limit.
pub fn check_shape_bounds<E>(
    name: &str,
    shape: (&PyInt, &PyInt),
    limit: usize,
) -> Result<(usize, usize), InteropError<E>> {
    let mut sizes = [0; 2];
    for (index, size) in [shape.0, shape.1].into_iter().enumerate() {
        match small(size) {
            Some(value) if value <= limit => sizes[index] = value,
            _ => {
                return Err(InteropError::Value(format!(
                    "{name}: shape[{index}] is {}; each dimension must lie between 0 and {limit}",
                    int_text(size)?
                )));
            }
        }
    }
    Ok((sizes[0], sizes[1]))
}

fn shown(value: Option<i64>) -> String {
    value.map_or_else(|| "None".to_owned(), |value| value.to_string())
}

/// `value < 0` of one coordinate from `to_pylist()`.
fn negative<E>(value: Option<i64>) -> Result<bool, InteropError<E>> {
    value.map(|value| value < 0).ok_or_else(|| {
        InteropError::Type("'<' not supported between instances of 'NoneType' and 'int'".to_owned())
    })
}

/// # Errors
/// `ValueError` for the first record with a negative, out-of-shape or repeated coordinate; the
/// out-of-shape fix names `limit`, the bound of each dimension.
#[allow(clippy::too_many_arguments)]
pub fn check_coordinates<E>(
    name: &str,
    schema: &Schema,
    row: usize,
    column: usize,
    shape: (usize, usize),
    rows: &[Option<i64>],
    columns: &[Option<i64>],
    limit: usize,
) -> Result<(), InteropError<E>> {
    let mut first: HashMap<(i64, i64), usize> = HashMap::new();
    let fields = format!(
        "row field {row} ({}) and column field {column} ({})",
        label(&schema.fields[row]),
        label(&schema.fields[column])
    );
    for (record, (&r, &c)) in rows.iter().zip(columns).enumerate() {
        let coordinate = format!("({}, {})", shown(r), shown(c));
        if negative(r)? || negative(c)? {
            return Err(InteropError::Value(format!(
                "{name}: record {record} has the negative coordinate {coordinate} in {fields}; \
                 coordinates start at 0, so filter such records out with a where in the query"
            )));
        }
        // Both were compared with 0 above, so both are ints.
        let (r, c) = (r.expect("int"), c.expect("int"));
        if r >= shape.0 as i64 || c >= shape.1 as i64 {
            return Err(InteropError::Value(format!(
                "{name}: record {record} has the coordinate {coordinate} in {fields}, outside the \
                 shape ({}, {}); pass a shape that holds it, at most {limit} in each \
                 dimension, or filter the record out with a where in the query",
                shape.0, shape.1
            )));
        }
        let earlier = *first.entry((r, c)).or_insert(record);
        if earlier != record {
            return Err(InteropError::Value(format!(
                "{name}: records {earlier} and {record} have the same coordinate {coordinate} in \
                 {fields}; {name} stores each coordinate once and never sums, so give each \
                 coordinate one record in the query, for example by grouping it by both fields"
            )));
        }
    }
    Ok(())
}

/// # Errors
/// `ValueError` for the first Int value outside ±2**53.
pub fn check_envelope<E>(
    name: &str,
    schema: &Schema,
    parameter: &str,
    ordinal: usize,
    values: &[Option<i64>],
) -> Result<(), InteropError<E>> {
    for (record, value) in values.iter().enumerate() {
        // A null is drawn as NaN, so only the values need the float64 range.
        if let Some(value) = value
            && !(-ENVELOPE..=ENVELOPE).contains(value)
        {
            return Err(InteropError::Value(format!(
                "{name}: {parameter} field {ordinal} ({}) has {value} in record {record}, outside \
                 the float64-exact range of ±2**53; convert the field with Float(...) in the query \
                 to accept its rounding, or filter the record out with a where",
                label(&schema.fields[ordinal])
            )));
        }
    }
    Ok(())
}

/// The target library; its absence names the extra that provides it.
///
/// # Errors
/// `ModuleNotFoundError` naming the extra when the target's top package is missing; any
/// other import failure, unwrapped.
pub fn target<H: Host>(
    host: &mut H,
    name: &str,
    module: &str,
) -> Result<H::Module, InteropError<H::Error>> {
    let top = module.split('.').next().unwrap_or(module);
    match host.import(module) {
        Ok(found) => Ok(found),
        Err(Import {
            missing: Some(missing),
            ..
        }) if missing == top => Err(InteropError::ModuleNotFound {
            message: format!(
                "{name} needs {top}: install \"pietto[arrow,{}]\"",
                extra(top)
            ),
            name: top.to_owned(),
        }),
        Err(Import { error, .. }) => Err(InteropError::Host(error)),
    }
}
