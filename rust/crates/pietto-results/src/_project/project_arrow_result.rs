//! Mirror of `pietto._project.project_arrow_result` (`src/pietto/_project/project_arrow_result.py`, 969 lines; Pietto 191f0eed).
//!
//! Arrow is arrow-rs 60.2.0 (lead ruling R-W9-27). A pyarrow type maps to an arrow-rs
//! `DataType`, and `pa.uuid()` to `FixedSizeBinary(16)` carrying the canonical extension as its
//! field's metadata, so field and schema equality also compare the extension class
//! (`_child_classes` and the uuid class checks fold into it). `_arrow` (the lazy pyarrow import,
//! `ARROW_DEPENDENCY_MISSING`) has no counterpart: arrow-rs is linked. `pinned` (the pyarrow
//! version pin of a public boundary) belongs to the PyO3 glue that hands batches to pyarrow.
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

use std::collections::HashMap;
use std::sync::Arc;

use arrow_array::builder::{
    Decimal128Builder, Decimal256Builder, FixedSizeBinaryBuilder, GenericStringBuilder,
    PrimitiveBuilder,
};
use arrow_array::cast::AsArray;
use arrow_array::types::{
    ArrowPrimitiveType, Date32Type, Decimal128Type, Decimal256Type, DurationMicrosecondType,
    Float64Type, Int8Type, Int16Type, Int32Type, Int64Type, TimestampMicrosecondType,
};
use arrow_array::{
    Array, ArrayRef, BinaryArray, BooleanArray, Date32Array, Float64Array, ListArray,
    OffsetSizeTrait, RecordBatch, StructArray, make_array, new_empty_array,
};
use arrow_buffer::{Buffer, NullBuffer, OffsetBuffer, ScalarBuffer, i256};
use arrow_data::ArrayData;
use arrow_data::transform::{Capacities, MutableArrayData};
use arrow_schema::{DataType, Field, FieldRef, Fields, Schema, SchemaRef, TimeUnit};
use pietto_emit::_project::project_scalar_meaning::{
    MAX_TIMESTAMP_TICKS, MIN_TIMESTAMP_TICKS, TIMESTAMP_LOWER, TIMESTAMP_UPPER, civil_ticks,
};
use pietto_emit::_project::project_sql_emission_rows::INT_WIDTHS;
use pietto_plan::_project::project_sql_emission_parameters::{Date, Datetime, DecimalValue};
use pietto_plan::_project::project_sql_plan::Raised;
use pietto_project_base::_project::project_verification_scope::Proven;
use pietto_semantic::semantic::times::MAX_DURATION;
use pyvalue::decimal::PyDecimal;
use pyvalue::{PyInt, PyStr};

use crate::_project::project_result_binding::{
    Bound, CHILD_KINDS, DecimalObservation, Leaf, MAX_CHILD_ROWS, ProducerFieldBinding,
    ProducerResultBinding, scalar_name, verify_producer_binding,
};
use crate::_project::project_result_contract::{Raise, ResultError, ResultField, Shape, fail};

/// py: `_project/project_arrow_result.py:40` (the pinned Arrow package of every public
/// Arrow-producing flow)
pub const PYARROW: (&str, &str, Option<&str>) = ("pyarrow", "27.0.0", Some("pyarrow"));

/// py: `_project/project_arrow_result.py:41`
pub const DATE_LOWER: Date = Date {
    year: 1000,
    month: 1,
    day: 1,
};

/// py: `_project/project_arrow_result.py:42`
pub const DATE_UPPER: Date = Date {
    year: 9999,
    month: 12,
    day: 31,
};

/// py: `_project/project_arrow_result.py:46`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BatchLimits {
    pub fields: i64,
    pub rows: i64,
    pub bytes: i64,
}
impl Default for BatchLimits {
    fn default() -> Self {
        Self {
            fields: 64,
            rows: 4096,
            bytes: 8 * 1024 * 1024,
        }
    }
}

/// py: `_project/project_arrow_result.py:53`
#[derive(Debug)]
pub struct IntegerWidthRequest {
    pub field: Arc<ResultField>,
    pub bits: i64,
}

/// py: `_project/project_arrow_result.py:59`
#[derive(Debug)]
pub struct TextOffsetWidthRequest {
    pub field: Arc<ResultField>,
    pub bits: i64,
}

/// py: `_project/project_arrow_result.py:65`
#[derive(Debug)]
pub struct DecimalWidthRequest {
    pub field: Arc<ResultField>,
    pub bits: i64,
}

/// py: `_project/project_arrow_result.py:71`
#[derive(Debug)]
pub struct UUIDRepresentationRequest {
    pub field: Arc<ResultField>,
    pub representation: String,
}

/// py: `_project/project_arrow_result.py:77`
#[derive(Debug)]
pub struct ArrowFieldLabelRequest {
    pub field: Arc<ResultField>,
    pub label: PyStr,
}

/// The requests of one adaptation: `None`, or one optional request per producer field.
pub type Requests<T> = Option<Vec<Option<Arc<T>>>>;

/// py: `_project/project_arrow_result.py:83`
pub struct ArrowResultBinding {
    pub producer: Arc<ProducerResultBinding>,
    pub schema: SchemaRef,
    pub integer_widths: Requests<IntegerWidthRequest>,
    pub text_offset_widths: Requests<TextOffsetWidthRequest>,
    pub decimal_widths: Requests<DecimalWidthRequest>,
    pub uuid_representations: Requests<UUIDRepresentationRequest>,
    pub field_labels: Requests<ArrowFieldLabelRequest>,
    /// It passed the complete check beside its own producer: each batch asks for it.
    pub proven: Proven,
}

/// A Python value a producer row or an Arrow scalar hands this module (exact types only: a
/// subclass instance is `Other`). An aware `datetime` has `utcoffset: Some(..)`.
#[derive(Debug, Clone)]
pub enum Value {
    None,
    Bool(bool),
    Int(PyInt),
    Float(f64),
    Str(PyStr),
    Bytes(Vec<u8>),
    Decimal(DecimalValue),
    Date(Date),
    Datetime { value: Datetime, fold: u8 },
    Uuid(u128),
    Tuple(Vec<Value>),
    List(Vec<Value>),
    Other,
}

/// `value` for comparisons with `i64` bounds: past `i128` only its sign matters.
fn int_order(value: &PyInt) -> i128 {
    let text = value.decimal_unlimited();
    text.parse().unwrap_or(if text.starts_with('-') {
        i128::MIN
    } else {
        i128::MAX
    })
}

/// The `TypeError` of `left <= right` with a `None` operand.
fn none_compared(left: &str, right: &str) -> Raise {
    Raised::new(
        "TypeError",
        &format!("'<=' not supported between instances of '{left}' and '{right}'"),
    )
    .into()
}

/// `INT_WIDTHS.get(storage)`.
fn int_width(storage: &str) -> Option<i64> {
    INT_WIDTHS
        .iter()
        .find(|(kind, _)| *kind == storage)
        .map(|(_, bits)| *bits)
}

/// The canonical name a scalar binding reads (`bound.field.shape.canonical.name`).
fn kind_of(field: &ResultField) -> &str {
    field.canonical().map_or("", |c| scalar_name(c))
}

/// py: `_project/project_arrow_result.py:110`
/// The scalar child bindings of a nested field, or None for a scalar field.
pub fn _children(bound: &Bound) -> Result<Option<&[Arc<ProducerFieldBinding>]>, Raise> {
    let nested = match bound {
        Bound::Field(bound) => {
            return match bound.field.shape {
                Shape::Scalar(_) => Ok(None),
                Shape::Nested(_) => fail("PRODUCER_FIELDS"),
            };
        }
        Bound::Nested(nested) => nested,
    };
    let Shape::Nested(shape) = &nested.field.shape else {
        return fail("PRODUCER_FIELDS");
    };
    let children = &nested.children;
    let mut labels: Vec<&str> = children.iter().map(|c| c.field.label.as_str()).collect();
    labels.sort_unstable();
    labels.dedup();
    if children.is_empty()
        || children.len() != shape.fields.len()
        || children.iter().zip(&shape.fields).any(|(child, leaf)| {
            !Arc::ptr_eq(&child.field, leaf) || !matches!(leaf.shape, Shape::Scalar(_))
        })
        // Struct values are keyed by label; a duplicate would drop a child value.
        || labels.len() != children.len()
    {
        return fail("PRODUCER_FIELDS");
    }
    if children
        .iter()
        .any(|child| !CHILD_KINDS.contains(&kind_of(&child.field)))
    {
        return fail("PRODUCER_UNSUPPORTED");
    }
    Ok(Some(children))
}

/// py: `_project/project_arrow_result.py:142`
/// True for a nested field; Phase71 offers no request on one (D-S10-3).
pub fn _nested_request<T>(
    bound: &Bound,
    request: Option<&T>,
    category: &str,
) -> Result<bool, Raise> {
    if _children(bound)?.is_none() {
        return Ok(false);
    }
    if request.is_some() {
        return fail(category);
    }
    Ok(true)
}

/// py: `_project/project_arrow_result.py:151`
/// N_fields: top-level fields plus every child field.
pub fn _width(fields: &[Bound]) -> Result<i64, Raise> {
    let mut total = 0;
    for bound in fields {
        total += 1 + _children(bound)?.map_or(0, <[_]>::len) as i64;
    }
    Ok(total)
}

/// The scalar binding of a field `_children` found scalar.
fn scalar(bound: &Bound) -> &ProducerFieldBinding {
    match bound {
        Bound::Field(bound) => bound,
        Bound::Nested(_) => unreachable!("_children returned None"),
    }
}

/// `requests` checked against the producer's fields (`(None,) * n` when absent).
fn aligned<'a, T>(
    producer: &ProducerResultBinding,
    requests: &'a Requests<T>,
    category: &str,
) -> Result<Vec<Option<&'a Arc<T>>>, Raise> {
    match requests {
        None => Ok(vec![None; producer.fields.len()]),
        Some(requests) if requests.len() == producer.fields.len() => {
            Ok(requests.iter().map(Option::as_ref).collect())
        }
        Some(_) => fail(category),
    }
}

/// py: `_project/project_arrow_result.py:156`
pub fn _widths(
    producer: &ProducerResultBinding,
    requests: &Requests<IntegerWidthRequest>,
) -> Result<Vec<Option<i64>>, Raise> {
    let mut widths = Vec::new();
    for (bound, request) in
        producer
            .fields
            .iter()
            .zip(aligned(producer, requests, "ARROW_ADAPTATION")?)
    {
        if _nested_request(bound, request, "ARROW_ADAPTATION")? {
            widths.push(None);
            continue;
        }
        let bound = scalar(bound);
        let observation = &bound.observation;
        let is_int = kind_of(&bound.field) == "Int";
        let mut width =
            if is_int {
                Some(int_width(&observation.storage).ok_or_else(|| {
                    Raised::new("KeyError", &format!("'{}'", observation.storage))
                })?)
            } else {
                None
            };
        if let Some(request) = request {
            if !is_int
                || !Arc::ptr_eq(&request.field, &bound.field)
                || ![16, 32, 64].contains(&request.bits)
            {
                return fail("ARROW_ADAPTATION");
            }
            // `-(1 << (width - 1)) <= lower <= upper < (1 << (width - 1))`, left to right.
            let half = 1i128 << (request.bits - 1);
            let lower = observation
                .lower
                .ok_or_else(|| none_compared("int", "NoneType"))?;
            if -half > i128::from(lower) {
                return fail("ARROW_ADAPTATION");
            }
            let upper = observation
                .upper
                .ok_or_else(|| none_compared("int", "NoneType"))?;
            if lower > upper || i128::from(upper) >= half {
                return fail("ARROW_ADAPTATION");
            }
            width = Some(request.bits);
        }
        widths.push(width);
    }
    Ok(widths)
}

/// py: `_project/project_arrow_result.py:186`
pub fn _text_widths(
    producer: &ProducerResultBinding,
    requests: &Requests<TextOffsetWidthRequest>,
) -> Result<Vec<Option<i64>>, Raise> {
    let mut widths = Vec::new();
    for (bound, request) in
        producer
            .fields
            .iter()
            .zip(aligned(producer, requests, "ARROW_ADAPTATION")?)
    {
        if _nested_request(bound, request, "ARROW_ADAPTATION")? {
            widths.push(None);
            continue;
        }
        let bound = scalar(bound);
        let kind = kind_of(&bound.field);
        let is_text = kind == "Text";
        let mut width = matches!(kind, "Text" | "Bytes" | "Json").then_some(32);
        if let Some(request) = request {
            if !is_text
                || !Arc::ptr_eq(&request.field, &bound.field)
                || ![32, 64].contains(&request.bits)
            {
                return fail("ARROW_ADAPTATION");
            }
            width = Some(request.bits);
        }
        widths.push(width);
    }
    Ok(widths)
}

/// py: `_project/project_arrow_result.py:209`
pub fn _decimal_widths(
    producer: &ProducerResultBinding,
    requests: &Requests<DecimalWidthRequest>,
) -> Result<Vec<Option<i64>>, Raise> {
    let mut widths = Vec::new();
    for (bound, request) in
        producer
            .fields
            .iter()
            .zip(aligned(producer, requests, "ARROW_ADAPTATION")?)
    {
        if _nested_request(bound, request, "ARROW_ADAPTATION")? {
            widths.push(None);
            continue;
        }
        let bound = scalar(bound);
        let decimal = bound.observation.decimal;
        let mut width = _decimal_width(decimal.as_ref());
        if let Some(request) = request {
            match decimal {
                Some(decimal)
                    if Arc::ptr_eq(&request.field, &bound.field)
                        && [128, 256].contains(&request.bits)
                        && !(request.bits == 128 && decimal.precision > 38) => {}
                _ => return fail("ARROW_ADAPTATION"),
            }
            width = Some(request.bits);
        }
        widths.push(width);
    }
    Ok(widths)
}

/// py: `_project/project_arrow_result.py:233`
pub fn _decimal_width(decimal: Option<&DecimalObservation>) -> Option<i64> {
    decimal.map(|d| if d.precision <= 38 { 128 } else { 256 })
}

/// py: `_project/project_arrow_result.py:237`
pub fn _uuid_representations(
    producer: &ProducerResultBinding,
    requests: &Requests<UUIDRepresentationRequest>,
) -> Result<Vec<Option<String>>, Raise> {
    let mut policies = Vec::new();
    for (bound, request) in
        producer
            .fields
            .iter()
            .zip(aligned(producer, requests, "ARROW_ADAPTATION")?)
    {
        if _nested_request(bound, request, "ARROW_ADAPTATION")? {
            policies.push(None);
            continue;
        }
        let bound = scalar(bound);
        let is_uuid = kind_of(&bound.field) == "UUID";
        let mut policy = is_uuid.then(|| "uuid".to_owned());
        if let Some(request) = request {
            if !is_uuid
                || !Arc::ptr_eq(&request.field, &bound.field)
                || !["uuid", "binary16"].contains(&request.representation.as_str())
            {
                return fail("ARROW_ADAPTATION");
            }
            policy = Some(request.representation.clone());
        }
        policies.push(policy);
    }
    Ok(policies)
}

/// The fixed Arrow parameters of a child: `(int width, text offset width, decimal width,
/// uuid policy)`.
pub type ChildDefaults = (Option<i64>, i64, Option<i64>, Option<&'static str>);

/// py: `_project/project_arrow_result.py:298`
/// The fixed Arrow parameters for a child, which has no adaptation request.
pub fn _child_defaults(child: &Leaf<'_>) -> Result<ChildDefaults, Raise> {
    let kind = child.kind;
    let width = if kind == "Int" {
        int_width(&child.observation.storage)
    } else {
        None
    };
    let decimal = _decimal_width(child.observation.decimal.as_ref());
    if (kind == "Int" && width.is_none()) || (kind == "Decimal" && decimal.is_none()) {
        return fail("PRODUCER_OBSERVATION");
    }
    Ok((width, 32, decimal, (kind == "UUID").then_some("uuid")))
}

/// py: `_project/project_arrow_result.py:308`
pub fn _field_labels(
    producer: &ProducerResultBinding,
    requests: &Requests<ArrowFieldLabelRequest>,
) -> Result<Vec<PyStr>, Raise> {
    let Some(requests) = requests else {
        return Ok(producer
            .fields
            .iter()
            .map(|bound| {
                let mut label = PyStr::new();
                label.push_str(&bound.field().label);
                label
            })
            .collect());
    };
    if requests.len() != producer.fields.len() {
        return fail("ARROW_LABELS");
    }
    let mut labels = Vec::new();
    let mut total = 0;
    for (bound, request) in producer.fields.iter().zip(requests) {
        let Some(request) = request else {
            let mut label = PyStr::new();
            label.push_str(&bound.field().label);
            labels.push(label);
            continue;
        };
        let label = &request.label;
        if _children(bound)?.is_some()
            || !Arc::ptr_eq(&request.field, bound.field())
            || label.is_empty()
            || label.len() > 1024
            || label.code_points().any(|cp| cp == 0)
        {
            return fail("ARROW_LABELS");
        }
        // `label.encode("utf-8")`: a lone surrogate cannot be encoded.
        if label.has_surrogates() {
            return fail("ARROW_LABELS");
        }
        let size = label.as_surrogatepass_bytes().len();
        total += size;
        if size > 1024 || total > 64 * 1024 {
            return fail("ARROW_LABELS");
        }
        labels.push(label.clone());
    }
    Ok(labels)
}

/// py: `_project/project_arrow_result.py:494`
pub fn _dimensions(fields: i64, rows: i64, limits: &BatchLimits) -> Result<(), Raise> {
    if [limits.fields, limits.rows, limits.bytes]
        .iter()
        .any(|v| *v < 0)
    {
        return fail("LIMIT");
    }
    if fields == 0 || fields > limits.fields.min(64) || rows > limits.rows.min(4096) {
        return fail("LIMIT");
    }
    Ok(())
}

/// py: `_project/project_arrow_result.py:503`
pub fn _base_charge(
    binding: &ArrowResultBinding,
    rows: i64,
    limits: &BatchLimits,
) -> Result<i64, Raise> {
    let charge = rows_charge(binding, rows)?;
    if charge > limits.bytes.min(8 * 1024 * 1024) {
        return fail("LIMIT");
    }
    Ok(charge)
}

/// What `rows` rows cost without their texts and the elements of their collections.
fn rows_charge(binding: &ArrowResultBinding, rows: i64) -> Result<i64, Raise> {
    let producer = &binding.producer;
    let widths = _text_widths(producer, &binding.text_offset_widths)?;
    let decimals = _decimal_widths(producer, &binding.decimal_widths)?;
    let mut charge = 0;
    for ((bound, width), decimal_width) in producer.fields.iter().zip(widths).zip(decimals) {
        charge += (rows + 7) / 8
            + if _children(bound)?.is_some() {
                // A nested field: its list validity and 32-bit offsets; children are charged by
                // _child_charge once their row count is known.
                4 * (rows + 1)
            } else if let Some(width) = width {
                width / 8 * (rows + 1)
            } else {
                rows * _value_bytes(kind_of(bound.field()), decimal_width)
            };
    }
    Ok(charge)
}

/// py: `_project/project_arrow_result.py:526` (`bound` read through its canonical name)
pub fn _value_bytes(kind: &str, decimal_width: Option<i64>) -> i64 {
    match decimal_width {
        Some(width) => width / 8,
        None if kind == "UUID" => 16,
        None => 8,
    }
}

/// py: `_project/project_arrow_result.py:532`
/// Struct validity plus each child leaf over `count` referenced child rows; Text bytes are
/// charged as they are read (32-bit child offsets).
pub fn _child_charge(children: &[Leaf<'_>], count: i64) -> Result<i64, Raise> {
    let validity = (count + 7) / 8;
    let mut charge = validity;
    for child in children {
        charge += validity
            + if child.kind == "Text" {
                4 * (count + 1)
            } else {
                count * _value_bytes(child.kind, _child_defaults(child)?.2)
            };
    }
    Ok(charge)
}

fn variable_size(value: &Value, remaining: i64) -> Result<i64, Raise> {
    match value {
        Value::None => Ok(0),
        Value::Str(text) => _text_bytes(text, remaining),
        Value::Bytes(bytes) if bytes.len() as i64 <= remaining => Ok(bytes.len() as i64),
        Value::Bytes(_) => fail("LIMIT"),
        _ => fail("VALUE_DOMAIN"),
    }
}

/// py: `_project/project_arrow_result.py:545`
/// No bulk encode before admission; stop once the cumulative allowance is spent.
pub fn _text_bytes(value: &PyStr, remaining: i64) -> Result<i64, Raise> {
    let mut size = 0;
    if value.len() as i64 > remaining {
        return fail("LIMIT");
    }
    for code in value.code_points() {
        if (0xD800..=0xDFFF).contains(&code) {
            return fail("VALUE_DOMAIN");
        }
        size += match code {
            0..0x80 => 1,
            0x80..0x800 => 2,
            0x800..0x10000 => 3,
            _ => 4,
        };
        if size > remaining {
            return fail("LIMIT");
        }
    }
    Ok(size)
}

/// The `AttributeError` of reading an attribute of a missing (`None`) observation part.
fn none_attribute(name: &str) -> Raise {
    Raised::new(
        "AttributeError",
        &format!("'NoneType' object has no attribute '{name}'"),
    )
    .into()
}

/// py: `_project/project_arrow_result.py:559`
/// Exact fixed-scale encoding, without consulting or changing Decimal context.
pub fn _decimal_value(value: &Value, decimal: Option<&DecimalObservation>) -> Result<Value, Raise> {
    let Value::Decimal(DecimalValue::Finite(value)) = value else {
        return fail("VALUE_DOMAIN");
    };
    let (sign, digits, exponent) = value.as_tuple();
    let mut end = digits.len();
    while end > 0 && digits[end - 1] == 0 {
        end -= 1;
    }
    let decimal = decimal.ok_or_else(|| none_attribute("scale"))?;
    let digit_text = |part: &[u8]| {
        part.iter()
            .map(|d| char::from(b'0' + d))
            .collect::<String>()
    };
    if end == 0 {
        let zero = PyDecimal::from_tuple(false, "0", -decimal.scale).expect("ASCII digits");
        return Ok(Value::Decimal(DecimalValue::Finite(zero)));
    }
    let shift = exponent as i128 + decimal.scale as i128 + (digits.len() - end) as i128;
    if shift < 0 || end as i128 + shift > decimal.precision as i128 {
        return fail("VALUE_DOMAIN");
    }
    // Only now can the tuple grow, bounded by the retained precision (at most 65).
    let mut text = digit_text(&digits[..end]);
    text.extend(std::iter::repeat_n('0', shift as usize));
    let exact = PyDecimal::from_tuple(sign == 1, &text, -decimal.scale).expect("ASCII digits");
    Ok(Value::Decimal(DecimalValue::Finite(exact)))
}

/// `(date, hour, minute, second, microsecond)`: a naive datetime's order.
fn moment(value: &Datetime) -> (Date, u32, u32, u32, u32) {
    (
        value.date,
        value.hour,
        value.minute,
        value.second,
        value.microsecond,
    )
}

/// py: `_project/project_arrow_result.py:579`
pub fn _value(value: &Value, bound: &Leaf<'_>, logical: bool) -> Result<Value, Raise> {
    Ok(checked(value, bound, logical)?.unwrap_or_else(|| value.clone()))
}

/// [`_value`] of a value that its caller gives up, which is copied only where it changes.
fn owned(value: Value, bound: &Leaf<'_>, logical: bool) -> Result<Value, Raise> {
    Ok(checked(&value, bound, logical)?.unwrap_or(value))
}

/// The check of [`_value`]: `None` for a value that stays as it is.
fn checked(value: &Value, bound: &Leaf<'_>, logical: bool) -> Result<Option<Value>, Raise> {
    if let Value::None = value {
        if !bound.nullable {
            return fail("NULL");
        }
        return Ok(None);
    }
    let observation = bound.observation;
    match bound.kind {
        "Int" => {
            let Value::Int(int) = value else {
                return fail("VALUE_DOMAIN");
            };
            // `lower <= value <= upper`, left to right.
            let value = int_order(int);
            let lower = observation
                .lower
                .ok_or_else(|| none_compared("NoneType", "int"))?;
            if i128::from(lower) > value {
                return fail("VALUE_DOMAIN");
            }
            let upper = observation
                .upper
                .ok_or_else(|| none_compared("int", "NoneType"))?;
            if value > i128::from(upper) {
                return fail("VALUE_DOMAIN");
            }
        }
        "Bool" => {
            if !logical && observation.carrier == "int01" {
                let Value::Int(int) = value else {
                    return fail("VALUE_DOMAIN");
                };
                return match int_order(int) {
                    v @ (0 | 1) => Ok(Some(Value::Bool(v == 1))),
                    _ => fail("VALUE_DOMAIN"),
                };
            }
            if !matches!(value, Value::Bool(_)) {
                return fail("VALUE_DOMAIN");
            }
        }
        "Bytes" => {
            if !matches!(value, Value::Bytes(bytes) if observation.upper.is_none_or(|n| bytes.len() as i64 <= n))
            {
                return fail("VALUE_DOMAIN");
            }
        }
        "Json" => {
            if !matches!(value, Value::Str(s) if s.as_str().is_some_and(pyvalue::json_read::is_json_text))
            {
                return fail("VALUE_DOMAIN");
            }
        }
        "Text" => {
            let Value::Str(string) = value else {
                return fail("VALUE_DOMAIN");
            };
            let text = observation
                .text
                .as_ref()
                .ok_or_else(|| none_attribute("max_characters"))?;
            let named = |labels: &Vec<String>| {
                string
                    .as_str()
                    .is_some_and(|text| labels.iter().any(|label| label == text))
            };
            if text.max_characters.is_some_and(|m| string.len() as i64 > m)
                || text.labels.as_ref().is_some_and(|labels| !named(labels))
                || (observation.storage == "pg_text" && string.code_points().any(|cp| cp == 0))
            {
                return fail("VALUE_DOMAIN");
            }
        }
        "Duration" => match value {
            Value::Int(int) if (-MAX_DURATION..=MAX_DURATION).contains(&int_order(int)) => {}
            _ => return fail("VALUE_DOMAIN"),
        },
        "Date" => match value {
            Value::Date(date) if DATE_LOWER <= *date && *date <= DATE_UPPER => {}
            _ => return fail("VALUE_DOMAIN"),
        },
        "Timestamp" | "Instant" => {
            // Only PostgreSQL's drivers give the zone of a `timestamptz`, which the session has set
            // to UTC.
            let offset = (observation.storage == "pg_timestamptz").then_some(0);
            let ticks = if logical {
                value.clone()
            } else {
                match value {
                    Value::Datetime { value, fold: 0 }
                        if value.utcoffset == offset
                            && moment(&TIMESTAMP_LOWER) <= moment(value)
                            && moment(value) <= moment(&TIMESTAMP_UPPER) =>
                    {
                        Value::Int(PyInt::from(civil_ticks(value)))
                    }
                    _ => return fail("VALUE_DOMAIN"),
                }
            };
            let Value::Int(int) = &ticks else {
                return fail("VALUE_DOMAIN");
            };
            let ticks_range = i128::from(MIN_TIMESTAMP_TICKS)..=i128::from(MAX_TIMESTAMP_TICKS);
            if !ticks_range.contains(&int_order(int)) {
                return fail("VALUE_DOMAIN");
            }
            return Ok(Some(ticks));
        }
        "UUID" => {
            let raw = if !logical && observation.carrier == "uuid" {
                let Value::Uuid(uuid) = value else {
                    return fail("VALUE_DOMAIN");
                };
                Value::Bytes(uuid.to_be_bytes().to_vec())
            } else {
                value.clone()
            };
            return match &raw {
                Value::Bytes(bytes) if bytes.len() == 16 => Ok(Some(raw)),
                _ => fail("VALUE_DOMAIN"),
            };
        }
        "Decimal" => return _decimal_value(value, observation.decimal.as_ref()).map(Some),
        "Float" => match value {
            Value::Float(float) if float.is_finite() => {}
            _ => return fail("VALUE_DOMAIN"),
        },
        _ => return fail("PRODUCER_UNSUPPORTED"),
    }
    Ok(None)
}

/// py: `_project/project_arrow_result.py:633`
/// A logical nested value, independent of any carrier: None for an absent container, else one
/// sequence of values per child field, all equally long.
pub fn _container(
    value: &Value,
    nullable: bool,
    children: usize,
) -> Result<Option<Vec<Vec<Value>>>, Raise> {
    let items = match value {
        Value::None if !nullable => return fail("NULL"),
        Value::None => return Ok(None),
        Value::Tuple(items) => items,
        _ => return fail("VALUE_DOMAIN"),
    };
    if items.len() != children {
        return fail("ROW_ARITY");
    }
    let mut sequences = Vec::new();
    for item in items {
        match item {
            Value::Tuple(sequence) | Value::List(sequence) => sequences.push(sequence.clone()),
            _ => return fail("VALUE_DOMAIN"),
        }
    }
    let mut lengths: Vec<usize> = sequences.iter().map(Vec::len).collect();
    lengths.sort_unstable();
    lengths.dedup();
    if lengths.len() != 1 {
        return fail("ROW_ARITY");
    }
    Ok(Some(sequences))
}

/// The values that a [`_Column`] holds before it makes an array of them: a value takes many times
/// the room that it has in an array.
const HELD_VALUES: usize = 1024;
/// The bytes of text that it holds likewise.
const HELD_TEXT: usize = 64 * 1024;

/// One child of a collected field: an array for each run of its values, and the values since.
#[derive(Debug, Default)]
pub struct _Column {
    held: Vec<Value>,
    text: usize,
    built: Vec<ArrayData>,
}
impl _Column {
    fn push(&mut self, value: Value, field: &Field) -> Result<(), Raise> {
        if self.held.len() == HELD_VALUES || self.text >= HELD_TEXT {
            self.build(field)?;
        }
        if let Value::Str(text) = &value {
            self.text += text.as_surrogatepass_bytes().len();
        }
        self.held.push(value);
        Ok(())
    }

    fn build(&mut self, field: &Field) -> Result<(), Raise> {
        let array = array_of(&self.held.iter().collect::<Vec<_>>(), field)?;
        self.built.push(array.to_data());
        self.held.clear();
        self.text = 0;
        Ok(())
    }

    fn finish(mut self, field: &Field) -> Result<ArrayRef, Raise> {
        if self.built.is_empty() || !self.held.is_empty() {
            self.build(field)?;
        }
        self.held = Vec::new();
        if let [built] = &self.built[..] {
            return Ok(make_array(built.clone()));
        }
        let count = self.built.iter().map(ArrayData::len).sum();
        let capacity = match field.data_type() {
            DataType::Utf8 => {
                let texts = self.built.iter().map(|part| part.buffers()[1].len()).sum();
                Capacities::Binary(count, Some(texts))
            }
            _ => Capacities::Array(count),
        };
        let parts = self.built.iter().collect();
        let mut joined = MutableArrayData::with_capacities(parts, false, capacity);
        for (index, part) in self.built.iter().enumerate() {
            (joined.try_extend(index, 0, part.len())).map_err(|_| overflow())?;
        }
        Ok(make_array(joined.freeze()))
    }
}

/// py: `_project/project_arrow_result.py:653`
/// Checked child columns of one nested field.
#[derive(Debug)]
pub struct _Collected {
    pub offsets: Vec<i64>,
    pub nulls: Vec<bool>,
    pub columns: Vec<_Column>,
    pub text: Vec<i64>,
}
impl _Collected {
    /// py: line 656
    pub fn new(children: usize) -> Self {
        Self {
            offsets: vec![0],
            nulls: Vec::new(),
            columns: (0..children).map(|_| _Column::default()).collect(),
            text: vec![0; children],
        }
    }

    /// The elements of all rows.
    fn elements(&self) -> i64 {
        self.offsets.last().copied().unwrap_or(0)
    }
}

/// The field metadata of `pa.uuid()`: arrow-rs carries a canonical extension type on its field.
pub fn uuid_metadata() -> HashMap<String, String> {
    HashMap::from([
        ("ARROW:extension:name".to_owned(), "arrow.uuid".to_owned()),
        ("ARROW:extension:metadata".to_owned(), String::new()),
    ])
}

/// A pyarrow type as arrow-rs carries it: the storage type, and whether it is `pa.uuid()`.
pub type ArrowType = (DataType, bool);

/// `pa.field(name, type, nullable=nullable)`.
fn arrow_field(name: &str, (data_type, uuid): ArrowType, nullable: bool) -> Field {
    let field = Field::new(name, data_type, nullable);
    if uuid {
        field.with_metadata(uuid_metadata())
    } else {
        field
    }
}

/// The `AttributeError` of `getattr(pa, name)` for a name pyarrow lacks.
fn no_type(name: &str) -> Raise {
    Raised::new(
        "AttributeError",
        &format!("module 'pyarrow' has no attribute '{name}'"),
    )
    .into()
}

/// A `PyStr` label as UTF-8 (`_field_labels` refused any lone surrogate).
fn label_text(label: &PyStr) -> String {
    String::from_utf8_lossy(label.as_surrogatepass_bytes()).into_owned()
}

/// py: `_project/project_arrow_result.py:273`
pub fn _arrow_type(
    bound: &Bound,
    width: Option<i64>,
    text_width: Option<i64>,
    decimal_width: Option<i64>,
    uuid_representation: Option<&str>,
) -> Result<ArrowType, Raise> {
    if let Some(children) = _children(bound)? {
        // One collected child relation (slice-07.md 5): 32-bit offsets, an always valid item,
        // children by ordinal with the default scalar policies.
        let mut fields = Vec::new();
        for child in children {
            let (width, text, decimal, uuid) = _child_defaults(&child.leaf())?;
            let child_bound = Bound::Field(child.clone());
            let kind = _arrow_type(&child_bound, width, Some(text), decimal, uuid)?;
            fields.push(arrow_field(&child.field.label, kind, child.nullable));
        }
        let item = Field::new("item", DataType::Struct(Fields::from(fields)), false);
        return Ok((DataType::List(Arc::new(item)), false));
    }
    let bound = scalar(bound);
    let kind = match kind_of(&bound.field) {
        "Int" => match width {
            Some(8) => DataType::Int8,
            Some(16) => DataType::Int16,
            Some(32) => DataType::Int32,
            Some(64) => DataType::Int64,
            width => return Err(no_type(&format!("int{}", py_opt(width)))),
        },
        "Bytes" => DataType::Binary,
        "Json" => DataType::Utf8,
        "Text" if text_width == Some(32) => DataType::Utf8,
        "Text" => DataType::LargeUtf8,
        "Decimal" => {
            let decimal = bound
                .observation
                .decimal
                .as_ref()
                .ok_or_else(|| none_attribute("precision"))?;
            let (Ok(precision), Ok(scale)) =
                (u8::try_from(decimal.precision), i8::try_from(decimal.scale))
            else {
                return Err(Raised::new("OverflowError", "value too large to convert").into());
            };
            match decimal_width {
                Some(128) => DataType::Decimal128(precision, scale),
                Some(256) => DataType::Decimal256(precision, scale),
                width => return Err(no_type(&format!("decimal{}", py_opt(width)))),
            }
        }
        "Date" => DataType::Date32,
        "Timestamp" => DataType::Timestamp(TimeUnit::Microsecond, None),
        "Instant" => utc_timestamp(),
        "Duration" => DataType::Duration(TimeUnit::Microsecond),
        "UUID" => {
            return Ok((
                DataType::FixedSizeBinary(16),
                uuid_representation == Some("uuid"),
            ));
        }
        "Bool" => DataType::Boolean,
        "Float" => DataType::Float64,
        _ => return fail("PRODUCER_UNSUPPORTED"),
    };
    Ok((kind, false))
}

/// `pa.timestamp("us", tz="UTC")`, the Arrow type of an `Instant`.
#[must_use]
pub fn utc_timestamp() -> DataType {
    DataType::Timestamp(TimeUnit::Microsecond, Some("UTC".into()))
}

/// `str(value)` of an optional int.
fn py_opt(value: Option<i64>) -> String {
    value.map_or_else(|| "None".to_owned(), |v| v.to_string())
}

/// The expected field of each producer field under the binding's requests and labels.
fn expected_fields(
    producer: &ProducerResultBinding,
    widths: Vec<Option<i64>>,
    text_widths: Vec<Option<i64>>,
    decimals: Vec<Option<i64>>,
    uuids: Vec<Option<String>>,
    labels: &[PyStr],
) -> Result<Vec<Field>, Raise> {
    let mut fields = Vec::new();
    for (k, bound) in producer.fields.iter().enumerate() {
        let kind = _arrow_type(
            bound,
            widths[k],
            text_widths[k],
            decimals[k],
            uuids[k].as_deref(),
        )?;
        fields.push(arrow_field(&label_text(&labels[k]), kind, bound.nullable()));
    }
    Ok(fields)
}

/// py: `_project/project_arrow_result.py:356`
pub fn bind_arrow(
    producer: &Arc<ProducerResultBinding>,
    integer_widths: Requests<IntegerWidthRequest>,
    text_offset_widths: Requests<TextOffsetWidthRequest>,
    decimal_widths: Requests<DecimalWidthRequest>,
    uuid_representations: Requests<UUIDRepresentationRequest>,
    field_labels: Requests<ArrowFieldLabelRequest>,
) -> Result<Arc<ArrowResultBinding>, Raise> {
    verify_producer_binding(producer, &producer.contract, &producer.artifact)?;
    let widths = _widths(producer, &integer_widths)?;
    let text_widths = _text_widths(producer, &text_offset_widths)?;
    let decimals = _decimal_widths(producer, &decimal_widths)?;
    let uuids = _uuid_representations(producer, &uuid_representations)?;
    let labels = _field_labels(producer, &field_labels)?;
    let fields = expected_fields(producer, widths, text_widths, decimals, uuids, &labels)?;
    let binding = Arc::new(ArrowResultBinding {
        producer: producer.clone(),
        schema: Arc::new(Schema::new(fields)),
        integer_widths,
        text_offset_widths,
        decimal_widths,
        uuid_representations,
        field_labels,
        proven: Default::default(),
    });
    verify_arrow_binding(&binding, producer)?;
    Ok(binding)
}

/// py: `_project/project_arrow_result.py:405`
/// `_child_classes` (line 477) has no arrow-rs counterpart: an extension type is its field's
/// metadata, which `Field` equality compares, so a foreign class named uuid cannot pass.
pub fn verify_arrow_binding(
    binding: &ArrowResultBinding,
    producer: &Arc<ProducerResultBinding>,
) -> Result<(), Raise> {
    let check = || _verify_arrow_binding(binding, producer);
    if !Arc::ptr_eq(&binding.producer, producer) {
        return check();
    }
    (binding.proven).once("project_arrow_result.verify_arrow_binding", check)
}

fn _verify_arrow_binding(
    binding: &ArrowResultBinding,
    producer: &Arc<ProducerResultBinding>,
) -> Result<(), Raise> {
    verify_producer_binding(producer, &producer.contract, &producer.artifact)?;
    if !Arc::ptr_eq(&binding.producer, producer) {
        return fail("ARROW_BINDING");
    }
    let labels = _field_labels(producer, &binding.field_labels)?;
    let widths = _widths(producer, &binding.integer_widths)?;
    let text_widths = _text_widths(producer, &binding.text_offset_widths)?;
    let decimals = _decimal_widths(producer, &binding.decimal_widths)?;
    let uuids = _uuid_representations(producer, &binding.uuid_representations)?;
    let schema = &binding.schema;
    if schema.fields().len() != producer.fields.len() || !schema.metadata().is_empty() {
        return fail("ARROW_BINDING");
    }
    let expected = expected_fields(producer, widths, text_widths, decimals, uuids, &labels)?;
    if schema
        .fields()
        .iter()
        .zip(&expected)
        .any(|(actual, expected)| **actual != *expected)
    {
        return fail("ARROW_BINDING");
    }
    Ok(())
}

/// Days since 1970-01-01 of a proleptic Gregorian date.
fn epoch_days(date: Date) -> i64 {
    let (year, month, day) = (
        i64::from(date.year),
        i64::from(date.month),
        i64::from(date.day),
    );
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let yoe = year - era * 400;
    let doy = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The date `days` after 1970-01-01, or None outside Python's years 1..=9999.
fn epoch_date(days: i64) -> Option<Date> {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    (1..=9999).contains(&year).then_some(Date {
        year: year as i32,
        month: month as u32,
        day: day as u32,
    })
}

/// The unscaled integer text of a checked fixed-scale Decimal (`_decimal_value`'s exponent is
/// `-scale`, so its digits are the unscaled value).
fn unscaled(value: &Value) -> Option<String> {
    let Value::Decimal(DecimalValue::Finite(value)) = value else {
        return None;
    };
    let (sign, digits, _) = value.as_tuple();
    let mut text = if sign == 1 {
        "-".to_owned()
    } else {
        String::new()
    };
    text.extend(digits.iter().map(|d| char::from(b'0' + d)));
    Some(text)
}

/// The `OverflowError` pyarrow raises for a Python value its type cannot hold.
fn overflow() -> Raise {
    Raised::new("OverflowError", "value out of range for the Arrow type").into()
}

/// `pa.array(values, type=field.type, from_pandas=False)` over checked values.
fn array_of(values: &[&Value], field: &Field) -> Result<ArrayRef, Raise> {
    fn ints<T: ArrowPrimitiveType>(values: &[&Value]) -> Result<ArrayRef, Raise>
    where
        T::Native: TryFrom<i128>,
    {
        let mut builder = PrimitiveBuilder::<T>::with_capacity(values.len());
        for value in values {
            match value {
                Value::Int(int) => builder
                    .append_value(T::Native::try_from(int_order(int)).map_err(|_| overflow())?),
                _ => builder.append_null(),
            }
        }
        Ok(Arc::new(builder.finish()))
    }
    /// The array has the room of its texts at once: a large one is not copied as it grows.
    fn texts<O: OffsetSizeTrait>(values: &[&Value]) -> ArrayRef {
        let size = |value: &&Value| match value {
            Value::Str(text) => text.as_surrogatepass_bytes().len(),
            _ => 0,
        };
        let size = values.iter().map(size).sum();
        let mut builder = GenericStringBuilder::<O>::with_capacity(values.len(), size);
        for value in values {
            match value {
                Value::Str(text) => {
                    builder.append_value(String::from_utf8_lossy(text.as_surrogatepass_bytes()));
                }
                _ => builder.append_null(),
            }
        }
        Arc::new(builder.finish())
    }
    Ok(match field.data_type() {
        DataType::Int8 => ints::<Int8Type>(values)?,
        DataType::Int16 => ints::<Int16Type>(values)?,
        DataType::Int32 => ints::<Int32Type>(values)?,
        DataType::Int64 => ints::<Int64Type>(values)?,
        DataType::Timestamp(TimeUnit::Microsecond, None) => {
            ints::<TimestampMicrosecondType>(values)?
        }
        kind if *kind == utc_timestamp() => {
            let civil = ints::<TimestampMicrosecondType>(values)?;
            Arc::new(
                (civil.as_primitive::<TimestampMicrosecondType>().clone()).with_timezone("UTC"),
            )
        }
        DataType::Duration(TimeUnit::Microsecond) => ints::<DurationMicrosecondType>(values)?,
        DataType::Boolean => Arc::new(
            values
                .iter()
                .map(|v| match v {
                    Value::Bool(flag) => Some(*flag),
                    _ => None,
                })
                .collect::<BooleanArray>(),
        ),
        DataType::Float64 => Arc::new(
            values
                .iter()
                .map(|v| match v {
                    Value::Float(float) => Some(*float),
                    _ => None,
                })
                .collect::<Float64Array>(),
        ),
        DataType::Date32 => Arc::new(
            values
                .iter()
                .map(|v| match v {
                    Value::Date(date) => Some(epoch_days(*date) as i32),
                    _ => None,
                })
                .collect::<Date32Array>(),
        ),
        DataType::Utf8 | DataType::LargeUtf8 => {
            if *field.data_type() == DataType::Utf8 {
                texts::<i32>(values)
            } else {
                texts::<i64>(values)
            }
        }
        DataType::Binary => Arc::new(
            values
                .iter()
                .map(|v| match v {
                    Value::Bytes(bytes) => Some(bytes.as_slice()),
                    _ => None,
                })
                .collect::<BinaryArray>(),
        ),
        DataType::FixedSizeBinary(16) => {
            let mut builder = FixedSizeBinaryBuilder::with_capacity(values.len(), 16);
            for value in values {
                match value {
                    Value::Bytes(bytes) => builder.append_value(bytes).map_err(|_| overflow())?,
                    _ => builder.append_null(),
                }
            }
            Arc::new(builder.finish())
        }
        DataType::Decimal128(precision, scale) => {
            let mut builder = Decimal128Builder::with_capacity(values.len());
            for value in values {
                match unscaled(value) {
                    Some(text) => builder.append_value(text.parse().map_err(|_| overflow())?),
                    None => builder.append_null(),
                }
            }
            let array = builder
                .finish()
                .with_precision_and_scale(*precision, *scale);
            Arc::new(array.map_err(|_| overflow())?)
        }
        DataType::Decimal256(precision, scale) => {
            let mut builder = Decimal256Builder::with_capacity(values.len());
            for value in values {
                match unscaled(value) {
                    Some(text) => {
                        builder.append_value(i256::from_string(&text).ok_or_else(overflow)?);
                    }
                    None => builder.append_null(),
                }
            }
            let array = builder
                .finish()
                .with_precision_and_scale(*precision, *scale);
            Arc::new(array.map_err(|_| overflow())?)
        }
        _ => return fail("PRODUCER_UNSUPPORTED"),
    })
}

/// The item of a `list<item: struct<...> not null>` field and the item's fields.
fn item_of(field: &Field) -> Result<(&FieldRef, &Fields), Raise> {
    if let DataType::List(item) = field.data_type()
        && let DataType::Struct(children) = item.data_type()
    {
        return Ok((item, children));
    }
    fail("ARROW_BINDING")
}

/// A collected field's checked children as one `list<item: struct<...> not null>` column.
fn list_of(state: _Collected, field: &Field) -> Result<ArrayRef, Raise> {
    let (item, children) = item_of(field)?;
    let rows = state.elements() as usize;
    let mut columns = Vec::new();
    for (column, child) in state.columns.into_iter().zip(children) {
        columns.push(column.finish(child)?);
    }
    // Columnar: a null container owns an empty segment and no struct validity is allocated.
    let error = |_| Raise::from(Raised::new("ArrowInvalid", "invalid nested arrays"));
    let structs =
        StructArray::try_new_with_length(children.clone(), columns, None, rows).map_err(error)?;
    let offsets = state
        .offsets
        .iter()
        .map(|&o| i32::try_from(o).map_err(|_| overflow()))
        .collect::<Result<Vec<_>, _>>()?;
    let nulls = state
        .nulls
        .iter()
        .any(|&n| n)
        .then(|| NullBuffer::from(state.nulls.iter().map(|&n| !n).collect::<Vec<_>>()));
    let list = ListArray::try_new(
        item.clone(),
        OffsetBuffer::new(ScalarBuffer::from(offsets)),
        Arc::new(structs),
        nulls,
    )
    .map_err(error)?;
    Ok(Arc::new(list))
}

/// py: `_project/project_arrow_result.py:663`
pub fn build_owned_batch(
    binding: &Arc<ArrowResultBinding>,
    rows: &Value,
    limits: &BatchLimits,
) -> Result<RecordBatch, Raise> {
    Ok(_build_owned_batch_with_usage(binding, rows, limits)?.0)
}

/// py: `_project/project_arrow_result.py:667`
pub fn _build_owned_batch_with_usage(
    binding: &Arc<ArrowResultBinding>,
    rows: &Value,
    limits: &BatchLimits,
) -> Result<(RecordBatch, (i64, i64)), Raise> {
    let mut batch = BatchBuilder::new(binding, limits)?;
    let (Value::Tuple(rows) | Value::List(rows)) = rows else {
        return fail("ROWS");
    };
    batch.reserve(rows.len() as i64)?;
    let fields = &binding.producer.fields;
    for row in rows {
        let row = match row {
            Value::Tuple(row) | Value::List(row) if row.len() == fields.len() => row,
            _ => return fail("ROW_ARITY"),
        };
        batch.push(row.iter().zip(fields).map(|(value, bound)| {
            let Some(children) = _children(bound)? else {
                return Ok(Cell::Value(value.clone()));
            };
            let checked = _container(value, bound.nullable(), children.len())
                .map_err(|e| e.of_column(&bound.field().label))?;
            Ok(Cell::Collection(checked.map(|children| {
                let elements = |child: Vec<Value>| Box::new(child.into_iter().map(Ok)) as Elements;
                let count = children[0].len() as i64;
                (count, children.into_iter().map(elements).collect())
            })))
        }))?;
    }
    batch.finish()
}

/// One cell of a row of a [`BatchBuilder`].
pub enum Cell<'c> {
    Value(Value),
    /// The number of elements and those of each child; `None` for a missing collection.
    Collection(Option<(i64, Vec<Elements<'c>>)>),
}

/// The values of one child of a collection, each read when the batch takes it.
pub type Elements<'c> = Box<dyn Iterator<Item = Result<Value, Raise>> + 'c>;

/// An owned batch in the making. It takes a row at a time and holds the elements of its
/// collections as Arrow arrays, so it needs little more room than the batch.
pub struct BatchBuilder<'b> {
    binding: &'b Arc<ArrowResultBinding>,
    limits: BatchLimits,
    children: Vec<Option<Vec<Leaf<'b>>>>,
    text_widths: Vec<Option<i64>>,
    text_sizes: Vec<i64>,
    /// The rows that the charge holds, and their part of it.
    reserved: (i64, i64),
    charge: i64,
    child_rows: i64,
    copied: Vec<Vec<Value>>,
    collected: Vec<Option<_Collected>>,
}
impl<'b> BatchBuilder<'b> {
    /// A batch without a row.
    ///
    /// # Errors
    /// The binding's refusals.
    pub fn new(binding: &'b Arc<ArrowResultBinding>, limits: &BatchLimits) -> Result<Self, Raise> {
        let producer = &binding.producer;
        verify_arrow_binding(binding, producer)?;
        let mut nested = Vec::new();
        let mut charge = 0;
        for bound in &producer.fields {
            let children =
                _children(bound)?.map(|c| c.iter().map(|c| c.leaf()).collect::<Vec<_>>());
            // Each row charges only its children's growth, so the struct and child arrays'
            // zero-row part (a Text child's first offset) is charged here, before any Arrow
            // allocation, as the verifier charges it.
            charge += (children.as_ref()).map_or(Ok(0), |children| _child_charge(children, 0))?;
            nested.push(children);
        }
        let collected = |c: &Option<Vec<_>>| c.as_ref().map(|c| _Collected::new(c.len()));
        Ok(Self {
            binding,
            limits: BatchLimits {
                bytes: limits.bytes.min(8 * 1024 * 1024),
                ..*limits
            },
            collected: nested.iter().map(collected).collect(),
            children: nested,
            text_widths: _text_widths(producer, &binding.text_offset_widths)?,
            text_sizes: vec![0; producer.fields.len()],
            reserved: (0, 0),
            charge,
            child_rows: 0,
            copied: Vec::new(),
        })
    }

    /// The rows that the batch holds.
    #[must_use]
    pub fn rows(&self) -> i64 {
        self.copied.len() as i64
    }

    /// Charges the batch for `rows` rows, without their texts and elements.
    fn reserve(&mut self, rows: i64) -> Result<(), Raise> {
        _dimensions(_width(&self.binding.producer.fields)?, rows, &self.limits)?;
        let base = _base_charge(self.binding, rows, &self.limits)?;
        self.charge += base - self.reserved.1;
        self.reserved = (rows, base);
        if self.charge > self.limits.bytes {
            return fail("LIMIT");
        }
        Ok(())
    }

    /// The bytes of the batch with one more row, whose collections hold `elements` in their order
    /// and whose texts take `texts` bytes.
    ///
    /// # Errors
    /// The binding's refusals.
    pub fn bytes_with(&self, elements: &[i64], texts: i64) -> Result<i64, Raise> {
        let rows = rows_charge(self.binding, self.rows() + 1)?;
        let mut charge = self.charge - self.reserved.1 + rows + texts;
        let collected = (self.children.iter().flatten()).zip(self.collected.iter().flatten());
        for ((children, state), count) in collected.zip(elements) {
            let before = state.elements();
            charge += _child_charge(children, before + count)? - _child_charge(children, before)?;
        }
        Ok(charge)
    }

    /// Takes one row, a cell for each field of the producer.
    ///
    /// # Errors
    /// `LIMIT` for a batch past its bytes, a value's refusal, `EXECUTION_CARRIER` for a child
    /// without the elements that its collection counts.
    pub fn push<'c>(
        &mut self,
        row: impl Iterator<Item = Result<Cell<'c>, Raise>>,
    ) -> Result<(), Raise> {
        if self.rows() == self.reserved.0 {
            self.reserve(self.rows() + 1)?;
        }
        let fields = &self.binding.producer.fields;
        let limit = self.limits.bytes;
        let mut values = Vec::new();
        let mut containers = Vec::new();
        // Unlike Text, binary and JSON fields have no general source length
        // bound. Check their row total before copying or scanning documents.
        let mut remaining = limit - self.charge;
        for (cell, bound) in row.zip(fields) {
            let named = |error: Raise| error.of_column(&bound.field().label);
            match cell? {
                Cell::Value(value) => {
                    let leaf = scalar(bound).leaf();
                    remaining -= match (leaf.kind, &value) {
                        ("Json", Value::Str(text)) => text.as_surrogatepass_bytes().len() as i64,
                        ("Bytes", Value::Bytes(bytes)) => bytes.len() as i64,
                        _ => 0,
                    };
                    if remaining < 0 {
                        return fail("LIMIT");
                    }
                    values.push(owned(value, &leaf, false).map_err(named)?);
                    containers.push(None);
                }
                Cell::Collection(None) if !bound.nullable() => return fail("NULL").map_err(named),
                Cell::Collection(children) => {
                    containers.push(children);
                    values.push(Value::None);
                }
            }
        }
        let schema = &self.binding.schema;
        for (i, container) in containers.into_iter().enumerate() {
            if let (Some(children), Some(state)) = (&self.children[i], &mut self.collected[i]) {
                let (_, child_fields) = item_of(schema.field(i))?;
                let missing = container.is_none();
                // Count and charge the children before checking their values.
                let (count, elements) = container.unwrap_or_default();
                self.child_rows += count;
                if self.child_rows > MAX_CHILD_ROWS {
                    return fail("LIMIT");
                }
                let before = state.elements();
                self.charge += _child_charge(children, before + count)?;
                self.charge -= _child_charge(children, before)?;
                if self.charge > limit {
                    return fail("LIMIT");
                }
                for (k, mut elements) in elements.into_iter().enumerate() {
                    let child = &children[k];
                    for _ in 0..count {
                        let Some(element) = elements.next() else {
                            return fail("EXECUTION_CARRIER")
                                .map_err(|e: Raise| e.of_column(&fields[i].field().label));
                        };
                        let checked = element
                            .and_then(|element| owned(element, child, false))
                            .map_err(|e| e.of_column(&fields[i].field().label))?;
                        if let ("Text", Value::Str(text)) = (child.kind, &checked) {
                            let size = _text_bytes(text, limit - self.charge)?;
                            state.text[k] += size;
                            if state.text[k] >= 1 << 31 {
                                return fail("LIMIT");
                            }
                            self.charge += size;
                        }
                        state.columns[k].push(checked, &child_fields[k])?;
                    }
                    if elements.next().is_some() {
                        return fail("EXECUTION_CARRIER")
                            .map_err(|e: Raise| e.of_column(&fields[i].field().label));
                    }
                }
                state.offsets.push(before + count);
                state.nulls.push(missing);
            } else if let Some(width) = self.text_widths[i] {
                let size = variable_size(&values[i], limit - self.charge)?;
                self.text_sizes[i] += size;
                if self.text_sizes[i] >= 1 << (width - 1) {
                    return fail("LIMIT");
                }
                self.charge += size;
            }
        }
        self.copied.push(values);
        Ok(())
    }

    /// The batch and its usage, checked as any batch is.
    ///
    /// # Errors
    /// `LIMIT`, and what the check of a batch refuses.
    pub fn finish(self) -> Result<(RecordBatch, (i64, i64)), Raise> {
        let schema = &self.binding.schema;
        let mut arrays = Vec::new();
        for (i, state) in self.collected.into_iter().enumerate() {
            let field = schema.field(i);
            arrays.push(match state {
                None => array_of(
                    &self.copied.iter().map(|row| &row[i]).collect::<Vec<_>>(),
                    field,
                )?,
                Some(state) => list_of(state, field)?,
            });
        }
        drop(self.copied);
        let batch = RecordBatch::try_new(schema.clone(), arrays)
            .map_err(|e| Raise::from(Raised::new("ArrowInvalid", &e.to_string())))?;
        let (binding, limits) = (self.binding, &self.limits);
        let usage =
            _checked_batch_usage(&Carrier::from(&batch), binding, &binding.producer, limits)?;
        Ok((batch, usage))
    }
}

/// py: `_project/project_arrow_result.py:767`
/// The uuid and child-class checks are field metadata in arrow-rs, which equality compares.
pub fn _verify_schema(schema: &Schema, binding: &ArrowResultBinding) -> Result<(), Raise> {
    if schema.fields().len() != binding.producer.fields.len() || *schema != *binding.schema {
        return fail("ARROW_SCHEMA");
    }
    Ok(())
}

/// py: `_project/project_arrow_result.py:791`
pub fn verify_batch(
    batch: &RecordBatch,
    binding: &ArrowResultBinding,
    producer: &Arc<ProducerResultBinding>,
    limits: &BatchLimits,
) -> Result<(), Raise> {
    _checked_batch_usage(&Carrier::from(batch), binding, producer, limits).map(|_| ())
}

/// py: `_project/project_arrow_result.py:795`
/// The owned canonical empty array used before Arrow validates zero lists.
pub fn _empty_array(kind: &DataType) -> ArrayRef {
    new_empty_array(kind)
}

/// py: `_project/project_arrow_result.py:811`
/// Replace only zero-length nested arrays before validation: such a list has no observable
/// container or child segment, so it is checked as the canonical empty array (PyArrow 26 reads
/// an absent zero-row offsets buffer as memory). Non-empty arrays keep their own buffers.
pub fn _validated_batch(
    batch: &RecordBatch,
    binding: &ArrowResultBinding,
    producer: &ProducerResultBinding,
) -> Result<Vec<ArrayRef>, Raise> {
    let mut columns = batch.columns().to_vec();
    for (index, bound) in producer.fields.iter().enumerate() {
        if _children(bound)?.is_some() && columns[index].is_empty() {
            columns[index] = _empty_array(binding.schema.field(index).data_type());
        }
    }
    Ok(columns)
}

/// py: `_project/project_arrow_result.py:831`
pub fn _checked_batch_usage(
    batch: &Carrier,
    binding: &ArrowResultBinding,
    producer: &Arc<ProducerResultBinding>,
    limits: &BatchLimits,
) -> Result<(i64, i64), Raise> {
    let (charge, retained, _) = _checked_batch_counts(batch, binding, producer, limits)?;
    Ok((charge, retained))
}

/// `sum(buffer.size for buffer in column.buffers() if buffer is not None)`: every buffer of the
/// array and its children.
pub fn retained(data: &ArrayData) -> i64 {
    let own: usize = data.nulls().map_or(0, |n| n.buffer().len())
        + data.buffers().iter().map(Buffer::len).sum::<usize>();
    own as i64 + data.child_data().iter().map(retained).sum::<i64>()
}

/// A record batch as PyArrow holds it (lead rulings R-W9-29 (2), R-W9-48 2b). A PyArrow slice
/// keeps every parent buffer whole and records an offset; an arrow-rs typed slice narrows its
/// value and offset buffers, but `ArrayData::slice` does not, so `retained` over each column's
/// window is the figure Python reads from `buffers()`. `validity` holds the bitmap bytes PyArrow
/// keeps that the window does not (arrow-rs's `build` drops a null buffer without a null; a
/// copy's window keeps the source's where it can): at every node, and at the nodes `_copy_batch`
/// copies (not a struct's).
#[derive(Clone, Debug)]
pub struct Carrier {
    pub batch: RecordBatch,
    pub window: Vec<ArrayData>,
    pub validity: (i64, i64),
}

impl From<&RecordBatch> for Carrier {
    fn from(batch: &RecordBatch) -> Self {
        let window = batch.columns().iter().map(|c| c.to_data()).collect();
        Self {
            batch: batch.clone(),
            window,
            validity: (0, 0),
        }
    }
}

impl From<RecordBatch> for Carrier {
    fn from(batch: RecordBatch) -> Self {
        Self::from(&batch)
    }
}

impl Carrier {
    /// `batch.slice(offset, length)`: the window keeps the parent's buffers.
    pub fn slice(&self, offset: usize, length: usize) -> Self {
        Self {
            batch: self.batch.slice(offset, length),
            window: self
                .window
                .iter()
                .map(|w| w.slice(offset, length))
                .collect(),
            validity: self.validity,
        }
    }

    /// `pa.concat_batches(parts)` given arrow-rs's `joined`: PyArrow allocates a validity bitmap
    /// at a node whenever a part's null count there is not known to be zero (a slice of a parent
    /// with nulls, even one without any); arrow-rs only when the result has a null.
    pub fn concatenated(joined: RecordBatch, parts: &[Carrier]) -> Self {
        fn allocated(joined: &ArrayData, parts: &[&ArrayData], copied: bool) -> i64 {
            let own = joined.nulls().is_none() && parts.iter().any(|p| p.nulls().is_some());
            let kept = !(copied && matches!(joined.data_type(), DataType::Struct(_)));
            let own = if own && kept {
                joined.len().div_ceil(8) as i64
            } else {
                0
            };
            let children = joined.child_data().iter().enumerate().map(|(i, child)| {
                let parts: Vec<_> = parts.iter().filter_map(|p| p.child_data().get(i)).collect();
                allocated(child, &parts, copied)
            });
            own + children.sum::<i64>()
        }
        let mut carrier = Self::from(joined);
        let column = |i: usize| -> Vec<&ArrayData> { parts.iter().map(|p| &p.window[i]).collect() };
        for (i, joined) in carrier.window.iter().enumerate() {
            carrier.validity.0 += allocated(joined, &column(i), false);
            carrier.validity.1 += allocated(joined, &column(i), true);
        }
        carrier
    }

    /// PyArrow's `sum(buffer.size for column in batch.columns for buffer in column.buffers())`.
    pub fn retained(&self) -> i64 {
        self.window.iter().map(retained).sum::<i64>() + self.validity.0
    }
}

/// The `ARROW_BATCH` refusal of a carrier Arrow rejects (`ArrowException`, `ValueError`,
/// `OverflowError` in Python).
fn invalid<T>(_: T) -> Raise {
    Raise::Result(ResultError::new("ARROW_BATCH"))
}

/// `array[position].as_py()` for the scalar types read through Python values.
fn py_value(array: &dyn Array, position: usize) -> Result<Value, Raise> {
    if array.is_null(position) {
        return Ok(Value::None);
    }
    Ok(match array.data_type() {
        DataType::Int8 => Value::Int(PyInt::from(i64::from(
            array.as_primitive::<Int8Type>().value(position),
        ))),
        DataType::Int16 => Value::Int(PyInt::from(i64::from(
            array.as_primitive::<Int16Type>().value(position),
        ))),
        DataType::Int32 => Value::Int(PyInt::from(i64::from(
            array.as_primitive::<Int32Type>().value(position),
        ))),
        DataType::Int64 => Value::Int(PyInt::from(
            array.as_primitive::<Int64Type>().value(position),
        )),
        DataType::Duration(TimeUnit::Microsecond) => Value::Int(PyInt::from(
            array
                .as_primitive::<DurationMicrosecondType>()
                .value(position),
        )),
        DataType::Boolean => Value::Bool(array.as_boolean().value(position)),
        DataType::Float64 => Value::Float(array.as_primitive::<Float64Type>().value(position)),
        DataType::Binary => Value::Bytes(array.as_binary::<i32>().value(position).to_vec()),
        DataType::Utf8 => Value::Str(PyStr::from(array.as_string::<i32>().value(position))),
        DataType::LargeUtf8 => Value::Str(PyStr::from(array.as_string::<i64>().value(position))),
        DataType::Date32 => {
            let days = array.as_primitive::<Date32Type>().value(position);
            Value::Date(epoch_date(i64::from(days)).ok_or_else(|| invalid(()))?)
        }
        DataType::Decimal128(_, scale) => decimal_value(
            &array
                .as_primitive::<Decimal128Type>()
                .value(position)
                .to_string(),
            *scale,
        ),
        DataType::Decimal256(_, scale) => decimal_value(
            &array
                .as_primitive::<Decimal256Type>()
                .value(position)
                .to_string(),
            *scale,
        ),
        _ => return fail("ARROW_BATCH"),
    })
}

/// pyarrow's `Decimal` of an unscaled integer: its digits at exponent `-scale`.
fn decimal_value(unscaled: &str, scale: i8) -> Value {
    let (negative, digits) = match unscaled.strip_prefix('-') {
        Some(digits) => (true, digits),
        None => (false, unscaled),
    };
    let value = PyDecimal::from_tuple(negative, digits, -i64::from(scale)).expect("ASCII digits");
    Value::Decimal(DecimalValue::Finite(value))
}

/// py: `_project/project_arrow_result.py:835`
/// Check the supplied carrier, not a rebuilt candidate or a checked flag; return its logical
/// allowance, retained bytes and referenced child rows. This proves bounded batch
/// correspondence, not EOF or whole-result completion.
pub fn _checked_batch_counts(
    carrier: &Carrier,
    binding: &ArrowResultBinding,
    producer: &Arc<ProducerResultBinding>,
    limits: &BatchLimits,
) -> Result<(i64, i64, i64), Raise> {
    let batch = &carrier.batch;
    verify_arrow_binding(binding, producer)?;
    let rows = batch.num_rows() as i64;
    _dimensions(batch.num_columns() as i64, rows, limits)?;
    _verify_schema(&batch.schema(), binding)?;
    // Identity comes only from batch.schema, never from a column's own type.
    _dimensions(_width(&producer.fields)?, rows, limits)?;
    let mut charge = _base_charge(binding, rows, limits)?;
    let limit = limits.bytes.min(8 * 1024 * 1024);
    let retained_bytes = carrier.retained();
    if retained_bytes > limit {
        return fail("LIMIT");
    }
    let checked = _validated_batch(batch, binding, producer)?;
    for column in &checked {
        column.to_data().validate_full().map_err(invalid)?;
        // Full validation in PyArrow also checks each decimal against its precision.
        match column.data_type() {
            DataType::Decimal128(precision, _) => column
                .as_primitive::<Decimal128Type>()
                .validate_decimal_precision(*precision)
                .map_err(invalid)?,
            DataType::Decimal256(precision, _) => column
                .as_primitive::<Decimal256Type>()
                .validate_decimal_precision(*precision)
                .map_err(invalid)?,
            _ => {}
        }
    }
    let widths = _text_widths(producer, &binding.text_offset_widths)?;
    let mut child_rows = 0;
    for (i, bound) in producer.fields.iter().enumerate() {
        let named = |error: Raise| error.of_column(&bound.field().label);
        let mut text_size = 0;
        let column = checked[i].as_ref();
        if let Some(children) = _children(bound)? {
            let leaves: Vec<_> = children.iter().map(|c| c.leaf()).collect();
            let count;
            (charge, count) =
                _nested_usage(column, bound, &leaves, charge, limit, child_rows).map_err(named)?;
            child_rows += count;
            continue;
        }
        let leaf = scalar(bound).leaf();
        if matches!(leaf.kind, "Timestamp" | "Instant" | "UUID") {
            _raw_values(column, &leaf).map_err(named)?;
            continue;
        }
        for position in 0..column.len() {
            let value = py_value(column, position)?;
            let value = owned(value, &leaf, true).map_err(named)?;
            if let Some(width) = widths[i] {
                let size = variable_size(&value, limit - charge)?;
                text_size += size;
                if text_size >= 1 << (width - 1) {
                    return fail("LIMIT");
                }
                charge += size;
            }
        }
    }
    Ok((charge, retained_bytes, child_rows))
}

/// py: `_project/project_arrow_result.py:895`
/// Check Timestamp or Instant ticks or UUID bytes at the array's own offset.
pub fn _raw_values(array: &dyn Array, bound: &Leaf<'_>) -> Result<(), Raise> {
    for position in 0..array.len() {
        if array.is_null(position) {
            _value(&Value::None, bound, true)?;
            continue;
        }
        let value = if matches!(bound.kind, "Timestamp" | "Instant") {
            let ticks = array
                .as_primitive_opt::<TimestampMicrosecondType>()
                .ok_or_else(|| invalid(()))?;
            Value::Int(PyInt::from(ticks.value(position)))
        } else {
            let bytes = array
                .as_fixed_size_binary_opt()
                .ok_or_else(|| invalid(()))?;
            Value::Bytes(bytes.value(position).to_vec())
        };
        _value(&value, bound, true)?;
    }
    Ok(())
}

/// py: `_project/project_arrow_result.py:923`
/// Check one supplied nested column after schema identity and full Arrow validation; return
/// the new charge and the referenced child rows.
pub fn _nested_usage(
    column: &dyn Array,
    bound: &Bound,
    children: &[Leaf<'_>],
    mut charge: i64,
    limit: i64,
    child_rows: i64,
) -> Result<(i64, i64), Raise> {
    let mut count = 0;
    let mut referenced = None;
    if !column.is_empty() {
        let list = column.as_list_opt::<i32>().ok_or_else(|| invalid(()))?;
        let offsets = list.offsets();
        if list.null_count() > 0 {
            for position in 0..list.len() {
                if list.is_null(position) {
                    if !bound.nullable() {
                        return fail("NULL");
                    }
                    // The canonical absent container owns an empty segment.
                    if offsets[position + 1] != offsets[position] {
                        return fail("ARROW_BATCH");
                    }
                }
            }
        }
        let first = offsets[0];
        count = i64::from(offsets[list.len()] - first);
        // Validation does not enforce the item's non-null flag.
        let slice = list.values().slice(first as usize, count as usize);
        if slice.null_count() > 0 {
            return fail("NULL");
        }
        referenced = Some(slice);
    }
    if child_rows + count > MAX_CHILD_ROWS {
        return fail("LIMIT");
    }
    charge += _child_charge(children, count)?;
    if charge > limit {
        return fail("LIMIT");
    }
    let Some(referenced) = referenced.filter(|_| count != 0) else {
        return Ok((charge, count));
    };
    let referenced = referenced.as_struct_opt().ok_or_else(|| invalid(()))?;
    for (k, child) in children.iter().enumerate() {
        let mut text_size = 0;
        let values = referenced.column(k).as_ref();
        if matches!(child.kind, "Timestamp" | "Instant" | "UUID") {
            _raw_values(values, child)?;
            continue;
        }
        for position in 0..values.len() {
            let value = owned(py_value(values, position)?, child, true)?;
            if let (true, Value::Str(text)) = (child.kind == "Text", &value) {
                let size = _text_bytes(text, limit - charge)?;
                text_size += size;
                if text_size >= 1 << 31 {
                    return fail("LIMIT");
                }
                charge += size;
            }
        }
    }
    Ok((charge, count))
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    /// A column that is built in runs is the array of all its values at once, and holds no more.
    #[test]
    fn a_column_built_in_runs_is_the_array_of_its_values() {
        let some = |n: i64, value: Value| if n % 7 == 3 { Value::None } else { value };
        let int = |n: i64| Value::Int(PyInt::from(n));
        // Runs end at 1,024 values and at 64 KiB of text; the longest text is a run of its own.
        let text = |n: i64| Value::Str(PyStr::from("é".repeat(n as usize * n as usize).as_str()));
        let columns: [(DataType, Vec<Value>); 6] = [
            (DataType::Int64, Vec::new()),
            (DataType::Int64, (0..1024).map(int).collect()),
            (
                DataType::Int64,
                (0..5000).map(|n| some(n, int(n))).collect(),
            ),
            (
                DataType::Boolean,
                (0..5001)
                    .map(|n| some(n, Value::Bool(n % 2 == 0)))
                    .collect(),
            ),
            (
                DataType::FixedSizeBinary(16),
                (0..2500)
                    .map(|n| some(n, Value::Bytes(vec![n as u8; 16])))
                    .collect(),
            ),
            (
                DataType::Utf8,
                (0..200).chain(0..20).map(|n| some(n, text(n))).collect(),
            ),
        ];
        for (kind, values) in columns {
            let field = Field::new("x", kind, true);
            let mut column = _Column::default();
            for value in &values {
                column.push(value.clone(), &field).expect("a value");
                assert!(column.held.len() <= HELD_VALUES);
            }
            let built = column.finish(&field).expect("an array");
            let whole = array_of(&values.iter().collect::<Vec<_>>(), &field).expect("an array");
            assert_eq!(&built, &whole, "{field}");
            assert_eq!(
                retained(&built.to_data()),
                retained(&whole.to_data()),
                "{field}"
            );
        }
    }
}
