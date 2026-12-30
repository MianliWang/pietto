//! Mirror of `pietto._project.project_compiled_verification` (`src/pietto/_project/project_compiled_verification.py`, 9178 lines; Pietto 191f0eed).
//!
//! Ported: `verify_description` and every record check it runs. A check raises what Python
//! raises: a `CompiledError` category, or the class of the exception a malformed record graph
//! raises (`KeyError`, `TypeError`, ...). The laws it reads from crates that are not ported yet
//! (emission, plan requirements, execution sources) come through [`DescriptionLaws`]. The export
//! check is in `export`, the emission and unit checks in `emission` and `units`, the logical
//! export check in `logical`.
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

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use indexmap::{IndexMap, IndexSet};
use pietto_emit::_project::project_sql_emission_ast as emission_ast;
use pietto_emit::_project::project_sql_emission_contract::{
    self as emission_contract, Premise, PremiseScope,
};
use pietto_emit::_project::project_sql_emission_rows as rows;
use pietto_emit::_project::project_sql_emission_verification::_values_column_realization;
use pietto_emit::_project::project_sql_emission_windows as windows;
use pietto_emit::frames::RECURSION_LIMIT;
use pietto_plan::_project::project_sql_plan::MAX_EXPRESSIONS;
use pietto_project_base::_project::project_compiled_schema::{
    AVERAGE_PARTS, Address, BLOCK_READ_OPERATORS, COLLECT_OPERATOR, CompiledError, Conversion,
    Description, FIELDS, MAX_EDGES, MAX_EXPRESSION_DEPTH, MAX_FIELDS, MAX_RECORDS, MEMBERS,
    READ_ONCE, Record, Records, ScalarValue, SchemaError, VERSIONS, Value, captured_reads,
    collection_source, compiled_flag_keys, compiled_grouping_sets, executed_operations, fields_of,
    is_join_law, json_value, positive_equalities, predicate_binding_position, row_bindings,
    scalar_read_port, scalar_wire, selected_relations, unit_captured_reads, unit_position,
    unnest_child_ports,
};
use pietto_project_core::ports::{DecimalValue, PyValue, RealizationDict};
use pietto_project_core::py::BoolOrStr;
use pietto_semantic::generated::time_zones::TIME_ZONES;
use pietto_semantic::semantic::grouping_sets::MOST_FLAGS;
use pyvalue::json::{Key, Value as Json};
use pyvalue::{PyInt, PyStr};
use std::sync::Arc;

use crate::ports::ExecArtifactPort;

pub use pietto_project_base::moved::_project::project_compiled_verification::{RELATIONS, need};

mod emission;
mod export;
mod logical;
mod reliances;
mod units;

pub use emission::{_verify_compiled_emission, EmissionContext, Guard, verify_compiled_emission};
pub(crate) use export::verify_view_export;
pub use export::{verify_any_export, verify_export, verify_predicate_export};
pub use logical::verify_logical_export;
pub use reliances::{read_collations, read_fields};
pub use units::{
    parameters_same, verify_compiled_function_unit, verify_compiled_join_unit,
    verify_compiled_result_unit, verify_compiled_set_unit, verify_compiled_values_unit,
    verify_compiled_window_stage,
};

type R<T> = Result<T, SchemaError>;

/// py: `_project/project_compiled_verification.py:46`
pub static MEMBER_KINDS: LazyLock<IndexMap<&'static str, HashSet<&'static str>>> =
    LazyLock::new(|| {
        let parameters = ["slot", "native_use", "parameter"];
        let targets = ["target", "premise"];
        let obligations = [
            "policy",
            "request",
            "provider",
            "requirement_origin",
            "requirement",
            "requirement_link",
        ];
        let structure = FIELDS
            .iter()
            .map(|(kind, _)| *kind)
            .filter(|k| {
                !parameters.contains(k)
                    && !targets.contains(k)
                    && !obligations.contains(k)
                    && *k != "output"
            })
            .collect();
        IndexMap::from([
            ("structure", structure),
            ("parameters", parameters.into_iter().collect()),
            ("targets", targets.into_iter().collect()),
            ("obligations", obligations.into_iter().collect()),
            ("outputs", HashSet::from(["output"])),
        ])
    });

// Emission refuses a statement by name before it passes one of these limits, which have none. An
// expression has six records or so.
const _: () = assert!(
    MAX_EXPRESSION_DEPTH as i64 >= RECURSION_LIMIT
        && MAX_FIELDS as i64 >= emission_contract::MAX_FIELDS
        && MAX_RECORDS >= 8 * MAX_EXPRESSIONS
        && MAX_EDGES >= 4 * MAX_RECORDS
);

/// py: `_project/project_compiled_verification.py:91`
pub const SERIES_IDENTITY: &str =
    "pg_catalog.generate_series(pg_catalog.int8,pg_catalog.int8,pg_catalog.int8)";

/// py: `_project/project_compiled_verification.py:94`
pub const SERIES_MAX_ROWS: i64 = 1048576;

/// py: `_project/project_compiled_verification.py:95`
pub const VALUES_LOGICAL: [(&str, &str); 10] = [
    ("Int", "non_null"),
    ("Int", "nullable"),
    ("Bool", "non_null"),
    ("Bool", "nullable"),
    ("Float", "non_null"),
    ("Float", "nullable"),
    ("Decimal", "non_null"),
    ("Decimal", "nullable"),
    ("Text", "non_null"),
    ("Text", "nullable"),
];

/// py: `_project/project_compiled_verification.py:100`
pub const VALUES: &[&str] = &[
    "literal",
    "null_literal",
    "parameter_read",
    "read",
    "operation",
    "aggregate_value",
    "window_value",
    "set_value",
    "join_value",
];

/// py: `_project/project_compiled_verification.py:113`
pub const AGGREGATE_ROW_VALUES: &[&str] = &[
    "literal",
    "null_literal",
    "parameter_read",
    "read",
    "operation",
];

/// py: `_project/project_compiled_verification.py:116`
pub const ROLES: &[&str] = &[
    "select",
    "let",
    "where",
    "on",
    "aggregate_argument",
    "satisfying",
    "qualify",
    "window_argument",
    "window_partition",
    "window_order",
    "frame",
    "relation_order",
    "limit",
    "connector",
    "type_argument",
    "unknown",
];

// The kind sets `verify_description` writes as set expressions over the ones above.
const RELATIONS_UNNEST: &[&str] = &[
    "source",
    "scan",
    "row",
    "join",
    "aggregate",
    "window",
    "result",
    "set",
    "values",
    "table_function",
    "unnest",
];
const UNITS: &[&str] = &[
    "scan",
    "row",
    "join",
    "aggregate",
    "window",
    "result",
    "set",
    "values",
    "table_function",
];
const PORT_SOURCES: &[&str] = &[
    "literal",
    "null_literal",
    "parameter_read",
    "read",
    "operation",
    "aggregate_value",
    "window_value",
    "set_value",
    "join_value",
    "field",
    "port",
];
const PREAGGREGATE_ROLES: &[&str] = &[
    "unary",
    "not",
    "binary",
    "comparison",
    "null_test",
    "between",
    "conditional",
    "membership",
    "scalar_call",
    "cast",
];
const CHILD_TAGS: &[&str] = &[
    "Int",
    "Bool",
    "Float",
    "Text",
    "Decimal",
    "Timestamp",
    "Date",
    "UUID",
];

// ---- Python value semantics over record values ----------------------------------------------

fn raise<T>(class: &'static str) -> R<T> {
    Err(SchemaError::Python(class))
}

fn fail<T>(category: &str) -> R<T> {
    Err(SchemaError::Compiled(CompiledError::new(category)))
}

/// `value == "text"`.
fn is(value: &Value, text: &str) -> bool {
    matches!(value, Value::Str(s) if s == text)
}

/// `value in ("a", "b", ...)` over strings.
fn is_in(value: &Value, texts: &[&str]) -> bool {
    matches!(value, Value::Str(s) if texts.contains(&s.as_str()))
}

/// The type of the slot of `literal` at `site`: that of the digits of a Decimal that is part of a
/// value, and None for one that a comparison reads and for another tag.
fn slot_decimal(site: &Record, literal: &Record) -> R<Option<(i64, i64)>> {
    use pietto_plan::_project::project_sql_emission_parameters::{
        DecimalValue, PyValue, decimal_fits, literal_digits,
    };
    let number = match literal.get("value")? {
        Value::Scalar(scalar) => match &scalar.value {
            ScalarValue::Decimal(number) => PyValue::Decimal(DecimalValue::Finite(number.clone())),
            _ => return Ok(None),
        },
        _ => return Ok(None),
    };
    let ancestry = site.get("ancestry")?.tuple().unwrap_or_default();
    let reader = (ancestry.iter().rev())
        .filter_map(|around| around.tuple()?.first())
        .find(|kind| !is(kind, "unary"));
    let comparisons = ["comparison", "between", "membership"];
    if reader.is_some_and(|kind| is_in(kind, &comparisons)) {
        need(decimal_fits(&number, 65, 30), "SLOT_DECIMAL")?;
        return Ok(None);
    }
    let digits = literal_digits(&number);
    need(digits.is_some(), "SLOT_DECIMAL")?;
    Ok(digits)
}

/// `type(value) is int`: the value, when it is one.
fn int(value: &Value) -> Option<i64> {
    match value {
        Value::Int(i) => Some(*i),
        _ => None,
    }
}

/// `type(value) is int and value >= 0`.
fn nonnegative(value: &Value) -> bool {
    int(value).is_some_and(|i| i >= 0)
}

/// `type(value) is str`: the text, when it is one.
fn text(value: &Value) -> Option<&str> {
    match value {
        Value::Str(s) => Some(s),
        _ => None,
    }
}

/// `type(value) is str`: a module path is a `Value::Path`, a str that may hold a lone surrogate.
fn is_str(value: &Value) -> bool {
    matches!(value, Value::Str(_) | Value::Path(_))
}

/// `bool(value)`.
fn truthy(value: &Value) -> bool {
    match value {
        Value::None => false,
        Value::Bool(b) => *b,
        Value::Int(i) => *i != 0,
        Value::Str(s) => !s.is_empty(),
        Value::Path(p) => !p.is_empty(),
        Value::Tuple(items) => !items.is_empty(),
        Value::Address(_) | Value::Scalar(_) => true,
    }
}

/// `value == address`.
fn points(value: &Value, address: &Address) -> bool {
    value.address() == Some(address)
}

fn addressed(address: &Address) -> Value {
    Value::Address(address.clone())
}

/// `len(value)`: a tuple or a string (in code points); a `TypeError` otherwise.
fn length(value: &Value) -> R<usize> {
    match value {
        Value::Tuple(items) => Ok(items.len()),
        Value::Str(s) => Ok(s.chars().count()),
        _ => raise("TypeError"),
    }
}

/// `iter(value)`: a tuple's items or a string's characters; a `TypeError` otherwise.
fn items(value: &Value) -> R<Cow<'_, [Value]>> {
    match value {
        Value::Tuple(items) => Ok(Cow::Borrowed(items)),
        Value::Str(s) => Ok(Cow::Owned(
            s.chars().map(|c| Value::Str(c.to_string())).collect(),
        )),
        _ => raise("TypeError"),
    }
}

/// `item in container`.
fn contains(container: &Value, item: &Value) -> R<bool> {
    match (container, item) {
        (Value::Tuple(items), _) => Ok(items.contains(item)),
        (Value::Str(s), Value::Str(t)) => Ok(s.contains(t.as_str())),
        _ => raise("TypeError"),
    }
}

/// `value[i]` for `i >= 0`.
fn nth(value: &Value, i: usize) -> R<Value> {
    match value {
        Value::Tuple(items) => items
            .get(i)
            .cloned()
            .map_or_else(|| raise("IndexError"), Ok),
        Value::Str(s) => s
            .chars()
            .nth(i)
            .map_or_else(|| raise("IndexError"), |c| Ok(Value::Str(c.to_string()))),
        _ => raise("TypeError"),
    }
}

/// `first, second = value`.
fn pair(value: &Value) -> R<(Value, Value)> {
    let parts = items(value)?;
    match &*parts {
        [a, b] => Ok((a.clone(), b.clone())),
        _ => raise("ValueError"),
    }
}

/// `value == tuple(addresses)`.
fn same_addresses(value: &Value, addresses: &[Address]) -> bool {
    value.tuple().is_some_and(|items| {
        items.len() == addresses.len() && items.iter().zip(addresses).all(|(v, a)| points(v, a))
    })
}

/// `value[:1] == ("collection",)`: a tuple whose first item is the text.
fn _collection(logical: &Value) -> bool {
    logical
        .tuple()
        .is_some_and(|items| items.first().is_some_and(|v| is(v, "collection")))
}

/// `records.get(value)`.
fn lookup<'a>(records: &'a Records, value: &Value) -> Option<&'a Record> {
    value
        .address()
        .and_then(|a| records.get(a))
        .map(Arc::as_ref)
}

/// `records[value]`.
fn at<'a>(records: &'a Records, value: &Value) -> R<&'a Record> {
    lookup(records, value).map_or_else(|| raise("KeyError"), Ok)
}

/// `value.kind`.
fn kind_of(value: &Value) -> R<&str> {
    value.kind()
}

/// `ref` and `refs` of `verify_description`: an address of one of `kinds` that names a record.
struct Refs<'a> {
    records: &'a Records,
}

impl<'a> Refs<'a> {
    fn one(&self, item: &Value, kinds: &[&str]) -> R<&'a Record> {
        match item.address() {
            Some(a) if kinds.contains(&a.kind.as_str()) => self
                .records
                .get(a)
                .map_or_else(|| fail("COMPILED_REFERENCE"), |r| Ok(&**r)),
            _ => fail("COMPILED_REFERENCE"),
        }
    }

    /// A LIMIT or a frame offset that reads a header parameter: an `Int` that is never None.
    fn count(&self, item: &Value) -> R<()> {
        let read = self.one(item, &["parameter_read"])?;
        let parameter = self.one(read.get("parameter")?, &["parameter"])?;
        need(
            is(parameter.get("tag")?, "Int") && *parameter.get("nullable")? == Value::Bool(false),
            "COUNT_PARAMETER",
        )?;
        Ok(())
    }

    fn all(&self, items: &Value, kinds: &[&str]) -> R<Vec<&'a Record>> {
        let Some(items) = items.tuple() else {
            return fail("COMPILED_REFERENCES");
        };
        items.iter().map(|item| self.one(item, kinds)).collect()
    }
}

/// A record value as `json.dumps` sees it: a tuple is a list; an address or a scalar is no JSON
/// value (`TypeError`).
fn value_json(value: &Value) -> R<Json> {
    Ok(match value {
        Value::None => Json::Null,
        Value::Bool(b) => Json::Bool(*b),
        Value::Int(i) => Json::Int((*i).into()),
        Value::Str(s) => Json::Str(PyStr::from(s.as_str())),
        Value::Path(p) => Json::Str(p.clone()),
        Value::Tuple(items) => Json::Array(items.iter().map(value_json).collect::<R<_>>()?),
        Value::Address(_) | Value::Scalar(_) => return raise("TypeError"),
    })
}

fn object(pairs: Vec<(&str, Json)>) -> Json {
    Json::Object(
        pairs
            .into_iter()
            .map(|(k, v)| (Key::Str(PyStr::from(k)), v))
            .collect(),
    )
}

/// `document[key]` of a JSON object.
pub(crate) fn member<'j>(document: &'j Json, key: &str) -> R<&'j Json> {
    match document {
        Json::Object(pairs) => pairs
            .iter()
            .find(|(k, _)| matches!(k, Key::Str(s) if s.as_str() == Some(key)))
            .map_or_else(|| raise("KeyError"), |(_, v)| Ok(v)),
        _ => raise("TypeError"),
    }
}

/// `type(document) is dict and set(document) == set(keys)`.
fn keyed(document: &Json, keys: &[&str]) -> bool {
    match document {
        Json::Object(pairs) => {
            pairs.len() == keys.len()
                && keys.iter().all(|key| {
                    pairs
                        .iter()
                        .any(|(k, _)| matches!(k, Key::Str(s) if s.as_str() == Some(key)))
                })
        }
        _ => false,
    }
}

/// `json == value` for a decoded JSON value and a record value (Python's numeric equality; a list
/// never equals a tuple).
fn json_matches(json: &Json, value: &Value) -> bool {
    fn number(json: &Json) -> Option<f64> {
        match json {
            Json::Bool(b) => Some(f64::from(u8::from(*b))),
            Json::Int(i) => i.decimal_unlimited().parse().ok(),
            Json::Float(f) => Some(*f),
            _ => None,
        }
    }
    match (json, value) {
        (Json::Null, Value::None) => true,
        (Json::Str(s), Value::Str(t)) => s.as_str() == Some(t.as_str()),
        (Json::Str(s), Value::Path(t)) => s == t,
        (Json::Int(i), Value::Int(j)) => i.decimal_unlimited() == j.to_string(),
        (_, Value::Bool(b)) => number(json) == Some(f64::from(u8::from(*b))),
        // shortcut: an int past 2**53 compares through f64 against a JSON float; records hold none.
        (_, Value::Int(j)) => number(json) == Some(*j as f64),
        _ => false,
    }
}

/// `json == {"k": value, ...}` for record values.
fn json_object_matches(json: &Json, pairs: &[(&str, &Value)]) -> bool {
    let keys: Vec<&str> = pairs.iter().map(|(k, _)| *k).collect();
    keyed(json, &keys)
        && pairs
            .iter()
            .all(|(k, v)| member(json, k).is_ok_and(|j| json_matches(j, v)))
}

fn json_text(json: &Json) -> Option<&str> {
    match json {
        Json::Str(s) => s.as_str(),
        _ => None,
    }
}

/// `canonical(value)` of the emission contract.
pub(crate) fn canonical(json: &Json) -> R<Vec<u8>> {
    pietto_emit::_project::project_sql_emission_contract::canonical(json)
        .map_err(|error| SchemaError::Python(error.kind.name()))
}

pub(crate) fn json_of(text: &str) -> R<Json> {
    Ok(json_value(text.as_bytes())?)
}

// ---- The laws of other crates ----------------------------------------------------------------

/// A compiled premise as `_verify_compiled_contract` hands it to the emission premise laws:
/// `Premise(position, key, scope, canonical value)`, with the record's own scope value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompiledPremise {
    pub position: i64,
    pub key: String,
    pub scope: Value,
    pub value: Vec<u8>,
}

/// The laws `verify_description` reads from crates other lanes port (emission, plan requirements,
/// execution sources). Each returns what the Python function returns or raises.
pub trait DescriptionLaws {
    /// `project_sql_emission_ast.resolved_representation_problem(tag, nullability, physical,
    /// family, decimal)`: `nullability` is `False`, `True` or `"unknown"`.
    fn resolved_representation_problem(
        &self,
        tag: &str,
        nullability: &Json,
        physical: &Json,
        family: &str,
        decimal: &Value,
    ) -> R<Option<(String, String)>>;
    /// `project_sql_emission_verification._values_column_realization(tag, decimal, nullable,
    /// cells, family)`, as the canonical text of `{"storage", "nullable", "domain"}` of its
    /// realization; `decimal` is the precision and scale of a Decimal column.
    fn values_column_physical(
        &self,
        tag: &str,
        decimal: Option<(i64, i64)>,
        nullable: bool,
        cells: &[Option<ScalarValue>],
        family: &str,
    ) -> R<String>;
    /// `project_sql_emission_windows.resolved_arguments(function, arguments, records, family)`.
    fn resolved_arguments(
        &self,
        function: &Value,
        arguments: &Value,
        records: &Records,
        family: &str,
    ) -> R<()>;
    /// `project_sql_plan_requirements.verify_compiled_requirement_inputs(records)`.
    fn verify_compiled_requirement_inputs(&self, records: &Records) -> R<()>;
    /// `project_execution_source.identifier(label, family=family)`.
    fn identifier(&self, label: &str, family: &Value) -> R<()>;
    /// `bool(project_sql_emission_ast.operator_premise_problems(premises, family, slots))`.
    fn operator_premise_problems(
        &self,
        premises: &[CompiledPremise],
        family: &str,
        slots: bool,
    ) -> R<bool>;
    /// `bool(project_sql_emission_ast.naming_premise_problems(premises, family))`.
    fn naming_premise_problems(&self, premises: &[CompiledPremise], family: &str) -> R<bool>;
    /// `bool(project_sql_emission_ast.source_premise_problems(premises, family))`.
    fn source_premise_problems(&self, premises: &[CompiledPremise], family: &str) -> R<bool>;
    /// `bool(project_sql_emission_ast.field_premise_problems(premises, representation))`.
    fn field_premise_problems(
        &self,
        premises: &[CompiledPremise],
        representation: &[u8],
    ) -> R<bool>;
}

/// The production laws: the ported functions of emission and plan, and `identifier` of
/// `pietto-exec` through its [`ExecArtifactPort`] (crate-dag 4.2), passed in by the caller.
pub struct Laws<'a, E>(pub &'a E);

/// An emission premise of a compiled one. Only `operator_premise_problems` reads the scope (its
/// statement premises), so the caller passes the statement premises alone there.
fn emission_premises(premises: &[CompiledPremise]) -> Vec<Arc<Premise>> {
    (premises.iter())
        .map(|p| {
            Arc::new(Premise {
                position: p.position,
                key: p.key.clone(),
                scope: PremiseScope::Statement,
                value: p.value.clone(),
            })
        })
        .collect()
}

pub(crate) fn dict_json(dict: &RealizationDict) -> Json {
    Json::Object(
        (dict.iter())
            .map(|(k, v)| (Key::Str(PyStr::from(k.as_str())), v.clone()))
            .collect(),
    )
}

/// The representation of a collected PERCENT_RANK or CUME_DIST, whose domain no contract names.
fn distribution(family: &str, nullable: Json) -> Json {
    let storage = (windows::FLOAT_STORAGE.iter())
        .find(|(name, _)| *name == family)
        .map_or("", |(_, storage)| storage);
    let member = |name: &str, value: Json| (Key::Str(PyStr::from(name)), value);
    Json::Object(vec![
        member("storage", dict_json(&rows::dict(&[("kind", storage)]))),
        member("nullable", nullable),
        member("domain", dict_json(&rows::dict(rows::DISTRIBUTION_FLOAT))),
    ])
}

pub(crate) fn bool_or_str_json(value: &BoolOrStr) -> Json {
    match value {
        BoolOrStr::Bool(b) => Json::Bool(*b),
        BoolOrStr::Str(s) => Json::Str(PyStr::from(s.as_str())),
    }
}

impl<E: ExecArtifactPort> DescriptionLaws for Laws<'_, E> {
    fn resolved_representation_problem(
        &self,
        tag: &str,
        nullability: &Json,
        physical: &Json,
        family: &str,
        decimal: &Value,
    ) -> R<Option<(String, String)>> {
        let nullability = match nullability {
            Json::Bool(b) => BoolOrStr::Bool(*b),
            other => BoolOrStr::Str(json_text(other).unwrap_or_default().to_owned()),
        };
        // `FIELD_DECIMAL` admitted only `None` or a pair of ints.
        let decimal = match decimal.tuple() {
            Some([Value::Int(p), Value::Int(s)]) => Some((*p, *s)),
            _ => None,
        };
        Ok(emission_ast::resolved_representation_problem(
            tag,
            &nullability,
            physical,
            family,
            decimal,
        ))
    }
    fn values_column_physical(
        &self,
        tag: &str,
        decimal: Option<(i64, i64)>,
        nullable: bool,
        cells: &[Option<ScalarValue>],
        family: &str,
    ) -> R<String> {
        let cells: Vec<PyValue> = (cells.iter())
            .map(|cell| match cell {
                None => PyValue::None,
                Some(ScalarValue::Bool(b)) => PyValue::Bool(*b),
                Some(ScalarValue::Int(i)) => PyValue::Int(PyInt::from(*i)),
                Some(ScalarValue::Float(f)) => PyValue::Float(*f),
                Some(ScalarValue::Decimal(d)) => PyValue::Decimal(DecimalValue::Finite(d.clone())),
                Some(ScalarValue::Str(s)) => PyValue::Str(PyStr::from(s.as_str())),
            })
            .collect();
        let (_, derived) =
            _values_column_realization(tag, decimal, &BoolOrStr::Bool(nullable), &cells, family)
                .map_err(|error| {
                    SchemaError::Python(if error == "KeyError" {
                        error
                    } else {
                        "ValueError"
                    })
                })?;
        let physical = Json::Object(vec![
            (
                Key::Str(PyStr::from("storage")),
                dict_json(&derived.storage),
            ),
            (
                Key::Str(PyStr::from("nullable")),
                bool_or_str_json(&derived.nullable),
            ),
            (Key::Str(PyStr::from("domain")), dict_json(&derived.domain)),
        ]);
        String::from_utf8(canonical(&physical)?)
            .map_err(|_| SchemaError::Python("UnicodeDecodeError"))
    }
    fn resolved_arguments(
        &self,
        function: &Value,
        arguments: &Value,
        records: &Records,
        family: &str,
    ) -> R<()> {
        // `function not in ARITY`: every record value is hashable, so a non-text one is absent.
        let Value::Str(function) = function else {
            return Err(SchemaError::Compiled(CompiledError::new(
                "COMPILED_WINDOW_ARITY",
            )));
        };
        windows::resolved_arguments(function, arguments, records, family).map(|_| ())
    }
    fn verify_compiled_requirement_inputs(&self, records: &Records) -> R<()> {
        pietto_plan::_project::project_sql_plan_requirements::verify_compiled_requirement_inputs(
            records,
        )
    }
    fn identifier(&self, label: &str, family: &Value) -> R<()> {
        // A non-text family is not in `("postgres", "mysql")`.
        let family = if let Value::Str(f) = family {
            f.as_str()
        } else {
            ""
        };
        self.0
            .identifier(label, family)
            .map(|_| ())
            .map_err(|_| SchemaError::Python("SourceAdmissionError"))
    }
    fn operator_premise_problems(
        &self,
        premises: &[CompiledPremise],
        family: &str,
        slots: bool,
    ) -> R<bool> {
        let statement: Vec<CompiledPremise> = (premises.iter())
            .filter(|p| matches!(&p.scope, Value::Str(s) if s == "statement"))
            .cloned()
            .collect();
        Ok(
            !emission_ast::operator_premise_problems(&emission_premises(&statement), family, slots)
                .is_empty(),
        )
    }
    fn naming_premise_problems(&self, premises: &[CompiledPremise], family: &str) -> R<bool> {
        Ok(!emission_ast::naming_premise_problems(&emission_premises(premises), family).is_empty())
    }
    fn source_premise_problems(&self, premises: &[CompiledPremise], family: &str) -> R<bool> {
        Ok(!emission_ast::source_premise_problems(&emission_premises(premises), family).is_empty())
    }
    fn field_premise_problems(
        &self,
        premises: &[CompiledPremise],
        representation: &[u8],
    ) -> R<bool> {
        Ok(
            !emission_ast::field_premise_problems(&emission_premises(premises), representation)
                .is_empty(),
        )
    }
}

// ---- Record checks ---------------------------------------------------------------------------

/// py: `_project/project_compiled_verification.py:138`
pub fn _physical_fields(fields: &[&Record]) -> R<bool> {
    for f in fields {
        let source = f.get("source")?;
        if !source.address().is_some_and(|a| a.kind == "source") {
            return Ok(false);
        }
    }
    Ok(true)
}

/// py: `_project/project_compiled_verification.py:156`
pub fn _declares(records: &Records, parent: &Record, r#let: &Record) -> R<bool> {
    if r#let.get("let")?.is_none() || !parent.get("let")?.is_none() {
        return Ok(false);
    }
    for n in ["module", "module_position", "position"] {
        if parent.get(n)? != r#let.get(n)? {
            return Ok(false);
        }
    }
    Ok((records.with("table_function", "owner", &addressed(&parent.address))?).is_empty())
}

/// The several grouping sets of an aggregate over `keys` keys: two or more, each once and with places
/// of keys in rising order, and each key in one of them; and a flag of `values` with places of keys.
fn verify_grouping_sets(
    records: &Records,
    aggregate: &Record,
    keys: usize,
    values: &[&Record],
) -> R<()> {
    let own = Value::Address(aggregate.address.clone());
    let sets = compiled_grouping_sets(records, &aggregate.address)?;
    let mut ok = sets.is_empty() || sets.len() > 1;
    for (position, set) in (0..).zip(records.with("grouping_set", "aggregate", &own)?) {
        ok = ok && *set.get("position")? == Value::Int(position);
    }
    let mut held: HashSet<&usize> = HashSet::new();
    let distinct: HashSet<&Vec<usize>> = sets.iter().collect();
    for set in &sets {
        ok =
            ok && set.windows(2).all(|pair| pair[0] < pair[1]) && set.iter().all(|key| *key < keys);
        held.extend(set);
    }
    need(
        ok && distinct.len() == sets.len() && (sets.is_empty() || held.len() == keys),
        "GROUPING_SETS",
    )?;
    for value in values {
        let flag = is_in(value.get("function")?, &["grouping", "grouping_id"]);
        let named = compiled_flag_keys(records, &value.address)?;
        let own = Value::Address(value.address.clone());
        need(
            records.with("grouping_flag", "value", &own)?.len() == usize::from(flag)
                && named.iter().all(|key| *key < keys),
            "GROUPING_FLAG",
        )?;
    }
    Ok(())
}

/// py: `_project/project_compiled_verification.py:174`
pub fn _collection_join_logical(join: &Record, r#use: &Record, source: &Record) -> R<Value> {
    let logical = source.get("logical")?;
    if !_collection(logical) || length(logical)? != 2 {
        return Ok(Value::None);
    }
    let second = nth(logical, 1)?;
    if !is_in(&second, &["non_null", "nullable"]) {
        return Ok(Value::None);
    }
    let kind = join.get("kind")?;
    let ordinal = r#use.get("ordinal")?;
    let nullable = is(&second, "nullable")
        || is(kind, "full")
        || (is(kind, "left") && *ordinal == Value::Int(1))
        || (is(kind, "right") && *ordinal == Value::Int(0));
    Ok(Value::Tuple(vec![
        Value::str("collection"),
        Value::str(if nullable { "nullable" } else { "non_null" }),
    ]))
}

/// py: `_project/project_compiled_verification.py:191`
pub fn _hidden_unnest_port(records: &Records, port: &Record) -> R<bool> {
    if port.address.kind != "port" || !_collection(port.get("logical")?) {
        return Ok(false);
    }
    let join = lookup(records, port.get("owner")?);
    let source = lookup(records, port.get("source")?);
    let (Some(join), Some(source)) = (join, source) else {
        return Ok(false);
    };
    if join.address.kind != "join" || source.address.kind != "port" {
        return Ok(false);
    }
    let uses = items(join.get("inputs")?)?
        .iter()
        .map(|a| at(records, a))
        .collect::<R<Vec<_>>>()?;
    if uses.len() != 2 {
        return Ok(false);
    }
    let taken = if is_in(join.get("kind")?, &["semi", "anti"]) {
        &uses[..1]
    } else {
        &uses[..]
    };
    let mut pairs = Vec::new();
    for r#use in taken {
        for address in items(r#use.get("ports")?)?.iter() {
            pairs.push((*r#use, address.clone()));
        }
    }
    let Some(ordinal) = int(port.get("ordinal")?) else {
        return Ok(false);
    };
    if !(0 <= ordinal && (ordinal as usize) < pairs.len()) {
        return Ok(false);
    }
    let (r#use, address) = &pairs[ordinal as usize];
    Ok(points(address, &source.address)
        && source.get("owner")? == r#use.get("producer")?
        && points(r#use.get("consumer")?, &join.address)
        && points(&nth(join.get("outputs")?, ordinal as usize)?, &port.address)
        && *port.get("logical")? == _collection_join_logical(join, r#use, source)?)
}

/// py: `_project/project_compiled_verification.py:225`
pub fn _verify_collections(records: &Records) -> R<()> {
    let captured_port = |record: &Record, address: &Address| -> R<bool> {
        if record.address.kind != "capture_use"
            || !contains(record.get("ports")?, &addressed(address))?
        {
            return Ok(false);
        }
        let read = at(records, record.get("read")?)?;
        if !["expression_block_use", "use"].contains(&read.address.kind.as_str()) {
            return Ok(false);
        }
        let mut uses = Vec::new();
        for r in records.with("use", "consumer", read.get("consumer")?)? {
            if read.address.kind != "use" || *r.get("ordinal")? == Value::Int(0) {
                uses.push(&r.address);
            }
        }
        if uses.len() != 1 {
            return Ok(false);
        }
        let ports = record.get("ports")?;
        Ok(row_bindings(records, uses[0])?
            .iter()
            .any(|binding| same_addresses(ports, binding)))
    };

    // Whether a window value, whose inputs are all ports of its window's input, stands over a port
    // of `owner`.
    let window_input = |value: &Record, port: &Value, owner: &Value| -> R<bool> {
        let here = addressed(&value.address);
        let mut holds = false;
        for window in records.with("window", "input", owner)? {
            holds |= contains(window.get("values")?, &here)?;
        }
        Ok(holds && contains(value.get("inputs")?, port)?)
    };

    for record in records.values() {
        let kind = record.address.kind.as_str();
        if !["operation", "port", "output", "join_value"].contains(&kind)
            && fields_of(kind).is_some_and(|f| f.contains(&"logical"))
        {
            need(!_collection(record.get("logical")?), "COLLECTION_LOGICAL")?;
        }
    }
    for record in records.values() {
        if record.address.kind != "join_value" || !_collection(record.get("logical")?) {
            continue;
        }
        let read = at(records, record.get("input")?)?;
        need(read.address.kind == "read", "COLLECTION_LOGICAL")?;
        let source = at(records, read.get("port")?)?;
        let r#use = at(records, read.get("use")?)?;
        let join = at(records, record.get("owner")?)?;
        let ok = join.address.kind == "join"
            && _collection(source.get("logical")?)
            && contains(join.get("inputs")?, &addressed(&r#use.address))?
            && contains(r#use.get("ports")?, &addressed(&source.address))?
            && r#use.get("producer")? == source.get("owner")?
            && points(r#use.get("consumer")?, &join.address)
            && *record.get("logical")? == _collection_join_logical(join, r#use, source)?
            && collection_source(records, &addressed(&source.address))?.is_some();
        need(ok, "COLLECTION_LOGICAL")?;
    }
    let mut ports: IndexSet<&Address> = IndexSet::new();
    let mut collects: IndexSet<&Address> = IndexSet::new();
    for (a, r) in records {
        if a.kind == "port" && _collection(r.get("logical")?) {
            ports.insert(a);
        }
    }
    for (a, r) in records {
        if a.kind == "operation"
            && r.get("operator")?
                .is_pair(COLLECT_OPERATOR.0, COLLECT_OPERATOR.1)
        {
            collects.insert(a);
        }
    }
    if ports.is_empty() && collects.is_empty() {
        return Ok(());
    }
    let in_ports = |v: &Value| v.address().is_some_and(|a| ports.contains(a));
    let in_collects = |v: &Value| v.address().is_some_and(|a| collects.contains(a));
    for record in records.values() {
        if record.address.kind != "port" {
            continue;
        }
        let source = at(records, record.get("source")?)?;
        let mut carried = Value::None;
        let mut unit: Option<String> = None;
        if collects.contains(&source.address) {
            carried = source.get("logical")?.clone();
            unit = Some("row".into());
        } else if source.address.kind == "read" && in_ports(source.get("port")?) {
            carried = at(records, source.get("port")?)?.get("logical")?.clone();
            let owner = kind_of(record.get("owner")?)?.to_owned();
            // A nested GROUP BY key (D73.05) is also an aggregate's output.
            need(
                ["row", "result", "aggregate", "window"].contains(&owner.as_str()),
                "COLLECTION_PORT",
            )?;
            unit = Some(owner);
        } else if source.address.kind == "join_value" && _collection(source.get("logical")?) {
            carried = source.get("logical")?.clone();
            unit = Some("join".into());
        } else if ports.contains(&source.address) && _hidden_unnest_port(records, record)? {
            carried = record.get("logical")?.clone();
            unit = Some("join".into());
        }
        if !carried.is_none() || ports.contains(&record.address) {
            let ok = *record.get("logical")? == carried
                && Some(kind_of(record.get("owner")?)?) == unit.as_deref();
            need(ok, "COLLECTION_PORT")?;
        }
    }
    let mut reads: IndexSet<&Address> = IndexSet::new();
    for (a, r) in records {
        if a.kind == "read" && in_ports(r.get("port")?) {
            reads.insert(a);
        }
    }
    let mut named: IndexMap<&Address, Vec<&Record>> = IndexMap::new();
    for a in collects.iter().chain(&ports).chain(&reads) {
        named.entry(a).or_default();
    }
    for record in records.values() {
        // A requirement anchors an occurrence; it places no value.
        if record.address.kind == "requirement" {
            continue;
        }
        let mut found = Vec::new();
        _references(&record.values, &mut |a| {
            found.push(a.clone());
            Ok(())
        })?;
        for address in found {
            if let Some(referrers) = named.get_mut(&address) {
                referrers.push(record);
            }
        }
    }
    let target = at(records, &Value::Address(Address::new("target", 0)));
    for (address, referrers) in &named {
        let mut kinds: Vec<&str> = referrers.iter().map(|r| r.address.kind.as_str()).collect();
        kinds.sort_unstable();
        if collects.contains(address) {
            need(
                kinds == ["expression_block_use", "port", "row"],
                "COLLECT_PLACEMENT",
            )?;
        } else if reads.contains(address) {
            let read = &records[*address];
            let here = addressed(address);
            if kinds == ["operation"] {
                // A list operation's own read of its row's collected field (S06).
                let operation = referrers[0];
                let ok = is(&nth(operation.get("operator")?, 0)?, "list")
                    && nth(operation.get("operands")?, 0)? == here
                    && is(read.get("role")?, "value");
                need(ok, "COLLECTION_READ")?;
            } else if let ["port", "result" | "row" | "window"] = kinds[..] {
                let result = referrers
                    .iter()
                    .find(|r| r.address.kind != "port")
                    .copied()
                    .map_or_else(|| raise("ValueError"), Ok)?;
                let is_result = result.address.kind == "result";
                let mut ok = is(read.get("role")?, "value")
                    && contains(
                        result.get(if is_result { "projection" } else { "values" })?,
                        &here,
                    )?;
                if ok && is_result && truthy(result.get("distinct")?) {
                    // A carried nested DISTINCT field (D73.05) on PostgreSQL, never a
                    // Collect read of the same body.
                    let port = at(records, read.get("port")?)?;
                    ok = is(target.clone()?.get("family")?, "postgres")
                        && !in_collects(port.get("source")?)
                        && at(records, port.get("source")?)?.address.kind == "read";
                }
                ok =
                    ok && points(
                        at(records, read.get("use")?)?.get("consumer")?,
                        &result.address,
                    ) && at(records, read.get("port")?)?.get("owner")? == result.get("input")?;
                need(ok, "COLLECTION_READ")?;
            } else if kinds.contains(&"aggregate") {
                // A nested GROUP BY key: one read of the aggregate's own input, a key and an
                // output of that aggregate on PostgreSQL.
                let mut aggregates: IndexMap<&Address, &Record> = IndexMap::new();
                for r in referrers.iter().filter(|r| r.address.kind == "aggregate") {
                    aggregates.insert(&r.address, r);
                }
                if aggregates.len() != 1 {
                    return raise("ValueError");
                }
                let aggregate = aggregates[0];
                let distinct: HashSet<&str> = kinds.iter().copied().collect();
                let ok = distinct == HashSet::from(["aggregate", "port"])
                    && kinds.iter().filter(|k| **k == "port").count() == 1
                    && is(read.get("role")?, "value")
                    && is(target.clone()?.get("family")?, "postgres")
                    && is(aggregate.get("mode")?, "grouped")
                    && points(
                        at(records, read.get("use")?)?.get("consumer")?,
                        &aggregate.address,
                    )
                    && at(records, read.get("port")?)?.get("owner")? == aggregate.get("input")?;
                need(ok, "COLLECTION_READ")?;
            } else {
                need(
                    kinds == ["join_value"] && is(read.get("role")?, "value"),
                    "COLLECTION_READ",
                )?;
                let value = referrers[0];
                let join = at(records, value.get("owner")?)?;
                let r#use = at(records, read.get("use")?)?;
                let ok = *value.get("logical")?
                    == _collection_join_logical(join, r#use, at(records, read.get("port")?)?)?
                    && join.address.kind == "join"
                    && contains(join.get("inputs")?, &addressed(&r#use.address))?
                    && contains(r#use.get("ports")?, read.get("port")?)?;
                need(ok, "COLLECTION_READ")?;
            }
        } else {
            let owner = records[*address].get("owner")?;
            let here = addressed(address);
            let mut ok = true;
            for r in referrers {
                let k = r.address.kind.as_str();
                let placed = points(owner, &r.address)
                    || captured_port(r, address)?
                    || ["entry", "output", "read"].contains(&k)
                    || (k == "use" && r.get("producer")? == owner)
                    || (k == "window_value" && window_input(r, &here, owner)?)
                    || (k == "unnest" && *r.get("source")? == here)
                    || (k == "port"
                        && *r.get("source")? == here
                        && _hidden_unnest_port(records, r)?);
                if !placed {
                    ok = false;
                    break;
                }
            }
            need(ok, "COLLECTION_READ")?;
        }
    }
    Ok(())
}

/// py: `_project/project_compiled_verification.py:426`
pub fn _verify_lists(records: &Records, family: &Value) -> R<()> {
    fn has_element(
        records: &Records,
        address: &Value,
        cache: &mut HashMap<Address, bool>,
    ) -> R<bool> {
        let k = kind_of(address)?;
        if let Some(a) = address.address()
            && let Some(known) = cache.get(a)
        {
            return Ok(*known);
        }
        let found = if k == "operation" {
            let operands = at(records, address)?.get("operands")?;
            let mut any = false;
            for operand in items(operands)?.iter() {
                if has_element(records, operand, cache)? {
                    any = true;
                    break;
                }
            }
            any
        } else {
            k == "read" && is(at(records, address)?.get("role")?, "element")
        };
        if let Some(a) = address.address() {
            cache.insert(a.clone(), found);
        }
        Ok(found)
    }

    let mut cache = HashMap::new();
    // One set for every list: a body shared by many lists is walked once.
    let mut seen: HashSet<Value> = HashSet::new();
    let mut doubled = false;
    for record in records.values() {
        if record.address.kind != "operation" || !is(&nth(record.get("operator")?, 0)?, "list") {
            continue;
        }
        need(is(family, "postgres"), "LIST_TARGET")?;
        let operands = items(record.get("operands")?)?;
        let Some((read, operands)) = operands.split_first() else {
            return raise("ValueError");
        };
        let ok = kind_of(read)? == "read"
            && is(at(records, read)?.get("role")?, "value")
            && _collection(at(records, at(records, read)?.get("port")?)?.get("logical")?);
        need(ok, "LIST_READ")?;
        let Some(collect) = collection_source(records, at(records, read)?.get("port")?)? else {
            return fail("COMPILED_LIST_COLLECT");
        };
        let mut pending: Vec<Value> = operands.to_vec();
        while let Some(address) = pending.pop() {
            if seen.contains(&address) {
                // A second path, in this list or another, reaches every element read below it
                // again.
                doubled |= has_element(records, &address, &mut cache)?;
                continue;
            }
            seen.insert(address.clone());
            let current = at(records, &address)?;
            if kind_of(&address)? == "operation" {
                need(
                    !is(&nth(current.get("operator")?, 0)?, "list"),
                    "LIST_NESTED",
                )?;
                pending.extend(items(current.get("operands")?)?.iter().cloned());
            } else if kind_of(&address)? == "read" && is(current.get("role")?, "element") {
                let r#use = at(records, current.get("use")?)?;
                need(
                    points(r#use.get("operation")?, &collect.address),
                    "ELEMENT_READ_SCOPE",
                )?;
            }
        }
    }
    let mut ok = !doubled;
    if ok {
        for (address, r) in records {
            if address.kind == "read"
                && is(r.get("role")?, "element")
                && !seen.contains(&addressed(address))
            {
                ok = false;
                break;
            }
        }
    }
    need(ok, "ELEMENT_READ_SCOPE")?;
    Ok(())
}

/// py: `_project/project_compiled_verification.py:481`
pub fn _verify_unnests(records: &Records, _entry: &Record, family: &Value) -> R<()> {
    let unnests: Vec<&Record> = records
        .values()
        .map(Arc::as_ref)
        .filter(|r| r.address.kind == "unnest")
        .collect();
    if unnests.is_empty() {
        return Ok(());
    }
    need(is(family, "postgres") && unnests.len() == 1, "UNNEST_ROUTE")?;
    let unnest = unnests[0];
    let owner = at(records, unnest.get("owner")?)?;
    let source = at(records, unnest.get("source")?)?;
    let source_logical = source.get("logical")?;
    let fields = items(unnest.get("fields")?)?
        .iter()
        .map(|a| at(records, a))
        .collect::<R<Vec<_>>>()?;
    let outputs = items(unnest.get("outputs")?)?
        .iter()
        .map(|a| at(records, a))
        .collect::<R<Vec<_>>>()?;
    let layout = unnest.get("layout")?;
    let distinct = |rs: &[&Record]| rs.iter().map(|r| &r.address).collect::<HashSet<_>>().len();
    let ok = owner.address.kind == "declaration"
        && is(owner.get("namespace")?, "relation")
        && is(owner.get("kind")?, "query")
        && nonnegative(unnest.get("position")?)
        && source.address.kind == "port"
        && _collection(source_logical)
        && !fields.is_empty()
        && fields.len() == outputs.len()
        && outputs.len() <= MAX_FIELDS
        && distinct(&fields) == fields.len()
        && distinct(&outputs) == outputs.len();
    need(ok, "UNNEST")?;
    let shaped = match layout.tuple() {
        Some([name, labels, join, ordinal, last]) => {
            text(name).is_some_and(|n| !n.is_empty())
                && labels.tuple().is_some_and(|ls| {
                    ls.iter().all(|l| text(l).is_some_and(|l| !l.is_empty()))
                        && ls.len() == outputs.len()
                })
                && join.address().is_some()
                && *ordinal == Value::Int(1)
                && last.is_none()
        }
        _ => false,
    };
    need(shaped, "UNNEST_LAYOUT")?;
    let layout = layout.tuple().unwrap_or_default();
    let join = at(records, &layout[2])?;
    let uses = records.with("use", "producer", &addressed(&unnest.address))?;
    let mut ok = join.address.kind == "join";
    if ok {
        // The Unnest let is a query of its own at the place of its reader, a table or a query.
        let join_owner = at(records, join.get("owner")?)?;
        for key in ["module", "module_position", "position", "namespace", "let"] {
            if join_owner.get(key)? != owner.get(key)? {
                ok = false;
                break;
            }
        }
    }
    let ok = ok && is_in(join.get("kind")?, &["cross", "inner", "left"]);
    need(ok, "UNNEST_JOIN")?;
    let inputs = items(join.get("inputs")?)?
        .iter()
        .map(|a| at(records, a))
        .collect::<R<Vec<_>>>()?;
    let [left, right] = inputs[..] else {
        return raise("ValueError");
    };
    let mut ok = *left.get("ordinal")? == Value::Int(0)
        && *right.get("ordinal")? == Value::Int(1)
        && contains(left.get("ports")?, &addressed(&source.address))?
        && source.get("owner")? == left.get("producer")?
        && uses.len() == 1
        && uses[0].as_ref() == right
        && same_addresses(
            right.get("ports")?,
            &outputs
                .iter()
                .map(|o| o.address.clone())
                .collect::<Vec<_>>(),
        );
    if ok {
        let alias = nth(&nth(join.get("layout")?, 2)?, 1)?;
        ok = layout[0] == alias;
    }
    if ok {
        let labels = outputs
            .iter()
            .map(|o| o.get("label").cloned())
            .collect::<R<Vec<_>>>()?;
        ok = layout[1] == Value::Tuple(labels);
    }
    need(ok, "UNNEST_JOIN_INPUT")?;
    let collect = collection_source(records, &addressed(&source.address))?;
    let mut collections = Vec::new();
    for r in records.values() {
        if r.address.kind == "operation"
            && r.get("operator")?
                .is_pair(COLLECT_OPERATOR.0, COLLECT_OPERATOR.1)
        {
            collections.push(r.as_ref());
        }
    }
    let Some(collect) = collect else {
        return fail("COMPILED_UNNEST_COLLECT");
    };
    need(
        collections.contains(&collect) && is(&nth(source_logical, 0)?, "collection"),
        "UNNEST_COLLECT",
    )?;
    let join_owner = at(records, join.get("owner")?)?;
    let collect = addressed(&collect.address);
    let mut ok = (records.with("expression_block_use", "operation", &collect)?).len() == 1;
    if ok {
        let join_owner = addressed(&join_owner.address);
        ok = (records.with("aggregate", "owner", &join_owner)?).is_empty()
            && (records.with("window", "owner", &join_owner)?).is_empty();
    }
    if ok {
        for r in records.with("result", "owner", &addressed(&join_owner.address))? {
            if truthy(r.get("distinct")?) {
                ok = false;
                break;
            }
        }
    }
    need(ok, "UNNEST_DOMAIN")?;
    // Collection placement already permits only the parent projection and its result carry.
    // Authored aliases are absent from this semantic wire form.
    let children = unnest_child_ports(records, unnest)?;
    need(children.len() == fields.len(), "UNNEST_CHILDREN")?;
    for (index, (field, output)) in fields.iter().zip(&outputs).enumerate() {
        let logical = field.get("logical")?;
        let output_logical = output.get("logical")?;
        let ok = field.address.kind == "field"
            && logical.tuple().is_some_and(|l| {
                l.len() == 2 && is_in(&l[0], CHILD_TAGS) && is_in(&l[1], &["non_null", "nullable"])
            })
            && points(output.get("owner")?, &unnest.address)
            && *output.get("ordinal")? == Value::Int(index as i64)
            && points(output.get("source")?, &field.address)
            && output_logical.tuple().is_some_and(|l| l.len() == 2)
            && output_logical == logical
            && points(field.get("source")?, &unnest.address)
            && *field.get("ordinal")? == Value::Int(index as i64)
            && logical == at(records, &addressed(&children[index]))?.get("logical")?;
        need(ok, "UNNEST_FIELD")?;
        if is(&nth(logical, 0)?, "Text") {
            let Some(encoded) = text(field.get("physical")?) else {
                return fail("COMPILED_UNNEST_TEXT");
            };
            let physical = json_of(encoded)?;
            let domain = member(&physical, "domain")
                .ok()
                .filter(|_| matches!(physical, Json::Object(_)));
            let width = domain
                .filter(|d| matches!(d, Json::Object(_)))
                .and_then(|d| member(d, "max_characters").ok());
            let ok = domain.is_some_and(|d| matches!(d, Json::Object(_)))
                && domain.is_some_and(|d| {
                    member(d, "kind").is_ok_and(|k| json_text(k) == Some("text"))
                })
                && width.is_some_and(|w| matches!(w, Json::Int(i) if { let d = i.decimal_unlimited(); !d.starts_with('-') && d != "0" }));
            need(ok, "UNNEST_TEXT")?;
        }
    }
    Ok(())
}

/// py: `_project/project_compiled_verification.py:644`: every address in `values`, depth first;
/// a scalar must have its wire form.
pub fn _references(values: &[Value], visit: &mut dyn FnMut(&Address) -> R<()>) -> R<()> {
    let mut pending: Vec<&Value> = values.iter().rev().collect();
    while let Some(item) = pending.pop() {
        match item {
            Value::Address(a) => visit(a)?,
            Value::Tuple(items) => pending.extend(items.iter().rev()),
            Value::Scalar(s) => {
                scalar_wire(s)?;
            }
            Value::None | Value::Bool(_) | Value::Int(_) | Value::Str(_) | Value::Path(_) => {}
        }
    }
    Ok(())
}

fn coordinates(record: &Record) -> R<Vec<Value>> {
    ["module", "module_position", "position"]
        .iter()
        .map(|n| record.get(n).cloned())
        .collect()
}

/// The leaves that a native use binds: a parameter read, or the literal of a slot.
fn _bound_leaves(records: &Records) -> HashSet<&Address> {
    (records.values())
        .filter(|r| r.address.kind == "native_use")
        .filter_map(|r| {
            let leaf = r.get("slot").ok()?.address()?;
            if leaf.kind != "slot" {
                return Some(leaf);
            }
            records.get(leaf)?.get("literal").ok()?.address()
        })
        .collect()
}

/// The values of the capturing let that each operation reads in place, by that operation: those of
/// the let's units without a layout position, from its last unit to its first.
fn _let_values(records: &Records) -> HashMap<&Address, Vec<&Address>> {
    let link = |r: &Record, name| r.get(name).ok().and_then(Value::address).cloned();
    let inputs: HashMap<Address, Address> = (records.values())
        .filter(|r| r.address.kind == "use")
        .filter_map(|r| Some((link(r, "consumer")?, link(r, "producer")?)))
        .collect();
    let mut result: HashMap<&Address, Vec<&Address>> = HashMap::new();
    for read in records.values() {
        if read.address.kind != "expression_block_use" {
            continue;
        }
        let Some(operation) = read.get("operation").ok().and_then(Value::address) else {
            continue;
        };
        let mut next = link(read, "producer");
        let mut seen = HashSet::new();
        while let Some(unit) = next.as_ref().and_then(|a| records.get(a))
            && matches!(unit.address.kind.as_str(), "row" | "result")
            && unit_position(unit).is_ok_and(Value::is_none)
            && seen.insert(&unit.address)
        {
            let values = ["values", "predicate", "limit_literal"].map(|name| unit.get(name).ok());
            for value in values.into_iter().flatten() {
                let listed = value.tuple().unwrap_or(std::slice::from_ref(value));
                result.entry(operation).or_default().extend(
                    (listed.iter().filter_map(Value::address))
                        .filter(|a| AGGREGATE_ROW_VALUES.contains(&a.kind.as_str())),
                );
            }
            next = inputs.get(&unit.address).cloned();
        }
    }
    result
}

/// How often the SQL of an `instant` in a named zone reads its time again at most.
const ZONE_READS: usize = 24;

/// Whether a frame offset of `spec` reads a header parameter.
fn _reads_a_count(spec: &Record) -> R<bool> {
    let bounds = spec.get("frame")?.tuple().unwrap_or_default().iter();
    Ok(bounds
        .flat_map(|bound| bound.tuple().unwrap_or_default())
        .any(|offset| offset.address().is_some_and(|a| a.kind == "parameter_read")))
}

/// py: `_project/project_compiled_verification.py:658`
pub fn _verify_parameter_owners(records: &Records, entry: &Record) -> R<()> {
    let header = at(records, entry.get("declaration")?)?;
    let origin = coordinates(header)?;
    // A record reads the same values under every unit of one owner class, so each class
    // expands a shared record once.
    let mut found: HashSet<Address> = HashSet::new();
    let mut expanded: [HashSet<Address>; 2] = [HashSet::new(), HashSet::new()];
    for unit in records.values() {
        if !["row", "join", "aggregate", "window", "result"].contains(&unit.address.kind.as_str()) {
            continue;
        }
        let owner = at(records, unit.get("owner")?)?;
        let reads_header = owner.address == header.address
            || (!owner.get("let")?.is_none() && coordinates(owner)? == origin);
        let seen = &mut expanded[usize::from(reads_header)];
        let mut pending: Vec<&Value> = unit.values.iter().collect();
        while let Some(value) = pending.pop() {
            match value {
                Value::Tuple(items) => pending.extend(items.iter()),
                Value::Address(a) if a.kind == "parameter_read" => {
                    need(reads_header, "PARAMETER_OWNER")?;
                    found.insert(a.clone());
                }
                Value::Address(a)
                    if [
                        "operation",
                        "aggregate_value",
                        "aggregate_order",
                        "window_value",
                        "window_spec",
                    ]
                    .contains(&a.kind.as_str())
                        && !seen.contains(a) =>
                {
                    seen.insert(a.clone());
                    pending.extend(at(records, value)?.values.iter());
                }
                _ => {}
            }
        }
    }
    let reads: HashSet<Address> = records
        .keys()
        .map(Arc::as_ref)
        .filter(|a| a.kind == "parameter_read")
        .cloned()
        .collect();
    need(found == reads, "PARAMETER_OWNER")?;
    Ok(())
}

/// py: `_project/project_compiled_verification.py:693`
pub fn verify_description(value: &Description, exec: &impl ExecArtifactPort) -> R<()> {
    verify_description_with(value, &Laws(exec))
}

/// `verify_description` over the given laws of other crates (the oracle replay passes its own).
pub fn verify_description_with(value: &Description, laws: &dyn DescriptionLaws) -> R<()> {
    let compatibility = &value.compatibility;
    // `type(value) is Description` and the tuple types are the Rust types.
    need(compatibility.len() == 5, "COMPATIBILITY")?;
    need(
        compatibility[..4]
            .iter()
            .zip(VERSIONS)
            .all(|(v, e)| *v == Value::Int(e))
            && compatibility[..4].iter().all(|v| int(v).is_some()),
        "COMPATIBILITY",
    )?;
    need(
        text(&compatibility[4]).is_some_and(|t| t.chars().count() == 64),
        "COMPATIBILITY",
    )?;
    need(value.members.len() == MEMBERS.len(), "MEMBERS")?;
    let mut records = Records::new();
    let mut counts: HashMap<String, i64> = HashMap::new();
    let mut edges = 0usize;
    for (expected, (name, group)) in MEMBERS.iter().zip(&value.members) {
        need(name.as_str() == *expected, "MEMBERS")?;
        for record in group {
            let address = &record.address;
            let count = counts.get(&address.kind).copied().unwrap_or(0);
            need(
                MEMBER_KINDS[*expected].contains(address.kind.as_str())
                    && address.position == count,
                "RECORD_ORDER",
            )?;
            need(
                !records.contains_key(address) && records.len() < MAX_RECORDS,
                "RECORD_INVENTORY",
            )?;
            need(
                fields_of(&address.kind).is_some_and(|f| f.len() == record.values.len()),
                "FIELDS",
            )?;
            records.insert(Arc::new(address.clone()), Arc::clone(record));
            *counts.entry(address.kind.clone()).or_default() += 1;
            _references(&record.values, &mut |_| {
                edges += 1;
                Ok(need(edges <= MAX_EDGES, "EDGE_LIMIT")?)
            })?;
        }
    }
    let count = |kind: &str| counts.get(kind).copied().unwrap_or(0);
    need(
        value.query.kind == "entry" && count("entry") == 1 && records.contains_key(&value.query),
        "QUERY",
    )?;
    need(
        count("target") == 1 && count("policy") == 1 && count("output") > 0,
        "REQUIRED_MEMBER",
    )?;
    let records = &records;
    let refs = Refs { records };

    for record in records.values() {
        _references(&record.values, &mut |a| {
            Ok(need(records.contains_key(a), "MISSING_REFERENCE")?)
        })?;
    }
    // Ref depth and repeated scalar expansion are bounded before any check walks an expression
    // or builds a dialect tree; a cycle or a compact DAG cannot allocate an endless or
    // exponential tree.
    let mut costs: HashMap<&Address, u64> = HashMap::new();
    let mut depths: HashMap<&Address, u64> = HashMap::new();
    // What stands inside the capturing lets that a value reads in place. `costs` leaves it out, as
    // the let's own unit holds it, but an operand that the SQL writes again brings it again.
    let mut let_costs: HashMap<&Address, u64> = HashMap::new();
    let let_values = _let_values(records);
    let bound = _bound_leaves(records);
    let target = (records.values()).find(|record| record.address.kind == "target");
    let written_for = (target.map(|target| target.get("family")).transpose()?)
        .and_then(text)
        .unwrap_or_default();
    let mut parameterized: HashSet<&Address> = HashSet::new();
    let mut active_values: HashSet<&Address> = HashSet::new();
    for address in records.keys().map(Arc::as_ref) {
        if !AGGREGATE_ROW_VALUES.contains(&address.kind.as_str()) {
            continue;
        }
        let mut stack = vec![(address, false)];
        while let Some((current, returning)) = stack.pop() {
            if costs.contains_key(current) {
                continue;
            }
            let record = &records[current];
            let children: Vec<&Address> = if current.kind == "operation" {
                refs.all(record.get("operands")?, AGGREGATE_ROW_VALUES)?
                    .into_iter()
                    .map(|r| &r.address)
                    .collect()
            } else {
                Vec::new()
            };
            let inside = let_values.get(current).map_or(&[][..], Vec::as_slice);
            if !returning {
                need(!active_values.contains(current), "EXPRESSION_CYCLE")?;
                active_values.insert(current);
                stack.push((current, true));
                stack.extend(children.iter().chain(inside).rev().map(|c| (*c, false)));
                continue;
            }
            active_values.remove(current);
            let base =
                if ["literal", "null_literal", "parameter_read"].contains(&current.kind.as_str()) {
                    2
                } else {
                    1
                };
            let mut cost = base;
            let mut depth = 0;
            for c in &children {
                cost += costs
                    .get(c)
                    .copied()
                    .map_or_else(|| raise("KeyError"), Ok)?;
                depth = depth.max(depths.get(c).copied().unwrap_or(0));
            }
            let inside_cost = (children.iter().map(|c| let_costs[c]))
                .chain(inside.iter().map(|c| costs[c] + let_costs[c]))
                .sum();
            let_costs.insert(current, inside_cost);
            need(inside_cost <= MAX_RECORDS as u64, "EXPRESSION_EXPANSION")?;
            if bound.contains(current)
                || (children.iter().chain(inside)).any(|c| parameterized.contains(c))
            {
                parameterized.insert(current);
            }
            // The SQL writes some arguments again, and one that holds a placeholder binds again.
            if let Some([Value::Str(role), Value::Str(callee)]) = (current.kind == "operation")
                .then(|| record.get("operator"))
                .transpose()?
                .and_then(Value::tuple)
            {
                let tag = record.get("logical")?.tuple().and_then(<[Value]>::first);
                let tag = tag.and_then(text).unwrap_or_default();
                let form = match (callee.as_str(), &children[..]) {
                    ("date_trunc", [unit, _]) if unit.kind == "literal" => {
                        usize::from(matches!(records[*unit].get("value")?,
                            Value::Scalar(unit) if matches!(&unit.value, ScalarValue::Str(unit) if unit == "week")))
                    }
                    ("lpad", [_, width, _]) => {
                        usize::from(matches!(width.kind.as_str(), "literal" | "null_literal"))
                    }
                    // A policy may stand behind a `let`, so the longest form counts.
                    ("instant", [_, zone, ..]) => match records[*zone].get("value") {
                        Ok(Value::Scalar(zone)) if matches!(&zone.value, ScalarValue::Str(zone) if zone == "UTC") => {
                            0
                        }
                        _ => ZONE_READS,
                    },
                    _ => 0,
                };
                let count = children.len();
                for (at, again) in
                    rows::written_operand_order(written_for, role, Some(callee), tag, count, form)
                {
                    if again && parameterized.contains(children[at]) {
                        cost += costs[children[at]] + let_costs[children[at]];
                    }
                }
            }
            costs.insert(current, cost);
            depths.insert(current, 1 + depth);
            need(
                cost <= MAX_RECORDS as u64 && depth < MAX_EXPRESSION_DEPTH as u64,
                "EXPRESSION_EXPANSION",
            )?;
        }
    }
    let mut roots: Vec<&Record> = Vec::new();
    for record in records.values() {
        let kind = record.address.kind.as_str();
        if kind == "row" {
            roots.extend(refs.all(record.get("values")?, AGGREGATE_ROW_VALUES)?);
        }
        if (kind == "row" || kind == "join") && !record.get("predicate")?.is_none() {
            roots.push(refs.one(record.get("predicate")?, AGGREGATE_ROW_VALUES)?);
        }
        if kind == "aggregate_value" {
            roots.extend(refs.all(record.get("arguments")?, AGGREGATE_ROW_VALUES)?);
            for order in refs.all(record.get("order_by")?, &["aggregate_order"])? {
                roots.push(refs.one(order.get("value")?, AGGREGATE_ROW_VALUES)?);
            }
        }
    }
    let mut total = 0u64;
    for root in &roots {
        total += costs
            .get(&root.address)
            .copied()
            .map_or_else(|| raise("KeyError"), Ok)?;
    }
    need(total <= MAX_RECORDS as u64, "EXPRESSION_EXPANSION")?;
    let target = &records[&Address::new("target", 0)];
    let [family_value, release, contract, profile] = &target.values[..] else {
        return raise("ValueError");
    };
    use pietto_emit::_project::project_sql_emission_contract::{
        _representation, LOCAL_KEYS, RELEASES, STATEMENT_KEYS,
    };
    let release_of = |family: &str| RELEASES.iter().find(|(f, _)| *f == family).map(|(_, r)| *r);
    need(
        is_in(family_value, &["postgres", "mysql"])
            && text(release).is_some()
            && text(contract).is_some()
            && text(family_value).and_then(release_of) == text(release),
        "TARGET",
    )?;
    let family = text(family_value).unwrap_or_default();
    need(
        is(
            profile,
            if family == "postgres" {
                "finite_pg_v1"
            } else {
                "finite_mysql_v1"
            },
        ),
        "PROFILE",
    )?;
    let contract_data = json_of(text(contract).unwrap_or_default())?;
    need(
        keyed(
            &contract_data,
            &["format", "target", "sources", "environment"],
        ) && json_text(member(&contract_data, "format")?) == Some("pietto.emission-contract.v1")
            && json_object_matches(
                member(&contract_data, "target")?,
                &[("family", family_value), ("release", release)],
            )
            && matches!(member(&contract_data, "sources")?, Json::Array(_))
            && matches!(member(&contract_data, "environment")?, Json::Array(_)),
        "TARGET_CONTRACT",
    )?;
    let entry = &records[&value.query];
    let selected = refs.one(entry.get("declaration")?, &["declaration"])?;
    // `compile_query` selects one module-level table or query, never a let.
    need(
        selected.get("let")?.is_none()
            && is(selected.get("namespace")?, "relation")
            && is_in(selected.get("kind")?, &["table", "query"]),
        "QUERY",
    )?;
    refs.one(entry.get("terminal")?, RELATIONS)?;
    let exports = refs.all(entry.get("exports")?, &["port"])?;
    refs.all(entry.get("requests")?, &["request"])?;
    refs.all(entry.get("retained")?, UNITS)?;
    need(exports.len() as i64 == count("output"), "OUTPUT_INVENTORY")?;
    let request_values = entry.get("requests")?.tuple().unwrap_or_default();
    let request_set: HashSet<&Value> = request_values.iter().collect();
    let request_records: HashSet<Value> = records
        .keys()
        .map(Arc::as_ref)
        .filter(|a| a.kind == "request")
        .map(addressed)
        .collect();
    need(
        request_set.len() == request_records.len()
            && request_set.iter().all(|v| request_records.contains(*v)),
        "REQUEST_INVENTORY",
    )?;
    let execution = selected_relations(records, entry)?;
    let executed = |a: &Address| execution.contains(&addressed(a));
    let mut slot_literals: HashSet<Address> = HashSet::new();
    let mut slot_sites: HashSet<Address> = HashSet::new();
    let mut parameter_labels: HashSet<String> = HashSet::new();
    // Python's `use` of the loop below: the last record any branch bound to it.
    let mut last_use: Option<&Record> = None;
    for record in records.values() {
        let kind = record.address.kind.as_str();
        let get = |n: &str| record.get(n);
        if RELATIONS.contains(&kind) {
            let field_refs = get(if kind == "source" {
                "fields"
            } else {
                "outputs"
            })?;
            need(
                field_refs.tuple().is_some_and(|f| f.len() <= MAX_FIELDS),
                "FIELD_LIMIT",
            )?;
        }
        match kind {
            "declaration" => {
                need(
                    is_str(get("module")?)
                        && nonnegative(get("module_position")?)
                        && is_in(get("namespace")?, &["type", "relation", "callable"])
                        && nonnegative(get("position")?),
                    "DECLARATION",
                )?;
                need(
                    is_in(
                        get("kind")?,
                        &[
                            "type",
                            "enum",
                            "shape",
                            "source",
                            "table",
                            "query",
                            "constraint",
                            "derive",
                        ],
                    ) && text(get("label")?).is_some_and(|l| !l.is_empty()),
                    "DECLARATION",
                )?;
                need(
                    get("let")?.is_none()
                        || (nonnegative(get("let")?)
                            && is(get("namespace")?, "relation")
                            && is(get("kind")?, "query")),
                    "DECLARATION",
                )?;
            }
            "source" => {
                refs.one(get("declaration")?, &["declaration"])?;
                need(
                    is_in(get("family")?, &["postgres", "mysql"])
                        && (!executed(&record.address) || is(get("family")?, family)),
                    "SOURCE_FAMILY",
                )?;
                let fields = refs.all(get("fields")?, &["field"])?;
                let mut ok = !fields.is_empty();
                for (i, f) in fields.iter().enumerate() {
                    ok = ok
                        && points(f.get("source")?, &record.address)
                        && *f.get("ordinal")? == Value::Int(i as i64);
                }
                need(ok, "SOURCE_FIELDS")?;
                need(
                    (get("namespace")?.is_none()
                        && get("name")?.is_none()
                        && !executed(&record.address))
                        || (text(get("namespace")?).is_some_and(|t| !t.is_empty())
                            && text(get("name")?).is_some_and(|t| !t.is_empty())),
                    "SOURCE",
                )?;
            }
            "expression_context" => {
                refs.one(get("owner")?, &["declaration"])?;
                let ok = text(get("kind")?).is_some()
                    && text(get("block_kind")?).is_some()
                    && nonnegative(get("position")?)
                    && nonnegative(get("block_position")?)
                    && _physical_fields(&refs.all(get("fields")?, &["field"])?)?;
                need(ok, "EXPRESSION_CONTEXT")?;
            }
            "premise" => {
                let Some(premise_value) = text(get("value")?) else {
                    return fail("COMPILED_PREMISE_VALUE");
                };
                json_of(premise_value)?;
                let key = get("key")?;
                need(
                    *get("position")? == Value::Int(record.address.position)
                        && int(get("position")?).is_some()
                        && (is_in(key, LOCAL_KEYS) || is_in(key, STATEMENT_KEYS)),
                    "PREMISE",
                )?;
                let scope = get("scope")?;
                if !is(scope, "statement") {
                    let source = if let Some(parts) = scope.tuple() {
                        need(parts.len() == 2, "PREMISE_SCOPE")?;
                        let source = refs.one(&parts[0], &["declaration"])?;
                        let context = refs.one(&parts[1], &["expression_context"])?;
                        let fields = refs.all(context.get("fields")?, &["field"])?;
                        let mut ok = _physical_fields(&fields)?;
                        if ok {
                            ok = false;
                            for f in &fields {
                                if points(
                                    at(records, f.get("source")?)?.get("declaration")?,
                                    &source.address,
                                ) {
                                    ok = true;
                                    break;
                                }
                            }
                        }
                        need(ok, "PREMISE_EXPRESSION_SOURCE")?;
                        source
                    } else {
                        refs.one(scope, &["declaration"])?
                    };
                    need(is(source.get("kind")?, "source"), "PREMISE_SOURCE")?;
                }
                need(
                    is_in(key, STATEMENT_KEYS) == is(scope, "statement"),
                    "PREMISE_DOMAIN",
                )?;
            }
            "source_unique" => {
                let source = refs.one(get("source")?, &["source"])?;
                let shape = refs.one(get("shape")?, &["declaration"])?;
                let fields = refs.all(get("fields")?, &["port"])?;
                let distinct: HashSet<&Address> = fields.iter().map(|f| &f.address).collect();
                let mut ok = is(shape.get("kind")?, "shape")
                    && nonnegative(get("position")?)
                    && !fields.is_empty()
                    && distinct.len() == fields.len();
                for f in &fields {
                    ok = ok && points(f.get("owner")?, &source.address);
                }
                ok = ok
                    && is(get("null_policy")?, "nulls_distinct")
                    && is(get("origin")?, "authored_contract")
                    && is(get("trust")?, "trusted")
                    && is(get("enforcement")?, "model_contract");
                need(ok, "SOURCE_UNIQUE")?;
            }
            "reliance" => reliances::verify_reliance_record(&refs, record)?,
            "access" => reliances::verify_access_record(&refs, record)?,
            "time_zone" => {
                let zone = get("name")?;
                need(!is(zone, "UTC") && is_in(zone, TIME_ZONES), "TIME_ZONE")?;
            }
            "field" => {
                let holder = refs.one(
                    get("source")?,
                    &["source", "values", "table_function", "unnest"],
                )?;
                need(nonnegative(get("ordinal")?), "FIELD")?;
                need(text(get("label")?).is_some(), "FIELD")?;
                let physical_mapping = !get("physical")?.is_none();
                need(
                    if physical_mapping {
                        text(get("column")?).is_some() && text(get("physical")?).is_some()
                    } else {
                        get("column")?.is_none() && !execution.contains(get("source")?)
                    },
                    "FIELD",
                )?;
                let logical = get("logical")?;
                let parts = logical.tuple().filter(|l| {
                    l.len() == 2
                        && (is_in(&l[0], CHILD_TAGS)
                            || is_in(&l[0], &["Bytes", "Json", "Instant", "Enum"]))
                        && is_in(&l[1], &["non_null", "nullable", "unknown"])
                });
                let Some([tag, nullability]) = parts else {
                    return fail("COMPILED_FIELD_LOGICAL");
                };
                let tag = text(tag).unwrap_or_default();
                let decimal = get("decimal")?;
                if tag == "Decimal" {
                    need(
                        decimal
                            .tuple()
                            .is_some_and(|d| d.len() == 2 && d.iter().all(|v| int(v).is_some())),
                        "FIELD_DECIMAL",
                    )?;
                } else {
                    need(decimal.is_none(), "FIELD_DECIMAL")?;
                }
                need(
                    if tag == "Timestamp" || tag == "UUID" {
                        is(get("meaning")?, tag)
                    } else {
                        get("meaning")?.is_none()
                    },
                    "FIELD_MEANING",
                )?;
                if holder.address.kind == "values" || holder.address.kind == "table_function" {
                    // A VALUES column is no contract source field: its values record
                    // re-derives its whole representation from the fixed cells.
                    let columns = holder.get("fields")?;
                    need(
                        columns
                            .tuple()
                            .is_some_and(|c| c.contains(&addressed(&record.address))),
                        "VALUES_COLUMNS",
                    )?;
                    continue;
                }
                if !physical_mapping {
                    continue;
                }
                let physical = json_of(text(get("physical")?).unwrap_or_default())?;
                let nullable = match text(nullability).unwrap_or_default() {
                    "non_null" => Json::Bool(false),
                    "nullable" => Json::Bool(true),
                    _ => Json::Str(PyStr::from("unknown")),
                };
                if holder.address.kind == "unnest"
                    && tag == "Float"
                    && canonical(&physical)? == canonical(&distribution(family, nullable.clone()))?
                {
                    continue;
                }
                need(
                    _representation(&physical, "compiled/field", &mut Vec::new()),
                    "FIELD_REPRESENTATION",
                )?;
                need(
                    laws.resolved_representation_problem(
                        tag, &nullable, &physical, family, decimal,
                    )?
                    .is_none(),
                    "FIELD_REPRESENTATION",
                )?;
            }
            "port" => {
                let owner = refs.one(get("owner")?, RELATIONS_UNNEST)?;
                need(
                    nonnegative(get("ordinal")?) && text(get("label")?).is_some(),
                    "PORT",
                )?;
                refs.one(get("source")?, PORT_SOURCES)?;
                if owner.address.kind == "unnest" {
                    need(kind_of(get("source")?)? == "field", "UNNEST_PORT")?;
                }
            }
            "use" => {
                let consumer = refs.one(get("consumer")?, RELATIONS)?;
                let producer = refs.one(get("producer")?, RELATIONS_UNNEST)?;
                need(nonnegative(get("ordinal")?), "USE")?;
                refs.all(get("ports")?, &["port"])?;
                if producer.address.kind == "unnest" {
                    need(
                        consumer.address.kind == "join" && *get("ordinal")? == Value::Int(1),
                        "UNNEST_USE",
                    )?;
                }
            }
            "expression_block_use" => {
                let operation = refs.one(get("operation")?, &["operation"])?;
                let consumer = refs.one(get("consumer")?, UNITS)?;
                let producer = refs.one(get("producer")?, RELATIONS)?;
                let operator = operation.get("operator")?;
                let shaped = if operator.is_pair(COLLECT_OPERATOR.0, COLLECT_OPERATOR.1) {
                    // PostgreSQL only, as at emission. A Collect reads the whole ordered
                    // (D71.03) result unit of a let into the projection row of its parent, the
                    // table or query declaring that let, entry or not, and names no column; a
                    // captured let's inline unit has no other reader.
                    need(family == "postgres", "COLLECT_TARGET")?;
                    get("column")?.is_none()
                        && producer.address.kind == "result"
                        && truthy(producer.get("ordering")?)
                        && consumer.address.kind == "row"
                        && is(consumer.get("stage")?, "projection")
                        && _declares(
                            records,
                            refs.one(consumer.get("owner")?, &["declaration"])?,
                            refs.one(producer.get("owner")?, &["declaration"])?,
                        )?
                        && (!unit_position(producer)?.is_none() || {
                            let producer = addressed(&producer.address);
                            let readers = records.with("use", "producer", &producer)?.len()
                                + records
                                    .with("expression_block_use", "producer", &producer)?
                                    .len();
                            readers == 1
                        })
                } else {
                    // An existence read has no column, a scalar read names one output port of
                    // its producer, and a membership read compares with column 0 of its
                    // single-column producer.
                    BLOCK_READ_OPERATORS
                        .iter()
                        .any(|(a, b)| operator.is_pair(a, b))
                        && if operator.is_pair("exists", "exists") {
                            get("column")?.is_none()
                        } else if operator.is_pair("scalar", "scalar") {
                            scalar_read_port(records, &addressed(&operation.address))?.is_some()
                        } else {
                            *get("column")? == Value::Int(0) && int(get("column")?).is_some() && {
                                let producer = addressed(&producer.address);
                                records.with("port", "owner", &producer)?.len() == 1
                            }
                        }
                };
                let ok = shaped
                    && !points(get("producer")?, &consumer.address)
                    && executed_operations(records, &addressed(&consumer.address))?
                        .contains(&operation.address);
                need(ok, "EXPRESSION_BLOCK_USE")?;
            }
            "capture_use" => {
                let block = refs.one(get("read")?, &["expression_block_use", "use"])?;
                let ports = refs.all(get("ports")?, &["port"])?;
                let mut uses = records.with("use", "consumer", block.get("consumer")?)?;
                if block.address.kind == "use" {
                    // LATERAL: the JOIN's right input executes the let and its captured fields
                    // read the same JOIN's left input.
                    let consumer = at(records, block.get("consumer")?)?;
                    need(
                        consumer.address.kind == "join" && *block.get("ordinal")? == Value::Int(1),
                        "CAPTURE_USE",
                    )?;
                    // Only a CROSS, INNER or LEFT JOIN reads a let LATERAL, as at the source
                    // (PIE-S2372): each pair extends a left row.
                    need(
                        is_in(
                            at(records, block.get("consumer")?)?.get("kind")?,
                            &["cross", "inner", "left"],
                        ),
                        "LATERAL_JOIN_KIND",
                    )?;
                    let mut kept = Vec::new();
                    for u in uses {
                        if *u.get("ordinal")? == Value::Int(0) {
                            kept.push(u);
                        }
                    }
                    uses = kept;
                }
                let inner = at(records, block.get("producer")?)?;
                let distinct: HashSet<&Address> = ports.iter().map(|p| &p.address).collect();
                let mut ok = nonnegative(get("ordinal")?)
                    && uses.len() == 1
                    && distinct.len() == ports.len();
                for p in &ports {
                    ok = ok && contains(uses[0].get("ports")?, &addressed(&p.address))?;
                }
                // The let's ORDER BY and LIMIT end it in a result unit.
                ok = ok
                    && ["row", "result"].contains(&inner.address.kind.as_str())
                    && unit_position(inner)?.is_none();
                need(ok, "CAPTURE_USE")?;
            }
            "literal" => {
                need(
                    matches!(get("value")?, Value::Scalar(s) if is(get("tag")?, &s.tag)),
                    "LITERAL",
                )?;
                refs.one(get("site")?, &["site"])?;
            }
            "null_literal" => {
                let site = refs.one(get("site")?, &["site"])?;
                need(
                    is(site.get("disposition")?, "preserved_with_reason"),
                    "STATIC_NULL",
                )?;
            }
            "parameter" => {
                use pietto_plan::_project::project_sql_emission_parameters::parameter_physical;
                use pietto_project_core::_project::query_parameters::MAX_QUERY_PARAMETERS;
                // Only the entry query declares parameters, in header order, each under its own
                // source name: a binding by name never picks a winner.
                let label = get("label")?;
                let identifier = |l: &str| {
                    l.is_ascii()
                        && l.chars()
                            .next()
                            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
                        && l.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                };
                let ok = get("declaration")? == entry.get("declaration")?
                    && int(get("ordinal")?).is_some()
                    && *get("ordinal")? == Value::Int(record.address.position)
                    && record.address.position < MAX_QUERY_PARAMETERS
                    && text(label).is_some_and(|l| identifier(l) && !parameter_labels.contains(l))
                    && text(get("tag")?)
                        .and_then(|t| parameter_physical(family, t))
                        .is_some()
                    && matches!(get("nullable")?, Value::Bool(_));
                need(ok, "PARAMETER")?;
                // Only a Decimal parameter has a (precision, scale): the Decimal(p, s) rule of
                // its declaration.
                let decimal = get("decimal")?;
                let (precision, scale) = match decimal.tuple() {
                    Some([Value::Int(p), Value::Int(s)]) => (*p, *s),
                    _ => (0, -1),
                };
                need(
                    if !is(get("tag")?, "Decimal") {
                        decimal.is_none()
                    } else {
                        (1..=65).contains(&precision)
                            && (0..=precision).contains(&scale)
                            && (family == "postgres" || scale <= 30)
                    },
                    "PARAMETER",
                )?;
                parameter_labels.insert(text(label).unwrap_or_default().to_owned());
            }
            "parameter_read" => {
                refs.one(get("parameter")?, &["parameter"])?;
            }
            "read" => {
                // An `element` read (S06) is one child of a list operation's collected list: a
                // port of the Collect's let, read through the Collect's expression block use,
                // as an `any` read is.
                let role = get("role")?;
                let local = is_in(role, &["any", "element"]);
                let port = refs.one(get("port")?, &["port"])?;
                let r#use = refs.one(
                    get("use")?,
                    if local {
                        &["expression_block_use"]
                    } else {
                        &["use"]
                    },
                )?;
                last_use = Some(r#use);
                need(
                    local || contains(r#use.get("ports")?, &addressed(&port.address))?,
                    "READ_USE",
                )?;
                need(
                    port.get("owner")? == r#use.get("producer")?,
                    "READ_PRODUCER",
                )?;
                need(
                    is_in(role, &["value", "capture", "any", "element"]),
                    "READ_ROLE",
                )?;
                if is(role, "element") {
                    need(
                        at(records, r#use.get("operation")?)?
                            .get("operator")?
                            .is_pair(COLLECT_OPERATOR.0, COLLECT_OPERATOR.1),
                        "ELEMENT_READ_COLLECT",
                    )?;
                }
            }
            "site" => {
                refs.one(get("owner")?, &["declaration"])?;
                need(
                    is_in(get("role")?, ROLES) && nonnegative(get("ordinal")?),
                    "SITE",
                )?;
                need(
                    get("ancestry")?.tuple().is_some()
                        && is_in(get("disposition")?, &["bound", "preserved_with_reason"]),
                    "SITE",
                )?;
            }
            "slot" => {
                let site = refs.one(get("site")?, &["site"])?;
                let literal = refs.one(get("literal")?, &["literal"])?;
                need(points(literal.get("site")?, &site.address), "SLOT_SITE")?;
                // The signed minimum stays inline. An ordinary Int slot may still
                // receive that value at binding time.
                need(
                    is(site.get("disposition")?, "bound")
                        && is_in(site.get("role")?, &["select", "let", "where", "on"])
                        && site.get("reason")?.is_none()
                        && !matches!(literal.get("value")?, Value::Scalar(s)
                            if matches!(s.value, ScalarValue::Int(i64::MIN))),
                    "SLOT_ELIGIBILITY",
                )?;
                need(
                    get("tag")? == literal.get("tag")?
                        && is_in(get("tag")?, &["Bool", "Int", "Float", "Text", "Decimal"]),
                    "SLOT_TAG",
                )?;
                slot_decimal(site, literal)?;
                need(
                    !slot_sites.contains(&site.address)
                        && !slot_literals.contains(&literal.address),
                    "SLOT_ALIAS",
                )?;
                slot_sites.insert(site.address.clone());
                slot_literals.insert(literal.address.clone());
            }
            "row" => {
                refs.one(get("owner")?, &["declaration"])?;
                let producer = refs.one(get("input")?, RELATIONS)?;
                let r#use = refs.one(get("use")?, &["use"])?;
                last_use = Some(r#use);
                let values = refs.all(get("values")?, AGGREGATE_ROW_VALUES)?;
                let outputs = refs.all(get("outputs")?, &["port"])?;
                let stage = get("stage")?;
                let mut sources = Vec::new();
                for p in &outputs {
                    sources.push(p.get("source")?.clone());
                }
                need(
                    is_in(
                        stage,
                        &["let", "where", "satisfying", "qualify", "projection"],
                    ) && points(r#use.get("consumer")?, &record.address)
                        && points(r#use.get("producer")?, &producer.address)
                        && values.len() == outputs.len()
                        && Value::Tuple(sources) == *get("values")?,
                    "ROW_SHAPE",
                )?;
                // Before the projection only a let adds a value to the ports it carries, and
                // only an aggregate or a window feeds a satisfying or a qualify: the label is
                // the body's stage, not a separate claim.
                need(
                    is(stage, "projection")
                        || (values.len()
                            == refs.all(r#use.get("ports")?, &["port"])?.len()
                                + usize::from(is(stage, "let"))
                            && is(stage, "satisfying") == (producer.address.kind == "aggregate")
                            && is(stage, "qualify") == (producer.address.kind == "window")),
                    "ROW_SHAPE",
                )?;
                if !get("predicate")?.is_none() {
                    refs.one(get("predicate")?, AGGREGATE_ROW_VALUES)?;
                }
                need(
                    !get("predicate")?.is_none()
                        == is_in(stage, &["where", "satisfying", "qualify"]),
                    "ROW_PREDICATE",
                )?;
            }
            "result" => {
                refs.one(get("owner")?, &["declaration"])?;
                let producer = refs.one(get("input")?, &["row"])?;
                need(
                    is(producer.get("stage")?, "projection")
                        && producer.get("owner")? == get("owner")?,
                    "RESULT_PROJECTION",
                )?;
                refs.all(get("projection")?, &["read"])?;
                let outputs = refs.all(get("outputs")?, &["port"])?;
                let mut sources = Vec::new();
                for p in &outputs {
                    sources.push(p.get("source")?.clone());
                }
                need(
                    Value::Tuple(sources) == *get("projection")?
                        && matches!(get("distinct")?, Value::Bool(_))
                        && get("ordering")?.tuple().is_some(),
                    "RESULT_COLUMNS",
                )?;
                for item in get("ordering")?.tuple().unwrap_or_default() {
                    let Some([read, direction, nulls]) = item.tuple() else {
                        return fail("COMPILED_RESULT_ORDER");
                    };
                    need(
                        is_in(direction, &["asc", "desc"]) && is_in(nulls, &["last", "first"]),
                        "RESULT_ORDER",
                    )?;
                    refs.one(read, &["read"])?;
                }
                let limit = get("limit")?;
                let operand = get("limit_literal")?;
                let limited = !limit.is_none() || !operand.is_none();
                if limit.is_none() {
                    // A header parameter's LIMIT has no value before a binding.
                    if limited {
                        refs.count(operand)?;
                    }
                } else {
                    let literal = refs.one(get("limit_literal")?, &["literal"])?;
                    let site = at(records, literal.get("site")?)?;
                    let valid = int(limit).is_some_and(|l| {
                        pietto_semantic::semantic::relation_limits::valid_resolved_limit(Some(
                            &l.into(),
                        ))
                    });
                    let ok = valid
                        && is(literal.get("tag")?, "Int")
                        && match literal.get("value")? {
                            Value::Scalar(s) => scalar_equals(&s.value, limit),
                            _ => return raise("AttributeError"),
                        }
                        && is(site.get("role")?, "limit")
                        && site.get("owner")? == get("owner")?
                        && is(site.get("disposition")?, "preserved_with_reason");
                    need(ok, "RESULT_LIMIT")?;
                }
                need(
                    truthy(get("distinct")?) || truthy(get("ordering")?) || limited,
                    "RESULT_BOUNDARIES",
                )?;
            }
            "aggregate" => {
                // Every JOIN is a current JOIN; no relationship law is compiled.
                need(
                    get("risk_law")?.is_none()
                        || is(get("risk_law")?, "current")
                        || is(get("risk_law")?, READ_ONCE),
                    "AGGREGATE_RISK_LAW",
                )?;
                let joins_here = !records.with("join", "owner", get("owner")?)?.is_empty();
                need(
                    get("risk_law")?.is_none() == !joins_here,
                    "AGGREGATE_RISK_CLOSURE",
                )?;
                refs.one(get("owner")?, &["declaration"])?;
                let producer = refs.one(get("input")?, RELATIONS)?;
                let r#use = refs.one(get("use")?, &["use"])?;
                last_use = Some(r#use);
                let keys = refs.all(get("keys")?, &["read"])?;
                let values = refs.all(get("values")?, &["aggregate_value"])?;
                let outputs = refs.all(get("outputs")?, &["port"])?;
                need(
                    is_in(get("mode")?, &["grouped", "global"])
                        && !keys.is_empty() == is(get("mode")?, "grouped"),
                    "AGGREGATE_MODE",
                )?;
                need(
                    points(r#use.get("consumer")?, &record.address)
                        && points(r#use.get("producer")?, &producer.address),
                    "AGGREGATE_INPUT",
                )?;
                let mut sources = Vec::new();
                for p in &outputs {
                    sources.push(p.get("source")?.clone());
                }
                let mut expected = get("keys")?.tuple().unwrap_or_default().to_vec();
                expected.extend(get("values")?.tuple().unwrap_or_default().iter().cloned());
                need(sources == expected, "AGGREGATE_OUTPUTS")?;
                let mut ok = true;
                for (i, p) in outputs.iter().enumerate() {
                    ok = ok
                        && points(p.get("owner")?, &record.address)
                        && *p.get("ordinal")? == Value::Int(i as i64);
                }
                need(ok, "AGGREGATE_PORTS")?;
                verify_grouping_sets(records, record, keys.len(), &values)?;
                // A value listed twice or an operand read twice is checked once.
                let mut unique: IndexMap<&Address, &Record> = IndexMap::new();
                for v in &values {
                    unique.insert(&v.address, v);
                }
                let mut reads: Vec<Value> = get("keys")?.tuple().unwrap_or_default().to_vec();
                for v in unique.values() {
                    reads.extend(items(v.get("arguments")?)?.iter().cloned());
                }
                for v in unique.values() {
                    for o in items(v.get("order_by")?)?.iter() {
                        reads.push(at(records, o)?.get("value")?.clone());
                    }
                }
                let mut cache = HashMap::new();
                let mut ok = true;
                for read in &reads {
                    if !same_preaggregate_scope(records, read, &r#use.address, &mut cache)? {
                        ok = false;
                        break;
                    }
                }
                need(ok, "AGGREGATE_SCOPE")?;
            }
            "grouping_set" => {
                refs.one(get("aggregate")?, &["aggregate"])?;
            }
            "grouping_flag" => {
                let value = refs.one(get("value")?, &["aggregate_value"])?;
                let count = compiled_flag_keys(records, &value.address)?.len();
                need(
                    is(value.get("function")?, "grouping") && count == 1
                        || is(value.get("function")?, "grouping_id")
                            && (1..=MOST_FLAGS).contains(&count),
                    "GROUPING_FLAG",
                )?;
            }
            "aggregate_value" => {
                // An argument may be a row expression; the aggregate's own pre-aggregate scope
                // check covers each of its reads.
                let arguments = refs.all(
                    get("arguments")?,
                    &[
                        "read",
                        "literal",
                        "null_literal",
                        "parameter_read",
                        "operation",
                    ],
                )?;
                let order_by = refs.all(get("order_by")?, &["aggregate_order"])?;
                let mut ordered = true;
                for item in &order_by {
                    ordered = is_in(item.get("direction")?, &["asc", "desc"])
                        && is_in(item.get("nulls")?, &["last", "first"])
                        && aggregate_row_value(
                            &refs,
                            refs.one(item.get("value")?, AGGREGATE_ROW_VALUES)?,
                            last_use,
                        )?;
                    if !ordered {
                        break;
                    }
                }
                let function = get("function")?;
                let f = |name: &str| is(function, name);
                let argument_count = arguments.len();
                let signed = (f("string_agg") && argument_count == 2 && !order_by.is_empty())
                    // A `first` or `last` reads one value at one row of its order.
                    || (is_in(function, &["first", "last"])
                        && argument_count == 1
                        && !order_by.is_empty())
                    // A `quantile` reads one value at the fraction that a literal or a header
                    // parameter gives.
                    || (f("quantile")
                        && argument_count == 2
                        && matches!(arguments[1].address.kind.as_str(), "literal" | "parameter_read")
                        && order_by.is_empty())
                    // A conditional count reads its test; a conditional sum one direct field,
                    // then its test.
                    || (is_in(function, &["filtered_count", "group_any", "group_all"])
                        && argument_count == 1
                        && order_by.is_empty())
                    || (f("filtered_sum")
                        && argument_count == 2
                        && arguments[0].address.kind == "read"
                        && order_by.is_empty())
                    // A flag reads no value: a record of its own has the keys that it names.
                    || (is_in(function, &["grouping", "grouping_id"])
                        && argument_count == 0
                        && order_by.is_empty())
                    // The distinct tuples of two or more fields.
                    || (f("count_distinct_tuple") && argument_count > 1 && order_by.is_empty())
                    || (is_in(
                        function,
                        &[
                            "count",
                            "count_distinct",
                            "sum",
                            "avg",
                            AVERAGE_PARTS,
                            "min",
                            "max",
                            "stddev",
                            "variance",
                            "pvariance",
                            "pstdev",
                            "median",
                        ],
                    ) && argument_count <= 1
                        && order_by.is_empty()
                        && (argument_count > 0 || f("count")));
                need(ordered && signed, "AGGREGATE_SIGNATURE")?;
            }
            "join" => verify_join_record(&refs, record)?,
            "any_filter" => {
                refs.one(get("join")?, &["join"])?;
            }
            "any_value" => {
                refs.one(get("read")?, &["expression_block_use"])?;
            }
            "predicate_call" => {
                refs.one(get("owner")?, &["row", "join", "aggregate"])?;
                refs.all(get("arguments")?, &["predicate_argument"])?;
                refs.all(get("equalities")?, &["operation"])?;
                for name in ["root", "expression"] {
                    refs.one(get(name)?, AGGREGATE_ROW_VALUES)?;
                }
            }
            "predicate_argument" => {
                refs.one(get("call")?, &["predicate_call"])?;
                refs.one(get("use")?, &["use", "expression_block_use"])?;
                refs.all(get("ports")?, &["port"])?;
            }
            "join_value" => {
                refs.one(get("owner")?, &["join"])?;
                refs.one(get("input")?, &["read"])?;
            }
            "join_equality" => {
                refs.one(get("owner")?, &["join"])?;
                refs.one(get("left")?, &["read"])?;
                refs.one(get("right")?, &["read"])?;
            }
            "set" => verify_set_record(&refs, record)?,
            "set_value" => {
                refs.one(get("owner")?, &["set"])?;
                need(
                    refs.all(get("inputs")?, &["read"])?.len() >= 2,
                    "SET_INPUTS",
                )?;
            }
            "values" => verify_values_record(&refs, record, family, laws)?,
            "table_function" => _verify_table_function_record(record, &refs, family, laws)?,
            "unnest" => {
                refs.one(get("owner")?, &["declaration"])?;
                refs.one(get("source")?, &["port"])?;
                refs.all(get("fields")?, &["field"])?;
                refs.all(get("outputs")?, &["port"])?;
            }
            "window" => {
                let r#use = verify_window_record(&refs, record)?;
                last_use = Some(r#use);
            }
            "window_value" => {
                use pietto_emit::_project::project_sql_emission_windows::AGGREGATE;
                refs.all(get("inputs")?, &["port"])?;
                refs.one(get("specification")?, &["window_spec"])?;
                need(
                    matches!(get("selected")?, Value::Bool(_))
                        && get("arguments")?.tuple().is_some(),
                    "WINDOW_VALUE",
                )?;
                for argument in get("arguments")?.tuple().unwrap_or_default() {
                    let Some([_, operand]) = argument.tuple() else {
                        return fail("COMPILED_WINDOW_ARGUMENT");
                    };
                    refs.one(
                        operand,
                        &["read", "literal", "null_literal", "parameter_read"],
                    )?;
                }
                laws.resolved_arguments(get("function")?, get("arguments")?, records, family)?;
                // Only an aggregate over a window may have no ORDER BY.
                need(
                    is_in(get("function")?, AGGREGATE)
                        || truthy(at(records, get("specification")?)?.get("ordering")?),
                    "WINDOW_ORDER",
                )?;
            }
            "window_spec" => {
                refs.all(get("partition")?, &["read"])?;
                need(get("ordering")?.tuple().is_some(), "WINDOW_ORDER")?;
                for item in get("ordering")?.tuple().unwrap_or_default() {
                    let Some([read, direction, nulls]) = item.tuple() else {
                        return fail("COMPILED_WINDOW_ORDER_ITEM");
                    };
                    need(
                        is_in(direction, &["asc", "desc"]) && is_in(nulls, &["last", "first"]),
                        "WINDOW_ORDER_ITEM",
                    )?;
                    refs.one(read, &["read"])?;
                }
                if !get("named")?.is_none() {
                    refs.one(get("named")?, &["window_definition"])?;
                }
                let frame = get("frame")?;
                if !frame.is_none() {
                    let Some(parts) = frame.tuple().filter(|f| f.len() == 4) else {
                        return fail("COMPILED_WINDOW_FRAME");
                    };
                    for bound in &parts[1..3] {
                        let Some([_, offset]) = bound.tuple() else {
                            return fail("COMPILED_WINDOW_FRAME_BOUND");
                        };
                        match offset.address().map(|a| a.kind.as_str()) {
                            Some("parameter_read") => refs.count(offset)?,
                            _ if offset.is_none() => {}
                            _ => {
                                refs.one(offset, &["literal"])?;
                            }
                        }
                    }
                }
            }
            "window_definition" => {
                let spec = refs.one(get("specification")?, &["window_spec"])?;
                need(
                    nonnegative(get("ordinal")?)
                        && text(get("label")?).is_some_and(|l| !l.is_empty())
                        && spec.get("named")?.is_none()
                        && !_reads_a_count(spec)?,
                    "WINDOW_DEFINITION",
                )?;
            }
            "native_use" => {
                refs.one(get("slot")?, &["slot", "parameter_read"])?;
                need(
                    int(get("ordinal")?) == Some(record.address.position)
                        && int(get("index")?).is_some_and(|i| i > 0),
                    "NATIVE_USE",
                )?;
            }
            "match_step" => {
                let ends = (int(get("source")?), int(get("target")?));
                need(
                    is_str(get("module")?)
                        && ["ordinal", "module_position", "position"]
                            .iter()
                            .all(|n| get(n).is_ok_and(nonnegative))
                        && matches!(ends, (Some(0), Some(1)) | (Some(1), Some(0))),
                    "MATCH_STEP",
                )?;
            }
            "match_path" => {
                let steps = refs.all(get("steps")?, &["match_step"])?;
                let distinct: HashSet<&Address> = steps.iter().map(|s| &s.address).collect();
                let mut ok = !steps.is_empty() && distinct.len() == steps.len();
                for (i, s) in steps.iter().enumerate() {
                    ok = ok && *s.get("ordinal")? == Value::Int(i as i64);
                }
                need(ok, "MATCH_PATH")?;
            }
            "match_use" => {
                let owner = refs.one(get("owner")?, &["declaration"])?;
                let boundaries = refs.all(get("boundaries")?, &["join"])?;
                let mut ok = !boundaries.is_empty() && nonnegative(get("position")?);
                for b in &boundaries {
                    ok = ok && points(b.get("owner")?, &owner.address);
                }
                need(ok, "MATCH_USE")?;
                if !get("path")?.is_none() {
                    let path = refs.one(get("path")?, &["match_path"])?;
                    need(
                        length(path.get("steps")?)? == boundaries.len(),
                        "MATCH_PATH_BOUNDARIES",
                    )?;
                }
            }
            "request" => {
                let r#use = verify_request_record(&refs, record)?;
                last_use = Some(r#use);
            }
            "provider" => {
                refs.one(get("source")?, &["source"])?;
                let mut ok = true;
                for key in [
                    "provider",
                    "version",
                    "revision",
                    "definition",
                    "role",
                    "guarantee",
                ] {
                    ok = ok && text(get(key)?).is_some_and(|t| !t.is_empty() && !t.contains('\0'));
                }
                need(ok, "PROVIDER_TEXT")?;
                let (registry, tokens) = (get("registry")?, get("tokens")?);
                let token_items = tokens.tuple();
                need(
                    registry.tuple().is_some_and(|r| r.len() == 2)
                        && token_items.is_some_and(|t| {
                            !t.is_empty()
                                && t.len() <= 16
                                && t.iter().collect::<HashSet<_>>().len() == t.len()
                        }),
                    "PROVIDER_FIELDS",
                )?;
                for label in registry
                    .tuple()
                    .unwrap_or_default()
                    .iter()
                    .chain(token_items.unwrap_or_default())
                {
                    let Some(label) = text(label) else {
                        return fail("COMPILED_PROVIDER_IDENTIFIER");
                    };
                    laws.identifier(label, target.get("family")?)?;
                }
            }
            "output" => {
                need(
                    int(get("ordinal")?) == Some(record.address.position),
                    "OUTPUT",
                )?;
                let port = refs.one(get("port")?, &["port"])?;
                // The type is its port's copy; no reader may see another one.
                let exported = exports
                    .get(record.address.position as usize)
                    .map_or_else(|| raise("IndexError"), Ok)?;
                need(
                    port.address == exported.address
                        && get("label")? == port.get("label")?
                        && get("logical")? == port.get("logical")?
                        && get("meaning")?.is_none(),
                    "OUTPUT_PORT",
                )?;
            }
            _ => {}
        }
    }
    let bound_sites: HashSet<Address> = records
        .values()
        .filter(|r| r.address.kind == "site")
        .filter(|r| r.get("disposition").is_ok_and(|d| is(d, "bound")))
        .map(|r| r.address.clone())
        .collect();
    need(slot_sites == bound_sites, "SLOT_INVENTORY")?;
    for record in records.values() {
        if record.address.kind == "operation" {
            verify_operation_record(&refs, record)?;
        }
    }
    _verify_collections(records)?;
    _verify_unnests(records, entry, family_value)?;
    _verify_lists(records, family_value)?;
    verify_description_closure(&refs, entry, laws)?;
    _verify_any_records(records)?;
    let scopes = _verify_any_scopes(records)?;
    _verify_predicate_records(records, &scopes)?;
    _verify_compiled_contract(records, entry, &contract_data, family, laws)?;
    reliances::verify_reliances(records, entry)
}

/// `scalar.value == value` (Python's numeric equality).
fn scalar_equals(scalar: &ScalarValue, value: &Value) -> bool {
    let other = match value {
        Value::Bool(b) => ScalarValue::Bool(*b),
        Value::Int(i) => ScalarValue::Int(*i),
        Value::Str(s) => ScalarValue::Str(s.clone()),
        _ => return false,
    };
    *scalar == other
}

/// `role, _token = value.get("operator")`; whether `role` keeps an aggregate argument in its
/// pre-aggregate row scope.
fn preaggregate_role(record: &Record) -> R<bool> {
    let (role, _) = pair(record.get("operator")?)?;
    Ok(is_in(&role, PREAGGREGATE_ROLES))
}

/// `same_preaggregate_scope` of the aggregate branch (`@cache`d by address).
fn same_preaggregate_scope(
    records: &Records,
    address: &Value,
    r#use: &Address,
    cache: &mut HashMap<Address, bool>,
) -> R<bool> {
    let value = at(records, address)?;
    let a = &value.address;
    if let Some(known) = cache.get(a) {
        return Ok(*known);
    }
    let found = match a.kind.as_str() {
        "read" => points(value.get("use")?, r#use),
        "literal" | "null_literal" | "parameter_read" => true,
        "operation" => {
            // The operand graph's bound checked every operand already.
            preaggregate_role(value)? && {
                let mut all = true;
                for operand in items(value.get("operands")?)?.iter() {
                    if !same_preaggregate_scope(records, operand, r#use, cache)? {
                        all = false;
                        break;
                    }
                }
                all
            }
        }
        _ => false,
    };
    cache.insert(a.clone(), found);
    Ok(found)
}

/// `aggregate_row_value` of the aggregate value branch: it reads the `use` that the loop bound
/// last (Python's closure; unbound, it is a `NameError`).
fn aggregate_row_value(refs: &Refs<'_>, value: &Record, r#use: Option<&Record>) -> R<bool> {
    match value.address.kind.as_str() {
        "read" => {
            let Some(r#use) = r#use else {
                return raise("NameError");
            };
            Ok(points(value.get("use")?, &r#use.address))
        }
        "literal" | "null_literal" | "parameter_read" => Ok(true),
        "operation" => {
            if !preaggregate_role(value)? {
                return Ok(false);
            }
            for operand in items(value.get("operands")?)?.iter() {
                let operand = refs.one(operand, AGGREGATE_ROW_VALUES)?;
                if !aggregate_row_value(refs, operand, r#use)? {
                    return Ok(false);
                }
            }
            Ok(true)
        }
        _ => Ok(false),
    }
}

fn verify_join_record(refs: &Refs<'_>, record: &Record) -> R<()> {
    let records = refs.records;
    let get = |n: &str| record.get(n);
    refs.one(get("owner")?, &["declaration"])?;
    let join_kind = get("kind")?;
    need(
        is_in(
            join_kind,
            &["cross", "inner", "left", "right", "full", "semi", "anti"],
        ),
        "JOIN_KIND",
    )?;
    let uses = refs.all(get("inputs")?, &["use"])?;
    // No relationship law is compiled.
    need(
        is_join_law(get("law")?) && get("source_positions")?.tuple().is_some(),
        "JOIN_LAW",
    )?;
    let mut ok = uses.len() == 2;
    for (i, u) in uses.iter().enumerate() {
        ok = ok
            && points(u.get("consumer")?, &record.address)
            && *u.get("ordinal")? == Value::Int(i as i64);
    }
    need(ok, "JOIN_INPUTS")?;
    let positions = get("source_positions")?.tuple().unwrap_or_default();
    let mut ok = true;
    let mut seen = Vec::new();
    for p in positions {
        let Some(i) = int(p) else {
            ok = false;
            break;
        };
        if !(0 <= i && (i as usize) < length(uses[0].get("ports")?)?) {
            ok = false;
            break;
        }
        seen.push(i);
    }
    if ok {
        let mut sorted = seen.clone();
        sorted.sort_unstable();
        sorted.dedup();
        ok = sorted == seen;
    }
    need(ok, "JOIN_SOURCE_POSITIONS")?;
    let equalities = refs.all(get("equalities")?, &["join_equality"])?;
    for equality in &equalities {
        need(
            points(equality.get("owner")?, &record.address)
                && points(
                    at(records, equality.get("left")?)?.get("use")?,
                    &uses[0].address,
                )
                && points(
                    at(records, equality.get("right")?)?.get("use")?,
                    &uses[1].address,
                ),
            "JOIN_EQUALITY_SCOPE",
        )?;
    }
    let predicate = get("predicate")?;
    if !predicate.is_none() {
        refs.one(predicate, AGGREGATE_ROW_VALUES)?;
    }
    need(
        is(join_kind, "cross") == (equalities.is_empty() && predicate.is_none()),
        "JOIN_CONDITION",
    )?;
    let outputs = refs.all(get("outputs")?, &["port"])?;
    let taken = if is_in(join_kind, &["semi", "anti"]) {
        &uses[..1]
    } else {
        &uses[..]
    };
    let mut expected = Vec::new();
    for u in taken {
        for a in items(u.get("ports")?)?.iter() {
            expected.push((&u.address, a.clone()));
        }
    }
    need(outputs.len() == expected.len(), "JOIN_OUTPUTS")?;
    for (index, (port, (use_address, port_address))) in outputs.iter().zip(&expected).enumerate() {
        if _hidden_unnest_port(records, port)? {
            need(*port_address == *port.get("source")?, "UNNEST_HIDDEN_PAIR")?;
            continue;
        }
        let column_value = refs.one(port.get("source")?, &["join_value"])?;
        let read = refs.one(column_value.get("input")?, &["read"])?;
        need(
            points(port.get("owner")?, &record.address)
                && *port.get("ordinal")? == Value::Int(index as i64)
                && points(column_value.get("owner")?, &record.address)
                && points(read.get("use")?, use_address)
                && read.get("port")? == port_address,
            "JOIN_OUTPUT_PORT",
        )?;
    }
    Ok(())
}

fn verify_set_record(refs: &Refs<'_>, record: &Record) -> R<()> {
    let get = |n: &str| record.get(n);
    refs.one(get("owner")?, &["declaration"])?;
    need(
        is_in(
            get("kind")?,
            &["union", "intersect", "except", "recursive_union"],
        ) && is_in(get("quantifier")?, &["all", "distinct"]),
        "SET_KIND",
    )?;
    let uses = refs.all(get("operands")?, &["use"])?;
    let outputs = refs.all(get("outputs")?, &["port"])?;
    let mut ok = uses.len() >= 2
        && !outputs.is_empty()
        && (!is(get("kind")?, "recursive_union")
            || (is(get("quantifier")?, "distinct")
                && uses.len() == 2
                && pietto_ast::syntax_admission::recursive_width(outputs.len()).is_some()));
    for (i, u) in uses.iter().enumerate() {
        ok = ok
            && points(u.get("consumer")?, &record.address)
            && *u.get("ordinal")? == Value::Int(i as i64)
            && length(u.get("ports")?)? == outputs.len();
    }
    need(ok, "SET_OPERANDS")?;
    for (index, port) in outputs.iter().enumerate() {
        let column_value = refs.one(port.get("source")?, &["set_value"])?;
        let reads = refs.all(column_value.get("inputs")?, &["read"])?;
        if is(get("kind")?, "recursive_union") && index == 2 * (outputs.len() / 2) {
            need(
                port.get("logical")?.is_pair("Int", "non_null")
                    && is(port.get("label")?, &format!("c{index}")),
                "SET_POSITIONAL_INPUTS",
            )?;
        }
        let mut ok = points(port.get("owner")?, &record.address)
            && *port.get("ordinal")? == Value::Int(index as i64)
            && points(column_value.get("owner")?, &record.address)
            && reads.len() == uses.len();
        if ok {
            for (r, u) in reads.iter().zip(&uses) {
                ok = points(r.get("use")?, &u.address)
                    && *r.get("port")? == nth(u.get("ports")?, index)?;
                if !ok {
                    break;
                }
            }
        }
        need(ok, "SET_POSITIONAL_INPUTS")?;
    }
    Ok(())
}

fn verify_values_record(
    refs: &Refs<'_>,
    record: &Record,
    family: &str,
    laws: &dyn DescriptionLaws,
) -> R<()> {
    let get = |n: &str| record.get(n);
    refs.one(get("owner")?, &["declaration"])?;
    let fields = refs.all(get("fields")?, &["field"])?;
    let outputs = refs.all(get("outputs")?, &["port"])?;
    let rows = get("rows")?;
    let mut ok = !fields.is_empty() && fields.len() == outputs.len() && outputs.len() <= 64;
    for (i, (f, p)) in fields.iter().zip(&outputs).enumerate() {
        if !ok {
            break;
        }
        let logical = f.get("logical")?;
        ok = points(f.get("source")?, &record.address)
            && *f.get("ordinal")? == Value::Int(i as i64)
            && is(f.get("column")?, &format!("c{i}"))
            && text(f.get("physical")?).is_some()
            && f.get("meaning")?.is_none()
            && VALUES_LOGICAL.iter().any(|(t, n)| logical.is_pair(t, n))
            && f.get("decimal")?.is_none() != is(&nth(logical, 0)?, "Decimal")
            && points(p.get("owner")?, &record.address)
            && *p.get("ordinal")? == Value::Int(i as i64)
            && points(p.get("source")?, &f.address)
            && p.get("logical")? == logical;
    }
    need(ok, "VALUES_COLUMNS")?;
    let mut ok = rows.tuple().is_some_and(|r| r.len() <= 1000);
    for row in rows.tuple().unwrap_or_default() {
        if !ok {
            break;
        }
        let Some(cells) = row.tuple().filter(|c| c.len() == fields.len()) else {
            ok = false;
            break;
        };
        for (cell, f) in cells.iter().zip(&fields) {
            let logical = f.get("logical")?;
            ok = match cell {
                Value::None => is(&nth(logical, 1)?, "nullable"),
                Value::Scalar(s) => is(&nth(logical, 0)?, &s.tag),
                _ => false,
            };
            if !ok {
                break;
            }
        }
    }
    need(ok, "VALUES_ROWS")?;
    // Each column's carrier, nullability and domain are what its cells give on this target,
    // never the producer's claim.
    let rows = rows.tuple().unwrap_or_default();
    for (i, f) in fields.iter().enumerate() {
        let (tag, nullability) = pair(f.get("logical")?)?;
        let mut cells = Vec::with_capacity(rows.len());
        for row in rows {
            cells.push(match nth(row, i)? {
                Value::None => None,
                Value::Scalar(s) => Some(s.value),
                _ => return raise("AttributeError"),
            });
        }
        let derived = match laws.values_column_physical(
            text(&tag).unwrap_or_default(),
            match f.get("decimal")?.tuple() {
                Some([Value::Int(precision), Value::Int(scale)]) => Some((*precision, *scale)),
                _ => None,
            },
            is(&nullability, "nullable"),
            &cells,
            family,
        ) {
            Ok(physical) => Some(physical),
            // `except ValueError`: a CompiledError is one too.
            Err(SchemaError::Compiled(_) | SchemaError::Python("ValueError")) => None,
            Err(error) => return Err(error),
        };
        need(
            derived.is_some_and(|d| is(f.get("physical").unwrap_or(&Value::None), &d)),
            "VALUES_REPRESENTATION",
        )?;
    }
    let layout = get("layout")?;
    need(
        matches!(layout.tuple(), Some([alias, columns, name, wrapped, position])
            if (alias.is_none() || text(alias).is_some())
                && columns.tuple().is_some_and(|c| c.iter().all(|n| text(n).is_some()))
                && text(name).is_some()
                && matches!(wrapped, Value::Bool(_))
                && int(position).is_some()),
        "VALUES_LAYOUT",
    )?;
    Ok(())
}

/// The window branch; returns the record it binds to `use`.
fn verify_window_record<'a>(refs: &Refs<'a>, record: &Record) -> R<&'a Record> {
    let records = refs.records;
    let get = |n: &str| record.get(n);
    refs.one(get("owner")?, &["declaration"])?;
    refs.one(get("input")?, RELATIONS)?;
    let r#use = refs.one(get("use")?, &["use"])?;
    need(
        points(r#use.get("consumer")?, &record.address) && r#use.get("producer")? == get("input")?,
        "WINDOW_INPUT",
    )?;
    let definitions = refs.all(get("definitions")?, &["window_definition"])?;
    let values = refs.all(get("values")?, &["read", "window_value"])?;
    let outputs = refs.all(get("outputs")?, &["port"])?;
    let mut sources = Vec::new();
    for p in &outputs {
        sources.push(p.get("source")?.clone());
    }
    let mut ok = Value::Tuple(sources) == *get("values")?;
    if ok {
        for (i, d) in definitions.iter().enumerate() {
            ok = ok && *d.get("ordinal")? == Value::Int(i as i64);
        }
    }
    need(ok, "WINDOW_INVENTORY")?;
    for window_value in values {
        if window_value.address.kind == "read" {
            need(
                points(window_value.get("use")?, &r#use.address),
                "WINDOW_CARRY",
            )?;
            continue;
        }
        need(
            window_value.get("inputs")? == r#use.get("ports")?,
            "WINDOW_INPUTS",
        )?;
        let spec = at(records, window_value.get("specification")?)?;
        let mut reads: Vec<Value> = items(spec.get("partition")?)?.to_vec();
        for item in items(spec.get("ordering")?)?.iter() {
            let parts = items(item)?;
            let [a, _, _] = &parts[..] else {
                return raise("ValueError");
            };
            reads.push(a.clone());
        }
        for argument in items(window_value.get("arguments")?)?.iter() {
            let (role, a) = pair(argument)?;
            if is(&role, "value") && kind_of(&a)? == "read" {
                reads.push(a);
            }
        }
        let mut ok = true;
        for a in &reads {
            if !points(at(records, a)?.get("use")?, &r#use.address) {
                ok = false;
                break;
            }
        }
        need(ok, "WINDOW_SCOPE")?;
    }
    Ok(r#use)
}

/// The request branch; returns the record it binds to `use`.
fn verify_request_record<'a>(refs: &Refs<'a>, record: &Record) -> R<&'a Record> {
    let records = refs.records;
    let get = |n: &str| record.get(n);
    let owner = refs.one(get("owner")?, &["declaration"])?;
    let r#use = refs.one(get("use")?, &["match_use"])?;
    need(
        points(r#use.get("owner")?, &owner.address)
            && is_in(get("scope")?, &["direct_binary", "whole_path", "path_hop"])
            && is(get("unit")?, "actual_matched_bag_occurrence"),
        "REQUEST_KIND",
    )?;
    let mut boundaries: Vec<Value> = Vec::new();
    let all_boundaries = r#use.get("boundaries")?;
    let path = get("path")?;
    let hop = get("hop")?;
    if is(get("scope")?, "direct_binary") {
        need(
            length(all_boundaries)? == 1 && path.is_none() && hop.is_none(),
            "REQUEST_DIRECT",
        )?;
        boundaries = items(all_boundaries)?.to_vec();
    } else if is(get("scope")?, "whole_path") {
        need(
            !path.is_none() && path == r#use.get("path")? && hop.is_none(),
            "REQUEST_PATH",
        )?;
        boundaries = items(all_boundaries)?.to_vec();
    } else {
        let step = match hop.tuple() {
            Some([_, Value::Int(i)]) if 0 <= *i && (*i as usize) < length(all_boundaries)? => {
                *i as usize
            }
            _ => return fail("COMPILED_REQUEST_HOP"),
        };
        let first = &hop.tuple().unwrap_or_default()[0];
        need(
            is_in(first, &["path_step", "traversal_step"])
                && (path.is_none() || path == r#use.get("path")?)
                && (!is(first, "path_step") || !path.is_none()),
            "REQUEST_HOP",
        )?;
        boundaries.push(nth(all_boundaries, step)?);
    }
    let mut ok = true;
    for a in &boundaries {
        if is(at(records, a)?.get("kind")?, "cross") {
            ok = false;
            break;
        }
    }
    need(ok, "REQUEST_CROSS")?;
    let mut pairs = Vec::new();
    for a in &boundaries {
        pairs.push(at(records, a)?.get("inputs")?.clone());
    }
    need(*get("pairs")? == Value::Tuple(pairs), "REQUEST_PAIRS")?;
    Ok(r#use)
}

fn verify_operation_record(refs: &Refs<'_>, record: &Record) -> R<()> {
    let records = refs.records;
    let operator = record.get("operator")?;
    let Some([role, token]) = operator.tuple() else {
        return fail("COMPILED_OPERATOR");
    };
    let (Some(role), Some(token)) = (text(role), text(token)) else {
        return fail("COMPILED_OPERATOR");
    };
    let allowed: Option<(&[&str], Option<usize>)> = match role {
        "unary" => Some((&["+", "-"], Some(1))),
        "not" => Some((&["not"], Some(1))),
        "binary" => Some((&["+", "-", "*", "/", "%", "and", "or"], Some(2))),
        "comparison" => Some((
            &["==", "!=", "<", "<=", ">", ">=", "like", "not like"],
            Some(2),
        )),
        "null_test" => Some((&["is_null", "is_not_null"], Some(1))),
        "between" => Some((&["between"], Some(3))),
        "conditional" => Some((&["if_else"], Some(3))),
        "membership" => Some((&["in", "not_in"], None)),
        "cast" => Some((&[], Some(1))),
        "exists" => Some((&["exists"], None)),
        "scalar" => Some((&["scalar"], Some(0))),
        "relation_membership" => Some((&["in", "not_in"], Some(1))),
        "collect" => Some((&["collect"], Some(0))),
        "list" => Some((&["len", "sum", "any"], None)),
        "scalar_call" => Some((
            &[
                "lower",
                "upper",
                "trim",
                "len",
                "substr",
                "replace",
                "contains",
                "matches",
                "starts_with",
                "ends_with",
                "coalesce",
                "nullif",
                "abs",
                "sign",
                "date_of",
                "year",
                "month",
                "day",
                "hour",
                "minute",
                "second",
                "microsecond",
                "quarter",
                "weekday",
                "day_of_year",
                "iso_year",
                "iso_week",
                "months_between",
                "round",
                "date_trunc",
                "concat",
                "same_value",
                "lpad",
                "add_months",
                "now",
                "microseconds",
                "milliseconds",
                "seconds",
                "minutes",
                "hours",
                "days",
                "weeks",
                "total_seconds",
                "date_bin",
                "local",
                "instant",
            ],
            None,
        )),
        _ => None,
    };
    let known = |tokens: &[&str]| match role {
        "cast" => Conversion::read(token).is_some(),
        _ => tokens.contains(&token),
    };
    let Some((_, arity)) = allowed.filter(|(tokens, _)| known(tokens)) else {
        return fail("COMPILED_OPERATOR");
    };
    let operands = record.get("operands")?;
    let ok = operands.tuple().is_some_and(|o| {
        let n = o.len();
        arity.is_none_or(|a| n == a)
            && (role != "membership" || n >= 1)
            && (role != "exists" || n <= 1)
            && (role != "scalar_call" || (n == 0) == (token == "now"))
            && (role != "list"
                || n == match token {
                    "len" => 1,
                    "any" => 2,
                    _ => 0,
                }
                || (token == "sum" && (n == 2 || n == 3)))
    });
    need(ok, "OPERATOR_ARITY")?;
    // The build writes no site on an operation: a literal, slot or predicate call names its own
    // site, so a set one is no record.
    need(record.get("site")?.is_none(), "OPERATION_SITE")?;
    refs.all(operands, AGGREGATE_ROW_VALUES)?;
    let collect = (role, token) == COLLECT_OPERATOR;
    if collect || BLOCK_READ_OPERATORS.contains(&(role, token)) {
        // Exactly one expression block use names each block read.
        let uses = records.with(
            "expression_block_use",
            "operation",
            &addressed(&record.address),
        )?;
        need(uses.len() == 1, "EXPRESSION_BLOCK_USE_INVENTORY")?;
    }
    // Only a Collect has a collection value; its container is never null (an empty child
    // relation is an empty collection, D71.06).
    let logical = record.get("logical")?;
    need(
        if collect {
            logical.is_pair("collection", "non_null")
        } else {
            !_collection(logical)
        },
        "COLLECT_LOGICAL",
    )?;
    Ok(())
}

/// The second half of `verify_description`: slot ancestry, aggregate composition, parameter
/// owners, policy and providers, the plan's requirement law, then the relation graph (stage
/// chains, inline units, captures, aliases, retained roots, declarations, cycles).
fn verify_description_closure(
    refs: &Refs<'_>,
    entry: &Record,
    laws: &dyn DescriptionLaws,
) -> R<()> {
    let records = refs.records;
    let mut bound_literals: IndexMap<Value, &Record> = IndexMap::new();
    for r in records.values() {
        if r.address.kind == "slot" {
            bound_literals.insert(r.get("literal")?.clone(), at(records, r.get("site")?)?);
        }
    }
    let mut located_slots: HashSet<Value> = HashSet::new();
    let execution_relations = selected_relations(records, entry)?;
    let executed = |a: &Address| execution_relations.contains(&addressed(a));
    let mut aggregate_stages: IndexMap<Value, Vec<&Record>> = IndexMap::new();
    for record in records.values() {
        if record.address.kind == "aggregate" && executed(&record.address) {
            aggregate_stages
                .entry(record.get("owner")?.clone())
                .or_default()
                .push(record);
        }
    }
    for relation in records.values() {
        if !(executed(&relation.address)
            && relation.address.kind == "row"
            && is(relation.get("stage")?, "projection")
            && aggregate_stages.contains_key(relation.get("owner")?))
        {
            continue;
        }
        let mut composition_roots = Vec::new();
        for root in items(relation.get("values")?)?.iter() {
            if kind_of(root)? != "read" {
                composition_roots.push(root.clone());
            }
        }
        if composition_roots.is_empty() {
            continue;
        }
        let stages = &aggregate_stages[relation.get("owner")?];
        need(
            stages.len() == 1 && truthy(stages[0].get("values")?),
            "AGGREGATE_COMPOSITION_STAGE",
        )?;
        let stage = stages[0];
        for composition_root in composition_roots {
            let mut composition_values = vec![composition_root];
            let mut composition_seen: HashSet<Value> = HashSet::new();
            while let Some(composition_value) = composition_values.pop() {
                if composition_seen.contains(&composition_value) {
                    continue;
                }
                composition_seen.insert(composition_value.clone());
                let value_kind = kind_of(&composition_value)?;
                if value_kind == "operation" {
                    let operation = at(records, &composition_value)?;
                    let (role, _) = pair(operation.get("operator")?)?;
                    need(
                        is_in(&role, PREAGGREGATE_ROLES),
                        "AGGREGATE_COMPOSITION_EXPRESSION",
                    )?;
                    composition_values.extend(items(operation.get("operands")?)?.iter().cloned());
                } else if value_kind == "read" {
                    let mut read = composition_value.clone();
                    let mut read_seen: HashSet<Value> = HashSet::new();
                    loop {
                        if kind_of(&read)? != "read" || read_seen.contains(&read) {
                            return fail("COMPILED_AGGREGATE_COMPOSITION_SCOPE");
                        }
                        read_seen.insert(read.clone());
                        let port = at(records, at(records, &read)?.get("port")?)?;
                        if points(port.get("owner")?, &stage.address) {
                            let source = port.get("source")?;
                            need(
                                contains(stage.get("keys")?, source)?
                                    || contains(stage.get("values")?, source)?,
                                "AGGREGATE_COMPOSITION_SCOPE",
                            )?;
                            break;
                        }
                        read = port.get("source")?.clone();
                    }
                }
            }
        }
    }
    for relation in records.values() {
        if !executed(&relation.address) {
            continue;
        }
        let mut roots: Vec<(Value, Value)> = Vec::new();
        if relation.address.kind == "row" {
            let stage = relation.get("stage")?;
            let role = if is(stage, "projection") {
                Value::str("select")
            } else {
                stage.clone()
            };
            for a in items(relation.get("values")?)?.iter() {
                roots.push((a.clone(), role.clone()));
            }
            if !relation.get("predicate")?.is_none() {
                roots.push((relation.get("predicate")?.clone(), stage.clone()));
            }
        } else if relation.address.kind == "join" && !relation.get("predicate")?.is_none() {
            roots.push((relation.get("predicate")?.clone(), Value::str("on")));
        }
        for (root, role) in roots {
            let mut pending: Vec<(Value, Vec<Value>)> = vec![(root, Vec::new())];
            while let Some((address, ancestry)) = pending.pop() {
                let current = at(records, &address)?;
                if kind_of(&address)? == "operation" {
                    let mut parent = nth(current.get("operator")?, 0)?;
                    // A site's ancestry names the source expression, where `not` is unary.
                    // Calls and list operations also differ, but hold no slot.
                    if is(&parent, "not") {
                        parent = Value::str("unary");
                    }
                    let operands = items(current.get("operands")?)?;
                    for (i, a) in operands.iter().enumerate().rev() {
                        let mut path = ancestry.clone();
                        path.push(Value::Tuple(vec![parent.clone(), Value::Int(i as i64)]));
                        pending.push((a.clone(), path));
                    }
                } else if let Some(site) = bound_literals.get(&address) {
                    need(
                        site.get("owner")? == relation.get("owner")?
                            && *site.get("role")? == role
                            && *site.get("ancestry")? == Value::Tuple(ancestry),
                        "SLOT_ANCESTRY",
                    )?;
                    located_slots.insert(address);
                }
            }
        }
    }
    need(
        located_slots.len() == bound_literals.len()
            && bound_literals.keys().all(|k| located_slots.contains(k)),
        "SLOT_EXECUTION_CLOSURE",
    )?;

    _verify_parameter_owners(records, entry)?;
    let policy = at(records, &Value::Address(Address::new("policy", 0)))?;
    need(
        is_in(
            policy.get("literal_policy")?,
            &["preserve_literals", "bind_safe_literals"],
        ),
        "LITERAL_POLICY",
    )?;
    need(matches!(policy.get("guarded")?, Value::Bool(_)), "POLICY")?;
    let refinement = policy.get("refinement")?;
    need(
        refinement.is_none() || is(refinement, "structural_occurrence_ascending"),
        "POLICY",
    )?;
    let providers = refs.all(policy.get("sources")?, &["provider"])?;
    let provider_records: Vec<&Address> = records
        .keys()
        .map(Arc::as_ref)
        .filter(|a| a.kind == "provider")
        .collect();
    need(
        providers.len() == provider_records.len()
            && providers
                .iter()
                .zip(&provider_records)
                .all(|(p, a)| p.address == **a),
        "PROVIDER_INVENTORY",
    )?;
    if refinement.is_none() {
        need(providers.is_empty(), "PROVIDER_MODE")?;
    } else {
        let mut sources = Vec::new();
        for p in &providers {
            sources.push(p.get("source")?.clone());
        }
        let selected = selected_relations(records, entry)?;
        let expected: Vec<Value> = records
            .keys()
            .map(Arc::as_ref)
            .filter(|a| a.kind == "source")
            .map(addressed)
            .filter(|a| selected.contains(a))
            .collect();
        need(sources == expected, "PROVIDER_SOURCE_CLOSURE")?;
    }

    laws.verify_compiled_requirement_inputs(records)?;

    // Ownership can point back to an enclosing record. Only actual producer edges determine
    // scheduling; caller-provided traversal order is not proof.
    let mut incoming: IndexMap<Address, Vec<Address>> = records
        .keys()
        .map(Arc::as_ref)
        .filter(|a| RELATIONS.contains(&a.kind.as_str()))
        .map(|a| (a.clone(), Vec::new()))
        .collect();
    for record in records.values() {
        if record.address.kind == "use" {
            let producer = record.get("producer")?;
            if kind_of(producer)? != "unnest" {
                let consumer = record.get("consumer")?;
                let Some(list) = consumer.address().and_then(|a| incoming.get_mut(a)) else {
                    return raise("KeyError");
                };
                list.push(
                    producer
                        .address()
                        .cloned()
                        .map_or_else(|| raise("AttributeError"), Ok)?,
                );
            }
        }
    }
    // Only a projection ends a declaration's stage chain: every other stage row feeds the next
    // stage of its own declaration.
    let mut staged: HashSet<&Address> = HashSet::new();
    for (consumer, producers) in &incoming {
        if !["row", "aggregate", "window"].contains(&consumer.kind.as_str()) {
            continue;
        }
        for producer in producers {
            if producer.kind == "row"
                && records[producer].get("owner")? == records[consumer].get("owner")?
            {
                staged.insert(producer);
            }
        }
    }
    let mut ok = true;
    for r in records.values() {
        if r.address.kind == "row"
            && is(r.get("stage")?, "projection") == staged.contains(&r.address)
        {
            ok = false;
            break;
        }
    }
    need(ok, "ROW_SHAPE")?;
    let mut reads: IndexMap<Address, Vec<Address>> =
        incoming.keys().map(|a| (a.clone(), Vec::new())).collect();
    for record in records.values() {
        if record.address.kind == "expression_block_use" {
            let consumer = record.get("consumer")?;
            let Some(list) = consumer.address().and_then(|a| reads.get_mut(a)) else {
                return raise("KeyError");
            };
            list.push(
                record
                    .get("producer")?
                    .address()
                    .cloned()
                    .map_or_else(|| raise("AttributeError"), Ok)?,
            );
        }
    }
    // Inline units are exactly the use chains of the capturing lets the capture records name,
    // each read once and never a unit position.
    let mut inline: HashSet<&Address> = HashSet::new();
    for a in incoming.keys() {
        if fields_of(&a.kind).is_some_and(|f| f.contains(&"layout"))
            && unit_position(&records[a])?.is_none()
        {
            inline.insert(a);
        }
    }
    let mut capture_reads: IndexSet<Value> = IndexSet::new();
    for r in records.values() {
        if r.address.kind == "capture_use" {
            capture_reads.insert(r.get("read")?.clone());
        }
    }
    let mut chained: HashSet<&Address> = HashSet::new();
    for read in &capture_reads {
        let mut current = at(records, read)?.get("producer")?.address().cloned();
        let outermost = current.clone();
        while let Some(unit) = current
            .as_ref()
            .and_then(|c| incoming.get_key_value(c))
            .map(|(k, _)| k)
        {
            if !inline.contains(unit) {
                break;
            }
            need(!chained.contains(unit), "INLINE_CHAIN")?;
            chained.insert(unit);
            let layout = records[unit].get("layout")?;
            let ok = (unit.kind == "row"
                // Only the outermost unit of a let is its result unit.
                || (unit.kind == "result" && Some(unit) == outermost.as_ref()))
                && match layout {
                    Value::Tuple(parts) => {
                        parts.len() >= 2
                            && parts[0].is_none()
                            && parts[1] == Value::Tuple(Vec::new())
                            && text(&nth(layout, 2)?).is_some()
                            && matches!(nth(layout, 3)?, Value::Bool(false))
                    }
                    Value::Str(_) => false,
                    _ => return raise("TypeError"),
                };
            need(ok, "INLINE_LAYOUT")?;
            let producers = &incoming[unit];
            need(producers.len() == 1, "INLINE_CHAIN")?;
            current = Some(producers[0].clone());
        }
    }
    need(chained == inline, "INLINE_INVENTORY")?;
    // The records of one capturing read are its lines 0, 1, ... in record order, each exactly
    // the ports of one distinct row binding of the reading body's input: the one input of an
    // EXISTS read's row, or the left input of the JOIN whose right input reads the let LATERAL.
    // Every captured field read lies in the inline units of one capturing read and reads,
    // through that reading use, a port of one of that read's records.
    let mut capture_records: IndexMap<Value, Vec<&Record>> = IndexMap::new();
    for record in records.values() {
        if record.address.kind == "capture_use" {
            capture_records
                .entry(record.get("read")?.clone())
                .or_default()
                .push(record);
        }
    }
    let mut reading_uses: HashMap<Value, Address> = HashMap::new();
    for (read, described) in &capture_records {
        let consumer = at(records, read)?.get("consumer")?;
        let lateral = kind_of(read)? == "use";
        let mut consumer_uses = Vec::new();
        for r in records.values() {
            if r.address.kind == "use"
                && r.get("consumer")? == consumer
                && (!lateral || *r.get("ordinal")? == Value::Int(0))
            {
                consumer_uses.push(r.address.clone());
            }
        }
        need(
            kind_of(consumer)? == if lateral { "join" } else { "row" } && consumer_uses.len() == 1,
            "CAPTURE_SCOPE",
        )?;
        let bindings = row_bindings(records, &consumer_uses[0])?;
        let mut ordinals = Vec::new();
        for r in described {
            ordinals.push(r.get("ordinal")?.clone());
        }
        need(
            ordinals
                .iter()
                .enumerate()
                .all(|(i, o)| *o == Value::Int(i as i64)),
            "CAPTURE_ORDINALS",
        )?;
        let mut ports = Vec::new();
        for r in described {
            ports.push(r.get("ports")?);
        }
        let distinct: HashSet<&Value> = ports.iter().copied().collect();
        need(
            ports
                .iter()
                .all(|p| bindings.iter().any(|b| same_addresses(p, b)))
                && distinct.len() == described.len(),
            "CAPTURE_PORTS",
        )?;
        reading_uses.insert(read.clone(), consumer_uses[0].clone());
    }
    let attributed = captured_reads(records)?;
    let capture_roles: HashSet<&Address> = records
        .values()
        .filter(|r| r.address.kind == "read" && r.get("role").is_ok_and(|v| is(v, "capture")))
        .map(|r| &r.address)
        .collect();
    let mut ok = attributed.len() == capture_roles.len()
        && attributed.keys().all(|a| capture_roles.contains(a));
    if ok {
        for (read, pairs) in &attributed {
            ok = pairs.len() == 1
                && pairs[0].1.is_some()
                && points(
                    records[read].get("use")?,
                    reading_uses
                        .get(&pairs[0].0)
                        .map_or_else(|| raise("KeyError"), Ok)?,
                );
            if !ok {
                break;
            }
        }
    }
    need(ok, "READ_CAPTURE")?;
    let execution = selected_relations(records, entry)?;
    // A correlated reference names an alias of its reading unit from inside the let's inline
    // units, so no inline unit of a read is named like a relation of that unit (its scan or JOIN
    // inputs, or the e<n> of a block read it makes) or like another unit of the same let; the
    // inputs of one JOIN or set have distinct aliases. The one exception is the ORDER BY and
    // LIMIT wrapper of the let, holding no reference: it names the derived table every reference
    // lies inside, never in scope there. Its t<n> counts ORDER BY and LIMIT clauses where that of
    // another unit counts blocks, so it repeats the alias of a unit inside it after a relation
    // with such clauses, and in a `scalar` or `in` read that of a JOIN reader. The units inside
    // it never name it, so it may repeat one of theirs also where it reads a captured row. Any
    // other unit is another scope, where an alias may repeat, and a retained unit is never
    // rendered.
    let executed_in_order: Vec<&Address> = records
        .keys()
        .map(Arc::as_ref)
        .filter(|a| execution.contains(&addressed(a)))
        .collect();
    for address in &executed_in_order {
        if !fields_of(&address.kind).is_some_and(|f| f.contains(&"layout")) {
            continue;
        }
        let alias = nth(records[*address].get("layout")?, 2)?;
        if address.kind == "join" || address.kind == "set" {
            let inputs = records[*address].get(if address.kind == "join" {
                "inputs"
            } else {
                "operands"
            })?;
            let ok = match alias.tuple() {
                Some(names) => {
                    names.iter().all(|a| text(a).is_some())
                        && names.iter().collect::<HashSet<_>>().len() == names.len()
                        && names.len() == length(inputs)?
                }
                None => false,
            };
            need(ok, "ALIASES")?;
        } else {
            need(text(&alias).is_some(), "ALIASES")?;
        }
    }
    for read in &capture_reads {
        let consumer = at(records, read)?.get("consumer")?;
        if !execution.contains(consumer) {
            continue;
        }
        let alias = nth(at(records, consumer)?.get("layout")?, 2)?;
        need(
            text(&alias).is_some()
                || alias
                    .tuple()
                    .is_some_and(|a| a.iter().all(|n| text(n).is_some())),
            "ALIASES",
        )?;
        let mut visible: HashSet<Value> = match &alias {
            Value::Tuple(names) => names.iter().cloned().collect(),
            other => HashSet::from([other.clone()]),
        };
        for r in records.with("expression_block_use", "consumer", consumer)? {
            visible.insert(Value::Str(format!("e{}", r.address.position)));
        }
        let mut chain: Vec<&Address> = Vec::new();
        let mut current = at(records, read)?.get("producer")?.address().cloned();
        while let Some(unit) = current.as_ref().and_then(|c| inline.get(c)).copied() {
            chain.push(unit);
            current = incoming[unit].first().cloned();
            if current.is_none() {
                return raise("IndexError");
            }
        }
        let mut names = Vec::new();
        for unit in &chain {
            names.push(nth(records[*unit].get("layout")?, 2)?);
        }
        let ordered = chain.first().is_some_and(|unit| unit.kind == "result");
        let wrapper = ordered
            && kind_of(read)? == "expression_block_use"
            && unit_captured_reads(records, &addressed(chain[0]))?.is_empty();
        let inner = &names[usize::from(ordered)..];
        let checked = if wrapper { inner } else { &names[..] };
        need(
            names.iter().all(|n| text(n).is_some())
                && inner.iter().collect::<HashSet<_>>().len() == inner.len()
                && !checked.iter().any(|n| visible.contains(n)),
            "ALIASES",
        )?;
    }
    let retained = items(entry.get("retained")?)?;
    let terminal = entry.get("terminal")?;
    need(
        retained.iter().collect::<HashSet<_>>().len() == retained.len()
            && !retained.contains(terminal),
        "RETAINED_ROOTS",
    )?;
    let mut execution_owners: HashSet<Value> = HashSet::new();
    for a in &executed_in_order {
        if a.kind != "source" {
            execution_owners.insert(records[*a].get("owner")?.clone());
        }
    }
    let mut requested_owners: HashSet<Value> = HashSet::new();
    for a in items(entry.get("requests")?)?.iter() {
        requested_owners.insert(at(records, a)?.get("owner")?.clone());
    }
    requested_owners.retain(|o| !execution_owners.contains(o));
    let mut retained_owners: HashSet<Value> = HashSet::new();
    for a in retained.iter() {
        retained_owners.insert(at(records, a)?.get("owner")?.clone());
    }
    need(
        retained_owners == requested_owners && retained.len() == requested_owners.len(),
        "RETAINED_REQUEST_CLOSURE",
    )?;
    let follow = |address: &Address| -> R<Vec<Address>> {
        let mut next = incoming
            .get(address)
            .map_or_else(|| raise("KeyError"), Ok)?
            .clone();
        next.extend(
            reads
                .get(address)
                .map_or_else(|| raise("KeyError"), Ok)?
                .iter()
                .cloned(),
        );
        Ok(next)
    };
    let mut reached: HashSet<Address> = executed_in_order.iter().map(|a| (*a).clone()).collect();
    for terminal in retained.iter() {
        let Some(terminal) = terminal.address() else {
            return raise("KeyError");
        };
        let mut retained_pending = vec![terminal.clone()];
        while let Some(address) = retained_pending.pop() {
            if reached.contains(&address) {
                continue;
            }
            // Every described block read is executed by its consumer.
            retained_pending.extend(follow(&address)?);
            reached.insert(address);
        }
    }
    need(
        reached.len() == incoming.len() && incoming.keys().all(|a| reached.contains(a)),
        "RELATION_INVENTORY_CLOSURE",
    )?;

    // A let is a block of the table or query record at its coordinates. Only its block and that
    // block's other lets read it, any number of times and in any written order, so a closure
    // reaches a let only through its block, and a block reaches every let: positions 0, 1, 2,
    // .... The one other root is a retained request owner that is a let of an unselected block;
    // its closure is that let and what it reads. An expression block use reads its producer like
    // a use does.
    //
    // A table-function declaration shares its reader's coordinates and `let`: it is no block or
    // let of its own, and only that reader reads it: every unit reading its call is the reader's.
    let mut functions: HashSet<Value> = HashSet::new();
    let mut unnest_owners: HashSet<Value> = HashSet::new();
    for (a, r) in records {
        if a.kind == "table_function" {
            functions.insert(r.get("owner")?.clone());
        }
        if a.kind == "unnest" {
            unnest_owners.insert(r.get("owner")?.clone());
        }
    }
    let mut calls: HashMap<Value, Vec<Value>> = HashMap::new();
    for (consumer, producers) in &incoming {
        for producer in producers {
            if producer.kind == "table_function" {
                calls
                    .entry(records[producer].get("owner")?.clone())
                    .or_default()
                    .push(records[consumer].get("owner")?.clone());
            }
        }
    }
    let mut blocks: IndexMap<Vec<Value>, Vec<&Record>> = IndexMap::new();
    let mut lets: IndexMap<Vec<Value>, IndexSet<&Address>> = IndexMap::new();
    for record in records.values() {
        let here = addressed(&record.address);
        if record.address.kind == "declaration"
            && !functions.contains(&here)
            && !unnest_owners.contains(&here)
        {
            if record.get("let")?.is_none() {
                blocks.entry(coordinates(record)?).or_default().push(record);
            } else {
                lets.entry(coordinates(record)?)
                    .or_default()
                    .insert(&record.address);
            }
        }
    }
    for (place, members) in &lets {
        let mut positions = Vec::new();
        for a in members {
            positions.push(records[*a].get("let")?.clone());
        }
        let parents = blocks.get(place).map(Vec::as_slice).unwrap_or_default();
        let distinct = positions.iter().collect::<HashSet<_>>().len() == positions.len();
        let ok = distinct
            && (parents.is_empty()
                || (parents.len() == 1
                    && is(parents[0].get("namespace")?, "relation")
                    && is_in(parents[0].get("kind")?, &["table", "query"])
                    && {
                        let mut sorted = Vec::new();
                        for p in &positions {
                            sorted.push(int(p).map_or_else(|| raise("TypeError"), Ok)?);
                        }
                        sorted.sort_unstable();
                        sorted.iter().enumerate().all(|(i, p)| *p == i as i64)
                    }));
        need(ok, "DECLARATION")?;
    }
    let mut read_owners: HashSet<Value> = HashSet::new();
    let mut terminals = vec![terminal.clone()];
    terminals.extend(retained.iter().cloned());
    for terminal in &terminals {
        let root = at(records, at(records, terminal)?.get("owner")?)?;
        let mut closure: IndexSet<Address> = IndexSet::new();
        let Some(start) = terminal.address() else {
            return raise("KeyError");
        };
        let mut closure_pending = vec![start.clone()];
        while let Some(address) = closure_pending.pop() {
            if !closure.contains(&address) {
                closure_pending.extend(follow(&address)?);
                closure.insert(address);
            }
        }
        let mut owners: IndexSet<Value> = IndexSet::new();
        for a in &closure {
            if a.kind != "source" {
                owners.insert(records[a].get("owner")?.clone());
            }
        }
        read_owners.extend(owners.iter().cloned());
        for owner in &owners {
            let record = at(records, owner)?;
            let place = coordinates(record)?;
            if functions.contains(owner) {
                let candidates: Vec<&Address> = if record.get("let")?.is_none() {
                    blocks
                        .get(&place)
                        .map(|ps| ps.iter().map(|p| &p.address).collect())
                        .unwrap_or_default()
                } else {
                    lets.get(&place)
                        .map(|ls| ls.iter().copied().collect())
                        .unwrap_or_default()
                };
                let mut readers = Vec::new();
                for a in candidates {
                    if records[a].get("let")? == record.get("let")? {
                        readers.push(a);
                    }
                }
                need(
                    readers.len() == 1
                        && owners.contains(&addressed(readers[0]))
                        && calls.get(owner) == Some(&vec![addressed(readers[0])]),
                    "DECLARATION",
                )?;
            } else if record.get("let")?.is_none() {
                need(
                    lets.get(&place)
                        .is_none_or(|ls| ls.iter().all(|a| owners.contains(&addressed(a)))),
                    "DECLARATION",
                )?;
            } else {
                let parents = blocks.get(&place).map(Vec::as_slice).unwrap_or_default();
                need(
                    (!parents.is_empty() && owners.contains(&addressed(&parents[0].address)))
                        || (!root.get("let")?.is_none() && coordinates(root)? == place),
                    "DECLARATION",
                )?;
            }
        }
    }
    need(
        lets.iter().all(|(place, members)| {
            members.iter().all(|a| read_owners.contains(&addressed(a)))
                && blocks.get(place).is_none_or(|ps| {
                    ps.iter()
                        .all(|p| read_owners.contains(&addressed(&p.address)))
                })
        }),
        "DECLARATION",
    )?;
    let mut active: HashSet<Address> = HashSet::new();
    let mut complete: HashSet<Address> = HashSet::new();
    for relation in incoming.keys() {
        let mut relation_pending = vec![(relation.clone(), false)];
        while let Some((current, returning)) = relation_pending.pop() {
            if returning {
                active.remove(&current);
                complete.insert(current);
            } else if !complete.contains(&current) {
                need(!active.contains(&current), "RELATION_CYCLE")?;
                active.insert(current.clone());
                let next = follow(&current)?;
                relation_pending.push((current, true));
                relation_pending.extend(next.into_iter().rev().map(|a| (a, false)));
            }
        }
    }
    Ok(())
}

/// py: `_project/project_compiled_verification.py:2614`
pub fn _source_identity(value: &Value) -> bool {
    matches!(value.tuple(), Some([file, a, b, c, d, label])
        if is_str(file)
            && [a, b, c, d].iter().all(|v| int(v).is_some_and(|i| i >= 1))
            && (label.is_none() || text(label).is_some()))
}

/// `context[1:3] <= location[1:3] <= location[3:5] <= context[3:5]` over source identities.
fn spans_within(location: &Value, context: &Value) -> bool {
    let span = |v: &Value, at: usize| -> (i64, i64) {
        let parts = v.tuple().unwrap_or_default();
        (
            int(&parts[at]).unwrap_or_default(),
            int(&parts[at + 1]).unwrap_or_default(),
        )
    };
    span(context, 1) <= span(location, 1)
        && span(location, 1) <= span(location, 3)
        && span(location, 3) <= span(context, 3)
}

/// py: `_project/project_compiled_verification.py:2624`
pub fn _verify_any_records(records: &Records) -> R<()> {
    if !records.contains_key(&Address::new("any_filter", 0)) {
        return Ok(());
    }
    let filters: Vec<&Record> = records
        .values()
        .map(Arc::as_ref)
        .filter(|r| r.address.kind == "any_filter")
        .collect();
    let mut counts: HashMap<Value, i64> = HashMap::new();
    let mut previous: HashMap<Value, i64> = HashMap::new();
    let mut seen: HashSet<&Address> = HashSet::new();
    let mut totals: HashMap<Value, i64> = HashMap::new();
    for r in &filters {
        *totals
            .entry(at(records, r.get("join")?)?.get("owner")?.clone())
            .or_default() += 1;
    }
    let mut joins: HashMap<Value, i64> = HashMap::new();
    for r in records.values() {
        if r.address.kind == "join" {
            *joins.entry(r.get("owner")?.clone()).or_default() += 1;
        }
    }
    for record in filters {
        let join = at(records, record.get("join")?)?;
        let (owner, ordinal) = (join.get("owner")?, join.get("ordinal")?);
        need(
            !seen.contains(&join.address)
                && is_in(join.get("kind")?, &["semi", "anti"])
                && int(ordinal).is_some_and(|o| o > previous.get(owner).copied().unwrap_or(-1)),
            "ANY_STAGE",
        )?;
        let ordinal = int(ordinal).unwrap_or_default();
        seen.insert(&join.address);
        previous.insert(owner.clone(), ordinal);
        let count = counts.get(owner).copied().unwrap_or(0);
        let prefix = record.get("prefix")?;
        need(
            int(prefix).is_some_and(|p| p >= 0 && p == ordinal - count),
            "ANY_PREFIX",
        )?;
        counts.insert(owner.clone(), count + 1);
        let room = joins.get(owner).copied().unwrap_or(0) - totals.get(owner).copied().unwrap_or(0);
        need(
            is(record.get("context")?, "join_filter") && int(prefix).is_some_and(|p| p < room),
            "ANY_CONTEXT",
        )?;
        let (location, context) = (record.get("location")?, record.get("context_location")?);
        need(
            _source_identity(location)
                && _source_identity(context)
                && nth(location, 5)?.is_none()
                && nth(context, 5)?.is_none()
                && nth(location, 0)? == nth(context, 0)?
                && spans_within(location, context),
            "ANY_LOCATION",
        )?;
    }
    Ok(())
}

/// What `_verify_any_scopes` returns: every value address reached from a unit, with the
/// `(unit, active EXISTS blocks)` paths that reach it.
pub type AnyScopes = IndexMap<Address, IndexSet<(Address, Vec<Address>)>>;

/// py: `_project/project_compiled_verification.py:2733`: every lexical path; an ancestor input
/// cannot become a sibling.
pub fn _verify_any_scopes(records: &Records) -> R<AnyScopes> {
    let mut blocks: IndexMap<Value, Address> = IndexMap::new();
    for r in records.values() {
        if r.address.kind == "expression_block_use" {
            blocks.insert(r.get("operation")?.clone(), r.address.clone());
        }
    }
    let mut scopes: AnyScopes = IndexMap::new();
    for owner in records
        .values()
        .filter(|r| UNITS.contains(&r.address.kind.as_str()))
    {
        let mut pending: Vec<(&Value, Vec<Address>)> =
            owner.values.iter().rev().map(|v| (v, Vec::new())).collect();
        let mut seen: HashSet<(Address, Vec<Address>)> = HashSet::new();
        while let Some((value, mut active)) = pending.pop() {
            if let Value::Tuple(items) = value {
                pending.extend(items.iter().rev().map(|item| (item, active.clone())));
                continue;
            }
            let Some(address) = value.address() else {
                continue;
            };
            if !seen.insert((address.clone(), active.clone())) {
                continue;
            }
            if !VALUES.contains(&address.kind.as_str()) {
                continue;
            }
            let record = at(records, value)?;
            scopes
                .entry(address.clone())
                .or_default()
                .insert((owner.address.clone(), active.clone()));
            match address.kind.as_str() {
                "literal" | "null_literal" | "parameter_read" => {}
                "read" => {
                    if is(record.get("role")?, "any") {
                        let r#use = record.get("use")?;
                        need(
                            r#use.address().is_some_and(|u| active.contains(u))
                                && points(at(records, r#use)?.get("consumer")?, &owner.address),
                            "ANY_SCOPE",
                        )?;
                    }
                }
                "operation" => {
                    let operands = record.get("operands")?;
                    if record.get("operator")?.is_pair("exists", "exists") && truthy(operands) {
                        let block = blocks.get(value).map_or_else(|| raise("KeyError"), Ok)?;
                        need(
                            points(records[block].get("consumer")?, &owner.address),
                            "ANY_CONSUMER",
                        )?;
                        active.push(block.clone());
                    }
                    let operands = match operands {
                        Value::Tuple(items) => items,
                        _ => return raise("TypeError"),
                    };
                    pending.extend(operands.iter().rev().map(|item| (item, active.clone())));
                }
                _ => pending.extend(record.values.iter().rev().map(|v| (v, active.clone()))),
            }
        }
    }
    let mut ok = true;
    for r in records.values() {
        if r.address.kind == "read" && is(r.get("role")?, "any") && !scopes.contains_key(&r.address)
        {
            ok = false;
            break;
        }
    }
    need(ok, "ANY_READ_INVENTORY")?;
    let values: Vec<&Record> = records
        .values()
        .map(Arc::as_ref)
        .filter(|r| r.address.kind == "any_value")
        .collect();
    let mut described: IndexMap<Value, &Record> = IndexMap::new();
    for r in &values {
        described.insert(r.get("read")?.clone(), r);
    }
    let mut expected: HashSet<Value> = HashSet::new();
    for (operation, block) in &blocks {
        let record = at(records, operation)?;
        if record.get("operator")?.is_pair("exists", "exists") && truthy(record.get("operands")?) {
            expected.insert(addressed(block));
        }
    }
    need(
        described.len() == values.len()
            && described.len() == expected.len()
            && described.keys().all(|k| expected.contains(k)),
        "ANY_VALUE_INVENTORY",
    )?;
    for (block, record) in &described {
        let read = at(records, block)?;
        let consumer = at(records, read.get("consumer")?)?;
        let owner = consumer.get("owner")?;
        let joined = consumer.address.kind == "join";
        need(
            joined || consumer.address.kind == "row",
            "ANY_VALUE_CONSUMER",
        )?;
        let mut prefix = if joined {
            match consumer.get("ordinal")? {
                Value::Int(i) => i + 1,
                Value::Bool(b) => i64::from(*b) + 1,
                _ => return raise("TypeError"),
            }
        } else {
            records.with("join", "owner", owner)?.len() as i64
        };
        let mut skipped = 0;
        for r in records.of("any_filter") {
            let join = at(records, r.get("join")?)?;
            if join.get("owner")? == owner {
                let below = match join.get("ordinal")? {
                    Value::Int(i) => *i < prefix,
                    Value::Bool(b) => i64::from(*b) < prefix,
                    _ => return raise("TypeError"),
                };
                if below {
                    skipped += 1;
                }
            }
        }
        prefix -= skipped;
        need(
            int(record.get("prefix")?) == Some(prefix),
            "ANY_VALUE_PREFIX",
        )?;
        let (location, context) = (record.get("location")?, record.get("context_location")?);
        need(
            _source_identity(location)
                && _source_identity(context)
                && nth(location, 5)?.is_none()
                && nth(location, 0)? == nth(context, 0)?
                && spans_within(location, context),
            "ANY_VALUE_LOCATION",
        )?;
        let role = record.get("context")?;
        need(
            is_in(role, &["on", "where", "select", "let", "any"]),
            "ANY_VALUE_CONTEXT",
        )?;
        if is(role, "any") {
            let operation = read.get("operation")?;
            let paths = operation
                .address()
                .and_then(|a| scopes.get(a))
                .map_or_else(|| raise("KeyError"), Ok)?;
            for (_, active) in paths {
                let mut parents: Vec<&Record> = Vec::new();
                if let Some(parent) = active.last() {
                    parents.push(
                        described
                            .get(&addressed(parent))
                            .copied()
                            .map_or_else(|| raise("KeyError"), Ok)?,
                    );
                }
                if parents.is_empty() && joined {
                    let join = addressed(&consumer.address);
                    parents.extend(
                        records
                            .with("any_filter", "join", &join)?
                            .into_iter()
                            .map(Arc::as_ref),
                    );
                }
                need(
                    parents.len() == 1 && parents[0].get("location")? == context,
                    "ANY_VALUE_PARENT",
                )?;
            }
        } else {
            // The argument of a selected aggregate is computed before the rows are grouped.
            let stages: &[&str] = match text(role).unwrap_or_default() {
                "where" => &["where"],
                "select" => &["projection", "let"],
                "let" => &["let"],
                _ => &[],
            };
            let ok = (joined && is(role, "on"))
                || (consumer.address.kind == "row"
                    && match stages {
                        [] => consumer.get("stage")?.is_none(),
                        _ => is_in(consumer.get("stage")?, stages),
                    });
            need(ok, "ANY_VALUE_CONTEXT")?;
        }
    }
    Ok(scopes)
}

/// py: `_project/project_compiled_verification.py:2872`: call evidence is closed over actual
/// scalar trees and exact row uses.
pub fn _verify_predicate_records(records: &Records, scopes: &AnyScopes) -> R<()> {
    let calls: Vec<&Record> = records
        .values()
        .map(Arc::as_ref)
        .filter(|r| r.address.kind == "predicate_call")
        .collect();
    let arguments: Vec<&Address> = records
        .keys()
        .map(Arc::as_ref)
        .filter(|a| a.kind == "predicate_argument")
        .collect();
    let mut seen_arguments: Vec<Value> = Vec::new();
    let mut identities: HashSet<(Address, Value, Value, Value)> = HashSet::new();
    let mut templates: HashMap<Value, Vec<(Value, Value)>> = HashMap::new();
    let mut aggregate_roots = HashMap::new();
    let identity = |value: &Value| need(_source_identity(value), "PREDICATE_IDENTITY");
    let subtree = |root: &Value| -> R<IndexSet<Value>> {
        let mut found = IndexSet::new();
        let mut pending = vec![root.clone()];
        while let Some(address) = pending.pop() {
            if found.contains(&address) {
                continue;
            }
            found.insert(address.clone());
            if kind_of(&address)? == "operation" {
                pending.extend(
                    items(at(records, &address)?.get("operands")?)?
                        .iter()
                        .cloned(),
                );
            }
        }
        Ok(found)
    };
    for call in calls {
        let owner = at(records, call.get("owner")?)?;
        let role = call.get("role")?;
        need(
            ["row", "join", "aggregate"].contains(&owner.address.kind.as_str()),
            "PREDICATE_OWNER",
        )?;
        need(
            if owner.address.kind == "aggregate" {
                is(role, "aggregate_argument")
            } else {
                is_in(role, &["on", "where", "select", "let"])
            },
            "PREDICATE_ROLE",
        )?;
        need(
            nonnegative(call.get("site")?) && nonnegative(call.get("ordinal")?),
            "PREDICATE_ORDINAL",
        )?;
        let key = (
            owner.address.clone(),
            role.clone(),
            call.get("site")?.clone(),
            call.get("ordinal")?.clone(),
        );
        need(!identities.contains(&key), "PREDICATE_OCCURRENCE")?;
        identities.insert(key);
        identity(call.get("template")?)?;
        identity(call.get("location")?)?;
        let root = call.get("root")?;
        if is(role, "aggregate_argument") {
            // Sites count each value's arguments and then its ordering expressions.
            // A sibling aggregate can read the same row but cannot own this call.
            let roots = match aggregate_roots.entry(&owner.address) {
                std::collections::hash_map::Entry::Occupied(entry) => entry.into_mut(),
                std::collections::hash_map::Entry::Vacant(entry) => {
                    let mut roots = Vec::new();
                    for address in items(owner.get("values")?)?.iter() {
                        let value = at(records, address)?;
                        roots.extend(items(value.get("arguments")?)?.iter().cloned());
                        for order in items(value.get("order_by")?)?.iter() {
                            roots.push(at(records, order)?.get("value")?.clone());
                        }
                    }
                    entry.insert(roots)
                }
            };
            let site = int(call.get("site")?).and_then(|i| usize::try_from(i).ok());
            need(
                site.and_then(|i| roots.get(i)) == Some(root),
                "PREDICATE_ROOT",
            )?;
        } else if is(role, "on") {
            need(
                owner.address.kind == "join" && root == owner.get("predicate")?,
                "PREDICATE_ROOT",
            )?;
        } else if is(role, "where") {
            need(
                owner.address.kind == "row" && root == owner.get("predicate")?,
                "PREDICATE_ROOT",
            )?;
        } else {
            need(
                owner.address.kind == "row" && contains(owner.get("values")?, root)?,
                "PREDICATE_ROOT",
            )?;
        }
        let expression = call.get("expression")?;
        need(subtree(root)?.contains(expression), "PREDICATE_EXPANSION")?;
        let mut uses: Vec<Address> = Vec::new();
        let here = addressed(&owner.address);
        for r in records.with("use", "consumer", &here)? {
            uses.push(r.address.clone());
        }
        let paths = expression.address().and_then(|a| scopes.get(a));
        for r in records.with("expression_block_use", "consumer", &here)? {
            if paths.is_some_and(|ps| {
                !ps.is_empty()
                    && ps.iter().all(|(consumer, active)| {
                        *consumer == owner.address && active.contains(&r.address)
                    })
            }) {
                uses.push(r.address.clone());
            }
        }
        let Some(described) = call.get("arguments")?.tuple() else {
            return fail("COMPILED_PREDICATE_ARGUMENTS");
        };
        let mut signature: Vec<(Value, Value)> = Vec::new();
        let mut supplied: HashSet<(Value, Value)> = HashSet::new();
        for (ordinal, address) in described.iter().enumerate() {
            let argument = at(records, address)?;
            need(
                kind_of(address)? == "predicate_argument"
                    && points(argument.get("call")?, &call.address)
                    && *argument.get("ordinal")? == Value::Int(ordinal as i64),
                "PREDICATE_ARGUMENT",
            )?;
            seen_arguments.push(address.clone());
            need(
                text(argument.get("parameter")?).is_some_and(|p| !p.is_empty()),
                "PREDICATE_PARAMETER",
            )?;
            identity(argument.get("shape")?)?;
            signature.push((
                argument.get("parameter")?.clone(),
                argument.get("shape")?.clone(),
            ));
            let (r#use, ports) = (argument.get("use")?, argument.get("ports")?);
            let use_address = r#use.address().filter(|a| uses.contains(a));
            let bound = match (use_address, ports.tuple()) {
                (Some(a), Some(p)) if !p.is_empty() => row_bindings(records, a)?
                    .iter()
                    .any(|b| same_addresses(ports, b)),
                _ => false,
            };
            need(bound, "PREDICATE_BINDING")?;
            let use_address = use_address.cloned().unwrap_or_else(|| Address::new("", 0));
            let ports = ports.tuple().unwrap_or_default();
            let binding = argument.get("binding")?;
            need(
                int(binding).is_some()
                    && *binding
                        == Value::Int(predicate_binding_position(records, &use_address, ports)?),
                "PREDICATE_BINDING",
            )?;
            for port in ports {
                supplied.insert((r#use.clone(), port.clone()));
            }
        }
        let names: HashSet<&Value> = signature.iter().map(|(name, _)| name).collect();
        need(names.len() == signature.len(), "PREDICATE_PARAMETER")?;
        let prior = templates
            .entry(call.get("template")?.clone())
            .or_insert_with(|| signature.clone());
        need(*prior == signature, "PREDICATE_TEMPLATE")?;
        for address in subtree(expression)? {
            if kind_of(&address)? == "read" {
                let read = at(records, &address)?;
                need(
                    supplied.contains(&(read.get("use")?.clone(), read.get("port")?.clone())),
                    "PREDICATE_READ",
                )?;
            }
        }
        let positive: HashSet<&Address> = if is_in(role, &["on", "where"]) {
            positive_equalities(records, root)?
                .into_iter()
                .map(|item| &item.address)
                .collect()
        } else {
            HashSet::new()
        };
        let expected: Vec<Value> = positive_equalities(records, expression)?
            .into_iter()
            .filter(|item| positive.contains(&item.address))
            .map(|item| addressed(&item.address))
            .collect();
        need(
            *call.get("equalities")? == Value::Tuple(expected),
            "PREDICATE_EQUALITIES",
        )?;
    }
    need(
        seen_arguments.len() == arguments.len()
            && seen_arguments
                .iter()
                .zip(&arguments)
                .all(|(v, a)| points(v, a)),
        "PREDICATE_ARGUMENT_INVENTORY",
    )?;
    Ok(())
}

/// py: `_project/project_compiled_verification.py:3140`: resolved contract inputs and original
/// admission laws, without lookup.
pub fn _verify_compiled_contract(
    records: &Records,
    entry: &Record,
    document: &Json,
    family: &str,
    laws: &dyn DescriptionLaws,
) -> R<()> {
    use pietto_emit::_project::project_sql_emission_contract::validate_resolved_premise;
    use pietto_semantic::semantic::source_connectors::identifier_valid;

    let selector = |address: &Value| -> R<Json> {
        let owner = at(records, address)?;
        Ok(object(vec![
            ("module", value_json(owner.get("module")?)?),
            ("kind", Json::Str(PyStr::from("source"))),
            ("name", value_json(owner.get("label")?)?),
        ]))
    };
    let selector_matches = |json: &Json, address: &Value| -> R<bool> {
        let owner = at(records, address)?;
        Ok(json_object_matches(
            json,
            &[
                ("module", owner.get("module")?),
                ("kind", &Value::str("source")),
                ("name", owner.get("label")?),
            ],
        ))
    };
    let valid = |name: &Value, label: bool, relation: bool| {
        text(name).is_some_and(|n| identifier_valid(n, family, label, relation))
    };
    let active = selected_relations(records, entry)?;
    let active_in_order: Vec<&Address> = records
        .keys()
        .map(Arc::as_ref)
        .filter(|a| active.contains(&addressed(a)))
        .collect();
    let sources: Vec<&Record> = records
        .values()
        .map(Arc::as_ref)
        .filter(|r| r.address.kind == "source" && active.contains(&addressed(&r.address)))
        .collect();
    let Json::Array(described_sources) = member(document, "sources")? else {
        return raise("TypeError");
    };
    need(sources.len() == described_sources.len(), "CONTRACT_SOURCES")?;
    let Json::Array(environment) = member(document, "environment")? else {
        return raise("TypeError");
    };
    let mut inputs: Vec<(&Json, Option<&Value>)> =
        environment.iter().map(|raw| (raw, None)).collect();
    for (source, raw) in sources.iter().zip(described_sources) {
        need(
            keyed(raw, &["selector", "relation", "scan", "fields", "premises"]),
            "CONTRACT_SOURCE",
        )?;
        let declaration = source.get("declaration")?;
        need(
            selector_matches(member(raw, "selector")?, declaration)?
                && json_text(member(raw, "scan")?) == Some("relation_rows"),
            "CONTRACT_SOURCE",
        )?;
        need(
            json_object_matches(
                member(raw, "relation")?,
                &[
                    ("namespace", source.get("namespace")?),
                    ("name", source.get("name")?),
                ],
            ),
            "CONTRACT_RELATION",
        )?;
        need(
            valid(source.get("namespace")?, false, true) && valid(source.get("name")?, false, true),
            "CONTRACT_IDENTIFIER",
        )?;
        let fields = source.get("fields")?;
        let described_fields = match member(raw, "fields")? {
            Json::Array(f) if f.len() == length(fields)? => f,
            _ => return fail("COMPILED_CONTRACT_FIELDS"),
        };
        let mut columns: HashSet<String> = HashSet::new();
        for (address, described) in items(fields)?.iter().zip(described_fields) {
            let record = at(records, address)?;
            let matches = matches!(described, Json::Object(_)) && {
                let left = canonical(described)?;
                let Some(physical) = text(record.get("physical")?) else {
                    return raise("AttributeError");
                };
                let representation = json_of(physical)?;
                let right = canonical(&object(vec![
                    ("ordinal", value_json(record.get("ordinal")?)?),
                    ("name", value_json(record.get("label")?)?),
                    ("column", value_json(record.get("column")?)?),
                    ("representation", representation),
                ]))?;
                left == right
            };
            need(matches, "CONTRACT_FIELD")?;
            // Equality alone must not identify bool with an integer ordinal.
            need(
                matches!(member(described, "ordinal")?, Json::Int(_)),
                "CONTRACT_FIELD",
            )?;
            let column = record.get("column")?;
            let column_key = if family == "postgres" {
                text(column).unwrap_or_default().to_owned()
            } else {
                let Some(column) = text(column) else {
                    return raise("AttributeError");
                };
                pyvalue::unicode::casefold(&PyStr::from(column))
                    .as_str()
                    .unwrap_or_default()
                    .to_owned()
            };
            need(
                valid(column, false, false) && !columns.contains(&column_key),
                "CONTRACT_COLUMN",
            )?;
            columns.insert(column_key);
        }
        let Json::Array(premises) = member(raw, "premises")? else {
            return fail("COMPILED_CONTRACT_PREMISES");
        };
        inputs.extend(premises.iter().map(|p| (p, Some(declaration))));
    }
    let described_premises: Vec<&Record> = records
        .values()
        .map(Arc::as_ref)
        .filter(|r| r.address.kind == "premise")
        .collect();
    need(
        inputs.len() == described_premises.len(),
        "CONTRACT_PREMISES",
    )?;
    let mut premises: Vec<CompiledPremise> = Vec::new();
    let mut prior: HashMap<(Value, Value), Vec<u8>> = HashMap::new();
    for (record, (raw, enclosing)) in described_premises.iter().zip(&inputs) {
        need(keyed(raw, &["key", "scope", "value"]), "CONTRACT_PREMISE")?;
        let scope = record.get("scope")?;
        let raw_scope = member(raw, "scope")?;
        let expected_scope = if is(scope, "statement") {
            Json::Str(PyStr::from("statement"))
        } else if let Some(parts) = scope.tuple() {
            let [owner, context] = parts else {
                return raise("ValueError");
            };
            let site = at(records, context)?;
            object(vec![
                ("kind", Json::Str(PyStr::from("expression"))),
                ("source", selector(owner)?),
                (
                    "site",
                    object(vec![
                        ("kind", value_json(site.get("kind")?)?),
                        ("position", value_json(site.get("position")?)?),
                    ]),
                ),
                (
                    "context",
                    object(vec![
                        ("kind", value_json(site.get("block_kind")?)?),
                        ("position", value_json(site.get("block_position")?)?),
                    ]),
                ),
            ])
        } else if json_text(raw_scope) == Some("source") && Some(scope) == *enclosing {
            Json::Str(PyStr::from("source"))
        } else {
            object(vec![
                ("kind", Json::Str(PyStr::from("source"))),
                ("selector", selector(scope)?),
            ])
        };
        need(
            canonical(raw_scope)? == canonical(&expected_scope)?,
            "CONTRACT_PREMISE_SCOPE",
        )?;
        let Some(premise_text) = text(record.get("value")?) else {
            return raise("AttributeError");
        };
        let value = json_of(premise_text)?;
        let key = text(record.get("key")?).unwrap_or_default();
        let mut errors = Vec::new();
        let scope_kind = if is(scope, "statement") {
            "statement"
        } else if scope.tuple().is_some() {
            "expression"
        } else {
            "source"
        };
        validate_resolved_premise(
            &Json::Str(PyStr::from(key)),
            scope_kind,
            &value,
            "compiled/premise",
            &mut errors,
        );
        need(errors.is_empty(), "PREMISE_VALUE")?;
        need(
            json_text(member(raw, "key")?) == Some(key)
                && canonical(member(raw, "value")?)? == canonical(&value)?,
            "CONTRACT_PREMISE",
        )?;
        let encoded = canonical(&value)?;
        need(premise_text.as_bytes() == encoded, "PREMISE_CANONICAL")?;
        let identity = (scope.clone(), record.get("key")?.clone());
        need(
            prior.get(&identity).is_none_or(|p| *p == encoded),
            "PREMISE_CONFLICT",
        )?;
        prior.insert(identity, encoded.clone());
        premises.push(CompiledPremise {
            position: record.address.position,
            key: key.to_owned(),
            scope: scope.clone(),
            value: encoded,
        });
    }
    let mut operators = false;
    for a in &active_in_order {
        let k = a.kind.as_str();
        operators = ["join", "aggregate", "window", "result", "set"].contains(&k)
            || (k == "row" && {
                let row = &records[*a];
                !row.get("predicate")?.is_none() || {
                    let mut any = false;
                    for v in items(row.get("values")?)?.iter() {
                        if kind_of(v)? != "read" {
                            any = true;
                            break;
                        }
                    }
                    any
                }
            });
        if operators {
            break;
        }
    }
    if operators {
        let slots = records.keys().any(|a| a.kind == "slot");
        need(
            !laws.operator_premise_problems(&premises, family, slots)?,
            "OPERATOR_PREMISE",
        )?;
    }
    if active_in_order
        .iter()
        .filter(|a| a.kind != "source" && a.kind != "scan")
        .count()
        > 1
    {
        need(
            !laws.naming_premise_problems(&premises, family)?,
            "NAMING_PREMISE",
        )?;
    }
    for source in &sources {
        let owner = source.get("declaration")?;
        let used: Vec<usize> = premises
            .iter()
            .enumerate()
            .filter(|(_, p)| is(&p.scope, "statement") || p.scope == *owner)
            .map(|(i, _)| i)
            .collect();
        let used_premises: Vec<CompiledPremise> =
            used.iter().map(|i| premises[*i].clone()).collect();
        need(
            !laws.source_premise_problems(&used_premises, family)?,
            "SOURCE_PREMISE",
        )?;
        for address in items(source.get("fields")?)?.iter() {
            let field = at(records, address)?;
            let mut scoped = Vec::new();
            for (i, p) in premises.iter().enumerate() {
                let keep = used.contains(&i)
                    || match p.scope.tuple() {
                        Some([scope_owner, context]) if scope_owner == owner => {
                            contains(at(records, context)?.get("fields")?, address)?
                        }
                        _ => false,
                    };
                if keep {
                    scoped.push(p.clone());
                }
            }
            let Some(physical) = text(field.get("physical")?) else {
                return raise("AttributeError");
            };
            need(
                !laws.field_premise_problems(&scoped, physical.as_bytes())?,
                "FIELD_PREMISE",
            )?;
        }
    }
    for address in items(entry.get("exports")?)?.iter() {
        need(
            valid(at(records, address)?.get("label")?, true, false),
            "OUTPUT_LABEL",
        )?;
    }
    Ok(())
}

/// py: `_project/project_compiled_verification.py:6994`: rows of one admitted series from its
/// three record values alone.
pub fn _series_rows(start: i64, stop: i64, step: i64) -> i128 {
    let (start, stop, step) = (i128::from(start), i128::from(stop), i128::from(step));
    if (step > 0 && start > stop) || (step < 0 && start < stop) {
        return 0;
    }
    (stop - start).abs() / step.abs() + 1
}

/// py: `_project/project_compiled_verification.py:7002`: identity, three values, row bound, its
/// one column and layout, re-derived.
fn _verify_table_function_record(
    record: &Record,
    refs: &Refs<'_>,
    family: &str,
    laws: &dyn DescriptionLaws,
) -> R<()> {
    let get = |n: &str| record.get(n);
    let owner = refs.one(get("owner")?, &["declaration"])?;
    let fields = refs.all(get("fields")?, &["field"])?;
    let outputs = refs.all(get("outputs")?, &["port"])?;
    let arguments = get("arguments")?;
    let values: Option<Vec<i64>> = arguments.tuple().filter(|a| a.len() == 3).and_then(|a| {
        a.iter()
            .map(|cell| match cell {
                Value::Scalar(s) if s.tag == "Int" => match s.value {
                    ScalarValue::Int(i) => Some(i),
                    _ => None,
                },
                _ => None,
            })
            .collect()
    });
    let series = family == "postgres" && is(get("function")?, SERIES_IDENTITY);
    let Some(values) = values.filter(|_| series) else {
        return fail("COMPILED_TABLE_FUNCTION");
    };
    need(
        values[2] != 0
            && _series_rows(values[0], values[1], values[2]) <= i128::from(SERIES_MAX_ROWS),
        "TABLE_FUNCTION_ROWS",
    )?;
    let derived = laws.values_column_physical("Int", None, false, &[], family)?;
    let layout = get("layout")?;
    let ok = fields.len() == 1
        && outputs.len() == 1
        && points(fields[0].get("source")?, &record.address)
        && *fields[0].get("ordinal")? == Value::Int(0)
        && is(fields[0].get("column")?, "c0")
        && fields[0].get("label")? == owner.get("label")?
        && fields[0].get("logical")?.is_pair("Int", "non_null")
        && fields[0].get("decimal")?.is_none()
        && fields[0].get("meaning")?.is_none()
        && is(fields[0].get("physical")?, &derived)
        && points(outputs[0].get("owner")?, &record.address)
        && *outputs[0].get("ordinal")? == Value::Int(0)
        && points(outputs[0].get("source")?, &fields[0].address)
        && outputs[0].get("logical")?.is_pair("Int", "non_null")
        && is(owner.get("namespace")?, "relation")
        && is(owner.get("kind")?, "query")
        && matches!(layout.tuple(), Some([name, columns, alias, wrapped, position])
            if text(name).is_some()
                && columns.tuple().is_some_and(|c| c.len() == 1 && is(&c[0], "c0"))
                && alias == owner.get("label")?
                && matches!(wrapped, Value::Bool(false))
                && int(position).is_some());
    need(ok, "TABLE_FUNCTION_LAYOUT")?;
    Ok(())
}

/// py: `_project/project_compiled_verification.py:8028`: the checked selected graph remains
/// exact; every source request survives. (Python's `artifact` argument is unread.)
pub fn verify_retained_export(
    description: &Description,
    selected: &Description,
    requests: &[std::sync::Arc<
        pietto_project_core::_project::project_single_match::ProjectSingleMatchRequest,
    >],
) -> R<()> {
    use pietto_project_base::_project::project_compiled_schema::{
        declaration_values, selected_relations,
    };
    let records = description.by_address();
    for record in selected.records() {
        let Some(actual) = records.get(&record.address) else {
            return fail("COMPILED_RETAINED_SELECTED_INVENTORY");
        };
        if record.address.kind == "entry" {
            need(
                actual.values.get(..3) == record.values.get(..3),
                "RETAINED_SELECTED_ENTRY",
            )?;
        } else {
            need(**actual == *record, "RETAINED_SELECTED_INPUT")?;
        }
    }
    let entry = at(&records, &Value::Address(description.query.clone()))?;
    let addresses = items(entry.get("requests")?)?.into_owned();
    need(
        addresses.len() == requests.len(),
        "RETAINED_REQUEST_INVENTORY",
    )?;
    let mut identities: IndexMap<usize, Value> = IndexMap::new();
    for (address, request) in addresses.iter().zip(requests) {
        let record = at(&records, address)?;
        let owner = at(&records, record.get("owner")?)?;
        let actual = &request.owner;
        let ok = owner.values
            == declaration_values(
                &actual.identity.module_path,
                actual.module_position,
                actual.declaration_position,
                actual.identity.namespace.value(),
                actual.identity.declaration_kind.value(),
                &actual.identity.declared_name,
                actual.let_position,
            )
            && is(record.get("scope")?, request.scope.value())
            && is(record.get("unit")?, request.unit.value());
        need(ok, "RETAINED_REQUEST_OWNER")?;
        let identity = std::sync::Arc::as_ptr(request) as usize;
        if let Some(previous) = identities.get(&identity) {
            need(previous == address, "RETAINED_REQUEST_ALIAS")?;
        }
        identities.insert(identity, address.clone());
    }
    let distinct: HashSet<&Value> = identities.values().collect();
    need(distinct.len() == identities.len(), "RETAINED_REQUEST_MERGE")?;
    let active = selected_relations(&records, entry)?;
    let original_records = selected.by_address();
    let original_entry = at(&original_records, &Value::Address(selected.query.clone()))?;
    need(
        active == selected_relations(&original_records, original_entry)?,
        "RETAINED_EXECUTION_SCOPE",
    )?;
    let mut active_owners = HashSet::new();
    for address in &active {
        if kind_of(address)? != "source" {
            active_owners.insert(at(&records, address)?.get("owner")?.clone());
        }
    }
    let mut expected_owners: Vec<Value> = Vec::new();
    for address in &addresses {
        let owner = at(&records, address)?.get("owner")?;
        if !active_owners.contains(owner) && !expected_owners.contains(owner) {
            expected_owners.push(owner.clone());
        }
    }
    let mut retained_owners = Vec::new();
    for address in items(entry.get("retained")?)?.iter() {
        retained_owners.push(at(&records, address)?.get("owner")?.clone());
    }
    let left: HashSet<&Value> = retained_owners.iter().collect();
    let right: HashSet<&Value> = expected_owners.iter().collect();
    need(
        left == right && retained_owners.len() == expected_owners.len(),
        "RETAINED_OWNER_CLOSURE",
    )?;
    Ok(())
}
