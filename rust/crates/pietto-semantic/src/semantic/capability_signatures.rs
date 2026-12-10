//! Mirror of `pietto.semantic.capability_signatures` (`src/pietto/semantic/capability_signatures.py`, 1308 lines; Pietto 191f0eed).
//!
//! The fact tables come from `crate::generated::capability_tables` (see `capability_inventory`);
//! the import-time builders (`_evidence`, `_fact`, `_*_evidence`) have no
//! Rust twin.

use std::sync::{Arc, LazyLock};

use crate::generated::capability_tables as tables;
use crate::semantic::capability_facts::{
    CapabilityDomain, CapabilityFact, CapabilityKey, CapabilityReasonCode, concat_facts,
    facts_from_rows,
};
use crate::semantic::capability_inventory::{is_in, operands_are};

const FREEZE: &str = "Capability signatures forbid exact duplicate facts";

/// py: `_freeze_signatures`'s duplicate refusal (the generated tables run it through `facts_from_rows`).
pub fn _freeze_signatures(
    facts: &[Arc<CapabilityFact>],
) -> Result<Vec<Arc<CapabilityFact>>, pyvalue::PyError> {
    crate::semantic::capability_facts::_freeze_facts(facts, FREEZE)
}

/// py: `_SCALAR_SIGNATURES` (subject, operation, operands)
pub const _SCALAR_SIGNATURES: &[(&str, &str, &[&str])] = &[
    ("Text", "lower", &["Text", "unknown"]),
    ("Text", "upper", &["Text", "unknown"]),
    ("Text", "trim", &["Text", "unknown"]),
    ("Text", "len", &["Int", "unknown"]),
    ("Text", "substr", &["Int", "Int", "Text", "unknown"]),
    ("Text", "replace", &["Text", "Text", "Text", "unknown"]),
    ("Text", "lpad", &["Int", "Text", "Text", "unknown"]),
    ("Text", "concat", &["Text", "Text", "unknown"]),
    ("Text", "contains", &["Text", "Bool", "unknown"]),
    ("Text", "starts_with", &["Text", "Bool", "unknown"]),
    ("Text", "ends_with", &["Text", "Bool", "unknown"]),
    ("Decimal", "abs", &["Decimal", "unknown"]),
    ("Int", "abs", &["Int", "unknown"]),
    ("Float", "abs", &["Float", "unknown"]),
    ("Timestamp", "date_of", &["Date", "unknown"]),
    ("Timestamp", "hour", &["Int", "unknown"]),
    ("Timestamp", "minute", &["Int", "unknown"]),
    ("Date", "add_months", &["Int", "Date", "unknown"]),
    ("Text", "matches", &["Text", "Bool", "unknown"]),
    (
        "ValueTypeKind.KNOWN",
        "coalesce",
        &["ValueTypeKind.KNOWN", "ValueTypeKind.KNOWN", "unknown"],
    ),
    (
        "ValueTypeKind.KNOWN",
        "nullif",
        &["ValueTypeKind.KNOWN", "ValueTypeKind.KNOWN", "unknown"],
    ),
    ("Int", "sign", &["Int", "unknown"]),
    ("Decimal", "sign", &["Int", "unknown"]),
    ("Timestamp", "year", &["Int", "unknown"]),
    ("Timestamp", "month", &["Int", "unknown"]),
    ("Timestamp", "day", &["Int", "unknown"]),
    ("Date", "year", &["Int", "unknown"]),
    ("Date", "month", &["Int", "unknown"]),
    ("Date", "day", &["Int", "unknown"]),
    ("Decimal", "round", &["Decimal", "unknown"]),
    ("Decimal", "round", &["Int", "Decimal", "unknown"]),
    ("Float", "round", &["Float", "unknown"]),
    ("Text", "date_trunc", &["Date", "Date", "unknown"]),
    ("Text", "date_trunc", &["Timestamp", "Timestamp", "unknown"]),
    (
        "ValueTypeKind.KNOWN",
        "conditional",
        &["Bool", "ValueTypeKind.KNOWN", "unknown"],
    ),
    ("ValueTypeKind.KNOWN", "in", &["Bool", "unknown"]),
    ("ValueTypeKind.KNOWN", "not in", &["Bool", "unknown"]),
];

/// py: `_SCALAR_FUNCTION_FACTS`
pub static _SCALAR_FUNCTION_FACTS: LazyLock<Vec<Arc<CapabilityFact>>> =
    LazyLock::new(|| facts_from_rows(&tables::SIGNATURES_SCALAR_FUNCTION_FACTS, FREEZE));

/// py: `_CONVERSION_FACTS`
pub static _CONVERSION_FACTS: LazyLock<Vec<Arc<CapabilityFact>>> =
    LazyLock::new(|| facts_from_rows(&tables::SIGNATURES_CONVERSION_FACTS, FREEZE));

/// py: `_UNARY_SIGNATURES` (subject, operation, operands)
pub const _UNARY_SIGNATURES: &[(&str, &str, [&str; 2])] = &[
    ("Int", "+", ["Int", "preserve_operand"]),
    ("Float", "+", ["Float", "preserve_operand"]),
    ("Int", "-", ["Int", "preserve_operand"]),
    ("Float", "-", ["Float", "preserve_operand"]),
    ("Bool", "not", ["Bool", "preserve_operand"]),
    ("Decimal", "+", ["Decimal", "preserve_operand"]),
    ("Decimal", "-", ["Decimal", "preserve_operand"]),
];

/// py: `_UNARY_OPERATOR_FACTS`
pub static _UNARY_OPERATOR_FACTS: LazyLock<Vec<Arc<CapabilityFact>>> =
    LazyLock::new(|| facts_from_rows(&tables::SIGNATURES_UNARY_OPERATOR_FACTS, FREEZE));

/// py: `_BINARY_SIGNATURES` (subject, operation, right, result, evidence kind)
pub const _BINARY_SIGNATURES: &[(&str, &str, &str, &str, &str)] = &[
    ("Int", "+", "Int", "Int", "int_float"),
    ("Int", "+", "Float", "Float", "int_float"),
    ("Float", "+", "Int", "Float", "int_float"),
    ("Float", "+", "Float", "Float", "int_float"),
    ("Decimal", "+", "Decimal", "Decimal", "decimal"),
    ("Decimal", "+", "Int", "Decimal", "decimal_int"),
    ("Int", "+", "Decimal", "Decimal", "decimal_int"),
    ("Int", "-", "Int", "Int", "int_float"),
    ("Int", "-", "Float", "Float", "int_float"),
    ("Float", "-", "Int", "Float", "int_float"),
    ("Float", "-", "Float", "Float", "int_float"),
    ("Decimal", "-", "Decimal", "Decimal", "decimal"),
    ("Decimal", "-", "Int", "Decimal", "decimal_int"),
    ("Int", "-", "Decimal", "Decimal", "decimal_int"),
    ("Int", "*", "Int", "Int", "int_float"),
    ("Int", "*", "Float", "Float", "int_float"),
    ("Float", "*", "Int", "Float", "int_float"),
    ("Float", "*", "Float", "Float", "int_float"),
    ("Decimal", "*", "Decimal", "Decimal", "decimal"),
    ("Int", "%", "Int", "Int", "modulo"),
    ("Float", "%", "Float", "Float", "float_remainder"),
    ("Int", "/", "Int", "Int", "division"),
    ("Int", "/", "Float", "Float", "division"),
    ("Float", "/", "Int", "Float", "division"),
    ("Float", "/", "Float", "Float", "division"),
    ("Bool", "and", "Bool", "Bool", "bool"),
    ("Bool", "or", "Bool", "Bool", "bool"),
    ("Decimal", "*", "Int", "Decimal", "decimal_int"),
    ("Int", "*", "Decimal", "Decimal", "decimal_int"),
];

/// py: `_BINARY_OPERATOR_FACTS`
pub static _BINARY_OPERATOR_FACTS: LazyLock<Vec<Arc<CapabilityFact>>> =
    LazyLock::new(|| facts_from_rows(&tables::SIGNATURES_BINARY_OPERATOR_FACTS, FREEZE));

/// py: `_COMPARISON_FACTS`
pub static _COMPARISON_FACTS: LazyLock<Vec<Arc<CapabilityFact>>> =
    LazyLock::new(|| facts_from_rows(&tables::SIGNATURES_COMPARISON_FACTS, FREEZE));

/// py: `_NULL_TEST_FACTS`
pub static _NULL_TEST_FACTS: LazyLock<Vec<Arc<CapabilityFact>>> =
    LazyLock::new(|| facts_from_rows(&tables::SIGNATURES_NULL_TEST_FACTS, FREEZE));

/// py: `_CAPABILITY_SIGNATURE_FACTS`
pub static _CAPABILITY_SIGNATURE_FACTS: LazyLock<Vec<Arc<CapabilityFact>>> = LazyLock::new(|| {
    concat_facts(&[
        &_SCALAR_FUNCTION_FACTS,
        &_UNARY_OPERATOR_FACTS,
        &_BINARY_OPERATOR_FACTS,
        &_COMPARISON_FACTS,
        &_NULL_TEST_FACTS,
        &_CONVERSION_FACTS,
    ])
});

pub const _COMPARISON_OPERATIONS: &[&str] = &["==", "!=", "<", "<=", ">", ">=", "like", "not like"];

pub const _LOGICAL_TYPE_ATOMS: &[&str] = &[
    "Int",
    "Float",
    "Decimal",
    "Text",
    "Bool",
    "Date",
    "Timestamp",
    "UUID",
];

pub const _RESULT_NULLABILITY_POSTURES: &[&str] = &["unknown", "non_null", "preserve_operand"];

fn atom(text: &str) -> bool {
    _LOGICAL_TYPE_ATOMS.contains(&text)
}

/// `(subject, operation) in _UNARY_IDENTITIES`
fn unary_identity(subject: Option<&str>, operation: Option<&str>) -> bool {
    _UNARY_SIGNATURES
        .iter()
        .any(|(s, o, _)| subject == Some(*s) && operation == Some(*o))
}

/// `(subject, operation, right) in _BINARY_IDENTITIES`
fn binary_identity(subject: Option<&str>, operation: Option<&str>, right: &str) -> bool {
    _BINARY_SIGNATURES
        .iter()
        .any(|(s, o, r, _, _)| subject == Some(*s) && operation == Some(*o) && right == *r)
}

/// py: `semantic/capability_signatures.py:1156`
pub fn _schema_is_complete(key: &CapabilityKey) -> bool {
    if key.context.as_deref() != Some("expression")
        || key.dialect.is_some()
        || key.extension.is_some()
    {
        return false;
    }
    let subject = key.subject.as_deref();
    let operation = key.operation.as_deref();
    let operands = &key.operands;
    let last = operands.last().map(String::as_str);
    match key.domain {
        CapabilityDomain::ScalarFunction => {
            let known = subject == Some("ValueTypeKind.KNOWN");
            if known && is_in(operation, &["coalesce", "nullif"]) {
                return operands_are(
                    key,
                    &["ValueTypeKind.KNOWN", "ValueTypeKind.KNOWN", "unknown"],
                );
            }
            if known && operation == Some("conditional") {
                return operands_are(key, &["Bool", "ValueTypeKind.KNOWN", "unknown"]);
            }
            if subject == Some("Text") && operation == Some("concat") {
                // One representative fact, as for coalesce: another arity is unknown, not absent.
                return operands_are(key, &["Text", "Text", "unknown"]);
            }
            if known && is_in(operation, &["in", "not in"]) {
                return operands_are(key, &["Bool", "unknown"]);
            }
            is_in(subject, _LOGICAL_TYPE_ATOMS)
                && operation.is_some()
                && operands.len() >= 2
                && operands[..operands.len() - 1]
                    .iter()
                    .all(|operand| atom(operand))
                && is_in(last, _RESULT_NULLABILITY_POSTURES)
        }
        CapabilityDomain::UnaryOperator => {
            unary_identity(subject, operation)
                && operands.len() == 2
                && atom(&operands[0])
                && last == Some("preserve_operand")
        }
        CapabilityDomain::BinaryOperator => {
            operands.len() == 3
                && binary_identity(subject, operation, &operands[0])
                && atom(&operands[1])
                && last == Some("unknown")
        }
        CapabilityDomain::Comparison => {
            if subject == Some("Expression") && is_in(operation, _COMPARISON_OPERATIONS) {
                return operands.len() == 3
                    && operands[0] == "Expression"
                    && atom(&operands[1])
                    && last == Some("unknown");
            }
            subject == Some("ValueTypeKind.KNOWN")
                && operation == Some("between")
                && operands.len() == 4
                && operands[0] == "ValueTypeKind.KNOWN"
                && operands[1] == "ValueTypeKind.KNOWN"
                && atom(&operands[2])
                && last == Some("unknown")
        }
        CapabilityDomain::NullTest => {
            subject == Some("Expression")
                && is_in(operation, &["is null", "is not null"])
                && operands.len() == 2
                && atom(&operands[0])
                && last == Some("non_null")
        }
        CapabilityDomain::Conversion => {
            subject == Some("Int")
                && operation == Some("cast")
                && (operands_are(key, &["Float", "unknown"])
                    || operands_are(key, &["Text", "unknown"]))
        }
        _ => false,
    }
}

/// The MySQL scalar-function lowering gaps of `_unknown_reason`.
const MYSQL_SCALAR_GAPS: &[(&str, &str, &[&str])] = &[
    ("Decimal", "round", &["Decimal", "unknown"]),
    ("Decimal", "round", &["Int", "Decimal", "unknown"]),
    ("Float", "round", &["Float", "unknown"]),
    ("Text", "date_trunc", &["Date", "Date", "unknown"]),
    ("Text", "date_trunc", &["Timestamp", "Timestamp", "unknown"]),
    ("Text", "concat", &["Text", "Text", "unknown"]),
    ("Text", "lpad", &["Int", "Text", "Text", "unknown"]),
    ("Date", "add_months", &["Int", "Date", "unknown"]),
];

/// py: `semantic/capability_signatures.py:1235`
pub fn _unknown_reason(key: &CapabilityKey) -> Option<CapabilityReasonCode> {
    let subject = key.subject.as_deref();
    let operation = key.operation.as_deref();
    let context = key.context.as_deref();
    let dialect = key.dialect.as_deref();
    let operands = &key.operands;
    if key.domain == CapabilityDomain::BinaryOperator
        && operation == Some("/")
        && context == Some("expression")
        && dialect.is_none()
        && key.extension.is_none()
        && is_in(subject, _LOGICAL_TYPE_ATOMS)
        && operands.len() == 3
        && atom(&operands[0])
        && atom(&operands[1])
        && operands[2] == "unknown"
    {
        return Some(CapabilityReasonCode::NoCurrentResultRule);
    }
    let mysql_expression =
        context == Some("expression") && dialect == Some("mysql") && key.extension.is_none();
    if key.domain == CapabilityDomain::ScalarFunction
        && mysql_expression
        && subject == Some("Text")
        && operation == Some("matches")
        && operands_are(key, &["Text", "Bool", "unknown"])
    {
        return Some(CapabilityReasonCode::DialectLoweringGap);
    }
    if key.domain == CapabilityDomain::ScalarFunction
        && dialect == Some("mysql")
        && MYSQL_SCALAR_GAPS.iter().any(|(s, o, ops)| {
            subject == Some(*s) && operation == Some(*o) && operands_are(key, ops)
        })
    {
        return Some(CapabilityReasonCode::DialectLoweringGap);
    }
    if key.domain == CapabilityDomain::Conversion
        && mysql_expression
        && subject == Some("Int")
        && operation == Some("cast")
        && operands_are(key, &["Text", "unknown"])
    {
        return Some(CapabilityReasonCode::DialectLoweringGap);
    }
    None
}

/// py: `semantic/capability_signatures.py:1282`: one signature family, exact completeness, and
/// bounded uncertainty.
pub fn signature_lookup_inputs(
    key: &CapabilityKey,
) -> (
    &'static [Arc<CapabilityFact>],
    bool,
    Option<CapabilityReasonCode>,
) {
    let facts: &'static [Arc<CapabilityFact>] = match key.domain {
        CapabilityDomain::ScalarFunction => &_SCALAR_FUNCTION_FACTS,
        CapabilityDomain::UnaryOperator => &_UNARY_OPERATOR_FACTS,
        CapabilityDomain::BinaryOperator => &_BINARY_OPERATOR_FACTS,
        CapabilityDomain::Comparison => &_COMPARISON_FACTS,
        CapabilityDomain::NullTest => &_NULL_TEST_FACTS,
        CapabilityDomain::Conversion => &_CONVERSION_FACTS,
        _ => &[],
    };
    let complete = _schema_is_complete(key);
    (
        facts,
        complete,
        if complete { None } else { _unknown_reason(key) },
    )
}
