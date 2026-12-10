//! `tests/test_semantic_aggregate_signature_algebra_facts.py`: forged
//! aggregate keys and facts against the aggregate provider and freezer.

use std::sync::Arc;

use pietto_semantic::semantic::capability_aggregates::{
    _AGGREGATE_ALGEBRA_FACTS, _AGGREGATE_CAPABILITY_FACTS, _AGGREGATE_SIGNATURE_FACTS,
    _freeze_aggregates, aggregate_lookup_inputs,
};
use pietto_semantic::semantic::capability_facts::{
    CapabilityDomain, CapabilityKey, CapabilityReasonCode,
};
use pietto_semantic::semantic::capability_lookup::{CapabilityLookupResult, lookup_capability};

use super::common::{
    assert_freezer, ckey, conflict, lookup_with, operands, unknown, unsupported_twin,
};
use crate::replace;

fn algebra_key(subject: &str, operation: &str, scope: &str, value: &str) -> CapabilityKey {
    ckey(
        CapabilityDomain::Aggregate,
        subject,
        operation,
        &[scope, value],
        "aggregate_algebra",
    )
}

fn lookup(key: &CapabilityKey) -> CapabilityLookupResult {
    lookup_with(key, aggregate_lookup_inputs(key))
}

/// tests/test_semantic_aggregate_signature_algebra_facts.py::test_algebra_completeness_absence_and_omission_are_exact
#[test]
fn test_algebra_completeness_absence_and_omission_are_exact() {
    for key in [
        algebra_key(
            "count",
            "argument_inspection",
            "arity_0",
            "eliminates_duplicates",
        ),
        algebra_key(
            "SEMANTIC_AGGREGATE_NAMES",
            "aggregate_filter",
            "all_current_aggregates",
            "zero",
        ),
        algebra_key(
            "SEMANTIC_AGGREGATE_NAMES",
            "nested_aggregate",
            "aggregate_argument",
            "sql_null",
        ),
    ] {
        match lookup(&key) {
            CapabilityLookupResult::Absent(absent) => {
                assert_eq!(absent.reason, CapabilityReasonCode::NoCatalogEntry)
            }
            other => panic!("{other:?}"),
        }
    }
    let canonical = algebra_key(
        "count",
        "argument_inspection",
        "arity_0",
        "does_not_inspect_values",
    );
    let text = |value: &str| Some(value.to_owned());
    let malformed: Vec<CapabilityKey> = vec![
        operands(&canonical, &["arity_0"]),
        operands(&canonical, &["arity_0", "does_not_inspect_values", "extra"]),
        operands(&canonical, &["arity_0", "Bogus"]),
        operands(&canonical, &["arity_0", "Zero"]),
        operands(&canonical, &["Bogus", "zero"]),
        (*replace!(canonical, subject = text("future_aggregate")).unwrap()).clone(),
        (*replace!(canonical, operation = text("future_property")).unwrap()).clone(),
        (*replace!(canonical, context = text("expression")).unwrap()).clone(),
        (*replace!(canonical, dialect = text("postgresql")).unwrap()).clone(),
        (*replace!(
            canonical,
            dialect = text("postgresql"),
            extension = text("future")
        )
        .unwrap())
        .clone(),
        algebra_key("avg", "empty_input_result", "arity_1", "sql_null"),
        algebra_key("sum", "associativity", "all_supported_signatures", "true"),
        algebra_key(
            "SEMANTIC_AGGREGATE_NAMES",
            "window_over",
            "all_current_aggregates",
            "supported",
        ),
        algebra_key(
            "SEMANTIC_AGGREGATE_NAMES",
            "aggregate_internal_ordering",
            "all_current_aggregates",
            "not_supported",
        ),
    ];
    for key in malformed {
        assert_eq!(
            lookup(&key),
            unknown(CapabilityReasonCode::NotEvidenced),
            "{key:?}"
        );
    }
}

/// tests/test_semantic_aggregate_signature_algebra_facts.py::test_freezer_and_combined_fact_order_are_exact
#[test]
fn test_freezer_and_combined_fact_order_are_exact() {
    let combined: Vec<_> = _AGGREGATE_SIGNATURE_FACTS
        .iter()
        .chain(_AGGREGATE_ALGEBRA_FACTS.iter())
        .cloned()
        .collect();
    assert_eq!(*_AGGREGATE_CAPABILITY_FACTS, combined);
    assert_freezer(
        _freeze_aggregates,
        &_AGGREGATE_SIGNATURE_FACTS[0],
        "Aggregate capabilities forbid exact duplicate facts",
    );
}

/// tests/test_semantic_aggregate_signature_algebra_facts.py::test_injected_conflict_and_duplicate_freeze_preserve_lookup_contract
#[test]
fn test_injected_conflict_and_duplicate_freeze_preserve_lookup_contract() {
    let original = &_AGGREGATE_SIGNATURE_FACTS[0];
    let conflicting = unsupported_twin(original);
    let pair = [original.clone(), conflicting];
    assert_eq!(
        lookup_capability(&original.key, &pair, true, None).unwrap(),
        conflict(&pair)
    );
    assert_freezer(
        _freeze_aggregates,
        original,
        "Aggregate capabilities forbid exact duplicate facts",
    );
    let _: &Arc<CapabilityKey> = &original.key;
}
