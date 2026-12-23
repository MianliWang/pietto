//! Mirror of `pietto._project.project_compiled_schema` (`src/pietto/_project/project_compiled_schema.py`, 999 lines; Pietto 191f0eed).
//!
//! Closed data for compiled programs; decoding never grants execution authority.
//! Record values keep Python's equality (`True == 1`, `1 == 1.0`) and hashing.
#![allow(clippy::module_name_repetitions)]

use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::sync::LazyLock;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{Date, DateTime};
use pyvalue::json::{Key, Value as Json, dumps_canonical};
use pyvalue::json_read::{HookCost, Hooks};
use pyvalue::{PyInt, PyStr};
use sha2::{Digest, Sha256};

/// The marker of a query bundle's bytes.
pub const FORMAT: &str = "pietto.compiled-execution.v3";

/// py: `_project/project_compiled_schema.py:29`
pub const VERSIONS: [i64; 4] = [8, 1, 8, 1];

/// py: `_project/project_compiled_schema.py:30`
pub const MEMBERS: [&str; 5] = [
    "structure",
    "parameters",
    "targets",
    "obligations",
    "outputs",
];

/// py: `_project/project_compiled_schema.py:31`
pub const MAX_BYTES: usize = 32 * 1024 * 1024;
/// py: `_project/project_compiled_schema.py:32`
pub const MAX_VALUES: usize = 1 << 20;
/// py: `_project/project_compiled_schema.py:33`
pub const MAX_RECORDS: usize = 1 << 17;
/// py: `_project/project_compiled_schema.py:34`
pub const MAX_EDGES: usize = 1 << 19;
/// py: `_project/project_compiled_schema.py:35`
pub const MAX_DEPTH: usize = 32;
/// py: `_project/project_compiled_schema.py:36`
pub const MAX_EXPRESSION_DEPTH: usize = 256;
/// py: `_project/project_compiled_schema.py:37`
pub const MAX_FIELDS: usize = 512;
/// py: `_project/project_compiled_schema.py:38`
pub const MAX_TEXT_BYTES: usize = 1024 * 1024;
/// py: `_project/project_compiled_schema.py:39`
pub const CONTENT_DOMAIN: &[u8] = b"pietto.compiled-execution.content.v1\0";
/// The hash domain of a producer record.
pub const BUILD_DOMAIN: &[u8] = b"pietto.compiled-build.v2\0";

pub const FIELDS: &[(&str, &[&str])] = &[
    (
        "entry",
        &["declaration", "terminal", "exports", "requests", "retained"],
    ),
    ("target", &["family", "release", "contract", "profile"]),
    ("premise", &["position", "key", "scope", "value"]),
    (
        "expression_context",
        &[
            "owner",
            "kind",
            "position",
            "block_kind",
            "block_position",
            "fields",
        ],
    ),
    (
        "policy",
        &["literal_policy", "guarded", "refinement", "sources"],
    ),
    (
        "declaration",
        &[
            "module",
            "module_position",
            "position",
            "namespace",
            "kind",
            "label",
            "let",
        ],
    ),
    (
        "source",
        &["declaration", "namespace", "name", "fields", "family"],
    ),
    (
        "source_unique",
        &[
            "source",
            "shape",
            "position",
            "fields",
            "null_policy",
            "origin",
            "trust",
            "enforcement",
        ],
    ),
    (
        "field",
        &[
            "source", "ordinal", "label", "column", "logical", "physical", "decimal", "meaning",
        ],
    ),
    ("use", &["consumer", "producer", "ordinal", "ports"]),
    (
        "expression_block_use",
        &["operation", "consumer", "producer", "column"],
    ),
    ("capture_use", &["read", "ordinal", "ports"]),
    ("port", &["owner", "ordinal", "label", "source", "logical"]),
    ("literal", &["tag", "value", "site"]),
    ("null_literal", &["site"]),
    ("read", &["port", "use", "role"]),
    ("operation", &["operator", "operands", "logical", "site"]),
    (
        "site",
        &[
            "owner",
            "role",
            "ordinal",
            "ancestry",
            "disposition",
            "reason",
        ],
    ),
    ("slot", &["site", "literal", "tag"]),
    ("native_use", &["slot", "ordinal", "index", "physical"]),
    (
        "parameter",
        &[
            "declaration",
            "ordinal",
            "label",
            "tag",
            "nullable",
            "decimal",
        ],
    ),
    ("parameter_read", &["parameter"]),
    ("scan", &["owner", "use", "source", "outputs"]),
    (
        "row",
        &[
            "owner",
            "use",
            "input",
            "stage",
            "values",
            "predicate",
            "outputs",
            "layout",
        ],
    ),
    (
        "join",
        &[
            "owner",
            "ordinal",
            "kind",
            "law",
            "source_positions",
            "inputs",
            "equalities",
            "predicate",
            "outputs",
            "layout",
        ],
    ),
    ("join_value", &["owner", "input", "logical"]),
    ("join_equality", &["owner", "left", "right"]),
    (
        "any_filter",
        &["join", "location", "context", "context_location", "prefix"],
    ),
    (
        "any_value",
        &["read", "location", "context", "context_location", "prefix"],
    ),
    (
        "predicate_call",
        &[
            "owner",
            "role",
            "site",
            "ordinal",
            "template",
            "location",
            "root",
            "expression",
            "arguments",
            "equalities",
        ],
    ),
    (
        "predicate_argument",
        &[
            "call",
            "ordinal",
            "parameter",
            "shape",
            "binding",
            "use",
            "ports",
        ],
    ),
    (
        "aggregate",
        &[
            "owner", "use", "input", "mode", "risk_law", "keys", "values", "outputs", "layout",
        ],
    ),
    (
        "aggregate_value",
        &["function", "arguments", "order_by", "logical"],
    ),
    ("aggregate_order", &["value", "direction"]),
    (
        "window",
        &[
            "owner",
            "use",
            "input",
            "definitions",
            "values",
            "outputs",
            "layout",
        ],
    ),
    ("window_spec", &["partition", "ordering", "frame", "named"]),
    ("window_definition", &["ordinal", "label", "specification"]),
    (
        "window_value",
        &[
            "function",
            "arguments",
            "specification",
            "inputs",
            "selected",
            "logical",
        ],
    ),
    (
        "result",
        &[
            "owner",
            "input",
            "projection",
            "distinct",
            "ordering",
            "limit",
            "limit_literal",
            "outputs",
            "layout",
        ],
    ),
    (
        "set",
        &[
            "owner",
            "kind",
            "quantifier",
            "operands",
            "outputs",
            "layout",
        ],
    ),
    ("set_value", &["owner", "inputs", "logical"]),
    ("values", &["owner", "fields", "rows", "outputs", "layout"]),
    (
        "table_function",
        &[
            "owner",
            "function",
            "arguments",
            "fields",
            "outputs",
            "layout",
        ],
    ),
    (
        "unnest",
        &["owner", "position", "source", "fields", "outputs", "layout"],
    ),
    (
        "request",
        &["owner", "use", "scope", "unit", "path", "hop", "pairs"],
    ),
    ("match_use", &["owner", "position", "boundaries", "path"]),
    ("match_path", &["steps"]),
    (
        "match_step",
        &[
            "ordinal",
            "module",
            "module_position",
            "position",
            "source",
            "target",
        ],
    ),
    (
        "provider",
        &[
            "source",
            "provider",
            "version",
            "revision",
            "registry",
            "definition",
            "tokens",
            "role",
            "guarantee",
        ],
    ),
    (
        "requirement_origin",
        &[
            "subject",
            "role",
            "provenance",
            "owner",
            "location",
            "antecedents",
        ],
    ),
    (
        "requirement",
        &[
            "family",
            "subkind",
            "subject",
            "definition",
            "stages",
            "uses",
            "origin",
            "anchors",
        ],
    ),
    ("requirement_link", &["kind", "source", "target"]),
    (
        "output",
        &["ordinal", "label", "port", "logical", "meaning"],
    ),
];

static FIELD_INDEX: LazyLock<HashMap<&'static str, &'static [&'static str]>> =
    LazyLock::new(|| FIELDS.iter().copied().collect());

/// `FIELDS[kind]`, when `kind` is a production.
#[must_use]
pub fn fields_of(kind: &str) -> Option<&'static [&'static str]> {
    FIELD_INDEX.get(kind).copied()
}

/// py: `_project/project_compiled_schema.py:257` (`CompiledError(ValueError)`): `str(exc)` is the
/// category, such as `COMPILED_SCALAR`; no bundle or parameter content enters it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompiledError(pub String);

impl CompiledError {
    #[must_use]
    pub fn new(category: &str) -> Self {
        Self(category.to_owned())
    }
}

impl std::fmt::Display for CompiledError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// What a record helper raises: a `CompiledError`, or the Python exception a
/// malformed (unverified) record graph raises (`KeyError`, `ValueError`,
/// `TypeError`, `AttributeError`, `IndexError`), named by its class, or by its
/// class and message (`str(error)`) when the message is known.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SchemaError {
    Compiled(CompiledError),
    Python(&'static str),
    Raised(&'static str, &'static str),
}

impl From<CompiledError> for SchemaError {
    fn from(error: CompiledError) -> Self {
        Self::Compiled(error)
    }
}

fn compiled<T>(category: &str) -> Result<T, CompiledError> {
    Err(CompiledError::new(category))
}

/// py: `_project/project_compiled_schema.py:262`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Address {
    pub kind: String,
    pub position: i64,
}

impl Address {
    #[must_use]
    pub fn new(kind: &str, position: i64) -> Self {
        Self {
            kind: kind.to_owned(),
            position,
        }
    }
}

/// A `Scalar` payload: `bool | int | float | str`; a Date or Timestamp is its `isoformat` text.
#[derive(Debug, Clone)]
pub enum ScalarValue {
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
}

/// py: `_project/project_compiled_schema.py:268`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Scalar {
    pub tag: String,
    pub value: ScalarValue,
}

/// One record value: `None`, `bool`, `int`, `str`, an [`Address`], a [`Scalar`] or a tuple.
#[derive(Debug, Clone)]
pub enum Value {
    None,
    Bool(bool),
    Int(i64),
    Str(String),
    /// A `str` that names a source path, which may hold a lone surrogate; equal to the `Str`
    /// of the same text.
    Path(PyStr),
    Address(Address),
    Scalar(Scalar),
    Tuple(Vec<Value>),
}

/// A Python number's value for `==` and `hash`.
#[derive(Clone, Copy)]
enum Number {
    Int(i64),
    Float(f64),
}

fn numbers_equal(left: Number, right: Number) -> bool {
    match (left, right) {
        (Number::Int(a), Number::Int(b)) => a == b,
        (Number::Float(a), Number::Float(b)) => a == b,
        (Number::Int(i), Number::Float(f)) | (Number::Float(f), Number::Int(i)) => {
            // shortcut: i64 -> f64 is exact below 2**53; scalars past it never meet floats.
            f.fract() == 0.0 && f == i as f64 && f as i64 == i
        }
    }
}

fn hash_number<H: Hasher>(number: Number, state: &mut H) {
    match number {
        Number::Int(i) => i.hash(state),
        Number::Float(f) if f.fract() == 0.0 && f.is_finite() && f.abs() < 9.2e18 => {
            (f as i64).hash(state);
        }
        Number::Float(f) => f.to_bits().hash(state),
    }
}

impl ScalarValue {
    fn number(&self) -> Option<Number> {
        match self {
            Self::Bool(b) => Some(Number::Int(i64::from(*b))),
            Self::Int(i) => Some(Number::Int(*i)),
            Self::Float(f) => Some(Number::Float(*f)),
            Self::Str(_) => None,
        }
    }
}

impl PartialEq for ScalarValue {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Str(a), Self::Str(b)) => a == b,
            _ => match (self.number(), other.number()) {
                (Some(a), Some(b)) => numbers_equal(a, b),
                _ => false,
            },
        }
    }
}
impl Eq for ScalarValue {}

impl Hash for ScalarValue {
    fn hash<H: Hasher>(&self, state: &mut H) {
        match (self, self.number()) {
            (Self::Str(s), _) => s.hash(state),
            (_, Some(n)) => hash_number(n, state),
            _ => {}
        }
    }
}

impl Value {
    fn number(&self) -> Option<Number> {
        match self {
            Self::Bool(b) => Some(Number::Int(i64::from(*b))),
            Self::Int(i) => Some(Number::Int(*i)),
            _ => None,
        }
    }

    /// The address, when this value is one (`type(value) is Address`).
    #[must_use]
    pub fn address(&self) -> Option<&Address> {
        match self {
            Self::Address(a) => Some(a),
            _ => None,
        }
    }

    /// `value.kind`: an `AttributeError` unless this value is an address.
    pub fn kind(&self) -> Result<&str, SchemaError> {
        self.address()
            .map(|a| a.kind.as_str())
            .ok_or(SchemaError::Python("AttributeError"))
    }

    /// The items, when this value is a tuple.
    #[must_use]
    pub fn tuple(&self) -> Option<&[Value]> {
        match self {
            Self::Tuple(items) => Some(items),
            _ => None,
        }
    }

    /// Whether this value equals a tuple of strings (`value == ("scalar", "scalar")`).
    #[must_use]
    pub fn is_pair(&self, first: &str, second: &str) -> bool {
        matches!(self.tuple(), Some([Self::Str(a), Self::Str(b)]) if a == first && b == second)
    }

    /// `value is None`.
    #[must_use]
    pub fn is_none(&self) -> bool {
        matches!(self, Self::None)
    }

    /// A text value.
    #[must_use]
    pub fn str(text: &str) -> Self {
        Self::Str(text.to_owned())
    }
}

impl PartialEq for Value {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::None, Self::None) => true,
            (Self::Str(a), Self::Str(b)) => a == b,
            (Self::Path(a), Self::Path(b)) => a == b,
            (Self::Str(a), Self::Path(b)) | (Self::Path(b), Self::Str(a)) => *b == a.as_str(),
            (Self::Address(a), Self::Address(b)) => a == b,
            (Self::Scalar(a), Self::Scalar(b)) => a == b,
            (Self::Tuple(a), Self::Tuple(b)) => a == b,
            _ => match (self.number(), other.number()) {
                (Some(a), Some(b)) => numbers_equal(a, b),
                _ => false,
            },
        }
    }
}
impl Eq for Value {}

impl Hash for Value {
    fn hash<H: Hasher>(&self, state: &mut H) {
        match self {
            Self::None => 0u8.hash(state),
            Self::Bool(_) | Self::Int(_) => {
                if let Some(n) = self.number() {
                    hash_number(n, state);
                }
            }
            Self::Str(s) => s.hash(state),
            Self::Path(p) => match p.as_str() {
                Some(s) => s.hash(state),
                None => p.hash(state),
            },
            Self::Address(a) => a.hash(state),
            Self::Scalar(s) => s.hash(state),
            Self::Tuple(items) => items.hash(state),
        }
    }
}

impl From<Address> for Value {
    fn from(address: Address) -> Self {
        Self::Address(address)
    }
}

/// py: `_project/project_compiled_schema.py:274`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Record {
    pub address: Address,
    pub values: Vec<Value>,
}

impl Record {
    /// py: line 278: `self.values[FIELDS[self.address.kind].index(name)]`.
    pub fn get(&self, name: &str) -> Result<&Value, SchemaError> {
        fields_of(&self.address.kind)
            .and_then(|fields| fields.iter().position(|f| *f == name))
            .ok_or(SchemaError::Python("ValueError"))
            .and_then(|i| self.values.get(i).ok_or(SchemaError::Python("IndexError")))
    }
}

/// py: `_project/project_compiled_schema.py:283`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Description {
    pub compatibility: Vec<Value>,
    pub query: Address,
    pub members: Vec<(String, Vec<Record>)>,
}

impl Description {
    /// py: line 290
    pub fn records(&self) -> impl Iterator<Item = &Record> {
        self.members.iter().flat_map(|(_, records)| records)
    }
}

/// The `records` dict the verifiers build: address to record, in description order.
pub type Records = IndexMap<Address, Record>;

/// `records[value]`: a `KeyError` unless `value` is the address of a record.
pub fn at<'a>(records: &'a Records, value: &Value) -> Result<&'a Record, SchemaError> {
    value
        .address()
        .and_then(|a| records.get(a))
        .ok_or(SchemaError::Python("KeyError"))
}

/// `value_valid(tag, value, "mysql")` of `project_sql_emission_parameters` over a scalar's
/// `bool | int | float | str` payload: a Decimal or UUID never has such a payload, and a Rust
/// `str` always encodes. The text of a Date or Timestamp constant is its one `isoformat`
/// spelling; the range of the civil value is checked where the value is read.
#[doc(hidden)] // public only for pietto-plan's cross-check against `value_valid`
pub fn scalar_valid(tag: &str, value: &ScalarValue) -> bool {
    match (tag, value) {
        ("Bool", ScalarValue::Bool(_))
        | ("Int", ScalarValue::Int(_))
        | ("Text", ScalarValue::Str(_)) => true,
        ("Date", ScalarValue::Str(text)) => Date::from_isoformat(text).is_some(),
        ("Timestamp", ScalarValue::Str(text)) => DateTime::from_isoformat(text).is_some(),
        ("Float", ScalarValue::Float(f)) => f.is_finite(),
        _ => false,
    }
}

/// py: `_project/project_compiled_schema.py:294`
pub fn scalar_wire(value: &Scalar) -> Result<Json, CompiledError> {
    if !scalar_valid(&value.tag, &value.value) {
        return compiled("COMPILED_SCALAR");
    }
    let payload = match &value.value {
        ScalarValue::Int(i) => Json::Str(PyStr::from(i.to_string())),
        ScalarValue::Float(f) => Json::Str(PyStr::from(pyvalue::float::hex(*f))),
        ScalarValue::Bool(b) => Json::Bool(*b),
        ScalarValue::Str(s) => Json::Str(PyStr::from(s.as_str())),
    };
    Ok(Json::Array(vec![
        Json::Str(PyStr::from(value.tag.as_str())),
        payload,
    ]))
}

fn json_str(value: &Json) -> Option<&str> {
    match value {
        Json::Str(s) => s.as_str(),
        _ => None,
    }
}

/// `int(text)` then `str(parsed) == text`: exactly the canonical decimal spellings.
fn canonical_int(text: &str) -> Option<i64> {
    let digits = text.strip_prefix('-').unwrap_or(text);
    let canonical = !digits.is_empty()
        && digits.bytes().all(|b| b.is_ascii_digit())
        && (digits == "0" || !digits.starts_with('0'))
        && text != "-0";
    if canonical { text.parse().ok() } else { None }
}

/// py: `_project/project_compiled_schema.py:307`
pub fn scalar_read(value: &Json) -> Result<Scalar, CompiledError> {
    let Json::Array(items) = value else {
        return compiled("COMPILED_SCALAR");
    };
    let [Json::Str(tag), payload] = items.as_slice() else {
        return compiled("COMPILED_SCALAR");
    };
    let tag = tag
        .as_str()
        .ok_or_else(|| CompiledError::new("COMPILED_SCALAR"))?;
    let parsed = match tag {
        "Int" => {
            let text = json_str(payload).filter(|t| t.chars().count() <= 20);
            // A canonical spelling past i64 fails `value_valid` in `scalar_wire`.
            ScalarValue::Int(
                text.and_then(canonical_int)
                    .ok_or_else(|| CompiledError::new("COMPILED_SCALAR"))?,
            )
        }
        "Float" => {
            let Some(text) = json_str(payload).filter(|t| t.chars().count() <= 32) else {
                return compiled("COMPILED_SCALAR");
            };
            let parsed = pyvalue::float::fromhex(&PyStr::from(text))
                .map_err(|_| CompiledError::new("COMPILED_SCALAR"))?;
            if !parsed.is_finite() || pyvalue::float::hex(parsed) != text {
                return compiled("COMPILED_SCALAR");
            }
            ScalarValue::Float(parsed)
        }
        _ => match payload {
            Json::Bool(b) => ScalarValue::Bool(*b),
            Json::Str(s) => ScalarValue::Str(
                s.as_str()
                    .ok_or_else(|| CompiledError::new("COMPILED_SCALAR"))?
                    .to_owned(),
            ),
            // Any other payload type fails `value_valid` for every tag.
            _ => return compiled("COMPILED_SCALAR"),
        },
    };
    let result = Scalar {
        tag: tag.to_owned(),
        value: parsed,
    };
    if scalar_wire(&result)? != *value {
        return compiled("COMPILED_SCALAR");
    }
    Ok(result)
}

/// py: `_project/project_compiled_schema.py:334`
pub fn address_read(value: &[Json]) -> Result<Address, CompiledError> {
    if let [Json::Str(kind), Json::Int(position)] = value
        && let Some(kind) = kind.as_str().filter(|k| fields_of(k).is_some())
        && let Some(position) = int_of(position)
        && (0..MAX_RECORDS as i64).contains(&position)
    {
        return Ok(Address::new(kind, position));
    }
    compiled("COMPILED_ADDRESS")
}

fn json_int(value: i64) -> Json {
    Json::Int(PyInt::from(value))
}

/// py: `_project/project_compiled_schema.py:347`
pub fn _wire(value: &Value) -> Result<Json, CompiledError> {
    Ok(match value {
        Value::Address(a) => Json::Object(vec![(
            Key::Str(PyStr::from("ref")),
            Json::Array(vec![
                Json::Str(PyStr::from(a.kind.as_str())),
                json_int(a.position),
            ]),
        )]),
        Value::Scalar(s) => Json::Object(vec![(Key::Str(PyStr::from("scalar")), scalar_wire(s)?)]),
        Value::Tuple(items) => Json::Array(items.iter().map(_wire).collect::<Result<_, _>>()?),
        Value::None => Json::Null,
        Value::Bool(b) => Json::Bool(*b),
        Value::Int(i) => json_int(*i),
        Value::Str(s) => Json::Str(PyStr::from(s.as_str())),
        Value::Path(p) => Json::Str(p.clone()),
    })
}

/// py: `_project/project_compiled_schema.py:359`
pub fn _read(value: &Json) -> Result<Value, CompiledError> {
    Ok(match value {
        Json::Object(pairs) => match pairs.as_slice() {
            [(Key::Str(key), Json::Array(items))] if key.as_str() == Some("ref") => {
                Value::Address(address_read(items)?)
            }
            [(Key::Str(key), _)] if key.as_str() == Some("ref") => {
                return compiled("COMPILED_ADDRESS");
            }
            [(Key::Str(key), inner)] if key.as_str() == Some("scalar") => {
                Value::Scalar(scalar_read(inner)?)
            }
            _ => return compiled("COMPILED_VALUE"),
        },
        Json::Array(items) => Value::Tuple(items.iter().map(_read).collect::<Result<_, _>>()?),
        Json::Null => Value::None,
        Json::Bool(b) => Value::Bool(*b),
        // `_integer` already bounded every decoded int to i64.
        Json::Int(i) => {
            Value::Int(int_of(i).ok_or_else(|| CompiledError::new("COMPILED_INTEGER"))?)
        }
        Json::Str(s) => Value::Str(
            s.as_str()
                .ok_or_else(|| CompiledError::new("COMPILED_JSON"))?
                .to_owned(),
        ),
        Json::Float(_) => return compiled("COMPILED_VALUE"),
    })
}

/// Remove the quoted spans exactly as `_QUOTED.sub(b"", raw)` does: a backslash escapes any next
/// byte and an unterminated tail stays quoted.
fn unquoted(raw: &[u8]) -> Vec<u8> {
    let (mut out, mut quoted, mut escaped) = (Vec::with_capacity(raw.len()), false, false);
    for &byte in raw {
        if quoted {
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == b'"' {
                quoted = false;
            }
        } else if byte == b'"' {
            quoted = true;
        } else {
            out.push(byte);
        }
    }
    out
}

/// py: `_project/project_compiled_schema.py:434`: whether no array or object of JSON bytes nests
/// deeper than `bound`, counting brackets outside quoted spans without recursion.
#[must_use]
pub fn nests_within(raw: &[u8], bound: i64) -> bool {
    let opening = raw.iter().filter(|&&b| b == b'[' || b == b'{').count();
    if i64::try_from(opening).unwrap_or(i64::MAX) <= bound {
        return true;
    }
    // `max(accumulate(steps), default=0)` over the unquoted brackets' +1/-1 steps.
    let (mut depth, mut deepest) = (0i64, None::<i64>);
    for byte in unquoted(raw) {
        match byte {
            b'[' | b'{' => depth += 1,
            b']' | b'}' => depth -= 1,
            _ => continue,
        }
        deepest = Some(deepest.map_or(depth, |d| d.max(depth)));
    }
    deepest.unwrap_or(0) <= bound
}

/// py: `_project/project_compiled_schema.py:490`: the same finite JSON boundary for a query bundle
/// and embedded contracts.
pub fn json_value(raw: &[u8]) -> Result<Json, CompiledError> {
    if raw.is_empty() || raw.len() > MAX_BYTES {
        return compiled("COMPILED_BYTE_LIMIT");
    }
    if !nests_within(raw, MAX_DEPTH as i64) {
        return compiled("COMPILED_DEPTH_LIMIT");
    }
    let text = std::str::from_utf8(raw).map_err(|_| CompiledError::new("COMPILED_JSON"))?;
    // A hook's CompiledError passes through `json.loads` unchanged.
    let raised: std::cell::Cell<Option<&'static str>> = std::cell::Cell::new(None);
    let fail = |category: &'static str| {
        raised.set(Some(category));
        Err(pyvalue::PyError {
            kind: pyvalue::PyErrorKind::ValueError,
            message: category.to_owned(),
        })
    };
    let mut hooks = Hooks {
        parse_float: Box::new(|_| fail("COMPILED_NUMBER")),
        parse_constant: Box::new(|_| fail("COMPILED_NUMBER")),
        parse_int: Box::new(|t| {
            if t.chars().count() > 20 {
                return fail("COMPILED_INTEGER");
            }
            match t.parse::<i64>() {
                Ok(v) => Ok(Json::Int(PyInt::from(v))),
                Err(_) => fail("COMPILED_INTEGER"),
            }
        }),
        object_pairs_hook: Some(Box::new(|pairs: Vec<(PyStr, Json)>| {
            let mut seen = HashSet::with_capacity(pairs.len());
            let mut out = Vec::with_capacity(pairs.len());
            for (key, value) in pairs {
                if !seen.insert(key.clone()) {
                    return fail("COMPILED_DUPLICATE_KEY");
                }
                out.push((Key::Str(key), value));
            }
            Ok(Json::Object(out))
        })),
        costs: [HookCost::PythonFunction; 4],
    };
    let loaded = pyvalue::json_read::loads(&PyStr::from(text), &mut hooks);
    drop(hooks);
    let value = match (loaded, raised.get()) {
        (_, Some(category)) => return compiled(category),
        (Err(_), None) => return compiled("COMPILED_JSON"),
        (Ok(value), None) => value,
    };
    // Keys first, then values, as `pending.extend(item.keys())` then `.extend(item.values())`.
    enum Item<'a> {
        Key(&'a PyStr),
        Json(&'a Json),
    }
    let mut pending = vec![Item::Json(&value)];
    let mut count = 0usize;
    while let Some(item) = pending.pop() {
        count += 1;
        if count > MAX_VALUES {
            return compiled("COMPILED_VALUE_LIMIT");
        }
        match item {
            Item::Key(s) | Item::Json(Json::Str(s)) => {
                // `len(item.encode("utf-8"))`: a lone surrogate raises UnicodeEncodeError.
                if s.has_surrogates() {
                    return compiled("COMPILED_JSON");
                }
                if s.as_surrogatepass_bytes().len() > MAX_TEXT_BYTES {
                    return compiled("COMPILED_TEXT_LIMIT");
                }
            }
            Item::Json(Json::Object(pairs)) => {
                pending.extend(pairs.iter().filter_map(|(k, _)| match k {
                    Key::Str(s) => Some(Item::Key(s)),
                    _ => None,
                }));
                pending.extend(pairs.iter().map(|(_, v)| Item::Json(v)));
            }
            Item::Json(Json::Array(items)) => pending.extend(items.iter().map(Item::Json)),
            Item::Json(_) => {}
        }
    }
    Ok(value)
}

fn int_of(value: &PyInt) -> Option<i64> {
    value.decimal_unlimited().parse().ok()
}

/// The values of an object with exactly the members `names`, in their order.
fn members_of<'a, const N: usize>(value: &'a Json, names: &[&str; N]) -> Option<[&'a Json; N]> {
    let Json::Object(pairs) = value else {
        return None;
    };
    let named = pairs.len() == N
        && (pairs.iter().zip(names))
            .all(|((key, _), name)| matches!(key, Key::Str(key) if key.as_str() == Some(name)));
    let values: Vec<&Json> = pairs.iter().filter(|_| named).map(|(_, v)| v).collect();
    values.try_into().ok()
}

/// Q17: all that a compiled query is a function of, with the installed code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompileInputs {
    /// The path and source text of each module in the query's import closure, in path order.
    pub modules: Vec<(PyStr, String)>,
    /// The constants of those modules that `--set` gave a value, in module and name order: the
    /// module, the name and the text of the value.
    pub constants: Vec<(PyStr, String, String)>,
    /// The emission contract trimmed to what the query reads, as canonical JSON.
    pub contract: Vec<u8>,
    pub module: PyStr,
    pub kind: String,
    pub name: PyStr,
    pub dialect: String,
    pub literal_policy: String,
}

impl CompileInputs {
    /// The canonical JSON of the inputs, with the code identity that compiles them.
    ///
    /// # Errors
    /// `bundle_inputs_unrepresentable` for inputs that [`Self::decode`] would refuse.
    pub fn encode(&self, compatibility: &str) -> Result<Vec<u8>, CompiledError> {
        let unrepresentable = || CompiledError::new("bundle_inputs_unrepresentable");
        let text = |text: &str| Json::Str(PyStr::from(text));
        let object = |members: Vec<(&str, Json)>| {
            Json::Object(
                (members.into_iter())
                    .map(|(key, value)| (Key::Str(PyStr::from(key)), value))
                    .collect(),
            )
        };
        let modules = (self.modules.iter())
            .map(|(path, source)| {
                let constants: Vec<Json> = (self.constants.iter())
                    .filter(|(module, _, _)| module == path)
                    .map(|(_, name, value)| {
                        object(vec![("name", text(name)), ("value", text(value))])
                    })
                    .collect();
                let mut members = vec![("path", Json::Str(path.clone())), ("source", text(source))];
                if !constants.is_empty() {
                    members.insert(0, ("constants", Json::Array(constants)));
                }
                object(members)
            })
            .collect();
        let document = object(vec![
            ("compatibility", text(compatibility)),
            (
                "contract",
                json_value(&self.contract).map_err(|_| unrepresentable())?,
            ),
            ("dialect", text(&self.dialect)),
            ("format", text(FORMAT)),
            ("literal_policy", text(&self.literal_policy)),
            ("modules", Json::Array(modules)),
            (
                "query",
                object(vec![
                    ("kind", text(&self.kind)),
                    ("module", Json::Str(self.module.clone())),
                    ("name", Json::Str(self.name.clone())),
                ]),
            ),
        ]);
        let raw = dumps_canonical(&document).map_err(|_| unrepresentable())?;
        match Self::decode(&raw) {
            Ok((inputs, _)) if inputs == *self => Ok(raw),
            _ => Err(unrepresentable()),
        }
    }

    /// The inputs that a query bundle's bytes hold and the code identity they name.
    ///
    /// # Errors
    /// `bundle_format_mismatch` for any bytes that [`Self::encode`] does not write.
    pub fn decode(raw: &[u8]) -> Result<(Self, String), CompiledError> {
        Self::read(raw).ok_or_else(|| CompiledError::new("bundle_format_mismatch"))
    }

    fn read(raw: &[u8]) -> Option<(Self, String)> {
        let value = json_value(raw).ok()?;
        let owned = |value: &Json| json_str(value).map(str::to_owned);
        let path = |value: &Json| owned(value).map(PyStr::from);
        let [
            compatibility,
            contract @ Json::Object(_),
            dialect,
            format,
            literal_policy,
            Json::Array(modules),
            query,
        ] = members_of(
            &value,
            &[
                "compatibility",
                "contract",
                "dialect",
                "format",
                "literal_policy",
                "modules",
                "query",
            ],
        )?
        else {
            return None;
        };
        let mut constants = Vec::new();
        let modules = (modules.iter())
            .map(|module| {
                let (at, source) = match members_of(module, &["path", "source"]) {
                    Some([at, source]) => (at, source),
                    None => {
                        let [Json::Array(set), at, source] =
                            members_of(module, &["constants", "path", "source"])?
                        else {
                            return None;
                        };
                        let first = constants.len();
                        for constant in set {
                            let [name, value] = members_of(constant, &["name", "value"])?;
                            constants.push((path(at)?, owned(name)?, owned(value)?));
                        }
                        let set = constants.get(first..)?;
                        if set.is_empty() || !set.is_sorted_by(|left, right| left.1 < right.1) {
                            return None;
                        }
                        (at, source)
                    }
                };
                Some((path(at)?, owned(source)?))
            })
            .collect::<Option<Vec<_>>>()?;
        let [kind, module, name] = members_of(query, &["kind", "module", "name"])?;
        let inputs = Self {
            modules,
            constants,
            contract: dumps_canonical(contract).ok()?,
            module: path(module)?,
            kind: owned(kind)?,
            name: path(name)?,
            dialect: owned(dialect)?,
            literal_policy: owned(literal_policy)?,
        };
        // One text for one set of inputs, so the producer names exactly one.
        (json_str(format) == Some(FORMAT)
            && matches!(inputs.kind.as_str(), "table" | "query")
            && matches!(inputs.dialect.as_str(), "postgres" | "mysql")
            && matches!(inputs.literal_policy.as_str(), "preserve" | "bind-safe")
            && inputs.modules.windows(2).all(|pair| pair[0].0 < pair[1].0)
            && dumps_canonical(&value).ok()? == raw)
            .then_some((inputs, owned(compatibility)?))
    }
}

/// A query bundle: the bytes and the three records a caller accepts them by.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct QueryBundle {
    pub payload: Vec<u8>,
    pub pin: String,
    pub producer: String,
    pub compatibility: String,
}

impl QueryBundle {
    /// The bundle of `inputs`, compiled by the code that `compatibility` names.
    ///
    /// # Errors
    /// [`CompileInputs::encode`]'s.
    pub fn new(inputs: &CompileInputs, compatibility: &str) -> Result<Self, CompiledError> {
        let payload = inputs.encode(compatibility)?;
        Ok(Self {
            pin: content_pin(&payload),
            producer: producer(&payload),
            compatibility: compatibility.to_owned(),
            payload,
        })
    }

    /// py: `execution/_query.py:167`
    #[must_use]
    pub fn __repr__(&self) -> String {
        let r = |s: &str| pyvalue::repr::repr_str(&PyStr::from(s));
        format!(
            "QueryBundle(payload=<{} bytes>, pin={}, producer={}, compatibility={})",
            self.payload.len(),
            r(&self.pin),
            r(&self.producer),
            r(&self.compatibility)
        )
    }
}

fn digest(parts: &[&[u8]]) -> String {
    let mut hasher = Sha256::new();
    for part in parts {
        hasher.update(part);
    }
    (hasher.finalize().iter())
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// py: `_project/project_compiled_schema.py:581`
#[must_use]
pub fn content_pin(raw: &[u8]) -> String {
    digest(&[CONTENT_DOMAIN, &(raw.len() as u64).to_be_bytes(), raw])
}

/// The producer record of a query bundle's bytes: the inputs and the code they were compiled from.
#[must_use]
pub fn producer(raw: &[u8]) -> String {
    digest(&[BUILD_DOMAIN, raw])
}

/// py: `_project/project_compiled_schema.py:588`: the exact `declaration` record values of one
/// live relation owner, from its `identity.module_path`, `module_position`,
/// `declaration_position`, `identity.namespace.value`, `identity.declaration_kind.value`,
/// `identity.declared_name` and `let_position`.
#[must_use]
pub fn declaration_values(
    module_path: &PyStr,
    module_position: i64,
    declaration_position: i64,
    namespace: &str,
    declaration_kind: &str,
    declared_name: &str,
    let_position: Option<i64>,
) -> Vec<Value> {
    vec![
        Value::Path(module_path.clone()),
        Value::Int(module_position),
        Value::Int(declaration_position),
        Value::str(namespace),
        Value::str(declaration_kind),
        Value::str(declared_name),
        let_position.map_or(Value::None, Value::Int),
    ]
}

/// py: `_project/project_compiled_schema.py:602`
pub const _SCALAR_CONTAINERS: [&str; 5] = [
    "operation",
    "aggregate_value",
    "window_value",
    "join_value",
    "set_value",
];

/// py: `_project/project_compiled_schema.py:607`: operations reachable from one relation's own
/// values, never across uses.
pub fn executed_operations(
    records: &Records,
    relation: &Value,
) -> Result<HashSet<Address>, SchemaError> {
    let (mut found, mut seen) = (HashSet::new(), HashSet::new());
    let mut pending: Vec<&Value> = at(records, relation)?.values.iter().collect();
    while let Some(value) = pending.pop() {
        if let Value::Tuple(items) = value {
            pending.extend(items);
            continue;
        }
        let Some(address) = value.address() else {
            continue;
        };
        if seen.contains(address) || !_SCALAR_CONTAINERS.contains(&address.kind.as_str()) {
            continue;
        }
        seen.insert(address.clone());
        if address.kind == "operation" {
            found.insert(address.clone());
        }
        pending.extend(&at(records, value)?.values);
    }
    Ok(found)
}

/// py: `_project/project_compiled_schema.py:631`
pub const BLOCK_READ_OPERATORS: [(&str, &str); 4] = [
    ("exists", "exists"),
    ("scalar", "scalar"),
    ("relation_membership", "in"),
    ("relation_membership", "not_in"),
];
/// py: `_project/project_compiled_schema.py:640`
pub const COLLECT_OPERATOR: (&str, &str) = ("collect", "collect");
/// py: `_project/project_compiled_schema.py:642`
pub const NOW_OPERATOR: (&str, &str) = ("scalar_call", "now");

fn kind_is(record: &Record, kind: &str) -> bool {
    record.address.kind == kind
}

/// py: `_project/project_compiled_schema.py:645`: the producer output a scalar read operation
/// reads through its block use.
pub fn scalar_read_port(
    records: &Records,
    operation: &Value,
) -> Result<Option<Address>, SchemaError> {
    let mut uses = Vec::new();
    for r in records.values() {
        if kind_is(r, "expression_block_use") && r.get("operation")? == operation {
            uses.push(r);
        }
    }
    if uses.len() != 1
        || !at(records, operation)?
            .get("operator")?
            .is_pair("scalar", "scalar")
    {
        return Ok(None);
    }
    let (producer, column) = (uses[0].get("producer")?, uses[0].get("column")?);
    let mut ports = Vec::new();
    for r in records.values() {
        if kind_is(r, "port") && r.get("owner")? == producer && r.get("ordinal")? == column {
            ports.push(&r.address);
        }
    }
    Ok(match (ports.as_slice(), column) {
        ([port], Value::Int(_)) => Some((*port).clone()),
        _ => None,
    })
}

/// py: `_project/project_compiled_schema.py:669`: a unit's layout position; an inline let's units
/// have none.
pub fn unit_position(record: &Record) -> Result<&Value, SchemaError> {
    match record.get("layout")? {
        Value::Tuple(layout) if layout.len() == 5 => Ok(&layout[4]),
        _ => Err(CompiledError::new("COMPILED_LAYOUT").into()),
    }
}

/// py: `reads_inline_limit`: whether a unit reads an inline (capturing) let's unit with a
/// `limit`, itself or through the units it uses or reads as a block: such a `limit` may pick
/// other tied rows in each read that MySQL merges a CTE into.
pub fn reads_inline_limit(records: &Records, unit: &Value) -> Result<bool, SchemaError> {
    let mut pending = vec![unit.clone()];
    let mut seen: HashSet<Value> = HashSet::new();
    while let Some(current) = pending.pop() {
        if !seen.insert(current.clone()) {
            continue;
        }
        let record = at(records, &current)?;
        if current.kind()? == "result"
            && !record.get("limit_literal")?.is_none()
            && unit_position(record)?.is_none()
        {
            return Ok(true);
        }
        for r in records.values() {
            if (kind_is(r, "use") || kind_is(r, "expression_block_use"))
                && *r.get("consumer")? == current
            {
                pending.push(r.get("producer")?.clone());
            }
        }
    }
    Ok(false)
}

/// py: `_project/project_compiled_schema.py:677`: the inline let units one capturing read
/// renders, outermost first.
pub fn inline_units(records: &Records, block_use: &Value) -> Result<Vec<Address>, SchemaError> {
    let mut chain: Vec<Address> = Vec::new();
    let mut current = at(records, block_use)?.get("producer")?.clone();
    while fields_of(current.kind()?)
        .ok_or(SchemaError::Python("KeyError"))?
        .contains(&"layout")
        && unit_position(at(records, &current)?)?.is_none()
    {
        let mut producers = Vec::new();
        for r in records.values() {
            if kind_is(r, "use") && *r.get("consumer")? == current {
                producers.push(r.get("producer")?);
            }
        }
        let address = current
            .address()
            .cloned()
            .ok_or(SchemaError::Python("AttributeError"))?;
        if chain.contains(&address) || producers.len() != 1 {
            return Err(CompiledError::new("COMPILED_INLINE_CHAIN").into());
        }
        chain.push(address);
        current = producers[0].clone();
    }
    Ok(chain)
}

/// py: `_project/project_compiled_schema.py:694`: the row bindings of one use's ports, each in
/// port order.
pub fn row_bindings(records: &Records, r#use: &Address) -> Result<Vec<Vec<Address>>, SchemaError> {
    let use_value = Value::Address(r#use.clone());
    if r#use.kind == "expression_block_use" {
        let producer = at(records, &use_value)?.get("producer")?;
        let mut ports = Vec::new();
        for (address, record) in records {
            if address.kind != "port" {
                continue;
            }
            if record.address != *address {
                return Err(CompiledError::new("COMPILED_ROW_BINDING_PORT").into());
            }
            if record.get("owner")? == producer {
                ports.push(address.clone());
            }
        }
        return Ok(vec![ports]);
    }
    let owner = at(records, at(records, &use_value)?.get("consumer")?)?.get("owner")?;
    let mut groups: IndexMap<Value, IndexMap<Address, Address>> = IndexMap::new();
    let ports = at(records, &use_value)?
        .get("ports")?
        .tuple()
        .ok_or(SchemaError::Python("TypeError"))?;
    for port in ports {
        let (binding, chain) = _carried(records, owner, port)?;
        if let Some(last) = chain.last() {
            let port = port
                .address()
                .cloned()
                .ok_or(SchemaError::Python("KeyError"))?;
            groups
                .entry(binding)
                .or_default()
                .entry(last.address.clone())
                .or_insert(port);
        }
    }
    Ok(groups
        .into_values()
        .map(|ports| ports.into_values().collect())
        .collect())
}

/// py: `_project/project_compiled_schema.py:723`: one port's row binding and the ports that carry
/// it from that binding's input, the port first; no ports for a value a stage computes.
pub fn _carried<'a>(
    records: &'a Records,
    owner: &Value,
    port: &Value,
) -> Result<(Value, Vec<&'a Record>), SchemaError> {
    let mut binding = Value::None;
    let mut chain = vec![at(records, port)?];
    let mut seen: HashSet<&Address> = HashSet::new();
    while let Some(&current) = chain.last() {
        if !seen.insert(&current.address) {
            break;
        }
        let unit = at(records, current.get("owner")?)?;
        if matches!(unit.address.kind.as_str(), "row" | "window") && unit.get("owner")? == owner {
            let source = current.get("source")?;
            if source.kind()? != "read" {
                return Ok((Value::None, Vec::new()));
            }
            chain.push(at(records, at(records, source)?.get("port")?)?);
            continue;
        }
        if unit.address.kind != "join" {
            break;
        }
        let value = at(records, current.get("source")?)?;
        if value.address.kind != "join_value" {
            return Err(CompiledError::new("COMPILED_CAPTURE_BINDING").into());
        }
        let read = at(records, value.get("input")?)?;
        binding = read.get("use")?.clone();
        chain.push(at(records, read.get("port")?)?);
        let producer = at(records, &binding)?.get("producer")?;
        if producer.kind()? != "join"
            || at(records, producer)?.get("owner")? != unit.get("owner")?
        {
            break;
        }
    }
    Ok((binding, chain))
}

/// `logical[1] == "nullable"`, with Python's indexing errors.
fn second_is_nullable(value: &Value) -> Result<bool, SchemaError> {
    match value {
        Value::Tuple(items) => items
            .get(1)
            .map(|v| *v == Value::str("nullable"))
            .ok_or(SchemaError::Python("IndexError")),
        // One character never equals "nullable".
        Value::Str(s) if s.chars().count() > 1 => Ok(false),
        Value::Str(_) => Err(SchemaError::Python("IndexError")),
        _ => Err(SchemaError::Python("TypeError")),
    }
}

/// py: `_project/project_compiled_schema.py:752`: a captured field read's type: its port's,
/// nullable, else unknown, when any port that carries the field from its binding's input is: no
/// JOIN condition narrows a captured field.
pub fn captured_logical(records: &Records, read: &Value) -> Result<(Value, Value), SchemaError> {
    let read_record = at(records, read)?;
    let used = at(records, read_record.get("use")?)?;
    let owner = at(records, used.get("consumer")?)?.get("owner")?;
    let (_, chain) = _carried(records, owner, read_record.get("port")?)?;
    let (tag, mut nullability) = match at(records, read_record.get("port")?)?.get("logical")? {
        Value::Tuple(pair) if pair.len() == 2 => (pair[0].clone(), pair[1].clone()),
        _ => return Err(SchemaError::Python("ValueError")),
    };
    for p in chain {
        let logical = p.get("logical")?;
        if second_is_nullable(logical)? {
            nullability = Value::str("nullable");
            break;
        }
        if logical.tuple().and_then(|pair| pair.get(1)) == Some(&Value::str("unknown")) {
            nullability = Value::str("unknown");
        }
    }
    Ok((tag, nullability))
}

/// Each captured read: `(capturing read, the capture_use record naming its port or None)`.
pub type CapturedReads = IndexMap<Address, Vec<(Value, Option<Address>)>>;

/// py: `_project/project_compiled_schema.py:765`: each captured field read with the capturing read
/// and record it names (`None` when no single record does). A read found twice is listed twice.
pub fn captured_reads(records: &Records) -> Result<CapturedReads, SchemaError> {
    let mut described: IndexMap<&Value, Vec<&Record>> = IndexMap::new();
    for record in records.values() {
        if kind_is(record, "capture_use") {
            described
                .entry(record.get("read")?)
                .or_default()
                .push(record);
        }
    }
    let mut found = CapturedReads::new();
    for (block, captures) in described {
        for unit in inline_units(records, block)? {
            for value in unit_captured_reads(records, &Value::Address(unit))? {
                let port = at(records, &Value::Address(value.clone()))?.get("port")?;
                let mut owners = Vec::new();
                for c in &captures {
                    let ports = c
                        .get("ports")?
                        .tuple()
                        .ok_or(SchemaError::Python("TypeError"))?;
                    if ports.contains(port) {
                        owners.push(c.address.clone());
                    }
                }
                let owner = if owners.len() == 1 {
                    owners.pop()
                } else {
                    None
                };
                found.entry(value).or_default().push((block.clone(), owner));
            }
        }
    }
    Ok(found)
}

/// py: `_project/project_compiled_schema.py:788`: the captured field reads in one unit's own
/// values; a read found twice is listed twice.
pub fn unit_captured_reads(records: &Records, unit: &Value) -> Result<Vec<Address>, SchemaError> {
    let (mut found, mut seen) = (Vec::new(), HashSet::new());
    let mut pending: Vec<&Value> = at(records, unit)?.values.iter().collect();
    while let Some(value) = pending.pop() {
        if let Value::Tuple(items) = value {
            pending.extend(items);
            continue;
        }
        let Some(address) = value.address() else {
            continue;
        };
        if !seen.insert(address) {
            continue;
        }
        if _SCALAR_CONTAINERS.contains(&address.kind.as_str()) {
            pending.extend(&at(records, value)?.values);
        } else if address.kind == "read"
            && *at(records, value)?.get("role")? == Value::str("capture")
        {
            found.push(address.clone());
        }
    }
    Ok(found)
}

/// py: `_project/project_compiled_schema.py:807`: the Collect operation carried by a port, or no
/// such closed lineage.
pub fn collection_source<'a>(
    records: &'a Records,
    port: &Value,
) -> Result<Option<&'a Record>, SchemaError> {
    let mut seen: HashSet<Value> = HashSet::new();
    let mut port = port.clone();
    while seen.insert(port.clone()) {
        let Some(record) = port.address().and_then(|a| records.get(a)) else {
            return Ok(None);
        };
        port = match record.address.kind.as_str() {
            "operation"
                if record
                    .get("operator")?
                    .is_pair(COLLECT_OPERATOR.0, COLLECT_OPERATOR.1) =>
            {
                return Ok(Some(record));
            }
            "port" => record.get("source")?.clone(),
            "read" => record.get("port")?.clone(),
            "join_value" => record.get("input")?.clone(),
            _ => return Ok(None),
        };
    }
    Ok(None)
}

/// py: `_project/project_compiled_schema.py:829`
pub fn unnest_child_ports(records: &Records, record: &Record) -> Result<Vec<Address>, SchemaError> {
    let Some(collect) = collection_source(records, record.get("source")?)? else {
        return Err(CompiledError::new("COMPILED_UNNEST_COLLECT").into());
    };
    let collect = Value::Address(collect.address.clone());
    let mut uses = Vec::new();
    for r in records.values() {
        if kind_is(r, "expression_block_use") && *r.get("operation")? == collect {
            uses.push(r);
        }
    }
    let [only] = uses.as_slice() else {
        return Err(CompiledError::new("COMPILED_UNNEST_COLLECT").into());
    };
    let producer = only.get("producer")?;
    let mut ports = Vec::new();
    for r in records.values() {
        if kind_is(r, "port") && r.get("owner")? == producer {
            ports.push(r.address.clone());
        }
    }
    Ok(ports)
}

/// py: `_project/project_compiled_schema.py:848`: an Unnest field forwards one exact collected
/// child occurrence.
pub fn unnest_field_source(
    records: &Records,
    record: &Record,
) -> Result<Option<Address>, SchemaError> {
    let owner = at(records, record.get("source")?)?;
    if owner.address.kind != "unnest" {
        return Ok(None);
    }
    let children = unnest_child_ports(records, owner)?;
    match record.get("ordinal")? {
        Value::Int(ordinal) if usize::try_from(*ordinal).is_ok_and(|o| o < children.len()) => Ok(
            Some(children[usize::try_from(*ordinal).unwrap_or_default()].clone()),
        ),
        _ => Err(CompiledError::new("COMPILED_UNNEST_FIELD").into()),
    }
}

/// py: `_project/project_compiled_schema.py:860`: the current execution closure; retained request
/// roots are checked separately.
pub fn selected_relations(
    records: &Records,
    entry: &Record,
) -> Result<HashSet<Value>, SchemaError> {
    let mut incoming: HashMap<&Value, Vec<&Value>> = HashMap::new();
    let mut reads: HashMap<&Value, Vec<&Record>> = HashMap::new();
    for record in records.values() {
        if kind_is(record, "use") {
            let producer = record.get("producer")?;
            // S13's private Unnest has no relation/CTE identity: never a closure node.
            if producer.address().is_none_or(|a| a.kind != "unnest") {
                incoming
                    .entry(record.get("consumer")?)
                    .or_default()
                    .push(producer);
            }
        } else if kind_is(record, "expression_block_use") {
            reads
                .entry(record.get("consumer")?)
                .or_default()
                .push(record);
        }
    }
    let mut reached: HashSet<Value> = HashSet::new();
    let mut pending: Vec<Value> = vec![entry.get("terminal")?.clone()];
    while let Some(address) = pending.pop() {
        if reached.contains(&address) {
            continue;
        }
        reached.insert(address.clone());
        pending.extend(
            incoming
                .get(&address)
                .into_iter()
                .flatten()
                .map(|v| (*v).clone()),
        );
        if let Some(local) = reads.get(&address).filter(|l| !l.is_empty()) {
            let executed = executed_operations(records, &address)?;
            for read in local {
                if read
                    .get("operation")?
                    .address()
                    .is_some_and(|o| executed.contains(o))
                {
                    pending.push(read.get("producer")?.clone());
                }
            }
        }
    }
    Ok(reached)
}

/// py: `_project/project_compiled_schema.py:895`: follow the actual selected relation and scalar
/// inputs, never a supplied set.
pub fn selected_records(
    records: &Records,
    entry: &Record,
) -> Result<HashSet<Address>, SchemaError> {
    let mut reached: HashSet<Address> = HashSet::new();
    let mut pending: Vec<Value> = selected_relations(records, entry)?.into_iter().collect();
    while let Some(value) = pending.pop() {
        match &value {
            Value::Tuple(items) => pending.extend(items.iter().cloned()),
            Value::Address(address) if !reached.contains(address) => {
                reached.insert(address.clone());
                let record = at(records, &value)?;
                pending.extend(record.values.iter().cloned());
                if address.kind == "operation"
                    && record.get("operator")?.is_pair("scalar", "scalar")
                {
                    pending.push(
                        scalar_read_port(records, &value)?.map_or(Value::None, Value::Address),
                    );
                }
            }
            _ => {}
        }
    }
    Ok(reached)
}

/// py: `_project/project_compiled_schema.py:918`: all actual row-predicate calls of one executable
/// unit, in site order.
pub fn predicate_calls<'a>(
    records: &'a Records,
    owner: &Record,
) -> Result<Vec<&'a Record>, SchemaError> {
    let owner = Value::Address(owner.address.clone());
    let mut calls = Vec::new();
    let mut position = 0;
    while let Some(record) = records.get(&Address::new("predicate_call", position)) {
        if *record.get("owner")? == owner {
            calls.push(record);
        }
        position += 1;
    }
    Ok(calls)
}

/// py: `_project/project_compiled_schema.py:929`: positive AND equality operations with two exact
/// row reads, in order.
pub fn positive_equalities<'a>(
    records: &'a Records,
    root: &Value,
) -> Result<Vec<&'a Record>, SchemaError> {
    let (mut result, mut seen) = (Vec::new(), HashSet::new());
    let mut pending = vec![root.clone()];
    while let Some(address) = pending.pop() {
        if !seen.insert(address.clone()) || address.is_none() || address.kind()? != "operation" {
            continue;
        }
        let record = at(records, &address)?;
        let operator = record.get("operator")?;
        let operands = || {
            record
                .get("operands")?
                .tuple()
                .ok_or(SchemaError::Python("TypeError"))
        };
        if operator.is_pair("binary", "and") {
            pending.extend(operands()?.iter().rev().cloned());
        } else if operator.is_pair("comparison", "==") {
            let mut all_reads = true;
            for child in operands()? {
                if child.kind()? != "read" {
                    all_reads = false;
                    break;
                }
            }
            if all_reads {
                result.push(record);
            }
        }
    }
    Ok(result)
}

/// `compiled_group_key_links`' result: each key's source port, its first equal
/// key and whether it is fixed.
pub type CompiledGroupKeyLinks = (Vec<Option<Value>>, Vec<usize>, Vec<bool>);

/// What the compiled readers read of a literal's value (a binding's where the literal is a
/// slot): whether it is 0 and whether it is below 2**53 in magnitude.
#[derive(Debug, Clone, Copy, Default)]
pub struct CompiledLiteral {
    pub zero: bool,
    pub small: bool,
}

/// The literal facts the compiled readers read, by literal address.
pub type CompiledLiterals<'a> = HashMap<&'a Address, CompiledLiteral>;

fn _literal<'a>(
    literals: &'a CompiledLiterals<'_>,
    address: &Value,
) -> Result<&'a CompiledLiteral, SchemaError> {
    address
        .address()
        .and_then(|key| literals.get(key))
        .ok_or(SchemaError::Python("KeyError"))
}

/// py: `_compiled_int_literal`: of an `Int` literal, a negative one (a unary minus) too,
/// whether its value is 0; None for anything else.
fn _compiled_int_literal(
    records: &Records,
    literals: &CompiledLiterals<'_>,
    address: &Value,
) -> Result<Option<bool>, SchemaError> {
    let record = at(records, address)?;
    if address.kind()? == "literal" && *record.get("tag")? == Value::str("Int") {
        return Ok(Some(_literal(literals, address)?.zero));
    }
    if address.kind()? == "operation" && record.get("operator")?.is_pair("unary", "-") {
        let operands = record
            .get("operands")?
            .tuple()
            .ok_or(SchemaError::Python("TypeError"))?;
        return _compiled_int_literal(
            records,
            literals,
            operands.first().ok_or(SchemaError::Python("IndexError"))?,
        );
    }
    Ok(None)
}

/// py: `compiled_equality`: the operands of a compiled `a == b`, or of the `a != b` of
/// `not (a != b)`, or None.
pub fn compiled_equality(
    records: &Records,
    address: &Value,
) -> Result<Option<Vec<Value>>, SchemaError> {
    let record = at(records, address)?;
    let operands = |record: &Record| -> Result<Vec<Value>, SchemaError> {
        record
            .get("operands")?
            .tuple()
            .map(<[Value]>::to_vec)
            .ok_or(SchemaError::Python("TypeError"))
    };
    let operator = record.get("operator")?;
    if operator.is_pair("comparison", "==") {
        return operands(record).map(Some);
    }
    if operator.is_pair("not", "not") {
        let items = operands(record)?;
        let first = items.first().ok_or(SchemaError::Python("IndexError"))?;
        if first.kind()? == "operation" {
            let inner = at(records, first)?;
            if inner.get("operator")?.is_pair("comparison", "!=") {
                return operands(inner).map(Some);
            }
        }
    }
    Ok(None)
}

/// py: `compiled_fixing_literal`: `_fixing_literal` of compiled records: `x == address` holds
/// for one value of `x`, of type `tag` or ("Float") the `Float` image of an `Int`, at most.
pub fn compiled_fixing_literal(
    records: &Records,
    literals: &CompiledLiterals<'_>,
    tag: Option<&str>,
    address: &Value,
) -> Result<bool, SchemaError> {
    if tag == Some("Int") {
        return Ok(_compiled_int_literal(records, literals, address)?.is_some());
    }
    let mut address = address.clone();
    while address.kind()? == "operation"
        && at(records, &address)?
            .get("operator")?
            .is_pair("unary", "-")
    {
        address = at(records, &address)?
            .get("operands")?
            .tuple()
            .and_then(|items| items.first().cloned())
            .ok_or(SchemaError::Python("IndexError"))?;
    }
    let value = if address.kind()? == "literal" {
        at(records, &address)?.get("value")?
    } else {
        &Value::None
    };
    let Value::Scalar(scalar) = value else {
        return Ok(false);
    };
    Ok(match tag {
        Some("Text") => scalar.tag == "Text",
        Some("Float") => {
            matches!(scalar.tag.as_str(), "Int" | "Float") && _literal(literals, &address)?.small
        }
        _ => false,
    })
}

/// py: `_project/project_compiled_schema.py:975`
///
/// `group_key_links` of a compiled grouped aggregate without JOIN, read from
/// its records: for each key, the port of the aggregate's input whose value it
/// is a one-to-one image of (None when no port is), the first key that WHERE
/// or HAVING makes it equal to and whether they fix its value, or the keys its
/// value reads fix it. `literals` gives each literal's facts (`CompiledLiteral`).
pub fn compiled_group_key_links(
    records: &Records,
    aggregate: &Record,
    zero: &CompiledLiterals<'_>,
) -> Result<CompiledGroupKeyLinks, SchemaError> {
    type R<T> = Result<T, SchemaError>;
    let owner = aggregate.get("owner")?;
    let first = |value: &Value| -> R<String> {
        match value.tuple().and_then(|items| items.first()) {
            Some(Value::Str(text)) => Ok(text.clone()),
            Some(_) => Ok(String::new()),
            None => Err(SchemaError::Python("TypeError")),
        }
    };
    let operands_of = |record: &Record| -> R<Vec<Value>> {
        record
            .get("operands")?
            .tuple()
            .map(<[Value]>::to_vec)
            .ok_or(SchemaError::Python("TypeError"))
    };
    // A port of this query's own stages or aggregate: a chain stops at its
    // input, whose field is the key's source, as live reads it.
    let local = |address: &Value| -> R<bool> {
        let relation = at(records, at(records, address)?.get("owner")?)?;
        Ok(
            matches!(relation.address.kind.as_str(), "row" | "aggregate")
                && relation.get("owner")? == owner,
        )
    };
    // The value a plain read chain stands for: a port or an operation.
    let origin = |address: &Value| -> R<Value> {
        let mut address = address.clone();
        loop {
            if address.kind()? == "read"
                && *at(records, &address)?.get("role")? == Value::str("value")
            {
                address = at(records, &address)?.get("port")?.clone();
            } else if address.kind()? == "port"
                && local(&address)?
                && at(records, &address)?.get("source")?.kind()? == "read"
            {
                address = at(records, &address)?.get("source")?.clone();
            } else {
                return Ok(address);
            }
        }
    };
    // The value a port of this query's own `let` computes, or None.
    let computed = |address: &Value| -> R<Option<Value>> {
        if address.kind()? != "port" {
            return Ok(None);
        }
        let source = at(records, address)?.get("source")?;
        Ok((!source.is_none()
            && matches!(source.kind()?, "operation" | "literal" | "null_literal")
            && local(address)?)
        .then(|| source.clone()))
    };
    // The origin a closed `Int` form maps one to one (`_injective_int_operand`).
    fn image(
        address: &Value,
        origin: &dyn Fn(&Value) -> R<Value>,
        computed: &dyn Fn(&Value) -> R<Option<Value>>,
        records: &Records,
        zero: &CompiledLiterals<'_>,
    ) -> R<Option<Value>> {
        let address = origin(address)?;
        let address = computed(&address)?.unwrap_or(address);
        if address.kind()? != "operation" {
            return Ok(Some(address));
        }
        let record = at(records, &address)?;
        let operator = record.get("operator")?;
        let operands = record
            .get("operands")?
            .tuple()
            .ok_or(SchemaError::Python("TypeError"))?;
        if !matches!(record.get("logical")?.tuple().and_then(|items| items.first()), Some(Value::Str(text)) if text == "Int")
        {
            return Ok(None);
        }
        if operator.is_pair("unary", "-") {
            return image(&operands[0], origin, computed, records, zero);
        }
        if ["+", "-", "*"]
            .iter()
            .any(|op| operator.is_pair("binary", op))
        {
            let times = operator.is_pair("binary", "*");
            for (value, constant) in [(&operands[0], &operands[1]), (&operands[1], &operands[0])] {
                if let Some(is_zero) = _compiled_int_literal(records, zero, constant)?
                    && (!times || !is_zero)
                {
                    return image(value, origin, computed, records, zero);
                }
            }
        }
        Ok(None)
    }
    let keys: Vec<Value> = aggregate
        .get("keys")?
        .tuple()
        .ok_or(SchemaError::Python("TypeError"))?
        .iter()
        .map(|read| Ok(at(records, read)?.get("port")?.clone()))
        .collect::<R<_>>()?;
    let origins: Vec<Value> = keys.iter().map(&origin).collect::<R<_>>()?;
    let input = aggregate.get("input")?;
    let mut ports: Vec<Value> = Vec::new();
    for record in records.values() {
        if kind_is(record, "port") && record.get("owner")? == input {
            ports.push(Value::Address(record.address.clone()));
        }
    }
    let mut sources: Vec<Option<Value>> = Vec::new();
    for port in &keys {
        let target = image(port, &origin, &computed, records, zero)?;
        let mut matches = Vec::new();
        for item in &ports {
            if Some(origin(item)?) == target {
                matches.push(item.clone());
            }
        }
        sources.push(if target.is_some() {
            matches.first().cloned()
        } else {
            None
        });
    }
    let (mut address, mut predicates) = (input.clone(), Vec::new());
    while address.kind()? == "row" && at(records, &address)?.get("owner")? == owner {
        let record = at(records, &address)?;
        if *record.get("stage")? == Value::str("where") {
            predicates.push(record.get("predicate")?.clone());
        }
        address = record.get("input")?.clone();
    }
    let aggregate_address = Value::Address(aggregate.address.clone());
    for record in records.values() {
        if kind_is(record, "row")
            && *record.get("stage")? == Value::str("satisfying")
            && *record.get("input")? == aggregate_address
        {
            predicates.push(record.get("predicate")?.clone());
        }
    }
    let index = |address: &Value| -> R<Option<usize>> {
        if origins.is_empty() {
            return Ok(None);
        }
        let target = origin(address)?;
        let found: Vec<usize> = (0..origins.len())
            .filter(|i| origins[*i] == target)
            .collect();
        Ok((found.len() == 1).then(|| found[0]))
    };
    let is_int = |position: usize| -> R<bool> {
        Ok(first(at(records, &keys[position])?.get("logical")?)? == "Int")
    };
    let (mut parent, mut fixed): (Vec<usize>, Vec<bool>) =
        ((0..keys.len()).collect(), vec![false; keys.len()]);
    let root = |parent: &[usize], mut position: usize| {
        while parent[position] != position {
            position = parent[position];
        }
        position
    };
    let mut pending: Vec<Value> = predicates.into_iter().rev().collect();
    while let Some(address) = pending.pop() {
        if address.is_none() || address.kind()? != "operation" {
            continue;
        }
        let record = at(records, &address)?;
        let operator = record.get("operator")?;
        let operands = operands_of(record)?;
        if let Some(operands) = compiled_equality(records, &address)? {
            let [left_operand, right_operand] = &operands[..] else {
                return Err(SchemaError::Python("ValueError"));
            };
            let (left, right) = (index(left_operand)?, index(right_operand)?);
            if let (Some(left), Some(right)) = (left, right) {
                if is_int(left)? && is_int(right)? {
                    let (a, b) = (root(&parent, left), root(&parent, right));
                    parent[a.max(b)] = a.min(b);
                }
                continue;
            }
            for (found, side, other) in [
                (left, left_operand, right_operand),
                (right, right_operand, left_operand),
            ] {
                let mut found = found;
                let mut tag = match found {
                    Some(found) => Some(first(at(records, &keys[found])?.get("logical")?)?),
                    None => None,
                };
                // A `Float` key is no such key: `f == 0.0` keeps 0.0 and -0.0.
                tag = tag.filter(|tag| matches!(tag.as_str(), "Int" | "Text"));
                if side.kind()? == "operation"
                    && at(records, side)?
                        .get("operator")?
                        .is_pair("cast", "int_to_float")
                {
                    let inner = operands_of(at(records, side)?)?;
                    found = index(inner.first().ok_or(SchemaError::Python("IndexError"))?)?;
                    tag = match found {
                        Some(found) if is_int(found)? => Some("Float".to_owned()),
                        _ => None,
                    };
                }
                if let Some(found) = found
                    && compiled_fixing_literal(records, zero, tag.as_deref(), other)?
                {
                    fixed[found] = true;
                }
            }
        } else if operator.is_pair("binary", "and") {
            pending.extend(operands.into_iter().rev());
        } else if operator.is_pair("null_test", "is_null")
            && let Some(found) = index(operands.first().ok_or(SchemaError::Python("IndexError"))?)?
        {
            fixed[found] = true;
        }
    }
    let equal: Vec<usize> = (0..keys.len()).map(|i| root(&parent, i)).collect();
    let mut plain: HashSet<Value> = HashSet::new();
    for (position, item) in origins.iter().enumerate() {
        if item.kind()? == "port" && computed(item)?.is_none() && is_int(position)? {
            plain.insert(item.clone());
        }
    }
    fn reads_plain(
        address: &Value,
        seen: &HashSet<Value>,
        plain: &HashSet<Value>,
        origin: &dyn Fn(&Value) -> R<Value>,
        computed: &dyn Fn(&Value) -> R<Option<Value>>,
        records: &Records,
    ) -> R<bool> {
        let address = origin(address)?;
        let address = computed(&address)?.unwrap_or(address);
        if plain.contains(&address) || matches!(address.kind()?, "literal" | "null_literal") {
            return Ok(true);
        }
        if address.kind()? != "operation" || seen.contains(&address) {
            return Ok(false);
        }
        let mut operands = Vec::new();
        let mut pending: Vec<Value> = at(records, &address)?
            .get("operands")?
            .tuple()
            .ok_or(SchemaError::Python("TypeError"))?
            .to_vec();
        while let Some(item) = pending.pop() {
            match item {
                Value::Tuple(items) => pending.extend(items),
                other => operands.push(other),
            }
        }
        let mut seen = seen.clone();
        seen.insert(address);
        for item in &operands {
            if !reads_plain(item, &seen, plain, origin, computed, records)? {
                return Ok(false);
            }
        }
        Ok(true)
    }
    for (position, item) in origins.iter().enumerate() {
        if computed(item)?.is_some()
            && sources[position].is_none()
            && equal.iter().filter(|e| **e == equal[position]).count() == 1
            && reads_plain(item, &HashSet::new(), &plain, &origin, &computed, records)?
        {
            fixed[position] = true;
        }
    }
    let constant = (0..keys.len())
        .map(|i| (0..keys.len()).any(|j| fixed[j] && equal[j] == equal[i]))
        .collect();
    Ok((sources, equal, constant))
}

/// py: `compiled_where_fixed_ports`: `where_fixed_fields` of a compiled row: for the WHERE of
/// a body without JOIN, the ports of the row's input that a top-level `and` conjunct fixes, to
/// one value (true) or only to NULL (false), under `literals` (`CompiledLiteral`).
pub fn compiled_where_fixed_ports(
    records: &Records,
    row: &Record,
    literals: &CompiledLiterals<'_>,
) -> Result<IndexMap<Value, bool>, SchemaError> {
    type R<T> = Result<T, SchemaError>;
    let mut fixed: IndexMap<Value, bool> = IndexMap::new();
    // A capturing let's rows render inline, without a layout position: its
    // WHERE runs once per outer row and fixes nothing (`where_fixed_fields`).
    if row.address.kind != "row"
        || *row.get("stage")? != Value::str("where")
        || unit_position(row)?.is_none()
    {
        return Ok(fixed);
    }
    // A JOIN body's WHERE reads the JOIN, past the body's own `let` rows.
    let owner = row.get("owner")?;
    let input = row.get("input")?;
    let mut address = input.clone();
    while address.kind()? == "row" && at(records, &address)?.get("owner")? == owner {
        address = at(records, &address)?.get("input")?.clone();
    }
    if address.kind()? == "join" {
        return Ok(fixed);
    }
    // The input port a plain read reads, or None.
    let port = |address: &Value| -> R<Option<Value>> {
        if address.kind()? != "read" || *at(records, address)?.get("role")? != Value::str("value") {
            return Ok(None);
        }
        let target = at(records, address)?.get("port")?;
        Ok((at(records, target)?.get("owner")? == input).then(|| target.clone()))
    };
    let tag = |address: &Option<Value>| -> R<Option<String>> {
        let Some(address) = address else {
            return Ok(None);
        };
        Ok(
            match at(records, address)?
                .get("logical")?
                .tuple()
                .and_then(|items| items.first())
            {
                Some(Value::Str(text)) => Some(text.clone()),
                Some(_) => Some(String::new()),
                None => return Err(SchemaError::Python("TypeError")),
            },
        )
    };
    let operands_of = |record: &Record| -> R<Vec<Value>> {
        record
            .get("operands")?
            .tuple()
            .map(<[Value]>::to_vec)
            .ok_or(SchemaError::Python("TypeError"))
    };
    let mut pending = vec![row.get("predicate")?.clone()];
    while let Some(address) = pending.pop() {
        if address.is_none() || address.kind()? != "operation" {
            continue;
        }
        let record = at(records, &address)?;
        let operator = record.get("operator")?;
        let operands = operands_of(record)?;
        if operator.is_pair("binary", "and") {
            pending.extend(operands.into_iter().rev());
        } else if operator.is_pair("null_test", "is_null") {
            if let Some(found) = port(operands.first().ok_or(SchemaError::Python("IndexError"))?)? {
                fixed.entry(found).or_insert(false);
            }
        } else if let Some(equality) = compiled_equality(records, &address)? {
            let [left, right] = &equality[..] else {
                return Err(SchemaError::Python("ValueError"));
            };
            for (side, other) in [(left, right), (right, left)] {
                let mut found = port(side)?;
                let mut kind = tag(&found)?.filter(|kind| matches!(kind.as_str(), "Int" | "Text"));
                if side.kind()? == "operation"
                    && at(records, side)?
                        .get("operator")?
                        .is_pair("cast", "int_to_float")
                {
                    let inner = operands_of(at(records, side)?)?;
                    found = port(inner.first().ok_or(SchemaError::Python("IndexError"))?)?;
                    kind = (tag(&found)?.as_deref() == Some("Int")).then(|| "Float".to_owned());
                }
                if let Some(found) = found
                    && compiled_fixing_literal(records, literals, kind.as_deref(), other)?
                {
                    fixed.insert(found, true);
                }
            }
        }
    }
    Ok(fixed)
}

/// py: `_project/project_compiled_schema.py:949`: a JOIN's positive ON equalities in normalized ON
/// order, once per occurrence, that keep a key's distinctions (PL.134).
pub fn predicate_equalities<'a>(
    records: &'a Records,
    owner: &Record,
) -> Result<Vec<&'a Record>, SchemaError> {
    if owner.address.kind != "join" {
        return Ok(Vec::new());
    }
    let mut kept = Vec::new();
    for equality in positive_equalities(records, owner.get("predicate")?)? {
        let mut types = Vec::new();
        for read in equality
            .get("operands")?
            .tuple()
            .ok_or(SchemaError::Python("TypeError"))?
        {
            let port = at(records, at(records, read)?.get("port")?)?;
            types.push(
                match port.get("logical")?.tuple().and_then(|items| items.first()) {
                    Some(Value::Str(text)) => Some(text.clone()),
                    Some(_) => None,
                    None => return Err(SchemaError::Python("TypeError")),
                },
            );
        }
        if let [left, right] = &types[..]
            && _keeps_key_distinctions(left.as_deref(), right.as_deref())
        {
            kept.push(equality);
        }
    }
    Ok(kept)
}

/// `pietto.semantic.join_fanout.keeps_key_distinctions` (PL.134), restated as this crate sits
/// below `pietto-semantic`: one type but `Any`, Int with Decimal, or Date with Timestamp.
fn _keeps_key_distinctions(left: Option<&str>, right: Option<&str>) -> bool {
    let Some(left) = left.filter(|left| *left != "Any") else {
        return false;
    };
    Some(left) == right
        || matches!(
            (left, right),
            ("Int", Some("Decimal"))
                | ("Decimal", Some("Int"))
                | ("Date", Some("Timestamp"))
                | ("Timestamp", Some("Date"))
        )
}

/// py: `_project/project_compiled_schema.py:957`: source declaration or call coordinates;
/// identity, never a proof alone. `name` is `getattr(node, "name", None)`.
#[must_use]
pub fn predicate_identity(span: &pietto_ast::ast_nodes::Span, name: Option<&str>) -> Value {
    Value::Tuple(vec![
        span.path
            .as_deref()
            .map_or(Value::None, |path| Value::Path(path.clone())),
        Value::Int(i64::from(span.line)),
        Value::Int(i64::from(span.column)),
        Value::Int(i64::from(span.end_line)),
        Value::Int(i64::from(span.end_column)),
        name.map_or(Value::None, Value::str),
    ])
}

/// py: `_project/project_compiled_schema.py:970`
pub fn any_context(kind: pietto_ast::ast_nodes::NodeKind) -> Result<&'static str, CompiledError> {
    use pietto_ast::ast_nodes::NodeKind as K;
    match kind {
        K::JoinOnClause => Ok("on"),
        K::WhereClause => Ok("where"),
        K::SelectItem => Ok("select"),
        K::LetBinding | K::QueryLetDeclaration => Ok("let"),
        K::AnyExpr => Ok("any"),
        _ => compiled("COMPILED_ANY_CONTEXT"),
    }
}

/// py: `_project/project_compiled_schema.py:987`: authored row occurrence ordinal, retaining gaps
/// left by SEMI/ANTI.
pub fn predicate_binding_position(
    records: &Records,
    r#use: &Address,
    ports: &[Value],
) -> Result<i64, SchemaError> {
    if r#use.kind == "expression_block_use" {
        return Ok(0);
    }
    let use_value = Value::Address(r#use.clone());
    let consumer = at(records, at(records, &use_value)?.get("consumer")?)?;
    let first = ports.first().ok_or(SchemaError::Python("IndexError"))?;
    let (binding, _) = _carried(records, consumer.get("owner")?, first)?;
    let origin = at(
        records,
        if binding.is_none() {
            &use_value
        } else {
            &binding
        },
    )?;
    let unit = at(records, origin.get("consumer")?)?;
    if unit.address.kind == "join" && *origin.get("ordinal")? == Value::Int(1) {
        return match unit.get("ordinal")? {
            Value::Int(i) => i.checked_add(1).ok_or(SchemaError::Python("OverflowError")),
            Value::Bool(b) => Ok(i64::from(*b) + 1),
            _ => Err(SchemaError::Python("TypeError")),
        };
    }
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_keep_python_equality() {
        assert_eq!(Value::Bool(true), Value::Int(1));
        assert_ne!(Value::Bool(true), Value::Int(2));
        assert_ne!(Value::str("1"), Value::Int(1));
        let one = Scalar {
            tag: "X".into(),
            value: ScalarValue::Int(1),
        };
        let float = Scalar {
            tag: "X".into(),
            value: ScalarValue::Float(1.0),
        };
        assert_eq!(Value::Scalar(one), Value::Scalar(float));
    }

    #[test]
    fn canonical_ints() {
        assert_eq!(canonical_int("0"), Some(0));
        assert_eq!(canonical_int("-0"), None);
        assert_eq!(canonical_int("05"), None);
        assert_eq!(canonical_int("+5"), None);
        assert_eq!(canonical_int("-9223372036854775808"), Some(i64::MIN));
        assert_eq!(canonical_int("9223372036854775808"), None);
    }

    /// A real U+10DC80 in Text stays that character on the wire (no carry turns it into a
    /// lone surrogate; carryfix test D).
    #[test]
    fn text_scalars_keep_plane_16_text() {
        let wire = scalar_wire(&Scalar {
            tag: "Text".into(),
            value: ScalarValue::Str("x\u{10dc80}y".into()),
        })
        .expect("a valid Text scalar");
        let Json::Array(pair) = wire else {
            panic!("a pair")
        };
        assert_eq!(json_str(&pair[1]), Some("x\u{10dc80}y"));
    }
}
