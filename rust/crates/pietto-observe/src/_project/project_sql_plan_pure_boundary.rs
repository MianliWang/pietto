//! Mirror of `pietto._project.project_sql_plan_pure_boundary`: bounded JSON
//! decoding and document consistency for the private Phase65 SQL-plan
//! observation; never executable plan import.
//!
//! Python's `except` clauses fold every exception into one status, so the
//! Rust checks return the folded [`Status`] where Python raises (see `obj`).
//! The decoder hands `_check` a `Record` whose `kind` was not a `str` as an
//! empty kind: neither is in `RECORD_RULES`, so both are `INVALID_RECORD`
//! at the same record.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};

use pyvalue::decimal::PyDecimal;
use pyvalue::json::{DumpsOptions, Key, Value as Json, dumps};
use pyvalue::json_read::{HookCost, Hooks, loads};
use pyvalue::{PyError, PyErrorKind, PyStr, float};

use super::project_sql_plan_portable_schema::{self as schema, Data, Document, Field, Record, Ref, Shape, Tag, Value};
use obj::{P, Rej, need};

mod claims;
#[cfg(test)]
mod forge_tests_l5orphans;
mod obj;
mod ordering;
mod relationships;
mod sources;

/// `Status`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Status {
    Ok,
    InvalidInput,
    InvalidUtf8,
    InvalidJson,
    DuplicateKey,
    UnknownFormat,
    InvalidDocument,
    InvalidRecord,
    InvalidField,
    InvalidValue,
    InvalidRef,
    InvalidRelation,
    ResourceLimit,
}

impl Status {
    /// The member's `.value`.
    #[must_use]
    pub const fn value(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::InvalidInput => "invalid_input",
            Self::InvalidUtf8 => "invalid_utf8",
            Self::InvalidJson => "invalid_json",
            Self::DuplicateKey => "duplicate_key",
            Self::UnknownFormat => "unknown_format",
            Self::InvalidDocument => "invalid_document",
            Self::InvalidRecord => "invalid_record",
            Self::InvalidField => "invalid_field",
            Self::InvalidValue => "invalid_value",
            Self::InvalidRef => "invalid_ref",
            Self::InvalidRelation => "invalid_relation",
            Self::ResourceLimit => "resource_limit",
        }
    }
}

/// `Outcome`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    pub status: Status,
    pub document: Option<Document>,
    pub canonical_bytes: Option<Vec<u8>>,
    pub record_position: Option<usize>,
    pub field_position: Option<usize>,
}

impl Outcome {
    const fn rejected(error: Rej) -> Self {
        Self {
            status: error.status,
            document: None,
            canonical_bytes: None,
            record_position: error.record,
            field_position: error.field,
        }
    }
}

fn text_ok(value: &PyStr) -> P<()> {
    need(value.len() <= schema::MAX_TEXT, Status::ResourceLimit)?;
    need(!value.has_surrogates(), Status::InvalidUtf8)
}

/// `_text(value)` for a payload that may not be a `str`.
fn text(data: &Data) -> P<&PyStr> {
    let Data::Text(value) = data else { return Err(Rej::of(Status::InvalidValue)) };
    text_ok(value)?;
    Ok(value)
}

fn integer(data: &Data) -> P<()> {
    let Data::Text(text) = data else { return Err(Rej::of(Status::InvalidValue)) };
    let bytes = text.as_surrogatepass_bytes();
    let digits = bytes.strip_prefix(b"-").unwrap_or(bytes);
    need(PyStr::from_surrogatepass_bytes(digits).map_or(0, |d| d.len()) <= schema::MAX_DIGITS, Status::ResourceLimit)?;
    let canonical = !digits.is_empty()
        && digits.iter().all(u8::is_ascii_digit)
        && (digits == b"0" || digits[0] != b'0')
        && bytes != b"-0";
    need(canonical, Status::InvalidValue)
}

fn float_hex(data: &Data) -> P<()> {
    let Data::Text(text) = data else { return Err(Rej::of(Status::InvalidValue)) };
    need(text.len() <= 64, Status::InvalidValue)?;
    let value = float::fromhex(text).map_err(|_| Rej::of(Status::InvalidValue))?;
    need(value.is_finite() && float::hex(value).as_bytes() == text.as_surrogatepass_bytes(), Status::InvalidValue)
}

/// The digits of a number written with a dot, as `PyDecimal::format_f` writes them.
fn decimal_text(data: &Data) -> P<()> {
    let digits = text(data)?.as_str().unwrap_or_default();
    need(digits.len() <= schema::MAX_DIGITS, Status::ResourceLimit)?;
    let canonical = PyDecimal::from_literal(digits).is_some_and(|value| value.format_f() == digits);
    need(canonical && !digits.starts_with('-'), Status::InvalidValue)
}

fn reference(r: &Ref) -> P<()> {
    need(!r.domain.is_empty() && r.position < schema::MAX_RECORDS, Status::InvalidRef)
}

fn contains(items: &[&str], value: &PyStr) -> bool {
    items.iter().any(|item| item.as_bytes() == value.as_surrogatepass_bytes())
}

fn validate_value(value: &Value, shape: &Shape, references: &mut Vec<Ref>, depth: usize) -> P<()> {
    need(depth <= schema::MAX_DEPTH, Status::ResourceLimit)?;
    need(shape.tags.contains(&value.tag), Status::InvalidValue)?;
    let data = &value.data;
    match value.tag {
        Tag::Absent => need(matches!(data, Data::None), Status::InvalidValue)?,
        Tag::Boolean => need(matches!(data, Data::Bool(_)), Status::InvalidValue)?,
        Tag::Text => {
            text(data)?;
        }
        Tag::Enum => {
            let value = text(data)?;
            need(contains(shape.enums, value), Status::InvalidValue)?;
        }
        Tag::Integer => integer(data)?,
        Tag::Float => float_hex(data)?,
        Tag::Decimal => decimal_text(data)?,
        Tag::Ref => {
            let Data::Ref(r) = data else { return Err(Rej::of(Status::InvalidRef)) };
            reference(r)?;
            need(contains(shape.domains, &r.domain), Status::InvalidRef)?;
            references.push(r.clone());
            need(references.len() <= schema::MAX_EDGES, Status::ResourceLimit)?;
        }
        Tag::Sequence | Tag::Mapping => {
            let Data::Items(items) = data else { return Err(Rej::of(Status::InvalidValue)) };
            need(items.len() <= schema::MAX_EDGES, Status::ResourceLimit)?;
            need(shape.items.is_some() || items.is_empty(), Status::InvalidValue)?;
            if value.tag == Tag::Sequence {
                for child in items {
                    validate_value(child, shape.items.unwrap_or(shape), references, depth + 1)?;
                }
            } else {
                let Some(keys_shape) = shape.keys else { return Err(Rej::of(Status::InvalidValue)) };
                let mut keys: HashSet<&Value> = HashSet::new();
                for pair in items {
                    let Data::Items(pair_items) = &pair.data else { return Err(Rej::of(Status::InvalidValue)) };
                    let [key, child] = pair_items.as_slice() else { return Err(Rej::of(Status::InvalidValue)) };
                    need(pair.tag == Tag::Sequence, Status::InvalidValue)?;
                    validate_value(key, keys_shape, references, depth + 1)?;
                    validate_value(child, shape.items.unwrap_or(shape), references, depth + 1)?;
                    need(keys.insert(key), Status::InvalidValue)?;
                }
            }
        }
    }
    Ok(())
}

fn wire_value(value: &Value) -> Json {
    let data = match &value.data {
        Data::Ref(r) => Json::Array(vec![Json::Str(r.domain.clone()), Json::Int(r.position.into())]),
        Data::Items(items) => Json::Array(items.iter().map(wire_value).collect()),
        Data::Bool(b) => Json::Bool(*b),
        Data::Text(text) => Json::Str(text.clone()),
        Data::None | Data::Other => Json::Null,
    };
    Json::Array(vec![Json::Str(PyStr::from(value.tag.value())), data])
}

fn wire(document: &Document) -> Json {
    let key = |name: &str| Key::Str(PyStr::from(name));
    let records = document.records.iter().map(|record| {
        let fields = record
            .fields
            .iter()
            .map(|field| Json::Array(vec![Json::Str(field.name.clone()), wire_value(&field.value)]))
            .collect();
        Json::Object(vec![
            (key("kind"), Json::Str(record.kind.clone())),
            (
                key("ref"),
                Json::Array(vec![Json::Str(record.r#ref.domain.clone()), Json::Int(record.r#ref.position.into())]),
            ),
            (key("fields"), Json::Array(fields)),
        ])
    });
    Json::Object(vec![
        (key("format"), Json::Str(document.format.clone())),
        (key("records"), Json::Array(records.collect())),
    ])
}

fn canonical(document: &Document) -> P<Vec<u8>> {
    let options = DumpsOptions { ensure_ascii: false, sort_keys: false, allow_nan: false, compact: true };
    let mut text = dumps(&wire(document), &options).map_err(|_| obj::EXC)?;
    text.push_str("\n");
    let value = text.as_str().ok_or(obj::EXC)?.as_bytes().to_vec();
    need(value.len() <= schema::MAX_BYTES, Status::ResourceLimit)?;
    Ok(value)
}

fn check(document: &Document) -> P<()> {
    need(document.format.as_surrogatepass_bytes() == schema::FORMAT.as_bytes(), Status::UnknownFormat)?;
    need(!document.records.is_empty(), Status::InvalidDocument)?;
    need(document.records.len() <= schema::MAX_RECORDS, Status::ResourceLimit)?;
    let mut declared: HashSet<&Ref> = HashSet::new();
    let mut positions: HashMap<&PyStr, usize> = HashMap::new();
    let mut references: Vec<Ref> = Vec::new();
    let (mut value_count, mut text_bytes) = (0usize, 0usize);
    for (position, record) in document.records.iter().enumerate() {
        let rule = schema::record_rule(&record.kind).ok_or(Rej::of(Status::InvalidRecord))?;
        reference(&record.r#ref)?;
        need(
            record.r#ref.domain.as_surrogatepass_bytes() == rule.domain.as_bytes() && !declared.contains(&record.r#ref),
            Status::InvalidRef,
        )?;
        need(record.r#ref.position == positions.get(&record.r#ref.domain).copied().unwrap_or(0), Status::InvalidRef)?;
        positions.insert(&record.r#ref.domain, record.r#ref.position + 1);
        declared.insert(&record.r#ref);
        need(record.fields.len() == rule.fields.len(), Status::InvalidField)?;
        let mut pending: Vec<(&Value, usize)> = record.fields.iter().map(|field| (&field.value, 0)).collect();
        while let Some((value, depth)) = pending.pop() {
            need(depth <= schema::MAX_DEPTH, Status::ResourceLimit)?;
            value_count += 1;
            need(value_count <= schema::MAX_EDGES * 8, Status::ResourceLimit)?;
            match &value.data {
                Data::Text(text) => {
                    need(text.len() <= schema::MAX_TEXT, Status::ResourceLimit)?;
                    // `.encode("utf-8")` of a lone surrogate: a `ValueError`.
                    text_bytes += text.as_str().ok_or(obj::EXC)?.len();
                    need(text_bytes <= schema::MAX_BYTES, Status::ResourceLimit)?;
                }
                Data::Items(items) => {
                    need(items.len() <= schema::MAX_EDGES, Status::ResourceLimit)?;
                    pending.extend(items.iter().map(|item| (item, depth + 1)));
                }
                _ => {}
            }
        }
        for (ordinal, (field, expected)) in record.fields.iter().zip(rule.fields).enumerate() {
            let checked = need(field.name.as_surrogatepass_bytes() == expected.name.as_bytes(), Status::InvalidField)
                .and_then(|()| validate_value(&field.value, expected.shape, &mut references, 0));
            checked.map_err(|error| Rej { status: error.status, record: Some(position), field: Some(ordinal) })?;
        }
    }
    need(references.iter().all(|r| declared.contains(r)), Status::InvalidRef)?;
    relationships::relationships(&obj::Cx::new(document))
}

/// `evaluate_project_sql_plan_document(document)`.
#[must_use]
pub fn evaluate_project_sql_plan_document(document: &Document) -> Outcome {
    match check(document).and_then(|()| canonical(document)) {
        Ok(bytes) => Outcome {
            status: Status::Ok,
            document: Some(document.clone()),
            canonical_bytes: Some(bytes),
            record_position: None,
            field_position: None,
        },
        Err(error) => Outcome::rejected(error),
    }
}

/// `_input_tree(root)`: bound the parsed containers before building records.
fn input_tree(root: &Json) -> P<()> {
    enum Item<'a> {
        Value(&'a Json, usize),
        Key(&'a Key, usize),
    }
    let mut pending = vec![Item::Value(root, 0)];
    let (mut total, mut nodes) = (0usize, 0usize);
    while let Some(item) = pending.pop() {
        nodes += 1;
        need(nodes <= schema::MAX_EDGES * 8, Status::ResourceLimit)?;
        let (value, depth) = match item {
            Item::Value(value, depth) => (value, depth),
            Item::Key(key, depth) => {
                need(depth <= schema::MAX_DEPTH, Status::ResourceLimit)?;
                let Key::Str(key) = key else { return Err(Rej::of(Status::InvalidInput)) };
                text_ok(key)?;
                total += key.as_surrogatepass_bytes().len();
                need(total <= schema::MAX_BYTES, Status::ResourceLimit)?;
                continue;
            }
        };
        need(depth <= schema::MAX_DEPTH, Status::ResourceLimit)?;
        match value {
            Json::Null | Json::Bool(_) => total += 5,
            Json::Int(int) => {
                need(obj_int(int).is_some_and(|n| n < schema::MAX_RECORDS), Status::InvalidValue)?;
                total += 8;
            }
            Json::Str(text) => {
                text_ok(text)?;
                total += text.as_surrogatepass_bytes().len();
            }
            Json::Float(_) => return Err(Rej::of(Status::InvalidInput)),
            Json::Array(items) => {
                need(items.len() <= schema::MAX_EDGES, Status::ResourceLimit)?;
                pending.extend(items.iter().map(|child| Item::Value(child, depth + 1)));
            }
            Json::Object(pairs) => {
                need(pairs.len() <= schema::MAX_EDGES, Status::ResourceLimit)?;
                need(pairs.iter().all(|(key, _)| matches!(key, Key::Str(_))), Status::InvalidField)?;
                for (key, child) in pairs {
                    pending.push(Item::Key(key, depth + 1));
                    pending.push(Item::Value(child, depth + 1));
                }
            }
        }
        need(total <= schema::MAX_BYTES, Status::ResourceLimit)?;
    }
    Ok(())
}

/// A non-negative `int` that fits `usize`.
fn obj_int(int: &pyvalue::PyInt) -> Option<usize> {
    int.decimal_unlimited().parse().ok()
}

fn lookup<'a>(pairs: &'a [(Key, Json)], name: &str) -> Option<&'a Json> {
    pairs.iter().find_map(|(key, value)| {
        matches!(key, Key::Str(k) if k.as_surrogatepass_bytes() == name.as_bytes()).then_some(value)
    })
}

fn has_keys(value: &Json, names: &[&str]) -> bool {
    matches!(value, Json::Object(pairs) if pairs.len() == names.len() && names.iter().all(|name| lookup(pairs, name).is_some()))
}

fn decode_ref(data: &Json) -> P<Ref> {
    let Json::Array(items) = data else { return Err(Rej::of(Status::InvalidRef)) };
    let [domain, position] = items.as_slice() else { return Err(Rej::of(Status::InvalidRef)) };
    let (Json::Str(domain), Json::Int(position)) = (domain, position) else { return Err(Rej::of(Status::InvalidRef)) };
    let position = obj_int(position).ok_or(Rej::of(Status::InvalidRef))?;
    let result = Ref { domain: domain.clone(), position };
    reference(&result)?;
    Ok(result)
}

fn decode_value(data: &Json) -> P<Value> {
    let Json::Array(items) = data else { return Err(Rej::of(Status::InvalidValue)) };
    let [tag, payload] = items.as_slice() else { return Err(Rej::of(Status::InvalidValue)) };
    let tag = match tag {
        Json::Str(text) => Tag::from_value(text),
        _ => None,
    }
    .ok_or(Rej::of(Status::InvalidValue))?;
    let data = match (tag, payload) {
        (Tag::Ref, _) => Data::Ref(decode_ref(payload)?),
        (Tag::Sequence | Tag::Mapping, Json::Array(children)) => {
            Data::Items(children.iter().map(decode_value).collect::<P<Vec<Value>>>()?)
        }
        (Tag::Sequence | Tag::Mapping, _) => return Err(Rej::of(Status::InvalidValue)),
        (_, Json::Null) => Data::None,
        (_, Json::Bool(b)) => Data::Bool(*b),
        (_, Json::Str(text)) => Data::Text(text.clone()),
        _ => Data::Other,
    };
    Ok(Value { tag, data })
}

fn decode(value: &Json) -> P<Document> {
    input_tree(value)?;
    need(has_keys(value, &["format", "records"]), Status::InvalidDocument)?;
    let Json::Object(pairs) = value else { return Err(Rej::of(Status::InvalidDocument)) };
    let format = match lookup(pairs, "format") {
        Some(Json::Str(text)) if text.as_surrogatepass_bytes() == schema::FORMAT.as_bytes() => text.clone(),
        _ => return Err(Rej::of(Status::UnknownFormat)),
    };
    let rows = match lookup(pairs, "records") {
        Some(Json::Array(rows)) if rows.len() <= schema::MAX_RECORDS => rows,
        _ => return Err(Rej::of(Status::ResourceLimit)),
    };
    let mut records = Vec::with_capacity(rows.len());
    for row in rows {
        need(has_keys(row, &["kind", "ref", "fields"]), Status::InvalidRecord)?;
        let Json::Object(row) = row else { return Err(Rej::of(Status::InvalidRecord)) };
        let Some(Json::Array(items)) = lookup(row, "fields") else { return Err(Rej::of(Status::InvalidField)) };
        let mut fields = Vec::with_capacity(items.len());
        for item in items {
            let pair = match item {
                Json::Array(pair) => pair.as_slice(),
                _ => &[],
            };
            let [Json::Str(name), value] = pair else { return Err(Rej::of(Status::InvalidField)) };
            fields.push(Field { name: name.clone(), value: decode_value(value)? });
        }
        let kind = match lookup(row, "kind") {
            Some(Json::Str(kind)) => kind.clone(),
            _ => PyStr::new(),
        };
        let r#ref = decode_ref(lookup(row, "ref").unwrap_or(&Json::Null))?;
        records.push(Record { kind, r#ref, fields });
    }
    Ok(Document { format, records })
}

/// `decode_project_sql_plan_mapping(value)` for a parsed JSON value.
#[must_use]
pub fn decode_project_sql_plan_mapping(value: &Json) -> Outcome {
    match decode(value) {
        Ok(document) => evaluate_project_sql_plan_document(&document),
        Err(error) => Outcome::rejected(error),
    }
}

/// `_raw_depth(text)`.
fn raw_depth(text: &str) -> P<()> {
    let (mut quoted, mut escaped) = (false, false);
    let mut depth: isize = 0;
    for char in text.chars() {
        if quoted {
            if escaped {
                escaped = false;
            } else if char == '\\' {
                escaped = true;
            } else if char == '"' {
                quoted = false;
            }
        } else if char == '"' {
            quoted = true;
        } else if char == '[' || char == '{' {
            depth += 1;
            need(depth <= 64, Status::ResourceLimit)?;
        } else if char == ']' || char == '}' {
            depth -= 1;
        }
    }
    Ok(())
}

fn hook_error() -> PyError {
    PyError { kind: PyErrorKind::ValueError, message: String::new() }
}

/// `parse_project_sql_plan_document(raw)` for `bytes`.
#[must_use]
pub fn parse_project_sql_plan_document(raw: &[u8]) -> Outcome {
    let bare = |status| Outcome::rejected(Rej::of(status));
    if raw.len() > schema::MAX_BYTES {
        return bare(Status::ResourceLimit);
    }
    let Ok(text) = std::str::from_utf8(raw) else { return bare(Status::InvalidUtf8) };
    if let Err(error) = raw_depth(text) {
        return bare(error.status);
    }
    let rejected: Cell<Option<Status>> = Cell::new(None);
    let reject = |status: Status| -> Result<Json, PyError> {
        rejected.set(Some(status));
        Err(hook_error())
    };
    let mut hooks = Hooks {
        parse_float: Box::new(|_| reject(Status::InvalidValue)),
        parse_int: Box::new(|digits: &str| {
            if digits.len() > 5 {
                return reject(Status::ResourceLimit);
            }
            if digits != "0" && (digits.starts_with('0') || !digits.bytes().all(|b| b.is_ascii_digit())) {
                return reject(Status::InvalidValue);
            }
            Ok(Json::Int(pyvalue::PyInt::from_decimal(false, digits).ok_or_else(hook_error)?))
        }),
        parse_constant: Box::new(|_| reject(Status::InvalidValue)),
        object_pairs_hook: Some(Box::new(|pairs: Vec<(PyStr, Json)>| {
            let mut seen: HashSet<&PyStr> = HashSet::new();
            if !pairs.iter().all(|(key, _)| seen.insert(key)) {
                return reject(Status::DuplicateKey);
            }
            Ok(Json::Object(pairs.into_iter().map(|(key, value)| (Key::Str(key), value)).collect()))
        })),
        costs: [HookCost::PythonFunction; 4],
    };
    let loaded = loads(&PyStr::from(text), &mut hooks);
    drop(hooks);
    match loaded {
        Ok(value) => decode_project_sql_plan_mapping(&value),
        Err(error) => match rejected.get() {
            Some(status) => bare(status),
            None if error.kind == PyErrorKind::RecursionError => bare(Status::ResourceLimit),
            None => bare(Status::InvalidJson),
        },
    }
}

/// `Inspection`: a checked document with its records by reference and kind.
#[derive(Clone, Debug)]
pub struct Inspection {
    pub document: Document,
    pub canonical_bytes: Vec<u8>,
    records: HashMap<Ref, usize>,
    kinds: HashMap<PyStr, Vec<usize>>,
}

impl Inspection {
    /// `Inspection(outcome)`.
    ///
    /// # Errors
    /// The `ValueError` message Python raises for an outcome that is not a
    /// consistent checked document.
    pub fn new(outcome: &Outcome) -> Result<Self, &'static str> {
        let (Status::Ok, Some(document)) = (outcome.status, &outcome.document) else {
            return Err("Portable inspection requires a checked document.");
        };
        let checked = evaluate_project_sql_plan_document(document);
        let (Status::Ok, Some(canonical_bytes)) = (checked.status, checked.canonical_bytes) else {
            return Err("Portable inspection requires a consistent document.");
        };
        if outcome.canonical_bytes.as_ref() != Some(&canonical_bytes) {
            return Err("Portable inspection requires a consistent document.");
        }
        let document = document.clone();
        let records = document.records.iter().enumerate().map(|(i, r)| (r.r#ref.clone(), i)).collect();
        let mut kinds: HashMap<PyStr, Vec<usize>> = HashMap::new();
        for (i, record) in document.records.iter().enumerate() {
            kinds.entry(record.kind.clone()).or_default().push(i);
        }
        Ok(Self { document, canonical_bytes, records, kinds })
    }

    /// `inspection.record(ref)`.
    ///
    /// # Errors
    /// Python's `ValueError` message for a reference the document does not own.
    pub fn record(&self, r: &Ref) -> Result<&Record, &'static str> {
        self.records
            .get(r)
            .map(|&i| &self.document.records[i])
            .ok_or("Portable query requires an owned document reference.")
    }

    /// `inspection.for_kind(kind)`.
    ///
    /// # Errors
    /// Python's `ValueError` message for a kind outside `RECORD_RULES`.
    pub fn for_kind(&self, kind: &PyStr) -> Result<Vec<&Record>, &'static str> {
        if schema::record_rule(kind).is_none() {
            return Err("Portable query requires a closed record kind.");
        }
        Ok(self
            .kinds
            .get(kind)
            .map_or_else(Vec::new, |found| found.iter().map(|&i| &self.document.records[i]).collect()))
    }
}
