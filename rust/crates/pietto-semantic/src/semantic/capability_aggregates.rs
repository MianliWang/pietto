//! Mirror of `pietto.semantic.capability_aggregates` (`src/pietto/semantic/capability_aggregates.py`, 1281 lines; Pietto 191f0eed).
//!
//! The fact tables come from `crate::generated::capability_tables` (see `capability_inventory`);
//! the import-time builders (`_evidence`, `_none`, `_advanced_aggregate_deferred`,
//! `_*_evidence`, `_signature_fact`, `_signature_operands`, `_algebra_fact`)
//! have no Rust twin.

use std::sync::{Arc, LazyLock};

use crate::generated::capability_tables as tables;
use crate::semantic::capability_facts::{
    CapabilityDomain, CapabilityFact, CapabilityKey, CapabilityReasonCode, concat_facts,
    facts_from_rows,
};

const FREEZE: &str = "Aggregate capabilities forbid exact duplicate facts";

/// py: `_freeze_aggregates`'s duplicate refusal (the generated tables run it through `facts_from_rows`).
pub fn _freeze_aggregates(
    facts: &[Arc<CapabilityFact>],
) -> Result<Vec<Arc<CapabilityFact>>, pyvalue::PyError> {
    crate::semantic::capability_facts::_freeze_facts(facts, FREEZE)
}

/// py: `_AGGREGATE_SIGNATURE_FACTS`
pub static _AGGREGATE_SIGNATURE_FACTS: LazyLock<Vec<Arc<CapabilityFact>>> =
    LazyLock::new(|| facts_from_rows(&tables::AGGREGATES_AGGREGATE_SIGNATURE_FACTS, FREEZE));

/// py: `_AGGREGATE_ALGEBRA_FACTS`
pub static _AGGREGATE_ALGEBRA_FACTS: LazyLock<Vec<Arc<CapabilityFact>>> =
    LazyLock::new(|| facts_from_rows(&tables::AGGREGATES_AGGREGATE_ALGEBRA_FACTS, FREEZE));

/// py: `_AGGREGATE_CAPABILITY_FACTS`
pub static _AGGREGATE_CAPABILITY_FACTS: LazyLock<Vec<Arc<CapabilityFact>>> =
    LazyLock::new(|| concat_facts(&[&_AGGREGATE_SIGNATURE_FACTS, &_AGGREGATE_ALGEBRA_FACTS]));

pub const _ALGEBRA_PROPERTY_VALUES: &[&str] = &[
    "zero",
    "sql_null",
    "nullable_on_empty_input",
    "does_not_inspect_values",
    "eliminates_sql_null_results",
    "eliminates_duplicates",
    "not_supported",
];

/// py: `semantic/capability_aggregates.py:1214`
pub fn _signature_schema_is_complete(key: &CapabilityKey) -> bool {
    if key.operation.as_deref() != Some("signature")
        || key.context.as_deref() != Some("aggregate_signature")
        || key.dialect.is_some()
        || key.extension.is_some()
        || key.operands.len() != 7
    {
        return false;
    }
    let operands: Vec<&str> = key.operands.iter().map(String::as_str).collect();
    let (result_type, nullability, stage, role) =
        (operands[3], operands[4], operands[5], operands[6]);
    if !["Int", "Float", "Decimal", "Date", "Text", "Timestamp"].contains(&result_type)
        || !["non_null", "nullable"].contains(&nullability)
        || stage != "GROUP"
        || role != "aggregate_result"
    {
        return false;
    }
    _AGGREGATE_SIGNATURE_FACTS.iter().any(|fact| {
        // fact.key.operands[:3] == (arity, argument_shape, argument_type)
        fact.key.subject == key.subject
            && fact
                .key
                .operands
                .iter()
                .take(3)
                .map(String::as_str)
                .eq(operands[..3].iter().copied())
    })
}

/// py: `semantic/capability_aggregates.py:1240`
pub fn _algebra_schema_is_complete(key: &CapabilityKey) -> bool {
    key.context.as_deref() == Some("aggregate_algebra")
        && key.dialect.is_none()
        && key.extension.is_none()
        && key.operands.len() == 2
        && _ALGEBRA_PROPERTY_VALUES.contains(&key.operands[1].as_str())
        && _AGGREGATE_ALGEBRA_FACTS.iter().any(|fact| {
            fact.key.subject == key.subject
                && fact.key.operation == key.operation
                && fact.key.operands[0] == key.operands[0]
        })
}

/// py: `semantic/capability_aggregates.py:1256`: aggregate facts, exact completeness, and bounded
/// uncertainty.
pub fn aggregate_lookup_inputs(
    key: &CapabilityKey,
) -> (
    &'static [Arc<CapabilityFact>],
    bool,
    Option<CapabilityReasonCode>,
) {
    if key.domain != CapabilityDomain::Aggregate {
        return (&[], false, None);
    }
    let (facts, complete): (&'static [Arc<CapabilityFact>], bool) = match key.context.as_deref() {
        Some("aggregate_signature") => (
            &_AGGREGATE_SIGNATURE_FACTS,
            _signature_schema_is_complete(key),
        ),
        Some("aggregate_algebra") => (&_AGGREGATE_ALGEBRA_FACTS, _algebra_schema_is_complete(key)),
        _ => return (&[], false, Some(CapabilityReasonCode::NotEvidenced)),
    };
    (
        facts,
        complete,
        if complete {
            None
        } else {
            Some(CapabilityReasonCode::NotEvidenced)
        },
    )
}
