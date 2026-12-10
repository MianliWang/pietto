//! `tests/test_semantic_logical_type_literal_parameter_nullability_inventory.py`:
//! forged inventory keys and facts against the inventory provider and freezer.

use pietto_semantic::semantic::capability_facts::{
    CapabilityDomain::{self, Aggregate, Literal, LogicalType, Parameter},
    CapabilityKey, CapabilityReasonCode, CapabilitySupport,
};
use pietto_semantic::semantic::capability_inventory::{
    _CAPABILITY_FACTS, _freeze_inventory, inventory_lookup_inputs,
};
use pietto_semantic::semantic::capability_lookup::CapabilityLookupResult;

use super::common::{assert_freezer, ckey, lookup_with, operands, unknown};
use crate::replace;

fn lookup(key: &CapabilityKey) -> CapabilityLookupResult {
    let (facts, complete) = inventory_lookup_inputs(key);
    lookup_with(key, (facts, complete, None))
}

fn key(
    domain: CapabilityDomain,
    subject: Option<&str>,
    operation: &str,
    operands: &[&str],
    context: &str,
) -> CapabilityKey {
    CapabilityKey::new(
        domain,
        subject,
        Some(operation),
        operands,
        Some(context),
        None,
        None,
    )
    .unwrap()
}

fn with(key: &CapabilityKey, subject: Option<&str>, context: Option<&str>) -> CapabilityKey {
    let mut forged = key.clone();
    if let Some(subject) = subject {
        forged = (*replace!(forged, subject = Some(subject.to_owned())).unwrap()).clone();
    }
    if let Some(context) = context {
        forged = (*replace!(forged, context = Some(context.to_owned())).unwrap()).clone();
    }
    forged
}

/// tests/test_semantic_logical_type_literal_parameter_nullability_inventory.py::test_decimal_precision_scale_is_one_bounded_supported_side_fact
#[test]
fn test_decimal_precision_scale_is_one_bounded_supported_side_fact() {
    let decimal = ckey(
        LogicalType,
        "Decimal",
        "precision_scale",
        &["Int", "Int"],
        "type_expression",
    );
    match lookup(&decimal) {
        CapabilityLookupResult::Found(found) => {
            assert_eq!(found.fact.support, CapabilitySupport::Supported)
        }
        other => panic!("{other:?}"),
    }
    let non_decimal = with(&decimal, Some("Text"), None);
    let (facts, complete) = inventory_lookup_inputs(&non_decimal);
    assert!(!facts.is_empty() && !complete);
    assert_eq!(
        lookup(&non_decimal),
        unknown(CapabilityReasonCode::NotEvidenced)
    );
}

/// tests/test_semantic_logical_type_literal_parameter_nullability_inventory.py::test_inventory_construction_rejects_exact_duplicates_but_preserves_conflicts
#[test]
fn test_inventory_construction_rejects_exact_duplicates_but_preserves_conflicts() {
    assert_freezer(
        _freeze_inventory,
        &_CAPABILITY_FACTS[0],
        "Capability inventory forbids exact duplicate facts",
    );
}

/// tests/test_semantic_logical_type_literal_parameter_nullability_inventory.py::test_seven_exact_completeness_schemas_and_unowned_domains_are_locked
#[test]
fn test_seven_exact_completeness_schemas_and_unowned_domains_are_locked() {
    let complete = [
        key(
            LogicalType,
            Some("Future"),
            "catalog_membership",
            &[],
            "builtin_registry",
        ),
        key(
            LogicalType,
            Some("future_kind"),
            "declaration_kind",
            &[],
            "semantic_model",
        ),
        key(
            LogicalType,
            Some("Decimal"),
            "precision_scale",
            &["Int", "Int"],
            "type_expression",
        ),
        key(
            Literal,
            Some("integer"),
            "result",
            &["Int", "non_null"],
            "expression",
        ),
        key(Literal, Some("Any"), "result", &[], "expression"),
        key(
            Parameter,
            Some("constraint"),
            "declare",
            &["name", "TypeExpr"],
            "callable_declaration",
        ),
        key(
            Parameter,
            Some("runtime_sql_parameter"),
            "substitute",
            &[],
            "runtime_execution",
        ),
        key(
            LogicalType,
            Some("implicit"),
            "effective_nullability",
            &["unknown"],
            "type_expression",
        ),
    ];
    assert!(complete.iter().all(|key| inventory_lookup_inputs(key).1));
    let incomplete = [
        key(
            LogicalType,
            None,
            "catalog_membership",
            &[],
            "builtin_registry",
        ),
        key(LogicalType, None, "declaration_kind", &[], "semantic_model"),
        operands(&complete[2], &["Int"]),
        operands(&complete[2], &["Int", "Int", "Int"]),
        operands(&complete[3], &[]),
        operands(&complete[3], &["Int", "non_null", "extra"]),
        operands(&complete[3], &["Bogus", "non_null"]),
        operands(&complete[3], &["Int", "Bogus"]),
        with(&complete[3], Some("Integer"), None),
        key(Literal, Some("future"), "result", &["Future"], "expression"),
        operands(&complete[4], &["unexpected"]),
        operands(&complete[5], &[]),
        operands(&complete[5], &["name", "TypeExpr", "extra"]),
        operands(&complete[5], &["name", "Bogus"]),
        with(&complete[5], Some("Constraint"), None),
        operands(&complete[6], &["unexpected"]),
        operands(&complete[7], &[]),
        operands(&complete[7], &["unknown", "extra"]),
        operands(&complete[7], &["Bogus"]),
        with(&complete[7], Some("Implicit"), None),
        with(&complete[7], None, Some("expression")),
    ];
    for key in &incomplete {
        let (facts, schema_complete) = inventory_lookup_inputs(key);
        assert!(!facts.is_empty() && !schema_complete, "{key:?}");
        assert_eq!(lookup(key), unknown(CapabilityReasonCode::NotEvidenced));
    }
    let unowned = CapabilityKey::new(
        Aggregate,
        Some("sum"),
        Some("result"),
        &[],
        None,
        None,
        None,
    )
    .unwrap();
    let (facts, schema_complete) = inventory_lookup_inputs(&unowned);
    assert!(facts.is_empty() && !schema_complete);
}
