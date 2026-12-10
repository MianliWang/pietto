//! `tests/test_semantic_capability_fact_parity.py`: forged keys and facts
//! against the canonical provider and `lookup_capability`.

use std::sync::Arc;

use pietto_semantic::semantic::capability_aggregates::_AGGREGATE_CAPABILITY_FACTS;
use pietto_semantic::semantic::capability_contexts::{
    _CAPABILITY_CONTEXT_FACTS, _CLAUSE_CAPABILITY_FACTS,
};
use pietto_semantic::semantic::capability_facts::{
    CapabilityDomain::{self, *},
    CapabilityFact, CapabilityKey, CapabilityReasonCode,
};
use pietto_semantic::semantic::capability_inventory::_CAPABILITY_FACTS;
use pietto_semantic::semantic::capability_lookup::{
    CapabilityLookupResult, Found, lookup_capability,
};
use pietto_semantic::semantic::capability_providers::canonical_capability_provider_inputs;
use pietto_semantic::semantic::capability_signatures::_CAPABILITY_SIGNATURE_FACTS;

use super::common::{absent, ckey, conflict, operands, unknown, unsupported_twin};
use crate::replace;

fn complete(key: &CapabilityKey) -> bool {
    canonical_capability_provider_inputs(&Arc::new(key.clone())).domain_complete
}

fn lookup(key: &CapabilityKey) -> CapabilityLookupResult {
    let inputs = canonical_capability_provider_inputs(&Arc::new(key.clone()));
    lookup_capability(
        &inputs.key,
        &inputs.facts,
        inputs.domain_complete,
        inputs.unknown_reason,
    )
    .unwrap()
}

fn keys(
    family: &[Arc<CapabilityFact>],
    keep: impl Fn(CapabilityDomain) -> bool,
) -> Vec<CapabilityKey> {
    family
        .iter()
        .filter(|fact| keep(fact.key.domain))
        .map(|fact| (*fact.key).clone())
        .collect()
}

/// tests/test_semantic_capability_fact_parity.py::test_all_populated_completeness_schemas_are_exact
///
/// The eight `schema_group` cases in one test.
#[test]
fn test_all_populated_completeness_schemas_are_exact() {
    let text = |value: &str| Some(value.to_owned());
    let groups: Vec<(
        Vec<CapabilityKey>,
        Box<dyn Fn(&[CapabilityKey]) -> CapabilityKey>,
    )> = vec![
        (
            keys(&_CAPABILITY_FACTS, |d| d == LogicalType),
            Box::new(|keys| operands(keys.last().unwrap(), &["future"])),
        ),
        (
            keys(&_CAPABILITY_FACTS, |d| d == Literal),
            Box::new(|keys| operands(&keys[0], &["Int"])),
        ),
        (
            keys(&_CAPABILITY_FACTS, |d| d == Parameter),
            Box::new(move |keys| {
                (*replace!(keys[0], context = text("future_context")).unwrap()).clone()
            }),
        ),
        (
            keys(&_CAPABILITY_SIGNATURE_FACTS, |d| d == ScalarFunction),
            Box::new(|keys| operands(&keys[0], &["Text", "future_tail"])),
        ),
        (
            keys(&_CAPABILITY_SIGNATURE_FACTS, |d| d != ScalarFunction),
            Box::new(|keys| operands(&keys[0], &["Int", "unknown"])),
        ),
        (
            keys(&_CAPABILITY_CONTEXT_FACTS, |d| d == ExpressionStage),
            Box::new(|keys| operands(&keys[0], &["WINDOW"])),
        ),
        (
            keys(&_CAPABILITY_CONTEXT_FACTS, |d| d == Clause),
            Box::new(|keys| operands(&keys[0], &["ROW"])),
        ),
        (
            keys(&_AGGREGATE_CAPABILITY_FACTS, |_| true),
            Box::new(|keys| {
                let all: Vec<&str> = keys[0].operands.iter().map(String::as_str).collect();
                operands(&keys[0], &all[..all.len() - 1])
            }),
        ),
    ];
    for (index, (keys, malformed)) in groups.into_iter().enumerate() {
        assert!(
            !keys.is_empty() && keys.iter().all(complete),
            "group {index}"
        );
        if index == 3 {
            assert!(complete(
                &replace!(keys[0], operation = Some("future_builtin".to_owned())).unwrap()
            ));
        }
        assert!(!complete(&malformed(&keys)), "group {index}");
    }
}

/// tests/test_semantic_capability_fact_parity.py::test_found_absent_unknown_conflict_precedence_and_duplicate_folding_are_exact
///
/// The `(fact, object())` collection (`ValueError`) is type-enforced (`&[Arc<CapabilityFact>]`).
#[test]
fn test_found_absent_unknown_conflict_precedence_and_duplicate_folding_are_exact() {
    let fact = &_CAPABILITY_FACTS[0];
    let distinct = unsupported_twin(fact);
    let found = CapabilityLookupResult::Found(Arc::new(Found::new(fact.clone())));
    assert_eq!(
        lookup_capability(&fact.key, std::slice::from_ref(fact), true, None).unwrap(),
        found
    );
    assert_eq!(
        lookup_capability(&fact.key, &[fact.clone(), fact.clone()], true, None).unwrap(),
        found
    );
    for pair in [
        [fact.clone(), distinct.clone()],
        [distinct.clone(), fact.clone()],
    ] {
        assert_eq!(
            lookup_capability(&fact.key, &pair, true, None).unwrap(),
            conflict(&pair)
        );
    }
    let missing = replace!(*fact.key, subject = Some("NoCatalogEntry".to_owned())).unwrap();
    assert_eq!(
        lookup_capability(&missing, std::slice::from_ref(fact), true, None).unwrap(),
        absent(&missing)
    );
    assert_eq!(
        lookup_capability(
            &missing,
            std::slice::from_ref(fact),
            false,
            Some(CapabilityReasonCode::NotEvidenced)
        )
        .unwrap(),
        unknown(CapabilityReasonCode::NotEvidenced)
    );
}

/// tests/test_semantic_capability_fact_parity.py::test_malformed_closed_future_dialect_extension_keys_are_unknown
#[test]
fn test_malformed_closed_future_dialect_extension_keys_are_unknown() {
    let clause = &*_CLAUSE_CAPABILITY_FACTS[0].key;
    let mut shaped: Vec<&str> = clause.operands.iter().map(String::as_str).collect();
    shaped[2] = "future_shape";
    let text = |value: &str| Some(value.to_owned());
    let keys = [
        ckey(
            LogicalType,
            "implicit",
            "effective_nullability",
            &["future"],
            "type_expression",
        ),
        ckey(Literal, "integer", "result", &["Int"], "expression"),
        ckey(
            Parameter,
            "future_parameter",
            "declare",
            &["name", "TypeExpr"],
            "callable_declaration",
        ),
        ckey(
            ScalarFunction,
            "FutureType",
            "lower",
            &["Text", "unknown"],
            "expression",
        ),
        ckey(
            UnaryOperator,
            "Int",
            "+",
            &["Int", "PRESERVE_OPERAND"],
            "expression",
        ),
        ckey(
            ExpressionStage,
            "literal_expression",
            "observed_stage",
            &["WINDOW"],
            "expression",
        ),
        operands(clause, &shaped),
        (*replace!(*clause, dialect = text("postgresql")).unwrap()).clone(),
        (*replace!(
            *clause,
            dialect = text("postgresql"),
            extension = text("future_extension")
        )
        .unwrap())
        .clone(),
    ];
    for key in &keys {
        assert_eq!(
            lookup(key),
            unknown(CapabilityReasonCode::NotEvidenced),
            "{key:?}"
        );
    }
}
