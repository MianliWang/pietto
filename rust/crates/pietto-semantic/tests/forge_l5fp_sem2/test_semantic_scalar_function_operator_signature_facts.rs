//! `tests/test_semantic_scalar_function_operator_signature_facts.py`:
//! forged signature keys and facts against the signature provider and freezer.

use pietto_semantic::semantic::capability_facts::{
    CapabilityDomain::{self, *},
    CapabilityKey, CapabilityReasonCode,
};
use pietto_semantic::semantic::capability_inventory::_CAPABILITY_FACTS;
use pietto_semantic::semantic::capability_lookup::{CapabilityLookupResult, lookup_capability};
use pietto_semantic::semantic::capability_signatures::{
    _BINARY_OPERATOR_FACTS, _COMPARISON_FACTS, _NULL_TEST_FACTS, _SCALAR_FUNCTION_FACTS,
    _UNARY_OPERATOR_FACTS, _freeze_signatures, signature_lookup_inputs,
};

use super::common::{
    absent, assert_freezer, ckey, conflict, lookup_with, operands, unknown, unsupported_twin,
};

fn lookup(key: &CapabilityKey) -> CapabilityLookupResult {
    lookup_with(key, signature_lookup_inputs(key))
}

fn tail(key: &CapabilityKey) -> (bool, Option<CapabilityReasonCode>) {
    let (_, complete, reason) = signature_lookup_inputs(key);
    (complete, reason)
}

fn set(key: &CapabilityKey, f: impl FnOnce(&mut CapabilityKey)) -> CapabilityKey {
    let mut forged = key.clone();
    f(&mut forged);
    forged.__post_init__().unwrap();
    forged
}

fn text(value: &str) -> Option<String> {
    Some(value.to_owned())
}

fn mysql(
    domain: CapabilityDomain,
    subject: &str,
    operation: &str,
    operands: &[&str],
) -> CapabilityKey {
    CapabilityKey::new(
        domain,
        Some(subject),
        Some(operation),
        operands,
        Some("expression"),
        Some("mysql"),
        None,
    )
    .unwrap()
}

/// tests/test_semantic_scalar_function_operator_signature_facts.py::test_complete_schema_zero_match_lookup_is_absent
#[test]
fn test_complete_schema_zero_match_lookup_is_absent() {
    let between = _COMPARISON_FACTS
        .iter()
        .find(|fact| fact.key.operation.as_deref() == Some("between"))
        .unwrap();
    let keys = [
        ckey(
            ScalarFunction,
            "Text",
            "unknown_function",
            &["Text", "unknown"],
            "expression",
        ),
        ckey(
            ScalarFunction,
            "Text",
            "lower",
            &["Text", "Text", "unknown"],
            "expression",
        ),
        operands(
            &_UNARY_OPERATOR_FACTS[0].key,
            &["Float", "preserve_operand"],
        ),
        operands(&_BINARY_OPERATOR_FACTS[0].key, &["Int", "Float", "unknown"]),
        operands(
            &_COMPARISON_FACTS[0].key,
            &["Expression", "Text", "unknown"],
        ),
        operands(
            &between.key,
            &[
                "ValueTypeKind.KNOWN",
                "ValueTypeKind.KNOWN",
                "Text",
                "unknown",
            ],
        ),
        operands(&_NULL_TEST_FACTS[0].key, &["Text", "non_null"]),
    ];
    for key in &keys {
        assert_eq!(lookup(key), absent(key), "{key:?}");
    }
}

/// tests/test_semantic_scalar_function_operator_signature_facts.py::test_distinct_same_key_facts_lookup_as_conflict_without_precedence
#[test]
fn test_distinct_same_key_facts_lookup_as_conflict_without_precedence() {
    let fact = &_CAPABILITY_FACTS[0];
    let pair = [fact.clone(), unsupported_twin(fact)];
    assert_eq!(
        lookup_capability(&fact.key, &pair, true, None).unwrap(),
        conflict(&pair)
    );
}

/// tests/test_semantic_scalar_function_operator_signature_facts.py::test_freeze_rejects_exact_duplicates_and_preserves_same_key_distinct_facts
#[test]
fn test_freeze_rejects_exact_duplicates_and_preserves_same_key_distinct_facts() {
    assert_freezer(
        _freeze_signatures,
        &_CAPABILITY_FACTS[0],
        "Capability signatures forbid exact duplicate facts",
    );
}

/// tests/test_semantic_scalar_function_operator_signature_facts.py::test_incomplete_and_division_lookups_are_unknown_with_exact_reasons
#[test]
fn test_incomplete_and_division_lookups_are_unknown_with_exact_reasons() {
    let division = ckey(
        BinaryOperator,
        "Decimal",
        "/",
        &["Decimal", "Decimal", "unknown"],
        "expression",
    );
    let matches = _SCALAR_FUNCTION_FACTS
        .iter()
        .find(|fact| fact.key.operation.as_deref() == Some("matches"))
        .unwrap();
    let matches_mysql = set(&matches.key, |key| key.dialect = text("mysql"));
    let date_trunc_mysql = mysql(
        ScalarFunction,
        "Text",
        "date_trunc",
        &["Date", "Date", "unknown"],
    );
    let concat_mysql = set(&date_trunc_mysql, |key| {
        key.operation = text("concat");
        key.operands = ["Text", "Text", "unknown"].map(str::to_owned).to_vec();
    });
    let gap = CapabilityReasonCode::DialectLoweringGap;
    let expected = [
        (division.clone(), CapabilityReasonCode::NoCurrentResultRule),
        (matches_mysql.clone(), gap),
        (
            mysql(ScalarFunction, "Float", "round", &["Float", "unknown"]),
            gap,
        ),
        (date_trunc_mysql, gap),
        (mysql(Conversion, "Int", "cast", &["Text", "unknown"]), gap),
        (concat_mysql, gap),
    ];
    for (key, reason) in &expected {
        assert_eq!(tail(key), (false, Some(*reason)), "{key:?}");
        assert_eq!(lookup(key), unknown(*reason));
    }
    let malformed = [
        set(&division, |key| key.subject = text("Bogus")),
        operands(&division, &["Bogus", "Int", "unknown"]),
        operands(&division, &["Int", "Bogus", "unknown"]),
        operands(&division, &["Int", "int", "unknown"]),
        operands(&division, &["Int", "Int"]),
        operands(&division, &["Int", "Int", "unknown", "extra"]),
        set(&division, |key| key.context = text("where")),
        set(&division, |key| key.dialect = text("postgresql")),
        set(&division, |key| {
            (key.dialect, key.extension) = (text("postgresql"), text("future"))
        }),
        set(&matches_mysql, |key| key.extension = text("future")),
    ];
    for key in &malformed {
        assert_eq!(tail(key), (false, None), "{key:?}");
        assert_eq!(lookup(key), unknown(CapabilityReasonCode::NotEvidenced));
    }
    let concrete = ckey(
        Comparison,
        "Date",
        "==",
        &["Date", "Bool", "unknown"],
        "expression",
    );
    assert_eq!(tail(&concrete), (false, None));
    assert_eq!(
        lookup(&concrete),
        unknown(CapabilityReasonCode::NotEvidenced)
    );
}

/// tests/test_semantic_scalar_function_operator_signature_facts.py::test_signature_completeness_schemas_are_exact
#[test]
fn test_signature_completeness_schemas_are_exact() {
    let known = "ValueTypeKind.KNOWN";
    let absences = [
        ckey(
            ScalarFunction,
            "Text",
            "unknown_function",
            &["Text", "unknown"],
            "expression",
        ),
        ckey(
            UnaryOperator,
            "Int",
            "+",
            &["Float", "preserve_operand"],
            "expression",
        ),
        ckey(
            BinaryOperator,
            "Int",
            "+",
            &["Int", "Float", "unknown"],
            "expression",
        ),
        ckey(
            Comparison,
            "Expression",
            "==",
            &["Expression", "Text", "unknown"],
            "expression",
        ),
        ckey(
            Comparison,
            known,
            "between",
            &[known, known, "Text", "unknown"],
            "expression",
        ),
        ckey(
            NullTest,
            "Expression",
            "is null",
            &["Text", "non_null"],
            "expression",
        ),
        ckey(
            Conversion,
            "Int",
            "cast",
            &["Float", "unknown"],
            "expression",
        ),
        ckey(
            Conversion,
            "Int",
            "cast",
            &["Text", "unknown"],
            "expression",
        ),
    ];
    assert!(absences.iter().all(|key| tail(key) == (true, None)));
    let incomplete = [
        set(&absences[0], |key| key.dialect = text("postgresql")),
        set(&absences[0], |key| {
            (key.dialect, key.extension) = (text("postgresql"), text("future"))
        }),
        set(&absences[0], |key| key.subject = text("text")),
        operands(&absences[0], &["Bogus", "unknown"]),
        operands(&absences[0], &["Text", "Bogus", "unknown"]),
        operands(&absences[0], &["Text"]),
        operands(&absences[0], &["Text", "unknown", "Bogus"]),
        operands(&absences[1], &["Int", "unknown"]),
        operands(&absences[1], &["Bogus", "preserve_operand"]),
        operands(&absences[1], &["int", "preserve_operand"]),
        operands(&absences[1], &["Int", "preserve_operand", "extra"]),
        set(&absences[2], |key| key.context = text("where")),
        operands(&absences[2], &["Int", "Bogus", "unknown"]),
        operands(&absences[3], &["Expression", "Bogus", "unknown"]),
        operands(&absences[4], &[known, known, "Bogus", "unknown"]),
        operands(&absences[5], &["Bogus", "non_null"]),
        set(&absences[0], |key| {
            key.operation = text("concat");
            key.operands = ["Text", "Text", "Text", "unknown"]
                .map(str::to_owned)
                .to_vec();
        }),
        ckey(Aggregate, "Int", "sum", &["Int", "unknown"], "expression"),
    ];
    for key in &incomplete {
        assert_eq!(tail(key), (false, None), "{key:?}");
    }
}
