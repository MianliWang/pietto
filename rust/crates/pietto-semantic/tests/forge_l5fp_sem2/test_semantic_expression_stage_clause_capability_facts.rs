//! `tests/test_semantic_expression_stage_clause_capability_facts.py`:
//! forged stage/clause keys and facts against the context provider.

use std::sync::Arc;

use pietto_semantic::semantic::capability_contexts::{
    _CAPABILITY_CONTEXT_FACTS, _CLAUSE_CAPABILITY_FACTS, _EXPRESSION_STAGE_FACTS, _freeze_contexts,
    stage_clause_lookup_inputs,
};
use pietto_semantic::semantic::capability_facts::{
    CapabilityDomain, CapabilityFact, CapabilityKey, CapabilityReasonCode,
};
use pietto_semantic::semantic::capability_lookup::{
    CapabilityLookupResult, Found, lookup_capability,
};

use super::common::{
    assert_freezer, ckey, conflict, lookup_with, operands, unknown, unsupported_twin,
};

const WHERE_OPERANDS: [&str; 5] = [
    "ROW",
    "Bool",
    "current_nonaggregate_expression",
    "input_fields_and_row_lets",
    "select_output_aliases_forbidden",
];

fn lookup(key: &CapabilityKey) -> CapabilityLookupResult {
    lookup_with(key, stage_clause_lookup_inputs(key))
}

/// `(*facts, distinct)` looked up under the provider's own inputs.
fn injected(fact: &Arc<CapabilityFact>) -> (CapabilityLookupResult, Arc<CapabilityFact>) {
    let distinct = unsupported_twin(fact);
    let (facts, complete, reason) = stage_clause_lookup_inputs(&fact.key);
    let mut all = facts.to_vec();
    all.push(distinct.clone());
    (
        lookup_capability(&fact.key, &all, complete, reason).unwrap(),
        distinct,
    )
}

/// tests/test_semantic_expression_stage_clause_capability_facts.py::test_clause_completeness_and_absence_are_exact
#[test]
fn test_clause_completeness_and_absence_are_exact() {
    let absent_key = ckey(
        CapabilityDomain::Clause,
        "where",
        "admit",
        &WHERE_OPERANDS,
        "pre_group_filter",
    );
    assert!(matches!(
        lookup(&absent_key),
        CapabilityLookupResult::Absent(_)
    ));
    assert_eq!(
        lookup(&operands(&absent_key, &["ROW"])),
        unknown(CapabilityReasonCode::NotEvidenced)
    );
}

/// tests/test_semantic_expression_stage_clause_capability_facts.py::test_clause_lookup_four_results_are_exact
#[test]
fn test_clause_lookup_four_results_are_exact() {
    let fact = &_CLAUSE_CAPABILITY_FACTS[0];
    assert_eq!(
        lookup(&fact.key),
        CapabilityLookupResult::Found(Arc::new(Found::new(fact.clone())))
    );
    assert!(matches!(
        lookup(&operands(&fact.key, &WHERE_OPERANDS)),
        CapabilityLookupResult::Absent(_)
    ));
    let unknown_key = operands(
        &fact.key,
        &[
            "WINDOW",
            "Bool_when_known",
            "current_nonaggregate_expression",
            "input_fields_and_row_lets",
            "select_output_aliases_forbidden",
        ],
    );
    assert_eq!(
        lookup(&unknown_key),
        unknown(CapabilityReasonCode::NotEvidenced)
    );
    let (result, distinct) = injected(fact);
    assert_eq!(result, conflict(&[fact.clone(), distinct]));
}

/// tests/test_semantic_expression_stage_clause_capability_facts.py::test_expression_stage_injected_conflict_preserves_order
#[test]
fn test_expression_stage_injected_conflict_preserves_order() {
    let fact = &_EXPRESSION_STAGE_FACTS[0];
    let (result, distinct) = injected(fact);
    assert_eq!(result, conflict(&[fact.clone(), distinct]));
}

/// tests/test_semantic_expression_stage_clause_capability_facts.py::test_freezer_and_combined_fact_order_are_exact
#[test]
fn test_freezer_and_combined_fact_order_are_exact() {
    let combined: Vec<_> = _EXPRESSION_STAGE_FACTS
        .iter()
        .chain(_CLAUSE_CAPABILITY_FACTS.iter())
        .cloned()
        .collect();
    assert_eq!(*_CAPABILITY_CONTEXT_FACTS, combined);
    assert_freezer(
        _freeze_contexts,
        &_EXPRESSION_STAGE_FACTS[0],
        "Capability contexts forbid exact duplicate facts",
    );
}
