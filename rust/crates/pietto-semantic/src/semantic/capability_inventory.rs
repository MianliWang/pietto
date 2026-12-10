//! Mirror of `pietto.semantic.capability_inventory` (`src/pietto/semantic/capability_inventory.py`, 934 lines; Pietto 191f0eed).
//!
//! The fact tables come from `crate::generated::capability_tables` (written from the Python
//! modules by `scripts/gen_capability_tables.py`), so the Python helpers that only build them at
//! import time (`_evidence`, `_none`, `_deferred`, `_fact`, `_*_evidence`)
//! have no Rust twin; the completeness schema and the lookup inputs are ported.

use std::sync::{Arc, LazyLock};

use crate::generated::capability_tables as tables;
use crate::semantic::capability_facts::{
    CapabilityDomain, CapabilityFact, CapabilityKey, concat_facts, facts_from_rows,
};

const FREEZE: &str = "Capability inventory forbids exact duplicate facts";

/// py: `_freeze_inventory`'s duplicate refusal (the generated tables run it through `facts_from_rows`).
pub fn _freeze_inventory(
    facts: &[Arc<CapabilityFact>],
) -> Result<Vec<Arc<CapabilityFact>>, pyvalue::PyError> {
    crate::semantic::capability_facts::_freeze_facts(facts, FREEZE)
}

pub const _BUILTIN_SUBJECTS: &[&str] = &[
    "Any",
    "Bool",
    "Bytes",
    "Date",
    "Decimal",
    "Float",
    "Int",
    "Json",
    "Text",
    "Timestamp",
    "UUID",
];

/// py: `_LOGICAL_TYPE_FACTS`
pub static _LOGICAL_TYPE_FACTS: LazyLock<Vec<Arc<CapabilityFact>>> =
    LazyLock::new(|| facts_from_rows(&tables::INVENTORY_LOGICAL_TYPE_FACTS, FREEZE));

/// py: `_SUPPORTED_LITERALS` (subject, (result, nullability))
pub const _SUPPORTED_LITERALS: &[(&str, [&str; 2])] = &[
    ("integer", ["Int", "non_null"]),
    ("float", ["Float", "non_null"]),
    ("text", ["Text", "non_null"]),
    ("boolean", ["Bool", "non_null"]),
    ("null", ["no_concrete_type", "unknown"]),
];

pub const _UNSUPPORTED_LITERALS: &[&str] = &[
    "Any",
    "Bytes",
    "Date",
    "Decimal",
    "Json",
    "Timestamp",
    "UUID",
    "Enum",
];

pub const _SUPPORTED_LITERAL_SUBJECTS: &[&str] = &["integer", "float", "text", "boolean", "null"];

pub const _SUPPORTED_LITERAL_RESULTS: &[&str] =
    &["Int", "Float", "Text", "Bool", "no_concrete_type"];

pub const _LITERAL_NULLABILITY_POSTURES: &[&str] = &["non_null", "unknown"];

pub const _UNSUPPORTED_LITERAL_SUBJECTS: &[&str] = _UNSUPPORTED_LITERALS;

pub const _CALLABLE_PARAMETER_SUBJECTS: &[&str] = &["constraint", "derive"];

pub const _NULLABILITY_SUBJECTS: &[&str] = &["implicit", "nullable", "not_null"];

pub const _NULLABILITY_RESULTS: &[&str] = &["unknown", "nullable", "non_null"];

/// py: `_LITERAL_FACTS`
pub static _LITERAL_FACTS: LazyLock<Vec<Arc<CapabilityFact>>> =
    LazyLock::new(|| facts_from_rows(&tables::INVENTORY_LITERAL_FACTS, FREEZE));

/// py: `_PARAMETER_FACTS`
pub static _PARAMETER_FACTS: LazyLock<Vec<Arc<CapabilityFact>>> =
    LazyLock::new(|| facts_from_rows(&tables::INVENTORY_PARAMETER_FACTS, FREEZE));

/// py: `_NULLABILITY_FACTS`
pub static _NULLABILITY_FACTS: LazyLock<Vec<Arc<CapabilityFact>>> =
    LazyLock::new(|| facts_from_rows(&tables::INVENTORY_NULLABILITY_FACTS, FREEZE));

/// py: `_CAPABILITY_FACTS`
pub static _CAPABILITY_FACTS: LazyLock<Vec<Arc<CapabilityFact>>> = LazyLock::new(|| {
    concat_facts(&[
        &_LOGICAL_TYPE_FACTS,
        &_LITERAL_FACTS,
        &_PARAMETER_FACTS,
        &_NULLABILITY_FACTS,
    ])
});

/// `(*_LOGICAL_TYPE_FACTS, *_NULLABILITY_FACTS)`, the LOGICAL_TYPE lookup domain.
static LOGICAL_TYPE_DOMAIN: LazyLock<Vec<Arc<CapabilityFact>>> =
    LazyLock::new(|| concat_facts(&[&_LOGICAL_TYPE_FACTS, &_NULLABILITY_FACTS]));

/// Python `value in frozenset(...)` where `value` may be `None`.
pub(crate) fn is_in(value: Option<&str>, set: &[&str]) -> bool {
    value.is_some_and(|value| set.contains(&value))
}

/// Python `key.operands == (...)`.
pub(crate) fn operands_are(key: &CapabilityKey, operands: &[&str]) -> bool {
    key.operands
        .iter()
        .map(String::as_str)
        .eq(operands.iter().copied())
}

/// py: `semantic/capability_inventory.py:859`
pub fn _schema_is_complete(key: &CapabilityKey) -> bool {
    if key.dialect.is_some() || key.extension.is_some() {
        return false;
    }
    let operation = key.operation.as_deref();
    let context = key.context.as_deref();
    match key.domain {
        CapabilityDomain::LogicalType => {
            if key.subject.is_some()
                && operation == Some("catalog_membership")
                && context == Some("builtin_registry")
                && key.operands.is_empty()
            {
                return true;
            }
            if key.subject.is_some()
                && operation == Some("declaration_kind")
                && context == Some("semantic_model")
                && key.operands.is_empty()
            {
                return true;
            }
            // key == CapabilityKey(LOGICAL_TYPE, "Decimal", "precision_scale", ("Int", "Int"), "type_expression")
            if key.subject.as_deref() == Some("Decimal")
                && operation == Some("precision_scale")
                && operands_are(key, &["Int", "Int"])
                && context == Some("type_expression")
            {
                return true;
            }
            operation == Some("effective_nullability")
                && context == Some("type_expression")
                && is_in(key.subject.as_deref(), _NULLABILITY_SUBJECTS)
                && key.operands.len() == 1
                && _NULLABILITY_RESULTS.contains(&key.operands[0].as_str())
        }
        CapabilityDomain::Literal => {
            if operation != Some("result") || context != Some("expression") {
                return false;
            }
            if is_in(key.subject.as_deref(), _SUPPORTED_LITERAL_SUBJECTS) {
                return key.operands.len() == 2
                    && _SUPPORTED_LITERAL_RESULTS.contains(&key.operands[0].as_str())
                    && _LITERAL_NULLABILITY_POSTURES.contains(&key.operands[1].as_str());
            }
            is_in(key.subject.as_deref(), _UNSUPPORTED_LITERAL_SUBJECTS) && key.operands.is_empty()
        }
        CapabilityDomain::Parameter => {
            if is_in(key.subject.as_deref(), _CALLABLE_PARAMETER_SUBJECTS)
                && operation == Some("declare")
                && operands_are(key, &["name", "TypeExpr"])
                && context == Some("callable_declaration")
            {
                return true;
            }
            key.subject.as_deref() == Some("runtime_sql_parameter")
                && operation == Some("substitute")
                && key.operands.is_empty()
                && context == Some("runtime_execution")
        }
        _ => false,
    }
}

/// py: `semantic/capability_inventory.py:919`: one domain's raw facts and exact-schema completeness.
pub fn inventory_lookup_inputs(key: &CapabilityKey) -> (&'static [Arc<CapabilityFact>], bool) {
    let facts: &'static [Arc<CapabilityFact>] = match key.domain {
        CapabilityDomain::LogicalType => &LOGICAL_TYPE_DOMAIN,
        CapabilityDomain::Literal => &_LITERAL_FACTS,
        CapabilityDomain::Parameter => &_PARAMETER_FACTS,
        _ => return (&[], false),
    };
    (facts, _schema_is_complete(key))
}
