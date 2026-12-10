//! Mirror of `pietto.semantic.capability_contexts` (`src/pietto/semantic/capability_contexts.py`, 1539 lines; Pietto 191f0eed).
//!
//! The fact tables come from `crate::generated::capability_tables` (see `capability_inventory`);
//! the import-time builders (`_evidence`, `_none`, `_deferred`, `_fact`) have
//! no Rust twin.

use std::sync::{Arc, LazyLock};

use crate::generated::capability_tables as tables;
use crate::semantic::capability_facts::{
    CapabilityDomain, CapabilityFact, CapabilityKey, CapabilityReasonCode, concat_facts,
    facts_from_rows,
};
use crate::semantic::capability_inventory::is_in;

const FREEZE: &str = "Capability contexts forbid exact duplicate facts";

/// py: `_freeze_contexts`'s duplicate refusal (the generated tables run it through `facts_from_rows`).
pub fn _freeze_contexts(
    facts: &[Arc<CapabilityFact>],
) -> Result<Vec<Arc<CapabilityFact>>, pyvalue::PyError> {
    crate::semantic::capability_facts::_freeze_facts(facts, FREEZE)
}

/// py: `_EXPRESSION_STAGE_FACTS`
pub static _EXPRESSION_STAGE_FACTS: LazyLock<Vec<Arc<CapabilityFact>>> =
    LazyLock::new(|| facts_from_rows(&tables::CONTEXTS_EXPRESSION_STAGE_FACTS, FREEZE));

/// py: `_CLAUSE_CAPABILITY_FACTS`
pub static _CLAUSE_CAPABILITY_FACTS: LazyLock<Vec<Arc<CapabilityFact>>> =
    LazyLock::new(|| facts_from_rows(&tables::CONTEXTS_CLAUSE_CAPABILITY_FACTS, FREEZE));

/// py: `_CAPABILITY_CONTEXT_FACTS`
pub static _CAPABILITY_CONTEXT_FACTS: LazyLock<Vec<Arc<CapabilityFact>>> =
    LazyLock::new(|| concat_facts(&[&_EXPRESSION_STAGE_FACTS, &_CLAUSE_CAPABILITY_FACTS]));

pub const _EXPRESSION_STAGE_SUBJECTS: &[&str] = &[
    "literal_expression",
    "constant_scalar_expression",
    "resolved_row_reference",
    "row_scalar_expression",
    "aggregate_dependent_expression",
    "group_output_reference",
    "unresolved_reference_expression",
];

pub const _EXPRESSION_STAGES: &[&str] = &["CONSTANT", "ROW", "GROUP", "UNKNOWN"];

pub const _CLAUSE_CONTEXTS: &[(&str, &str)] = &[
    ("where", "pre_group_filter"),
    ("group_by", "group_key"),
    ("satisfying", "grouped_result_filter"),
    ("satisfying", "no_group_result_filter"),
    ("order_by", "input_order"),
    ("order_by", "grouped_result_order"),
];

pub const _CLAUSE_STAGES: &[&str] = &["ROW", "GROUP"];

pub const _CLAUSE_RESULTS: &[&str] = &["Bool_when_known", "Bool", "no_result_type_constraint"];

pub const _CLAUSE_SHAPES: &[&str] = &[
    "current_nonaggregate_expression",
    "direct_input_field_or_direct_field_row_let",
    "bounded_result_predicate",
    "bare_selected_output_or_matching_group_key_row_let",
    "aggregate_dependent_expression",
    "non_field_group_key",
    "global_aggregate_postfilter",
    "non_bare_or_unselected_grouped_order_expression",
];

pub const _CLAUSE_SCOPES: &[&str] = &[
    "input_fields_and_row_lets",
    "selected_group_key_and_aggregate_outputs",
    "no_group_aggregate_outputs",
    "unselected_raw_input_fields",
    "grouped_input_or_unselected_outputs",
];

pub const _CLAUSE_ALIAS_POLICIES: &[&str] = &[
    "select_output_aliases_forbidden",
    "selected_output_names_with_matching_aggregate_let_exception",
    "selected_output_names_with_matching_group_key_let_exception",
    "selected_output_aliases_do_not_create_satisfying_scope",
    "selected_output_names_required",
];

/// py: `semantic/capability_contexts.py:1493`
pub fn _expression_stage_complete(key: &CapabilityKey) -> bool {
    is_in(key.subject.as_deref(), _EXPRESSION_STAGE_SUBJECTS)
        && key.operation.as_deref() == Some("observed_stage")
        && key.operands.len() == 1
        && _EXPRESSION_STAGES.contains(&key.operands[0].as_str())
        && key.context.as_deref() == Some("expression")
        && key.dialect.is_none()
        && key.extension.is_none()
}

/// py: `semantic/capability_contexts.py:1505`
pub fn _clause_complete(key: &CapabilityKey) -> bool {
    let in_context = _CLAUSE_CONTEXTS.iter().any(|(subject, context)| {
        key.subject.as_deref() == Some(*subject) && key.context.as_deref() == Some(*context)
    });
    if !in_context
        || key.operation.as_deref() != Some("admit")
        || key.operands.len() != 5
        || key.dialect.is_some()
        || key.extension.is_some()
    {
        return false;
    }
    let [stage, result, shape, scope, alias_policy] =
        [0, 1, 2, 3, 4].map(|i| key.operands[i].as_str());
    _CLAUSE_STAGES.contains(&stage)
        && _CLAUSE_RESULTS.contains(&result)
        && _CLAUSE_SHAPES.contains(&shape)
        && _CLAUSE_SCOPES.contains(&scope)
        && _CLAUSE_ALIAS_POLICIES.contains(&alias_policy)
}

/// py: `semantic/capability_contexts.py:1524`: exact fact inputs and schema completeness for one
/// context key.
pub fn stage_clause_lookup_inputs(
    key: &CapabilityKey,
) -> (
    &'static [Arc<CapabilityFact>],
    bool,
    Option<CapabilityReasonCode>,
) {
    match key.domain {
        CapabilityDomain::ExpressionStage => (
            &_EXPRESSION_STAGE_FACTS,
            _expression_stage_complete(key),
            None,
        ),
        CapabilityDomain::Clause => (&_CLAUSE_CAPABILITY_FACTS, _clause_complete(key), None),
        _ => (&[], false, None),
    }
}
