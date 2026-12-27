//! Bounded private result descriptions; stdlib only, never runtime authority
//! (`pietto._project.project_result_contract_pure_boundary`).
//!
//! A document is a [`Value`] tree: the dicts, lists, `str`, `int`, `bool`
//! and `None` the exporter builds or `json.loads` reads. Every Python
//! exception `validate_document` turns into `DOCUMENT` (a `TypeError` from
//! hashing a list, a `KeyError`, ...) is that category here directly.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::fmt;

use pyvalue::codec::{Errors, decode_utf8};
use pyvalue::datetime::{Date, Datetime, Timespec};
use pyvalue::decimal::PyDecimal;
use pyvalue::json::{DumpsOptions, Key, Value, dumps, dumps_canonical};
use pyvalue::json_read::{HookCost, Hooks, loads};
use pyvalue::{PyError, PyErrorKind, PyInt, PyStr, float};

pub const FORMAT: &str = "pietto.result-contract.v1";
pub const FORMAT_V2: &str = "pietto.result-contract.v2";
/// `NULLABILITY` (a set).
pub const NULLABILITY: &[&str] = &["non_null", "nullable", "unknown"];
/// `BUILTINS` (a set).
pub const BUILTINS: &[&str] = &[
    "Int",
    "Float",
    "Bool",
    "Text",
    "Decimal",
    "Date",
    "Timestamp",
    "Instant",
    "Duration",
    "UUID",
    "Bytes",
    "Any",
    "Json",
];

/// The members that hold the law of a Timestamp that a query computes: of `now()`, and of `local`.
const COMPUTED: [&str; 2] = ["statement_clock", "zone_conversion"];

const DOCUMENT: &str = "DOCUMENT";
const LIMIT: &str = "LIMIT";
const REFERENCE: &str = "REFERENCE";
const MAX_INDEX: i64 = (1 << 31) - 1;
const NAMESPACES: &[&str] = &["type", "relation", "callable"];
const DECLARATION_KINDS: &[&str] = &["type", "enum", "shape", "source", "table", "query", "constraint", "derive"];
const SCALAR_LEAF: &[&str] = &[
    "ordinal",
    "label",
    "identity",
    "port",
    "output",
    "position",
    "declared",
    "canonical",
    "nullability",
    "declared_nullability",
    "role",
    "provenance",
    "type_resolution",
];
const NESTED_LEAF: &[&str] = &[
    "ordinal",
    "label",
    "identity",
    "port",
    "output",
    "position",
    "kind",
    "element",
    "nullability",
    "declared_nullability",
    "role",
    "provenance",
];
const RESOLUTION: &[&str] = &["direct_kind", "canonical_kind", "canonical_name", "aliases", "target", "origins"];

/// `ContractDocumentError`: one closed rejection category.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ContractDocumentError {
    pub category: &'static str,
}

impl fmt::Display for ContractDocumentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.category)
    }
}

impl std::error::Error for ContractDocumentError {}

/// A step that raises `ContractDocumentError` on failure.
pub type Checked<T = ()> = Result<T, ContractDocumentError>;

/// `require(condition, category)`.
///
/// # Errors
/// `category` unless `condition` holds.
pub const fn require(condition: bool, category: &'static str) -> Checked {
    if condition { Ok(()) } else { Err(ContractDocumentError { category }) }
}

/// `require(condition)`, whose default category is `DOCUMENT`.
const fn need(condition: bool) -> Checked {
    require(condition, DOCUMENT)
}

const fn fail<T>(category: &'static str) -> Checked<T> {
    Err(ContractDocumentError { category })
}

/// `DocumentLimits`. Python's type and sign checks are static here.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DocumentLimits {
    pub bytes: usize,
    pub depth: usize,
    pub values: usize,
    pub records: usize,
    pub references: usize,
    pub text: usize,
    pub total_text: usize,
    pub fields: usize,
}

impl Default for DocumentLimits {
    fn default() -> Self {
        Self {
            bytes: 4 * 1024 * 1024,
            depth: 48,
            values: 65536,
            records: 8192,
            references: 16384,
            text: 131_072,
            total_text: 2 * 1024 * 1024,
            fields: 1024,
        }
    }
}

/// `limits_for(limits)`: each limit capped at its hard default.
#[must_use]
pub fn limits_for(limits: DocumentLimits) -> DocumentLimits {
    let hard = DocumentLimits::default();
    DocumentLimits {
        bytes: limits.bytes.min(hard.bytes),
        depth: limits.depth.min(hard.depth),
        values: limits.values.min(hard.values),
        records: limits.records.min(hard.records),
        references: limits.references.min(hard.references),
        text: limits.text.min(hard.text),
        total_text: limits.total_text.min(hard.total_text),
        fields: limits.fields.min(hard.fields),
    }
}

/// A Python `int` (never a `bool`) that fits `i64`; a wider one is `None`.
fn small(number: &PyInt) -> Option<i64> {
    if number.digit_count() > 18 { None } else { number.decimal_unlimited().parse().ok() }
}

fn int_of(value: &Value) -> Option<i64> {
    match value {
        Value::Int(number) => small(number),
        _ => None,
    }
}

/// `Budget`: shared low-level resource accounting, with no semantic projection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Budget {
    pub limits: DocumentLimits,
    pub values: usize,
    pub records: usize,
    pub text: usize,
    pub references: usize,
}

impl Budget {
    /// `Budget(limits)`.
    #[must_use]
    pub fn new(limits: DocumentLimits) -> Self {
        Self { limits: limits_for(limits), values: 0, records: 0, text: 0, references: 0 }
    }

    fn tick(&mut self, depth: usize) -> Checked {
        self.values += 1;
        require(self.values <= self.limits.values && depth <= self.limits.depth, LIMIT)
    }

    fn count_text(&mut self, text: &PyStr) -> Checked {
        require(text.len() <= self.limits.text, LIMIT)?;
        if text.has_surrogates() {
            return fail("TEXT");
        }
        let size = text.as_surrogatepass_bytes().len();
        self.text += size;
        require(size <= self.limits.text && self.text <= self.limits.total_text, LIMIT)
    }

    /// `Budget.value(value, depth)`.
    ///
    /// # Errors
    /// `LIMIT`, `TEXT`, `NUMBER` or `DOCUMENT` as the Python method raises.
    pub fn value(&mut self, value: &Value, depth: usize) -> Checked {
        self.tick(depth)?;
        match value {
            Value::Str(text) => self.count_text(text),
            Value::Object(_) => {
                self.records += 1;
                require(self.records <= self.limits.records, LIMIT)
            }
            Value::Int(number) => require(small(number).is_some_and(|n| (0..=MAX_INDEX).contains(&n)), "NUMBER"),
            Value::Null | Value::Bool(_) | Value::Array(_) => Ok(()),
            Value::Float(_) => fail(DOCUMENT),
        }
    }

    /// `Budget.reference()`.
    ///
    /// # Errors
    /// `LIMIT` past the reference limit.
    pub fn reference(&mut self) -> Checked {
        self.references += 1;
        require(self.references <= self.limits.references, LIMIT)
    }
}

fn get<'a>(value: &'a Value, key: &str) -> Option<&'a Value> {
    match value {
        Value::Object(items) => {
            items.iter().find(|(k, _)| matches!(k, Key::Str(s) if s.as_str() == Some(key))).map(|(_, v)| v)
        }
        _ => None,
    }
}

/// `value[key]`: a `KeyError` or `TypeError` is `DOCUMENT`.
fn at<'a>(value: &'a Value, key: &str) -> Checked<&'a Value> {
    get(value, key).ok_or(ContractDocumentError { category: DOCUMENT })
}

/// `key in value` for a dict; any other container never holds a dict key
/// in a way that passes the `record` check that follows.
fn has(value: &Value, key: &str) -> bool {
    get(value, key).is_some()
}

fn is_str(value: &Value, literal: &str) -> bool {
    matches!(value, Value::Str(s) if s.as_str() == Some(literal))
}

const fn is_none(value: &Value) -> bool {
    matches!(value, Value::Null)
}

/// `value in (a, b, ...)`: equality only, never a hash.
fn in_tuple(value: &Value, options: &[&str]) -> bool {
    options.iter().any(|option| is_str(value, option))
}

/// `value in {a, b, ...}`: hashing a list or dict raises `TypeError`.
fn in_set(value: &Value, options: &[&str]) -> Checked<bool> {
    match value {
        Value::Array(_) | Value::Object(_) => fail(DOCUMENT),
        _ => Ok(in_tuple(value, options)),
    }
}

fn list(value: &Value) -> Option<&[Value]> {
    match value {
        Value::Array(items) => Some(items),
        _ => None,
    }
}

/// `type(value) is list`, as the list.
fn need_list(value: &Value) -> Checked<&[Value]> {
    list(value).ok_or(ContractDocumentError { category: DOCUMENT })
}

/// Python `==` over document values. Floats never reach it: `bounded`
/// rejects every float first.
fn py_eq(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Null, Value::Null) => true,
        (Value::Str(x), Value::Str(y)) => x == y,
        (Value::Int(x), Value::Int(y)) => x == y,
        (Value::Bool(x), Value::Bool(y)) => x == y,
        (Value::Bool(flag), Value::Int(n)) | (Value::Int(n), Value::Bool(flag)) => small(n) == Some(i64::from(*flag)),
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(p, q)| py_eq(p, q)),
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len() && x.iter().all(|(k, v)| y.iter().any(|(k2, v2)| k == k2 && py_eq(v, v2)))
        }
        _ => false,
    }
}

/// `json.dumps(value, sort_keys=True)`, compared only for equality.
fn sorted_json(value: &Value) -> Checked<PyStr> {
    let options = DumpsOptions { sort_keys: true, ..DumpsOptions::default() };
    // Unreachable after `bounded`: no float, no wide int, no non-str key.
    dumps(value, &options).map_err(|_| ContractDocumentError { category: DOCUMENT })
}

/// `bounded(value, limits)`.
///
/// # Errors
/// The first budget or key-type rejection, in the Python walk's order.
pub fn bounded(value: &Value, limits: DocumentLimits) -> Checked<Budget> {
    enum Item<'a> {
        Value(&'a Value),
        Key(&'a PyStr),
    }
    let mut budget = Budget::new(limits);
    let mut stack = vec![(Item::Value(value), 0)];
    while let Some((current, depth)) = stack.pop() {
        let current = match current {
            Item::Key(key) => {
                budget.tick(depth)?;
                budget.count_text(key)?;
                continue;
            }
            Item::Value(current) => current,
        };
        budget.value(current, depth)?;
        match current {
            Value::Object(items) => {
                if items.len() == 2 && has(current, "kind") && has(current, "position") {
                    budget.reference()?;
                }
                for (key, item) in items {
                    let Key::Str(key) = key else { return fail(DOCUMENT) };
                    stack.push((Item::Key(key), depth + 1));
                    stack.push((Item::Value(item), depth + 1));
                }
            }
            Value::Array(items) => stack.extend(items.iter().map(|item| (Item::Value(item), depth + 1))),
            _ => {}
        }
    }
    Ok(budget)
}

/// `record(value, names)`: a dict with exactly these keys.
fn record(value: &Value, names: &[&str]) -> Checked {
    let Value::Object(items) = value else { return fail(DOCUMENT) };
    need(items.len() == names.len() && names.iter().all(|name| has(value, name)))
}

fn index(value: &Value) -> Checked<i64> {
    match int_of(value) {
        Some(number) if (0..=MAX_INDEX).contains(&number) => Ok(number),
        _ => fail("INDEX"),
    }
}

fn text(value: &Value, empty: bool) -> Checked<&PyStr> {
    match value {
        Value::Str(s) if empty || !s.is_empty() => Ok(s),
        _ => fail("TEXT"),
    }
}

/// `path(value)`: a relative, normalized POSIX path without `..` or `\`.
fn path(value: &Value) -> Checked {
    let bytes = text(value, false)?.as_surrogatepass_bytes();
    let mut parts = bytes.split(|b| *b == b'/');
    // `PurePosixPath(value).as_posix() == value`: no empty or `.` part, unless the whole path is `.`.
    let normalized = bytes == b"." || parts.clone().all(|part| !part.is_empty() && part != b".");
    let parent = parts.any(|part| part == b"..");
    require(!bytes.starts_with(b"/") && !parent && !bytes.contains(&b'\\') && normalized, "PATH")
}

fn location(value: &Value) -> Checked {
    if is_none(value) {
        return Ok(());
    }
    record(value, &["path", "line", "column", "end_line", "end_column"])?;
    let file = at(value, "path")?;
    if !is_none(file) {
        path(file)?;
    }
    for key in ["line", "column", "end_line", "end_column"] {
        let number = at(value, key)?;
        if !is_none(number) {
            need(index(number)? >= 1)?;
        }
    }
    need(!is_none(at(value, "line")?) && !is_none(at(value, "column")?))
}

fn nominal(value: &Value) -> Checked {
    record(value, &["module", "namespace", "kind", "name"])?;
    path(at(value, "module")?)?;
    text(at(value, "name")?, false)?;
    let namespace = at(value, "namespace")?;
    need(in_tuple(namespace, NAMESPACES))?;
    let kind = at(value, "kind")?;
    need(in_set(kind, DECLARATION_KINDS)?)?;
    need(is_str(namespace, "type") == in_tuple(kind, &["type", "enum", "shape"]))
}

fn owner(value: &Value) -> Checked {
    record(value, &["identity", "module_position", "declaration_position"])?;
    nominal(at(value, "identity")?)?;
    index(at(value, "module_position")?)?;
    index(at(value, "declaration_position")?).map(drop)
}

/// A collected let: its declaration plus the let position that identifies it.
fn let_owner(value: &Value) -> Checked {
    record(value, &["identity", "module_position", "declaration_position", "let_position"])?;
    let identity = at(value, "identity")?;
    nominal(identity)?;
    need(is_str(at(identity, "namespace")?, "relation"))?;
    need(is_str(at(identity, "kind")?, "query"))?;
    index(at(value, "module_position")?)?;
    index(at(value, "declaration_position")?)?;
    index(at(value, "let_position")?).map(drop)
}

fn coordinate(value: &Value, kinds: &[&str]) -> Checked {
    record(value, &["kind", "position"])?;
    require(in_set(at(value, "kind")?, kinds)?, REFERENCE)?;
    index(at(value, "position")?).map(drop)
}

fn expression_names(tag: &str) -> Option<&'static [&'static str]> {
    Some(match tag {
        "literal" => &["tag", "kind", "value", "location"],
        "name" => &["tag", "name", "location"],
        "parameter" => &["tag", "name", "ordinal", "type_name", "nullability", "location"],
        "dotted" => &["tag", "parts", "location"],
        "call" => &["tag", "callee", "arguments", "location"],
        "unary" => &["tag", "operator", "operand", "location"],
        "binary" | "comparison" => &["tag", "operator", "left", "right", "location"],
        "between" => &["tag", "value", "lower", "upper", "location"],
        "is_null" => &["tag", "value", "negated", "location"],
        "conditional" => &["tag", "when_true", "condition", "when_false", "location"],
        "membership" => &["tag", "value", "options", "negated", "location"],
        "cast" => &["tag", "value", "target", "location"],
        _ => return None,
    })
}

/// `re.fullmatch(r"0|-?[1-9][0-9]*", text)`.
fn int_text(text: &PyStr) -> bool {
    let bytes = text.as_surrogatepass_bytes();
    let digits = bytes.strip_prefix(b"-").unwrap_or(bytes);
    bytes == b"0"
        || (digits.first().is_some_and(|b| (b'1'..=b'9').contains(b)) && digits.iter().all(u8::is_ascii_digit))
}

fn literal(value: &Value) -> Checked {
    let (kind, item) = (at(value, "kind")?, at(value, "value")?);
    let kinds = &["Int", "Float", "Decimal", "Bool", "Text", "Null", "Date", "Timestamp"];
    require(in_set(kind, kinds)?, "TAG")?;
    if is_str(kind, "Int") {
        require(matches!(item, Value::Str(s) if int_text(s)), "NUMBER")
    } else if is_str(kind, "Float") {
        let Value::Str(hex) = item else { return fail("NUMBER") };
        let number = float::fromhex(hex).map_err(|_| ContractDocumentError { category: "NUMBER" })?;
        require(number.is_finite() && hex.as_str() == Some(float::hex(number).as_str()), "NUMBER")
    } else if is_str(kind, "Decimal") {
        // A number written with a dot: every digit after it, and no other spelling.
        let digits = match item {
            Value::Str(digits) => digits.as_str().unwrap_or(""),
            _ => "",
        };
        let canonical = PyDecimal::from_literal(digits).is_some_and(|value| value.format_f() == digits);
        require(canonical && !digits.starts_with('-'), "NUMBER")
    } else if is_str(kind, "Bool") {
        require(matches!(item, Value::Bool(_)), "NUMBER")
    } else if is_str(kind, "Null") {
        need(is_none(item))
    } else if is_str(kind, "Date") || is_str(kind, "Timestamp") {
        // A constant's read, in its one spelling.
        let Value::Str(written) = item else { return fail("NUMBER") };
        let spelled = if is_str(kind, "Date") {
            Date::fromisoformat(written).map(|date| date.isoformat())
        } else {
            Datetime::fromisoformat(written)
                .map(|moment| Datetime { utcoffset: None, ..moment }.isoformat('T', Timespec::Auto))
        };
        require(spelled.is_ok_and(|spelled| written.as_str() == Some(spelled.as_str())), "NUMBER")
    } else {
        text(item, true).map(drop)
    }
}

fn expression(value: &Value) -> Checked {
    need(matches!(value, Value::Object(_)))?;
    let tag = match get(value, "tag") {
        Some(Value::Str(tag)) => tag.as_str().unwrap_or(""),
        _ => "",
    };
    let names = expression_names(tag).ok_or(ContractDocumentError { category: "TAG" })?;
    record(value, names)?;
    location(at(value, "location")?)?;
    match tag {
        "literal" => literal(value),
        "name" => text(at(value, "name")?, false).map(drop),
        "parameter" => {
            // A header parameter read: the eight parameter types, never implicit.
            text(at(value, "name")?, false)?;
            index(at(value, "ordinal")?)?;
            let types = &["Bool", "Int", "Float", "Text", "Decimal", "Date", "Timestamp", "UUID"];
            need(in_tuple(at(value, "type_name")?, types))?;
            need(in_tuple(at(value, "nullability")?, &["nullable", "not_null"]))
        }
        "dotted" => {
            let parts = list(at(value, "parts")?).filter(|parts| parts.len() >= 2);
            for item in parts.ok_or(ContractDocumentError { category: DOCUMENT })? {
                text(item, false)?;
            }
            Ok(())
        }
        "call" => {
            let callee = at(value, "callee")?;
            expression(callee)?;
            need(in_set(at(callee, "tag")?, &["name", "dotted"])?)?;
            need_list(at(value, "arguments")?)?.iter().try_for_each(expression)
        }
        "membership" => {
            expression(at(value, "value")?)?;
            need_list(at(value, "options")?)?.iter().try_for_each(expression)?;
            need(matches!(at(value, "negated")?, Value::Bool(_)))
        }
        "cast" => {
            expression(at(value, "value")?)?;
            let target = at(value, "target")?;
            need(!is_none(target))?;
            declared(target)
        }
        _ => {
            let children: &[&str] = match tag {
                "unary" => &["operand"],
                "binary" | "comparison" => &["left", "right"],
                "between" => &["value", "lower", "upper"],
                "is_null" => &["value"],
                _ => &["when_true", "condition", "when_false"],
            };
            for key in children {
                expression(at(value, key)?)?;
            }
            if tag == "is_null" {
                need(matches!(at(value, "negated")?, Value::Bool(_)))
            } else if matches!(tag, "unary" | "binary" | "comparison") {
                text(at(value, "operator")?, false).map(drop)
            } else {
                Ok(())
            }
        }
    }
}

fn declared(value: &Value) -> Checked {
    if is_none(value) {
        return Ok(());
    }
    record(value, &["name", "arguments", "nullability", "location"])?;
    text(at(value, "name")?, false)?;
    need(in_set(at(value, "nullability")?, &["implicit", "nullable", "not_null"])?)?;
    location(at(value, "location")?)?;
    for argument in need_list(at(value, "arguments")?)? {
        record(argument, &["name", "value"])?;
        let name = at(argument, "name")?;
        if !is_none(name) {
            text(name, false)?;
        }
        expression(at(argument, "value")?)?;
    }
    Ok(())
}

fn symbol(value: &Value) -> Checked {
    if is_none(value) {
        return Ok(());
    }
    record(value, &["identity", "location"])?;
    nominal(at(value, "identity")?)?;
    location(at(value, "location")?)
}

fn output(value: &Value, holder: fn(&Value) -> Checked) -> Checked {
    record(value, &["kind", "position", "producer", "owner", "field_count"])?;
    need(is_str(at(value, "kind")?, "relation_output"))?;
    for key in ["position", "producer", "field_count"] {
        index(at(value, key)?)?;
    }
    holder(at(value, "owner")?)
}

fn import_site(value: &Value) -> Checked {
    record(
        value,
        &["module", "namespace", "kind", "local_name", "target_module", "exported_name", "statement", "item"],
    )?;
    for key in ["module", "target_module"] {
        path(at(value, key)?)?;
    }
    for key in ["local_name", "exported_name"] {
        text(at(value, key)?, false)?;
    }
    for key in ["statement", "item"] {
        index(at(value, key)?)?;
    }
    need(in_set(at(value, "namespace")?, NAMESPACES)?)?;
    need(in_set(at(value, "kind")?, DECLARATION_KINDS)?)
}

/// A retained nominal access route, without loading its modules.
fn origin(value: &Value) -> Checked {
    record(value, &["module", "namespace", "kind", "local_name", "target", "local", "import", "hops"])?;
    path(at(value, "module")?)?;
    text(at(value, "local_name")?, false)?;
    let target = at(value, "target")?;
    owner(target)?;
    let identity = at(target, "identity")?;
    need(py_eq(at(value, "namespace")?, at(identity, "namespace")?))?;
    need(py_eq(at(value, "kind")?, at(identity, "kind")?))?;
    let hops = need_list(at(value, "hops")?)?;
    let (local, import) = (at(value, "local")?, at(value, "import")?);
    if is_none(local) {
        import_site(import)?;
        need(!hops.is_empty())?;
        need(py_eq(at(&hops[0], "import")?, import))?;
    } else {
        owner(local)?;
        need(py_eq(local, target) && is_none(import) && hops.is_empty())?;
        need(py_eq(at(value, "module")?, at(identity, "module")?))?;
        need(py_eq(at(value, "local_name")?, at(identity, "name")?))?;
    }
    for hop in hops {
        record(hop, &["import", "facade", "origin", "target"])?;
        let hop_import = at(hop, "import")?;
        import_site(hop_import)?;
        let facade = at(hop, "facade")?;
        record(facade, &["module", "namespace", "kind", "name", "statement", "item"])?;
        path(at(facade, "module")?)?;
        text(at(facade, "name")?, false)?;
        index(at(facade, "statement")?)?;
        index(at(facade, "item")?)?;
        let hop_target = at(hop, "target")?;
        nominal(hop_target)?;
        need(py_eq(hop_target, identity))?;
        need(
            py_eq(at(hop_import, "target_module")?, at(facade, "module")?)
                && py_eq(at(hop_import, "exported_name")?, at(facade, "name")?),
        )?;
        text(at(hop, "origin")?, false)?;
    }
    for pair in hops.windows(2) {
        need(py_eq(at(at(&pair[0], "facade")?, "module")?, at(at(&pair[1], "import")?, "module")?))?;
    }
    Ok(())
}

fn reference(value: &Value) -> Checked {
    record(value, &["owner", "role", "position"])?;
    let holder = at(value, "owner")?;
    owner(holder)?;
    let role = at(value, "role")?;
    require(in_set(role, &["type_alias_base", "shape_field_type"])?, REFERENCE)?;
    index(at(value, "position")?)?;
    let kind = if is_str(role, "type_alias_base") { "type" } else { "shape" };
    require(is_str(at(at(holder, "identity")?, "kind")?, kind), REFERENCE)
}

fn distinct_json<'a>(values: impl IntoIterator<Item = &'a Value>) -> Checked<bool> {
    let mut seen = HashSet::new();
    for value in values {
        if !seen.insert(sorted_json(value)?) {
            return Ok(false);
        }
    }
    Ok(true)
}

fn provenance_paths(value: &Value) -> Checked {
    record(value, &["reference", "paths"])?;
    let root = at(value, "reference")?;
    reference(root)?;
    let paths = list(at(value, "paths")?).filter(|paths| !paths.is_empty());
    let paths = paths.ok_or(ContractDocumentError { category: DOCUMENT })?;
    require(distinct_json(paths)?, REFERENCE)?;
    for route in paths {
        record(route, &["hops", "builtin", "terminal_reference", "terminal_target"])?;
        let hops = need_list(at(route, "hops")?)?;
        let (builtin, terminal_target) = (at(route, "builtin")?, at(route, "terminal_target")?);
        require(is_none(builtin) != is_none(terminal_target), REFERENCE)?;
        if is_none(builtin) {
            owner(terminal_target)?;
            require(is_none(at(route, "terminal_reference")?) && !hops.is_empty(), REFERENCE)?;
        } else {
            need(in_set(builtin, BUILTINS)?)?;
            reference(at(route, "terminal_reference")?)?;
        }
        let mut previous: Option<&Value> = None;
        let mut targets = Vec::new();
        for hop in hops {
            record(hop, &["reference", "target", "origin"])?;
            let (hop_reference, hop_target, hop_origin) =
                (at(hop, "reference")?, at(hop, "target")?, at(hop, "origin")?);
            reference(hop_reference)?;
            owner(hop_target)?;
            origin(hop_origin)?;
            require(py_eq(hop_target, at(hop_origin, "target")?), REFERENCE)?;
            let module = at(at(at(hop_reference, "owner")?, "identity")?, "module")?;
            require(py_eq(at(hop_origin, "module")?, module), REFERENCE)?;
            let linked = match previous {
                None => py_eq(hop_reference, root),
                Some(previous) => py_eq(at(hop_reference, "owner")?, previous),
            };
            require(linked, REFERENCE)?;
            previous = Some(hop_target);
            targets.push(hop_target);
        }
        require(distinct_json(targets)?, REFERENCE)?;
        let terminal = match previous {
            None => py_eq(at(route, "terminal_reference")?, root),
            Some(previous) if is_none(builtin) => py_eq(terminal_target, previous),
            Some(previous) => py_eq(at(at(route, "terminal_reference")?, "owner")?, previous),
        };
        require(terminal, REFERENCE)?;
    }
    Ok(())
}

/// One document walk: type reach order, export coordinates and leaf total.
struct Walk<'a> {
    types: &'a [Value],
    budget: Budget,
    meanings: Option<&'a [Value]>,
    computed_reached: [bool; 2],
    reached: Vec<i64>,
    ports: HashSet<i64>,
    leaves: i64,
    owners: HashMap<(&'static str, i64), &'a Value>,
    elements: HashMap<(i64, i64, i64), &'a Value>,
}

impl<'a> Walk<'a> {
    /// A relation's own coordinate belongs to that one relation owner.
    fn owned(&mut self, kind: &'static str, position: &Value, holder: &'a Value) -> Checked {
        let position = int_of(position).ok_or(ContractDocumentError { category: DOCUMENT })?;
        require(py_eq(self.owners.entry((kind, position)).or_insert(holder), holder), REFERENCE)
    }

    /// A `type_declaration` reference into `types`, reached in first-use order.
    fn type_reference(&mut self, value: &Value) -> Checked<i64> {
        record(value, &["kind", "index"])?;
        require(is_str(at(value, "kind")?, "type_declaration"), REFERENCE)?;
        let position = index(at(value, "index")?)?;
        require(usize::try_from(position).is_ok_and(|p| p < self.types.len()), REFERENCE)?;
        self.budget.reference()?;
        if !self.reached.contains(&position) {
            self.reached.push(position);
        }
        Ok(position)
    }

    fn type_owner_identity(&self, position: i64) -> Checked<&'a Value> {
        let typ = usize::try_from(position).ok().and_then(|p| self.types.get(p));
        at(at(typ.ok_or(ContractDocumentError { category: DOCUMENT })?, "owner")?, "identity")
    }
}

fn order_value_type(walk: &mut Walk<'_>, value: &Value) -> Checked {
    record(value, &["kind", "type_kind", "name", "nullability", "declaration"])?;
    let type_kind = at(value, "type_kind")?;
    need(is_str(at(value, "kind")?, "known") && in_set(type_kind, &["builtin", "type_alias", "enum"])?)?;
    text(at(value, "name")?, false)?;
    need(in_set(at(value, "nullability")?, NULLABILITY)?)?;
    let declaration = at(value, "declaration")?;
    if !is_none(declaration) {
        walk.type_reference(declaration).map(drop)
    } else if is_str(type_kind, "builtin") {
        Ok(())
    } else {
        fail(REFERENCE)
    }
}

const PORT_KINDS: &[&str] = &[
    "source_port",
    "input_port",
    "export",
    "stage_port",
    "join_port",
    "result_port",
    "set_column",
    "group_key",
    "aggregate",
    "window",
    "let_value",
    "expression",
    "aggregate_projection",
    "window_projection",
];

fn prepared_order(walk: &mut Walk<'_>, value: &Value) -> Checked {
    record(value, &["order", "item", "expression", "value", "value_type", "uses"])?;
    coordinate(at(value, "order")?, &["relation_order"])?;
    coordinate(at(value, "item")?, &["order_item"])?;
    coordinate(at(value, "expression")?, &["order_expression"])?;
    coordinate(at(value, "value")?, &["order_expression", "hidden_order_requirement", "result_port"])?;
    for (position, entry) in need_list(at(value, "uses")?)?.iter().enumerate() {
        record(entry, &["position", "expression", "value_type", "scope", "ports", "requirement"])?;
        require(int_of(at(entry, "position")?) == i64::try_from(position).ok(), "INDEX")?;
        expression(at(entry, "expression")?)?;
        order_value_type(walk, at(entry, "value_type")?)?;
        coordinate(at(entry, "scope")?, &["definition", "result_boundary"])?;
        let ports = need_list(at(entry, "ports")?)?;
        for port in ports {
            coordinate(port, PORT_KINDS)?;
        }
        let requirement = at(entry, "requirement")?;
        if !is_none(requirement) {
            coordinate(requirement, &["hidden_order_requirement"])?;
        }
        require(ports.is_empty() != is_none(requirement), REFERENCE)?;
    }
    order_value_type(walk, at(value, "value_type")?)
}

fn ints(value: &Value) -> Option<Vec<i64>> {
    list(value)?.iter().map(int_of).collect()
}

/// The one closed civil Timestamp law of a source entry or the clock.
fn timestamp_law(law: &Value) -> Checked {
    record(law, &["kind", "calendar", "resolution", "timezone", "lower", "upper"])?;
    let words = ["kind", "calendar", "resolution", "timezone"];
    for key in words {
        need(matches!(at(law, key)?, Value::Str(_)))?;
    }
    for key in ["lower", "upper"] {
        let bound = need_list(at(law, key)?)?;
        need(bound.len() == 7 && bound.iter().all(|n| matches!(n, Value::Int(_))))?;
    }
    let expected = ["timestamp", "proleptic_gregorian", "microsecond", "absent"];
    let same = words.iter().zip(expected).all(|(key, word)| get(law, key).is_some_and(|v| is_str(v, word)))
        && ints(at(law, "lower")?) == Some(vec![1000, 1, 1, 0, 0, 0, 0])
        && ints(at(law, "upper")?) == Some(vec![9999, 12, 31, 23, 59, 59, 499_999]);
    require(same, "MEANING")
}

fn scalar_meaning_description<'a>(value: &'a Value, budget: &Budget) -> Checked<&'a [Value]> {
    record(value, &["format", "sources"])?;
    require(is_str(at(value, "format")?, "pietto.scalar-meaning.v1"), "TAG")?;
    let sources = list(at(value, "sources")?).filter(|sources| sources.len() <= budget.limits.fields);
    let sources = sources.ok_or(ContractDocumentError { category: DOCUMENT })?;
    let mut coordinates = HashSet::new();
    for (ordinal, entry) in sources.iter().enumerate() {
        record(entry, &["ordinal", "port", "output", "position", "declared", "canonical", "type_resolution", "law"])?;
        require(int_of(at(entry, "ordinal")?) == i64::try_from(ordinal).ok(), "INDEX")?;
        let port = at(entry, "port")?;
        coordinate(port, &["source_port"])?;
        require(coordinates.insert(int_of(at(port, "position")?)), REFERENCE)?;
        let source = at(entry, "output")?;
        output(source, owner)?;
        require(is_str(at(at(at(source, "owner")?, "identity")?, "kind")?, "source"), REFERENCE)?;
        let position = index(at(entry, "position")?)?;
        require(Some(position) < int_of(at(source, "field_count")?), REFERENCE)?;
        let declaration = at(entry, "declared")?;
        declared(declaration)?;
        let canonical = at(entry, "canonical")?;
        record(canonical, &["kind", "name", "symbol"])?;
        let kind = at(canonical, "name")?;
        let builtin = is_str(at(canonical, "kind")?, "builtin") && is_none(at(canonical, "symbol")?);
        require(builtin && in_set(kind, &["Timestamp", "UUID"])?, "TAG")?;
        let plain = !is_none(declaration)
            && py_eq(at(declaration, "name")?, kind)
            && list(at(declaration, "arguments")?).is_some_and(<[Value]>::is_empty);
        require(plain, REFERENCE)?;
        let resolution = at(entry, "type_resolution")?;
        record(resolution, RESOLUTION)?;
        let direct = is_str(at(resolution, "direct_kind")?, "builtin")
            && is_str(at(resolution, "canonical_kind")?, "builtin")
            && py_eq(at(resolution, "canonical_name")?, kind)
            && list(at(resolution, "aliases")?).is_some_and(<[Value]>::is_empty)
            && is_none(at(resolution, "target")?);
        require(direct, REFERENCE)?;
        let origins = list(at(resolution, "origins")?).filter(|origins| !origins.is_empty());
        for item in origins.ok_or(ContractDocumentError { category: DOCUMENT })? {
            provenance_paths(item)?;
        }
        let law = at(entry, "law")?;
        if is_str(kind, "Timestamp") {
            timestamp_law(law)?;
        } else {
            record(law, &["kind", "byte_order", "byte_width"])?;
            let uuid = is_str(at(law, "kind")?, "uuid")
                && is_str(at(law, "byte_order")?, "big_endian")
                && int_of(at(law, "byte_width")?) == Some(16);
            require(uuid, "MEANING")?;
        }
    }
    Ok(sources)
}

/// One leaf's identity, port and output under its parent relation.
fn leaf_port<'a>(
    walk: &mut Walk<'a>,
    leaf: &'a Value,
    position: usize,
    siblings: &'a [Value],
    parent_owner: &'a Value,
    parent_output: &Value,
    holder: fn(&Value) -> Checked,
) -> Checked {
    let ordinal = i64::try_from(position).ok();
    require(int_of(at(leaf, "ordinal")?) == ordinal, "INDEX")?;
    let label = at(leaf, "label")?;
    text(label, false)?;
    let identity = at(leaf, "identity")?;
    record(identity, &["owner", "kind", "position", "name"])?;
    let identity_owner = at(identity, "owner")?;
    holder(identity_owner)?;
    let same = py_eq(identity_owner, parent_owner)
        && is_str(at(identity, "kind")?, "relation_output")
        && int_of(at(identity, "position")?) == ordinal
        && py_eq(at(identity, "name")?, label);
    require(same, REFERENCE)?;
    let port = at(leaf, "port")?;
    record(port, &["coordinate", "owner", "producer"])?;
    let port_coordinate = at(port, "coordinate")?;
    coordinate(port_coordinate, &["export"])?;
    let port_owner = at(port, "owner")?;
    coordinate(port_owner, &["definition"])?;
    walk.owned("definition", at(port_owner, "position")?, parent_owner)?;
    let producer = at(port, "producer")?;
    if !is_none(producer) {
        coordinate(producer, &["source_port", "input_port", "export"])?;
    }
    let key = int_of(at(port_coordinate, "position")?).ok_or(ContractDocumentError { category: DOCUMENT })?;
    require(walk.ports.insert(key), REFERENCE)?;
    let leaf_output = at(leaf, "output")?;
    output(leaf_output, holder)?;
    let leaf_position = index(at(leaf, "position")?)?;
    require(py_eq(leaf_output, parent_output) && Some(leaf_position) == ordinal, REFERENCE)?;
    let first = siblings.first().ok_or(ContractDocumentError { category: DOCUMENT })?;
    require(py_eq(port_owner, at(at(first, "port")?, "owner")?), REFERENCE)
}

fn provenance(value: &Value) -> Checked {
    if is_none(value) {
        return Ok(());
    }
    record(value, &["kind", "symbol", "location"])?;
    let kinds = &[
        "source_field",
        "direct_projection",
        "derived_expression",
        "let_derived",
        "expression",
        "aggregate",
        "unknown",
    ];
    need(in_set(at(value, "kind")?, kinds)?)?;
    symbol(at(value, "symbol")?)?;
    location(at(value, "location")?)
}

fn nullabilities(leaf: &Value) -> Checked {
    need(in_set(at(leaf, "nullability")?, NULLABILITY)? && in_set(at(leaf, "declared_nullability")?, NULLABILITY)?)
}

fn scalar_leaf<'a>(
    walk: &mut Walk<'a>,
    leaf: &'a Value,
    position: usize,
    siblings: &'a [Value],
    parent_owner: &'a Value,
    parent_output: &Value,
    holder: fn(&Value) -> Checked,
) -> Checked {
    let meaning = get(leaf, "meaning");
    if meaning.is_some() {
        let mut names = SCALAR_LEAF.to_vec();
        names.push("meaning");
        record(leaf, &names)?;
    } else {
        record(leaf, SCALAR_LEAF)?;
    }
    leaf_port(walk, leaf, position, siblings, parent_owner, parent_output, holder)?;
    let declaration = at(leaf, "declared")?;
    declared(declaration)?;
    let canonical = at(leaf, "canonical")?;
    record(canonical, &["kind", "name", "symbol"])?;
    let (kind, name, canonical_symbol) = (at(canonical, "kind")?, at(canonical, "name")?, at(canonical, "symbol")?);
    require(in_set(kind, &["builtin", "type", "enum"])?, "TAG")?;
    text(name, false)?;
    symbol(canonical_symbol)?;
    let builtin = is_str(kind, "builtin");
    need(builtin == is_none(canonical_symbol))?;
    if builtin {
        require(in_tuple(name, BUILTINS), "TAG")?;
    }
    if let Some(computed) = COMPUTED.iter().position(|law| meaning.is_some_and(|m| is_str(m, law))) {
        require(builtin && is_str(name, "Timestamp") && is_none(canonical_symbol), REFERENCE)?;
        walk.computed_reached[computed] = true;
        walk.budget.reference()?;
    } else if let Some(meanings) = walk.meanings.filter(|_| builtin && in_tuple(name, &["Timestamp", "UUID"])) {
        let entry = meaning.and_then(int_of).and_then(|m| usize::try_from(m).ok()).and_then(|m| meanings.get(m));
        let entry = entry.ok_or(ContractDocumentError { category: REFERENCE })?;
        require(py_eq(at(entry, "canonical")?, canonical), REFERENCE)?;
        walk.budget.reference()?;
    } else {
        require(meaning.is_none(), REFERENCE)?;
    }
    nullabilities(leaf)?;
    need(in_set(at(leaf, "role")?, &["ordinary_row_value", "group_key", "aggregate_result", "window_result"])?)?;
    provenance(at(leaf, "provenance")?)?;
    let resolution = at(leaf, "type_resolution")?;
    if is_none(resolution) {
        return Ok(());
    }
    record(resolution, RESOLUTION)?;
    need(!is_none(declaration))?;
    let canonical_kind = at(resolution, "canonical_kind")?;
    need(py_eq(canonical_kind, kind) && py_eq(at(resolution, "canonical_name")?, name))?;
    let direct = at(resolution, "direct_kind")?;
    need(in_set(direct, &["builtin", "type", "enum"])?)?;
    let (aliases, origins) = (list(at(resolution, "aliases")?), list(at(resolution, "origins")?));
    let (Some(aliases), Some(origins)) = (aliases, origins) else { return fail(DOCUMENT) };
    let target = at(resolution, "target")?;
    let mut local = Vec::new();
    for item in aliases.iter().chain((!is_none(target)).then_some(target)) {
        local.push(walk.type_reference(item)?);
    }
    require(local.iter().collect::<HashSet<_>>().len() == local.len(), REFERENCE)?;
    for position in &local[..aliases.len()] {
        require(is_str(at(walk.type_owner_identity(*position)?, "kind")?, "type"), REFERENCE)?;
    }
    need(is_str(direct, "type") == !aliases.is_empty())?;
    need(is_str(canonical_kind, "enum") == !is_none(target))?;
    if let Some(&position) = local.get(aliases.len()) {
        let identity = walk.type_owner_identity(position)?;
        let enum_ok =
            is_str(at(identity, "kind")?, "enum") && py_eq(at(identity, "name")?, at(resolution, "canonical_name")?);
        require(enum_ok, REFERENCE)?;
    }
    require(!origins.is_empty(), REFERENCE)?;
    origins.iter().try_for_each(provenance_paths)
}

fn ordering<'a>(
    walk: &mut Walk<'a>,
    value: &'a Value,
    expected_owner: &'a Value,
    holder: fn(&Value) -> Checked,
) -> Checked {
    record(value, &["kind", "owner", "keys"])?;
    need(in_set(at(value, "kind")?, &["provided", "final"])?)?;
    let value_owner = at(value, "owner")?;
    holder(value_owner)?;
    need(py_eq(value_owner, expected_owner))?;
    let keys = list(at(value, "keys")?).filter(|keys| !keys.is_empty());
    let keys = keys.ok_or(ContractDocumentError { category: DOCUMENT })?;
    for (position, key) in keys.iter().enumerate() {
        record(key, &["position", "expression", "authored_direction", "direction", "nulls", "prepared"])?;
        require(int_of(at(key, "position")?) == i64::try_from(position).ok(), "INDEX")?;
        expression(at(key, "expression")?)?;
        let authored = at(key, "authored_direction")?;
        need(is_none(authored) || in_set(authored, &["asc", "desc"])?)?;
        let direction = if is_str(authored, "desc") { "desc" } else { "asc" };
        need(is_str(at(key, "direction")?, direction))?;
        need(in_set(at(key, "nulls")?, &["last", "first"])?)?;
        let prepared = at(key, "prepared")?;
        prepared_order(walk, prepared)?;
        require(py_eq(at(prepared, "order")?, at(at(&keys[0], "prepared")?, "order")?), REFERENCE)?;
    }
    let mut items = HashSet::new();
    for key in keys {
        items.insert(int_of(at(at(at(key, "prepared")?, "item")?, "position")?));
    }
    require(items.len() == keys.len(), REFERENCE)?;
    let order = at(at(at(&keys[0], "prepared")?, "order")?, "position")?;
    walk.owned("relation_order", order, expected_owner)
}

/// One collection: container facts, then its closed one-level element.
fn nested_leaf<'a>(walk: &mut Walk<'a>, leaf: &'a Value, position: usize, doc: &'a Value) -> Checked {
    record(leaf, NESTED_LEAF)?;
    let siblings = need_list(at(doc, "fields")?)?;
    leaf_port(walk, leaf, position, siblings, at(doc, "owner")?, at(doc, "output")?, owner)?;
    require(is_str(at(leaf, "kind")?, "collection"), "TAG")?;
    nullabilities(leaf)?;
    // A nested GROUP BY key (D73.05) keeps its group key role.
    need(in_set(at(leaf, "role")?, &["ordinary_row_value", "group_key"])?)?;
    provenance(at(leaf, "provenance")?)?;
    let element = at(leaf, "element")?;
    record(element, &["owner", "output", "multiplicity", "nullability", "ordering", "field_count", "fields"])?;
    let let_ = at(element, "owner")?;
    let_owner(let_)?;
    let field_count = index(at(element, "field_count")?)?;
    walk.leaves += field_count;
    require(usize::try_from(walk.leaves).is_ok_and(|n| n <= walk.budget.limits.fields), LIMIT)?;
    let position_of = |key: &str| at(let_, key).map(int_of).map(Option::unwrap_or_default);
    let key = (position_of("module_position")?, position_of("declaration_position")?, position_of("let_position")?);
    // One let has one element: collecting it again repeats the same record.
    if let Some(first) = walk.elements.get(&key) {
        return require(sorted_json(element)? == sorted_json(first)?, REFERENCE);
    }
    walk.elements.insert(key, element);
    let element_output = at(element, "output")?;
    output(element_output, let_owner)?;
    need(py_eq(at(element_output, "owner")?, let_))?;
    walk.owned("relation_output", at(element_output, "position")?, let_)?;
    // Closed by this version: relaxing either constant needs another format.
    need(is_str(at(element, "multiplicity")?, "bag") && is_str(at(element, "nullability")?, "non_null"))?;
    let element_ordering = at(element, "ordering")?;
    need(!is_none(element_ordering))?;
    let children = list(at(element, "fields")?).filter(|children| {
        !children.is_empty()
            && i64::try_from(children.len()).ok() == Some(field_count)
            && get(element_output, "field_count").and_then(int_of) == Some(field_count)
    });
    let children = children.ok_or(ContractDocumentError { category: DOCUMENT })?;
    for (child_position, child) in children.iter().enumerate() {
        scalar_leaf(walk, child, child_position, children, let_, element_output, let_owner)?;
    }
    ordering(walk, element_ordering, let_, let_owner)
}

fn validate(doc: &Value, limits: DocumentLimits) -> Checked {
    let budget = bounded(doc, limits)?;
    let meaning = get(doc, "scalar_meaning");
    let computed = COMPUTED.map(|name| get(doc, name));
    let mut names = vec!["format", "owner", "output", "field_count", "fields", "types", "multiplicity", "ordering"];
    names.extend(meaning.map(|_| "scalar_meaning"));
    names.extend(COMPUTED.iter().zip(computed).filter_map(|(name, law)| law.map(|_| *name)));
    record(doc, &names)?;
    let meanings = meaning.map(|meaning| scalar_meaning_description(meaning, &budget)).transpose()?;
    computed.into_iter().flatten().try_for_each(timestamp_law)?;
    let format = at(doc, "format")?;
    require(in_tuple(format, &[FORMAT, FORMAT_V2]), "VERSION")?;
    let doc_owner = at(doc, "owner")?;
    owner(doc_owner)?;
    need(in_set(at(at(doc_owner, "identity")?, "kind")?, &["table", "query"])?)?;
    let doc_output = at(doc, "output")?;
    output(doc_output, owner)?;
    need(py_eq(at(doc_output, "owner")?, doc_owner))?;
    let field_count = index(at(doc, "field_count")?)?;
    require(usize::try_from(field_count).is_ok_and(|n| n <= budget.limits.fields), LIMIT)?;
    let fields = list(at(doc, "fields")?).filter(|fields| {
        i64::try_from(fields.len()).ok() == Some(field_count)
            && get(doc_output, "field_count").and_then(int_of) == Some(field_count)
    });
    let fields = fields.ok_or(ContractDocumentError { category: DOCUMENT })?;
    need(is_str(at(doc, "multiplicity")?, "bag"))?;
    let types = need_list(at(doc, "types")?)?;
    for (position, typ) in types.iter().enumerate() {
        record(typ, &["id", "owner", "base", "ensures", "members"])?;
        require(int_of(at(typ, "id")?) == i64::try_from(position).ok(), "INDEX")?;
        let type_owner = at(typ, "owner")?;
        owner(type_owner)?;
        let kind = at(at(type_owner, "identity")?, "kind")?;
        need(in_set(kind, &["type", "enum"])?)?;
        let base = at(typ, "base")?;
        declared(base)?;
        let (Some(ensures), Some(members)) = (list(at(typ, "ensures")?), list(at(typ, "members")?)) else {
            return fail(DOCUMENT);
        };
        let alias = is_str(kind, "type");
        need(alias == !is_none(base))?;
        need(if alias { members.is_empty() } else { ensures.is_empty() })?;
        ensures.iter().try_for_each(expression)?;
        for item in members {
            text(item, false)?;
        }
    }
    let owners: Vec<&Value> = types.iter().map(|typ| at(typ, "owner")).collect::<Checked<_>>()?;
    require(distinct_json(owners)?, REFERENCE)?;
    let leaves = field_count;
    let mut walk = Walk {
        types,
        budget,
        meanings,
        computed_reached: [false; 2],
        reached: Vec::new(),
        ports: HashSet::new(),
        leaves,
        owners: HashMap::new(),
        elements: HashMap::new(),
    };
    walk.owned("relation_output", at(doc_output, "position")?, doc_owner)?;
    let v2 = is_str(format, FORMAT_V2);
    let mut nested = false;
    for (position, leaf) in fields.iter().enumerate() {
        if v2 && has(leaf, "element") {
            nested_leaf(&mut walk, leaf, position, doc)?;
            nested = true;
        } else {
            scalar_leaf(&mut walk, leaf, position, fields, doc_owner, doc_output, owner)?;
        }
    }
    // One meaning, one encoding: a contract without a collection is only v1,
    // and a computed time's law is described only while a leaf reads it.
    require(nested == v2, "VERSION")?;
    require(walk.computed_reached == computed.map(|law| law.is_some()), REFERENCE)?;
    let doc_ordering = at(doc, "ordering")?;
    if !is_none(doc_ordering) {
        ordering(&mut walk, doc_ordering, doc_owner, owner)?;
    }
    let all: Vec<i64> = (0..i64::try_from(types.len()).unwrap_or(i64::MAX)).collect();
    require(walk.reached == all, REFERENCE)
}

/// `validate_document(doc, limits=limits)`.
///
/// # Errors
/// The document's first rejection category.
pub fn validate_document(doc: &Value, limits: DocumentLimits) -> Checked {
    validate(doc, limits)
}

/// `_canonical(doc)`: sorted compact UTF-8 JSON and one final LF.
fn canonical(doc: &Value) -> Checked<Vec<u8>> {
    // Unreachable after validation: no float, wide int or lone surrogate is left.
    let mut bytes = dumps_canonical(doc).map_err(|_| ContractDocumentError { category: DOCUMENT })?;
    bytes.push(b'\n');
    Ok(bytes)
}

/// `encode_document(doc, limits=limits)`.
///
/// # Errors
/// A validation category, or `LIMIT` past the byte limit.
pub fn encode_document(doc: &Value, limits: DocumentLimits) -> Checked<Vec<u8>> {
    validate_document(doc, limits)?;
    let result = canonical(doc)?;
    require(result.len() <= limits_for(limits).bytes, LIMIT)?;
    Ok(result)
}

fn hook_error() -> PyError {
    PyError { kind: PyErrorKind::ValueError, message: String::new() }
}

/// `_integer(value)`: a JSON integer is a decimal index of at most 10 digits.
fn integer(value: &str) -> Checked<Value> {
    let digits = value.as_bytes();
    let decimal =
        digits == b"0" || (digits.first().is_some_and(|b| *b != b'0') && digits.iter().all(u8::is_ascii_digit));
    require(digits.len() <= 10 && decimal, "NUMBER")?;
    let number = Value::Int(PyInt::from_decimal(false, value).ok_or(ContractDocumentError { category: "NUMBER" })?);
    index(&number)?;
    Ok(number)
}

fn read(data: &[u8], limits: DocumentLimits) -> Checked<Value> {
    let limit = limits_for(limits);
    require(data.len() <= limit.bytes, LIMIT)?;
    let source = decode_utf8(data, Errors::Strict).map_err(|_| ContractDocumentError { category: "UTF8" })?;
    // Only count structural delimiters outside strings; JSON syntax stays stdlib-owned.
    let (mut depth, mut values, mut records) = (0_i64, 0_usize, 0_usize);
    let (mut quoted, mut escaped, mut scalar) = (false, false, false);
    for cp in source.code_points() {
        let ch = char::from_u32(cp).unwrap_or('\u{FFFD}');
        if quoted {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                quoted = false;
            }
        } else if ch == '"' {
            quoted = true;
            scalar = false;
            values += 1;
        } else if matches!(ch, '[' | '{') {
            depth += 1;
            values += 1;
            records += usize::from(ch == '{');
            scalar = false;
        } else if matches!(ch, ']' | '}') {
            depth -= 1;
            scalar = false;
        } else if matches!(ch, ',' | ':' | ' ' | '\t' | '\r' | '\n') {
            scalar = false;
        } else if !scalar {
            values += 1;
            scalar = true;
        }
        let deep = usize::try_from(depth).is_ok_and(|d| d > limit.depth);
        require(!deep && values <= limit.values && records <= limit.records, LIMIT)?;
    }
    let raised: Cell<Option<&'static str>> = Cell::new(None);
    let raise = |category: &'static str| {
        raised.set(Some(category));
        hook_error()
    };
    let mut hooks = Hooks {
        parse_float: Box::new(|_| Err(raise("NUMBER"))),
        parse_int: Box::new(|t| integer(t).map_err(|e| raise(e.category))),
        parse_constant: Box::new(|_| Err(raise("NUMBER"))),
        object_pairs_hook: Some(Box::new(|pairs: Vec<(PyStr, Value)>| {
            let mut seen = HashSet::new();
            if pairs.iter().any(|(key, _)| !seen.insert(key.clone())) {
                return Err(raise("DUPLICATE_KEY"));
            }
            Ok(Value::Object(pairs.into_iter().map(|(key, value)| (Key::Str(key), value)).collect()))
        })),
        costs: [HookCost::PythonFunction; 4],
    };
    let parsed = loads(&source, &mut hooks);
    drop(hooks);
    let doc = parsed.map_err(|_| ContractDocumentError { category: raised.get().unwrap_or("JSON") })?;
    validate_document(&doc, limit)?;
    require(canonical(&doc)? == data, "CANONICAL")?;
    Ok(doc)
}

/// `ContractView`: canonical bytes already read once.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ContractView {
    pub canonical_bytes: Vec<u8>,
}

impl ContractView {
    /// The `document` property: the bytes read again under the default limits.
    ///
    /// # Errors
    /// A category only for bytes that were not produced by [`decode_contract`].
    pub fn document(&self) -> Checked<Value> {
        read(&self.canonical_bytes, DocumentLimits::default())
    }

    /// The `fields` property.
    ///
    /// # Errors
    /// As [`ContractView::document`].
    pub fn fields(&self) -> Checked<Vec<Value>> {
        let doc = self.document()?;
        Ok(get(&doc, "fields").and_then(list).map(<[Value]>::to_vec).unwrap_or_default())
    }
}

/// `decode_contract(data, limits=limits)`.
///
/// # Errors
/// `LIMIT`, `UTF8`, `JSON`, `DUPLICATE_KEY`, `NUMBER`, `INDEX`, a
/// validation category, or `CANONICAL` for valid but non-canonical bytes.
pub fn decode_contract(data: &[u8], limits: DocumentLimits) -> Checked<ContractView> {
    read(data, limits)?;
    Ok(ContractView { canonical_bytes: data.to_vec() })
}

/// `reencode_contract(view, limits=limits)`.
///
/// # Errors
/// As [`decode_contract`] and [`encode_document`].
pub fn reencode_contract(view: &ContractView, limits: DocumentLimits) -> Checked<Vec<u8>> {
    encode_document(&read(&view.canonical_bytes, limits)?, limits)
}
