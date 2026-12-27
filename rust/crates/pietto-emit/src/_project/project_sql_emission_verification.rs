//! Mirror of `pietto._project.project_sql_emission_verification` (`src/pietto/_project/project_sql_emission_verification.py`, 10736 lines; Pietto 191f0eed).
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

use pyvalue::json::Value;
use pyvalue::{PyInt, PyStr};

use pietto_ast::ast_nodes::{
    Ast, Expr, NodeId, NodeKind, SetOperationKind, SetOperationQuantifier,
};
use pietto_plan::_project::project_sql_emission_parameters::{
    self as parameters, PyValue, ValueNode,
};
use pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpression;
use pietto_plan::py::SQLNullOrSQLAnchorOrSQLUnary as Chain;
use pietto_project_core::_project::project_row_equivalence::ProjectRowEquivalenceReason;

use crate::_project::project_sql_emission::{EmissionArtifact, EmissionArtifactBase};
use crate::_project::project_sql_emission_aggregation as grouping;
use crate::_project::project_sql_emission_ast::{
    GeneratedRequirement, OrCompiled, OriginalRequirement, Producer, SQLSymbol, Unit, unit_column,
};
use crate::_project::project_sql_emission_contract::{
    BoundSource, PreparedEmission, ResourceLimits,
};
use crate::_project::project_sql_emission_enums as enums;
use crate::_project::project_sql_emission_joins::{JoinBody, JoinInput, JoinOutput};
use crate::_project::project_sql_emission_nested::{self as nested, CollectColumn, GroupColumn};
use crate::_project::project_sql_emission_rendering::{RenderedSQL, Subject as RenderSubject};
use crate::_project::project_sql_emission_results::PortObject;
use crate::_project::project_sql_emission_rows::ReadCast;
use crate::_project::project_sql_emission_rows::StageColumn;
use crate::_project::project_sql_emission_rows::{
    self as rows, Realization, RowValue, dict, dict_eq,
};
use crate::_project::project_sql_emission_scopes as scopes;
use crate::_project::project_sql_emission_unnest::NestedRead;
use crate::_project::project_sql_emission_windows as windowing;
use crate::py::BoolOrStr;
use crate::py::StageColumnOrNestedRead as ReadColumn;
use indexmap::IndexMap;
use pietto_plan::_project::project_sql_emission_parameters::{Original, Parameter};
use pietto_plan::_project::project_sql_plan::ProjectSQLPlanRefKind;
use pietto_plan::_project::project_sql_plan::ProjectSQLPort;
use pietto_plan::_project::project_sql_plan::{
    ProjectSQLCapture, ProjectSQLExpressionBlockUse, ProjectSQLSourceBinding,
};
use pietto_plan::_project::project_sql_plan::{ProjectSQLPlan, ProjectSQLPlanRef as Ref, Raised};
use pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpression as E;
use pietto_plan::_project::project_sql_plan_joins::{
    ProjectSQLJoin, ProjectSQLJoinInput, ProjectSQLJoinPort, ProjectSQLRelationshipMatch,
};
use pietto_plan::_project::project_sql_plan_nested::ProjectSQLUnnest;
use pietto_plan::_project::project_sql_plan_results::{
    ProjectSQLOrder, ProjectSQLOrderItem, ProjectSQLResultLimit, ProjectSQLResultPort,
    ProjectSQLResultPortRole,
};
use pietto_plan::_project::project_sql_plan_rewrites::{
    ProjectSQLRewrite, ProjectSQLRewriteRule, check_project_sql_rewrite,
};
use pietto_plan::_project::project_sql_plan_sets::{
    ProjectSQLSetBody, ProjectSQLSetColumn, ProjectSQLSetInput, ProjectSQLSetOperand,
};
use pietto_plan::_project::project_sql_plan_values::{
    ProjectSQLValuesBody, ProjectSQLValuesColumn,
};
use pietto_plan::_project::project_sql_plan_windows::ProjectSQLWindowPolicy;
use pietto_project_core::_project::query_parameters::declared_decimal;
use pietto_sql::sql::mysql_zeros::{Kept, Operand, ZeroTest, range_test, zero_test};
use std::cell::OnceCell;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

mod aggregates;
mod collect;
pub(super) mod decimals;
mod durations;
mod fractions;
mod joins;
mod left_out;
mod literals;
mod names;
mod quantiles;
mod reads;
mod requirements;
mod results;
/// `verify_row_bytes`' nested functions over one token reader (Python's closure state).
mod row_bytes;
mod row_query;
mod scalars;
mod select;
mod sets;
mod stages;
mod tokens;
mod types;
mod values;
mod windows;
mod zones;

use aggregates::readables_of;
pub use aggregates::{
    _aggregate_result_realization, _mysql_guarded_argument, _verify_aggregate_body,
    _verify_aggregate_projection, _verify_body_scope, _verify_helper_carry,
};
pub use collect::{
    _collect_group_problems, _collect_problems, _nested_group_read, _original_collect,
    _same_carried_group, _same_nested_read, _unnest_problems,
};
pub use joins::{
    _join_reads, _verify_join_unit, JoinContext, JoinLateral, JoinReads, joining_node_count,
};
use joins::{
    is_join_port, output_label, output_port_is, output_position, port_collects, producer_group_at,
    reads_past_projection, unit_group_at,
};
pub use literals::{
    _active_specialized_literal, _literal_ports, verify_parameters, verify_row_parameters,
};
pub use reads::{_block_scope_column, _block_scopes, _verify_block_membership};
pub use requirements::{verify_row_generated_requirements, verify_row_requirements};
pub use results::{
    _KNOWN_EXPRESSIONS, _result_carrier, _result_ports, _same_order_expression, _verify_result_body,
};
pub use row_query::{_row_reads, verify_row_query};
use row_query::{ByJoin, DefinitionBlocks, Produced, ensure, listed, origin_port_is, ports_are};
pub use scalars::{
    _civil_cast, _decimal_operand_origin, _float_carrier, _float_literal_value, _int8_widened,
    _mysql_remainder_operands, _null_cast, _operand_children, _order_key, _reads_row,
    _row_realization, _target_checked, _temporal_carrier, _uuid_carrier, _verify_list_operation,
    _verify_row_value, _verify_value, _zero_test, TARGET_CHECKED, resolved_row_realization,
};
use scalars::{_failure_evidence, _verify_repeat, chain_of, same_chain};
pub use select::{verify_requirements, verify_sql_ast, verify_sql_bytes};
pub use sets::{_set_column_realization, _verify_set_unit, resolved_set_column_realization};
use sets::{refs_eq, unit_column_at};
use stages::Expected;
pub(crate) use tokens::same_subject;
pub use tokens::value_spaces;
use values::same_terminals;
pub use values::{_values_column_realization, _verify_function_unit, _verify_values_unit};
pub use windows::{
    _COUNT_LOWER, _COUNT_STORAGE, _COUNT_UPPER, _I64_MAX, _I64_MIN, _MYSQL_FIELD_DISPLAY,
    _PG_INT_BITS, _PG_INT_OF_BITS, _range_thresholds_exact, _verify_window_column,
    _window_frame_expectation, _window_integer_result, _window_parameter_argument,
    _window_result_realization, FrameExpectation, count_leaf, resolved_window_integer_result,
    resolved_window_value_result,
};

/// py: `_project/project_sql_emission_verification.py:128`
/// Equal length and each item `is` its pair: for the plan and emission types, whose `==` is
/// Python identity.
pub fn _same<T: PartialEq>(actual: &[T], expected: &[T]) -> bool {
    let _frame = crate::frames::enter("_same");
    if actual.len() == expected.len() {
        crate::frames::peak(&["<genexpr>"]);
    }
    actual == expected
}

/// `actual == expected` of a result body's tuple against the plan's own objects; `project`
/// reads an element's plan object (None on the compiled path, which equals no plan object).
fn _same_project<A, T: PartialEq>(
    actual: &[A],
    expected: &[Arc<T>],
    project: impl Fn(&A) -> Option<&Arc<T>>,
) -> bool {
    actual.len() == expected.len()
        && (actual.iter().zip(expected)).all(|(a, b)| project(a).is_some_and(|a| a == b))
}

/// `actual is expected` of two optional objects.
fn is<T>(actual: &Option<Arc<T>>, expected: &Option<Arc<T>>) -> bool {
    match (actual, expected) {
        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
        (a, b) => a.is_none() && b.is_none(),
    }
}

/// Whether `request` was prepared over `ast` and still holds the verification its retained
/// report, source map, assessment and layout were derived from (D-l5fp-emit1-1).
pub fn bound(ast: &Ast, request: &PreparedEmission) -> bool {
    let checked = &request.verification;
    std::ptr::eq(ast, &*request.arena)
        && Arc::ptr_eq(&request.report.source_verification, checked)
        && Arc::ptr_eq(&request.source_map.source_verification, checked)
        && Arc::ptr_eq(&request.assessment.source_verification, checked)
        && Arc::ptr_eq(&request.layout.verification, checked)
}

/// py: `_project/project_sql_emission_verification.py:136`
/// Whether a prepared request still corresponds to its retained plan verification, reports,
/// layout and bound sources. `Err` is an exception a plan verifier raises (Python lets it
/// propagate). Python first compares every field with the `_accepted` snapshot taken at
/// construction; here the request must be bound to `ast` and every retained derivation to the
/// request's verification, so a grafted request never reads one project's nodes in another's
/// arena.
#[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
pub fn prepared_current(ast: &Ast, request: &PreparedEmission) -> Result<bool, Raised> {
    if !bound(ast, request) {
        return Ok(false);
    }
    let check = || match _prepared_current(ast, request) {
        Ok(true) => Ok(()),
        found => Err(found),
    };
    (request.proven)
        .once("project_sql_emission_verification.prepared_current", check)
        .map_or_else(|found| found, |()| Ok(true))
}

#[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
fn _prepared_current(ast: &Ast, request: &PreparedEmission) -> Result<bool, Raised> {
    use pietto_plan::_project::project_sql_plan_requirements::verify_project_sql_requirement_report;
    use pietto_plan::_project::project_sql_plan_source_maps::verify_project_sql_source_map;
    use pietto_plan::_project::project_sql_plan_target_assessment::verify_project_sql_target_assessment;
    use pietto_plan::_project::project_sql_plan_verification::verify_project_sql_plan;
    use pietto_plan::py::ProjectSQLPlanOrProjectSQLPlanUnavailable as Plan;
    let checked = &request.verification;
    if !matches!(checked.plan, Plan::ProjectSQLPlan(_))
        || !verify_project_sql_plan(
            ast,
            &checked.plan,
            &checked.completed,
            &checked.analysis_bundle,
            &checked.selected_owner,
            checked.literal_policy,
            checked.envelope.as_ref(),
        )?
        .verified()
    {
        return Ok(false);
    }
    if !verify_project_sql_requirement_report(ast, &request.report.report, checked)?.verified()
        || !Arc::ptr_eq(&request.report.source_verification, checked)
    {
        return Ok(false);
    }
    if !verify_project_sql_source_map(ast, &request.source_map.source_map, checked)?.verified()
        || !Arc::ptr_eq(&request.source_map.source_verification, checked)
    {
        return Ok(false);
    }
    if !verify_project_sql_target_assessment(
        ast,
        &request.assessment.assessment,
        checked,
        &request.target_request,
    )?
    .verified()
        || !Arc::ptr_eq(&request.assessment.source_verification, checked)
    {
        return Ok(false);
    }
    if !scopes::verify_emission_layout(ast, &request.layout, checked) {
        return Ok(false);
    }
    Ok(retained_sources(ast, request).is_some())
}

#[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
fn checked_limits(request: &PreparedEmission) -> Check<ResourceLimits> {
    ResourceLimits::for_server(&request.family)
        .checked(&request.premises)
        .ok_or("ValueError")
}

/// Check the original bindings without rerunning selector resolution or Decimal inference.
/// Missing or unreadable evidence invalidates the request just like a stale identity.
#[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
fn retained_sources(ast: &Ast, request: &PreparedEmission) -> Option<()> {
    use crate::_project::project_sql_emission_contract::{
        MAX_INPUT_BYTES, PremiseScope, canonical, get_member, is_str, read_contract, site_block,
    };
    use pietto_project_core::_project::model::ProjectSymbolKind;
    use pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence;
    use pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockEntry as Entry;
    let checked = &request.verification;
    // Decode only the accepted input, with the same depth, duplicate-key and finite
    // number checks as preparation. The serializer consumes its canonical form.
    if request.accepted_bytes.len() > MAX_INPUT_BYTES as usize {
        return None;
    }
    let (document, normalized) = read_contract(&request.accepted_bytes).ok()?;
    if normalized != request.normalized_bytes
        || !matches!(&document, Value::Object(items) if items.len() == 4)
        || !is_str(
            get_member(&document, "format")?,
            "pietto.emission-contract.v1",
        )
    {
        return None;
    }
    let Value::Array(descriptions) = get_member(&document, "sources")? else {
        return None;
    };
    if descriptions.len() != request.sources.len() {
        return None;
    }
    let root = checked.analysis_bundle.root();
    let same_source = |raw: &Value, owner: &Arc<ProjectDeclarationOccurrence>| {
        let identity = &owner.identity;
        Some(
            matches!(raw, Value::Object(items) if items.len() == 3)
                && identity.declaration_kind == ProjectSymbolKind::Source
                && is_str(get_member(raw, "kind")?, "source")
                && matches!(get_member(raw, "module")?, Value::Str(path) if path == &identity.module_path)
                && is_str(get_member(raw, "name")?, &identity.declared_name)
                && root.owners.iter().any(|item| Arc::ptr_eq(item, owner)),
        )
    };
    let same_ref = |raw: &Value, reference: &Ref| {
        Some(
            matches!(raw, Value::Object(items) if items.len() == 2)
                && is_str(get_member(raw, "kind")?, reference.kind.value())
                && get_member(raw, "position")? == &Value::Int(PyInt::from(reference.position)),
        )
    };
    // Binding visits the environment before source-local declarations. All these
    // values are retained for publication, including non-resource premises.
    let mut bound = request.premises.iter().enumerate();
    let mut limits = ResourceLimits::for_server(&request.family);
    let mut check_premises =
        |raw: &Value, enclosing: Option<&Arc<ProjectDeclarationOccurrence>>| {
            let Value::Array(items) = raw else {
                return None;
            };
            for item in items {
                let (position, premise) = bound.next()?;
                let scope = get_member(item, "scope")?;
                let value = get_member(item, "value")?;
                if !matches!(item, Value::Object(fields) if fields.len() == 3)
                    || premise.position != position as i64
                    || !is_str(get_member(item, "key")?, &premise.key)
                    || canonical(value).ok()? != premise.value
                {
                    return None;
                }
                let matches_scope = match &premise.scope {
                    PremiseScope::Statement => is_str(scope, "statement"),
                    PremiseScope::Source(owner) if is_str(scope, "source") => {
                        Arc::ptr_eq(enclosing?, owner)
                    }
                    PremiseScope::Source(owner) => {
                        matches!(scope, Value::Object(fields) if fields.len() == 2)
                            && is_str(get_member(scope, "kind")?, "source")
                            && same_source(get_member(scope, "selector")?, owner)?
                    }
                    PremiseScope::Expression(owner, site) => {
                        matches!(scope, Value::Object(fields) if fields.len() == 4)
                            && is_str(get_member(scope, "kind")?, "expression")
                            && same_source(get_member(scope, "source")?, owner)?
                            && same_ref(get_member(scope, "site")?, site.r#ref())?
                            && same_ref(get_member(scope, "context")?, &site_block(site))?
                    }
                    PremiseScope::CompiledSource(_) | PremiseScope::CompiledExpression(..) => false,
                };
                if !matches_scope {
                    return None;
                }
                if premise.key == "resource_limits" {
                    if !matches!(premise.scope, PremiseScope::Statement) {
                        return None;
                    }
                    limits.lower(value)?;
                }
            }
            Some(())
        };
    check_premises(get_member(&document, "environment")?, None)?;
    for (source, description) in request.sources.iter().zip(descriptions) {
        let owner = source.owner.as_project()?;
        check_premises(get_member(description, "premises")?, Some(owner))?;
        let selector = get_member(description, "selector")?;
        let relation = get_member(description, "relation")?;
        let Value::Array(field_descriptions) = get_member(description, "fields")? else {
            return None;
        };
        if !matches!(description, Value::Object(items) if items.len() == 5)
            || !is_str(get_member(description, "scan")?, "relation_rows")
            || source.selector != canonical(selector).ok()?
            || !same_source(selector, owner)?
            || !matches!(relation, Value::Object(items) if items.len() == 2)
            || !is_str(get_member(relation, "namespace")?, &source.namespace)
            || !is_str(get_member(relation, "name")?, &source.name)
            || source.fields.len() != field_descriptions.len()
        {
            return None;
        }
        let entries = root.find_owner(owner);
        let [Entry::ProjectIRReusedEffectiveOutput(entry)] = &entries[..] else {
            return None;
        };
        let fields = &entry.active_properties.relational.fields;
        for (field, field_description) in source.fields.iter().zip(field_descriptions) {
            if !matches!(field_description, Value::Object(items) if items.len() == 4)
                || get_member(field_description, "ordinal")?
                    != &Value::Int(PyInt::from(field.ordinal))
                || !is_str(get_member(field_description, "name")?, &field.name)
                || !is_str(get_member(field_description, "column")?, &field.column)
                || canonical(get_member(field_description, "representation")?).ok()?
                    != field.representation
            {
                return None;
            }
            let retained = fields.get(usize::try_from(field.ordinal).ok()?)?;
            if !field.field.is(retained) || field.name != retained.evidence.name {
                return None;
            }
            if let Some(resolution) = &field.resolution {
                let types = &checked
                    .completed
                    .semantic_result
                    .module_type_source_resolutions;
                if !types.as_ref().is_some_and(|types| {
                    types.environments.iter().any(|env| {
                        env.type_resolutions
                            .iter()
                            .any(|value| Arc::ptr_eq(resolution, value))
                    })
                }) {
                    return None;
                }
            }
            if let Some(decimal) = &field.decimal {
                // This is correspondence to the retained checked argument values, not
                // creation/validation of a Pietto Decimal semantic fact.
                let expression = field.decimal_expression?;
                if expression.raw().index() >= ast.len()
                    || ast.cast(expression.raw()) != Some(expression)
                {
                    return None;
                }
                let arguments = &ast.get(expression).arguments;
                let values: Vec<Option<i128>> = arguments
                    .iter()
                    .map(|argument| match ast.get(*argument).value {
                        pietto_ast::ast_nodes::Expr::LiteralExpr(literal) => {
                            match &ast.get(literal).value {
                                pietto_ast::ast_nodes::LiteralValue::Int(n) => {
                                    n.decimal_unlimited().parse().ok()
                                }
                                pietto_ast::ast_nodes::LiteralValue::Bool(b) => Some((*b).into()),
                                _ => None,
                            }
                        }
                        _ => None,
                    })
                    .collect();
                if values != [Some(decimal.precision.into()), Some(decimal.scale.into())] {
                    return None;
                }
            }
        }
    }
    bound.next().is_none().then_some(())
}

/// py: `_project/project_sql_emission_verification.py:263`
/// A guarded scope's refusal is its `GuardPreparationError`, a `ValueError` to every caller here.
pub fn _structural_blockers(
    ast: &Ast,
    request: &Arc<PreparedEmission>,
    guarded: Option<&dyn crate::ports::GuardPort>,
) -> Check<Vec<Arc<crate::_project::project_sql_emission_contract::Blocker>>> {
    let _frame = crate::frames::enter("_structural_blockers");
    match guarded {
        None => {
            #[cfg(feature = "forge-hooks")]
            if let Some(replaced) = crate::_project::forge_hooks::hook::<
                fn(
                    &Ast,
                    &Arc<PreparedEmission>,
                    Option<&dyn Fn(&PreparedEmission)>,
                )
                    -> Vec<Arc<crate::_project::project_sql_emission_contract::Blocker>>,
            >("verification.emission_blockers")
            {
                return Ok(replaced(ast, request, None));
            }
            Ok(crate::_project::project_sql_emission_ast::emission_blockers(ast, request, None))
        }
        Some(scope) => scope
            .structural_blockers(ast, request)
            .map_err(|_| "ValueError"),
    }
}

/// The byte verifiers' token reader (Python's `take` closure over `events`, `offset`, `data`,
/// `subjects` and `quote`): each event must own exactly the next bytes, with its source-map
/// origins and, for an identifier, the quoted spelling of `expected`.
/// The tokens from the first one of a value on.
#[derive(Clone)]
pub(crate) struct OpenDecimal<'a>(
    std::slice::Iter<'a, Arc<crate::_project::project_sql_emission_rendering::RenderingEvent>>,
);

pub(crate) struct Tokens<'a> {
    data: &'a [u8],
    events:
        std::slice::Iter<'a, Arc<crate::_project::project_sql_emission_rendering::RenderingEvent>>,
    pub(crate) offset: i64,
    subjects: &'a IndexMap<
        pietto_plan::py::ProjectSQLPlanScopeOrProjectSQLPlanRef,
        Arc<pietto_plan::_project::project_sql_plan_source_maps::ProjectSQLMappedSubject>,
    >,
    quote: char,
    /// The range of each `value_space` token.
    spaces: Vec<(i64, i64)>,
    /// `semantic_ranges`: (role, subject, start, end) of each closed expression.
    pub(crate) semantic_ranges: Vec<(&'static str, RenderSubject, i64, i64)>,
}

/// py: `_project/project_sql_emission_verification.py:1134`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct EmissionVerification {
    pub issues: Vec<String>,
}
impl EmissionVerification {
    /// py: line 1138
    pub fn verified(&self) -> bool {
        self.issues.is_empty()
    }
}

/// py: `_project/project_sql_emission_verification.py:1142`: this legacy result never turns
/// pending guard work into VERIFIED authority.
pub fn verify_project_sql_emission(
    artifact: &Arc<dyn EmissionArtifact>,
    request: &Arc<PreparedEmission>,
) -> EmissionVerification {
    let _frame = crate::frames::enter("verify_project_sql_emission");
    EmissionVerification {
        issues: _verify_emission_structure(artifact, request, None)
            .into_iter()
            .map(str::to_owned)
            .collect(),
    }
}

/// The rewritten forms that the emission verifier admits (Phase88 88A): a rule and the plan
/// kind of its site. R1 rewrites a `not in` expression (`row_bytes`' `guarded_not_in`); R3
/// drops a DISTINCT (`row_bytes`' `result_select`).
pub const REWRITTEN_FORMS: &[(ProjectSQLRewriteRule, ProjectSQLPlanRefKind)] = &[
    (ProjectSQLRewriteRule::R1, ProjectSQLPlanRefKind::Expression),
    (ProjectSQLRewriteRule::R3, ProjectSQLPlanRefKind::Distinct),
];

/// The rewritten-site role's law: `rule`'s rewritten form is admitted at a site of `kind`.
pub fn _rewritten_form_admitted(rule: ProjectSQLRewriteRule, kind: ProjectSQLPlanRefKind) -> bool {
    REWRITTEN_FORMS.contains(&(rule, kind))
}

/// The rewritten-site role (Phase88 88A): a rewritten statement's records pass the independent
/// check again against the request's plan, and each names a form that the verifier admits at
/// its site. A request without records is verified as the default emission is.
pub fn verify_rewritten_sites(
    ast: &Ast,
    request: &PreparedEmission,
    rewrite: &ProjectSQLRewrite,
) -> bool {
    let Ok(plan) = request.plan() else {
        return false;
    };
    check_project_sql_rewrite(ast, &plan, rewrite).is_ok()
        && rewrite.records.iter().all(|record| {
            record
                .site()
                .is_some_and(|site| _rewritten_form_admitted(record.rule, site.kind))
        })
}

/// py: `_project/project_sql_emission_verification.py:1147`
/// shortcut: a `CompiledPreparedEmission` request (lane compiled's `verify_compiled_emission`)
/// is not accepted here yet. A `GuardedArtifact` reads as unaccepted here: its only caller, exec's
/// guard preparation, accepts it against its own scope and passes its fields to
/// `_verify_base_structure`.
pub fn _verify_emission_structure(
    artifact: &Arc<dyn EmissionArtifact>,
    request: &Arc<PreparedEmission>,
    guarded: Option<&dyn crate::ports::GuardPort>,
) -> Vec<&'static str> {
    let _frame = crate::frames::enter("_verify_emission_structure");
    _verify_base_structure(artifact.base(), request, guarded)
}

/// `_verify_emission_structure` over the fields of an exact `EmissionArtifact` (`None`: another
/// class), for a caller that holds the artifact by reference (exec's `ExecArtifactPort::inspect`).
pub fn _verify_base_structure(
    base: Option<&crate::_project::project_sql_emission::EmissionArtifactBase>,
    request: &Arc<PreparedEmission>,
    guarded: Option<&dyn crate::ports::GuardPort>,
) -> Vec<&'static str> {
    let Some(base) = base else {
        // Not accepted: Python's AttributeError on a foreign object's fields ends the same.
        return vec!["plan_ast_correspondence", "artifact_structure"];
    };
    // The mark is of the ordinary profile: the recovery profile refuses more of the same artifact.
    let whole = guarded.is_some()
        || !Arc::ptr_eq(&base.request, request)
        || super::project_sql_emission_rows::another_profile();
    // Test seam: what a replaced function lets through says nothing of the artifact.
    #[cfg(feature = "forge-hooks")]
    let whole = whole || crate::_project::forge_hooks::patched();
    if whole {
        return _base_issues(base, request, guarded);
    }
    let check = || match _base_issues(base, request, None) {
        issues if issues.is_empty() => Ok(()),
        issues => Err(issues),
    };
    (base.proven)
        .once(
            "project_sql_emission_verification._verify_base_structure",
            check,
        )
        .err()
        .unwrap_or_default()
}

fn _base_issues(
    base: &crate::_project::project_sql_emission::EmissionArtifactBase,
    request: &Arc<PreparedEmission>,
    guarded: Option<&dyn crate::ports::GuardPort>,
) -> Vec<&'static str> {
    use crate::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery as Q;
    let mut issues = Vec::new();
    let ast = &*base.arena;
    let rows_query = matches!(base.ast, Q::SQLRowQuery(_) | Q::SQLJoinQuery(_));
    let checked = (|| -> Check<()> {
        if !Arc::ptr_eq(&base.request, request)
            || !(if rows_query {
                verify_row_query(ast, request, &base.ast, guarded)
            } else {
                verify_sql_ast(ast, request, &base.ast, guarded)
            })
        {
            issues.push("plan_ast_correspondence");
        }
        if !(if rows_query {
            verify_row_bytes(ast, &base.ast, &base.rendered)?
        } else {
            verify_sql_bytes(ast, &base.ast, &base.rendered)?
        }) {
            issues.push("sql_bytes_or_ranges");
        }
        if !(if rows_query {
            verify_row_requirements(
                ast,
                request,
                &base.ast,
                &base.original_requirements,
                &base.generated_requirements,
            )?
        } else {
            verify_requirements(
                ast,
                request,
                &base.ast,
                &base.original_requirements,
                &base.generated_requirements,
            )?
        }) {
            issues.push("requirement_denominators");
        }
        if !(if rows_query {
            verify_row_parameters(base)?
        } else {
            verify_parameters(base)?
        }) {
            issues.push("fixed_value_or_parameter_correspondence");
        }
        if let Some(rewrite) = &request.rewrite
            && !verify_rewritten_sites(ast, request, rewrite)
        {
            issues.push("rewritten_site_correspondence");
        }
        // Accepted bytes are retained, not reopened; semantic target changes invalidate this
        // product even when a query's spelling is unchanged.
        use crate::_project::project_sql_emission_contract::retained_json;
        use crate::_project::project_sqlite_emission::member_get;
        let document = retained_json(&request.normalized_bytes).ok_or("ValueError")?;
        let target = member_get(&document, "target").ok_or("KeyError")?;
        let text = |key: &str| match member_get(target, key) {
            Some(pyvalue::json::Value::Str(text)) => text.as_str().map(str::to_owned),
            _ => None,
        };
        if !matches!(target, pyvalue::json::Value::Object(items) if items.len() == 2)
            || text("family").as_deref() != Some(request.family.as_str())
            || text("release").as_deref() != Some(request.release.as_str())
        {
            issues.push("target_input_binding");
        }
        Ok(())
    })();
    if checked.is_err() {
        issues.push("artifact_structure");
    }
    issues
}

/// py: `_project/project_sql_emission_verification.py:2275`
/// Independent field-by-field image of one scan column; identity is not reused.
pub fn _same_column_image(actual: &StageColumn, expected: &StageColumn) -> bool {
    let scope = match (&actual.scope, &expected.scope) {
        (Some(a), Some(b)) => {
            Arc::ptr_eq(a, b)
                || a.position == b.position && a.name == b.name && a.binding == b.binding
        }
        (a, b) => a.is_none() && b.is_none(),
    };
    (actual.position, &actual.name) == (expected.position, &expected.name)
        && actual.terminal == expected.terminal
        && is(&actual.field, &expected.field)
        && actual.source_port == expected.source_port
        && is(&actual.literal, &expected.literal)
        && scope
        && is(&actual.window, &expected.window)
        && match (&actual.mean, &expected.mean) {
            (Some(actual), Some(expected)) => _same_realization(actual, expected),
            (actual, expected) => actual.is_none() && expected.is_none(),
        }
        && _same_origin(actual.aggregate.as_deref(), expected.aggregate.as_deref())
}

/// py: `_project/project_sql_emission_verification.py:2298`
/// The same column image and the same realization (`_same_realization` of a missing one is
/// false: Python's `type(None) is Realization` fails, or `None.tag` raises and is caught).
pub fn _same_read(actual: &StageColumn, expected: &StageColumn) -> bool {
    _same_column_image(actual, expected)
        && match (&actual.realization, &expected.realization) {
            (Some(a), Some(b)) => _same_realization(a, b),
            _ => false,
        }
}

/// A key of GROUP BY or DISTINCT as the statement shows it: with the binary COLLATE, which a Text
/// takes where its own collation orders in another way.
fn _shown_key(family: &str, realization: &Arc<Realization>) -> Arc<Realization> {
    let (binary, target): (&[&str], _) = match family {
        "postgres" => (&["C", "POSIX", "ucs_basic", "pg_c_utf8"], "C"),
        "mysql" => (&["utf8mb4_0900_bin"], "utf8mb4_0900_bin"),
        _ => return realization.clone(),
    };
    let own = match realization.domain.get("collation") {
        Some(Value::Str(name)) => !name.as_str().is_some_and(|name| binary.contains(&name)),
        _ => false,
    };
    let mut shown = (**realization).clone();
    if realization.tag == "Text" && own {
        for (key, value) in [("collation", target), ("padding", "NO PAD")] {
            (shown.domain).insert(key.to_owned(), Value::Str(PyStr::from(value)));
        }
    }
    Arc::new(shown)
}

/// py: `_project/project_sql_emission_verification.py:2304`
pub fn _same_group_read(actual: &StageColumn, expected: &StageColumn) -> bool {
    _same_column_image(actual, expected)
        && actual.realization.is_none()
        && expected.realization.is_none()
}

/// py: `_project/project_sql_emission_verification.py:2312`
/// One transported value's aggregate provenance, compared structurally.
pub fn _same_origin(
    actual: Option<&grouping::AggregateOrigin>,
    expected: Option<&grouping::AggregateOrigin>,
) -> bool {
    let (Some(actual), Some(expected)) = (actual, expected) else {
        return actual.is_none() && expected.is_none();
    };
    actual.kind == expected.kind
        && actual.aggregation == expected.aggregation
        && actual.result == expected.result
        && _same(&actual.inputs, &expected.inputs)
        && actual.key == expected.key
        && actual.aggregate == expected.aggregate
        && actual.function == expected.function
}

/// Python `int(value)` of a JSON scalar that is a number (bool included); `None` where it
/// raises `TypeError`.
fn py_number(value: &Value) -> Option<i128> {
    match value {
        Value::Bool(b) => Some(i128::from(*b)),
        Value::Int(n) => n.decimal_unlimited().parse().ok(),
        _ => None,
    }
}

/// A dict of JSON values in this insertion order.
fn dict_pairs(pairs: &[(&str, Value)]) -> rows::Dict {
    pairs
        .iter()
        .map(|(key, value)| ((*key).to_owned(), value.clone()))
        .collect()
}

/// `[terminal.ref for terminal in unit.terminals]` (a JOIN unit has none).
fn unit_terminal_refs(unit: &Unit) -> Check<Vec<Arc<Ref>>> {
    let of = |terminals: &[scopes::Terminal]| -> Vec<Arc<Ref>> {
        terminals.iter().map(|t| terminal_ref(t).clone()).collect()
    };
    Ok(match unit {
        Unit::Row(u) => u.terminals.iter().map(|t| t.r#ref().clone()).collect(),
        Unit::Result(u) => u.terminals.iter().map(|t| t.r#ref().clone()).collect(),
        Unit::Set(u) => of(&u.terminals),
        Unit::Values(u) => of(&u.terminals),
        Unit::Join(_) => return Err("AttributeError"),
    })
}

/// `terminal.ref`.
fn terminal_ref(terminal: &scopes::Terminal) -> &Arc<Ref> {
    use crate::_project::project_sql_emission_scopes::Terminal as T;
    match terminal {
        T::ProjectSQLPort(port) => &port.r#ref,
        T::ProjectSQLResultPort(port) => &port.r#ref,
        T::Compiled(_) => panic!("a compiled port where the project path reads a plan ref"),
    }
}

/// `value.realization` of a realized row value (None for a node without one).
fn value_realization(value: &RowValue) -> Option<&Realization> {
    match value {
        RowValue::SQLStageReference(v) => Some(&v.realization),
        RowValue::SQLOperation(v) => Some(&v.realization),
        RowValue::SQLParameterRead(v) => Some(&v.realization),
        RowValue::SQLBlockRead(v) => Some(&v.realization),
        RowValue::SQLCapturedReference(v) => Some(&v.realization),
        RowValue::SQLListOperation(v) => Some(&v.realization),
        _ => None,
    }
}

/// `terminal` as the port object a column's export or output names.
fn terminal_port(terminal: &scopes::Terminal) -> PortObject {
    use crate::_project::project_sql_emission_scopes::Terminal as T;
    match terminal {
        T::ProjectSQLPort(port) => PortObject::Port(port.clone()),
        T::ProjectSQLResultPort(port) => PortObject::Result(port.clone()),
        T::Compiled(port) => PortObject::Compiled(port.clone()),
    }
}

/// py: `_project/project_sql_emission_verification.py:3601`
pub fn _same_realization(actual: &Realization, expected: &Realization) -> bool {
    (actual.tag == expected.tag && actual.nullable == expected.nullable)
        && dict_eq(&actual.storage, &expected.storage)
        && dict_eq(&actual.domain, &expected.domain)
        && actual.proven_int_range == expected.proven_int_range
        && actual.origins == expected.origins
        && actual.binding == expected.binding
        && actual.obligation == expected.obligation
}

/// An exception raised inside `verify_row_query`'s `try` (its message): the caller answers
/// False for every one of them.
pub type Check<T> = Result<T, &'static str>;

/// A key of the verifier's readable scope (Python's `columns` dict): a plan ref, or a ref
/// paired with `"any"` or `"list"` (the tuple keys), by identity.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ReadKey {
    Ref(*const Ref),
    Any(*const Ref),
    List(*const Ref),
}
impl ReadKey {
    pub fn of(reference: &Arc<Ref>) -> Self {
        Self::Ref(Arc::as_ptr(reference))
    }
}

/// A value of the verifier's readable scope.
#[derive(Clone)]
pub enum Readable {
    Column(Arc<StageColumn>),
    Nested(Arc<crate::_project::project_sql_emission_unnest::NestedRead>),
    Block(Arc<_BlockScope>),
    Capture(Arc<_CaptureImage>),
    Symbol(Arc<SQLSymbol>),
    List(Arc<rows::SQLListOperation>),
}

/// The verifier's readable scope: Python's `columns` dict (its order is never read).
pub type Readables = HashMap<ReadKey, Readable>;

/// Python's `children` (`_operand_children`): each parent's ordered operand refs.
pub type Children = IndexMap<*const Ref, Vec<Arc<Ref>>>;

/// The verifier's walk state (Python's `state` dict).
#[derive(Default)]
pub struct State {
    pub expressions: Vec<ProjectSQLExpression>,
    pub value_nodes: Vec<ValueNode>,
    pub nodes: i64,
    pub symbols: Vec<Arc<SQLSymbol>>,
    pub block_reads: Vec<Arc<ProjectSQLExpressionBlockUse>>,
    pub repeated: OnceCell<HashSet<NodeId>>,
}
impl State {
    /// `check` of what the SQL writes again: the inventory counts the first writing alone.
    pub fn again<T>(&mut self, check: impl FnOnce(&mut Self) -> Check<T>) -> Check<T> {
        let counted = (
            self.expressions.len(),
            self.value_nodes.len(),
            self.nodes,
            self.symbols.len(),
            self.block_reads.len(),
        );
        let result = check(self)?;
        self.expressions.truncate(counted.0);
        self.value_nodes.truncate(counted.1);
        self.nodes = counted.2;
        self.symbols.truncate(counted.3);
        self.block_reads.truncate(counted.4);
        Ok(result)
    }
}

/// py: `_project/project_sql_emission_verification.py:3614`
/// `producer` is the bound source when `source` is set, else the producer's terminal unit.
pub struct _BlockScope {
    pub r#use: Arc<ProjectSQLExpressionBlockUse>,
    pub producer: Producer,
    pub source: Option<Arc<ProjectSQLSourceBinding>>,
    /// The bodies of a capturing let at each further writing of its read.
    pub again: Vec<Producer>,
}
impl _BlockScope {
    pub fn produces(&self, producer: &Producer) -> bool {
        self.producer == *producer || self.again.contains(producer)
    }
}
impl std::fmt::Debug for _BlockScope {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "_BlockScope({})", self.r#use.r#ref.position)
    }
}
impl PartialEq for _BlockScope {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for _BlockScope {}
impl std::hash::Hash for _BlockScope {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_emission_verification.py:3622`: an inline let body: a stage or
/// result body with no unit name that is not final.
pub fn _inline_body(unit: &crate::_project::project_sql_emission_ast::Unit) -> bool {
    use crate::_project::project_sql_emission_ast::Unit;
    match unit {
        Unit::Row(body) => body.symbol.is_none() && !body.r#final,
        Unit::Result(body) => body.symbol.is_none() && !body.r#final,
        _ => false,
    }
}

/// py: `_project/project_sql_emission_verification.py:3632`: the lets with capture lines, by
/// identity.
pub fn _captured_lets(plan: &ProjectSQLPlan) -> HashSet<*const Ref> {
    plan.captures
        .iter()
        .map(|capture| Arc::as_ptr(&capture.inner))
        .collect()
}

/// py: `_project/project_sql_emission_verification.py:3637`: the inline body one inline body
/// scans, or None.
pub fn _inline_reads(
    unit: &crate::_project::project_sql_emission_ast::Unit,
) -> Option<Arc<crate::_project::project_sql_emission_ast::RowBody>> {
    use crate::_project::project_sql_emission_ast::{Scan, Unit};
    let body = match unit {
        Unit::Row(row) => match &row.scan {
            Scan::Stage(scan) => &scan.body,
            Scan::Result(scan) => &scan.body,
            _ => return None,
        },
        Unit::Result(result) => &result.scan.body,
        _ => panic!("AttributeError: this unit has no scan"),
    };
    _inline_body(&Unit::Row(body.clone())).then(|| body.clone())
}

/// py: `_project/project_sql_emission_verification.py:3646`
pub struct _CaptureImage {
    pub capture: Arc<ProjectSQLCapture>,
    pub alias: Arc<SQLSymbol>,
    pub reads: Vec<Readable>,
}
impl std::fmt::Debug for _CaptureImage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "_CaptureImage({})", self.capture.r#ref.position)
    }
}
impl PartialEq for _CaptureImage {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for _CaptureImage {}
impl std::hash::Hash for _CaptureImage {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// `len(unit.columns)`.
fn unit_len(unit: &Unit) -> usize {
    match unit {
        Unit::Row(u) => u.columns.len(),
        Unit::Result(u) => u.columns.len(),
        Unit::Join(u) => u.columns.len(),
        Unit::Set(u) => u.columns.len(),
        Unit::Values(u) => u.columns.len(),
    }
}

/// `unit.columns[position].label` of a named producer (IndexError past the end).
fn unit_label(unit: &Unit, position: usize) -> Check<String> {
    use crate::_project::project_sql_emission_ast::RowColumn as C;
    use crate::py::ResultColumnOrResultGroupColumn as R;
    Ok(match unit {
        Unit::Row(u) => match u.columns.get(position).ok_or("IndexError")? {
            C::Carry(c) => c.label.clone(),
            C::Value(c) => c.label.clone(),
            C::AggregateKey(c) => c.label.clone(),
            C::AggregateProjection(c) => c.label.clone(),
            C::AggregateValue(c) => c.label.clone(),
            C::Window(c) => c.label.clone(),
            C::WindowProjection(c) => c.label.clone(),
            C::Collect(c) => c.label.clone(),
            C::ResultGroup(c) => c.label.clone(),
        },
        Unit::Result(u) => match u.columns.get(position).ok_or("IndexError")? {
            R::ResultColumn(c) => c.label.clone(),
            R::ResultGroupColumn(c) => c.label.clone(),
        },
        Unit::Set(u) => u.columns.get(position).ok_or("IndexError")?.label.clone(),
        Unit::Values(u) => u.columns.get(position).ok_or("IndexError")?.label.clone(),
        Unit::Join(_) => return Err("AttributeError"),
    })
}

/// `getattr(expression, "use", None)`.
fn expression_use(expression: &ProjectSQLExpression) -> Option<&Arc<Ref>> {
    match expression {
        E::ProjectSQLRelationExists(e) => Some(&e.r#use),
        E::ProjectSQLRelationScalar(e) => Some(&e.r#use),
        E::ProjectSQLRelationMembership(e) => Some(&e.r#use),
        E::ProjectSQLAny(e) => Some(&e.r#use),
        E::ProjectSQLAnyReference(e) => e.r#use.as_ref(),
        _ => None,
    }
}

/// `expression.port` of a stage reference node (None for any other kind).
fn reference_port(expression: &ProjectSQLExpression) -> Option<&Arc<Ref>> {
    match expression {
        E::ProjectSQLReference(e) => Some(&e.port),
        E::ProjectSQLJoinedReference(e) => Some(&e.port),
        E::ProjectSQLMatchReference(e) => Some(&e.port),
        E::ProjectSQLResultReference(e) => Some(&e.port),
        E::ProjectSQLWindowReference(e) => Some(&e.port),
        _ => None,
    }
}

/// `a is b` of two plan ports.
fn same_port(a: &PortObject, b: &PortObject) -> bool {
    match (a, b) {
        (PortObject::Port(a), PortObject::Port(b)) => Arc::ptr_eq(a, b),
        (PortObject::Result(a), PortObject::Result(b)) => Arc::ptr_eq(a, b),
        (PortObject::Join(a), PortObject::Join(b)) => Arc::ptr_eq(a, b),
        (PortObject::Stage(a), PortObject::Stage(b)) => Arc::ptr_eq(a, b),
        _ => false,
    }
}

/// `verify_row_query`'s plan indexes (its closures' variables). `produced` and `by_join` grow
/// in its loop, so each method takes them.
struct RowCheck<'a> {
    ast: &'a Ast,
    request: &'a Arc<PreparedEmission>,
    plan: Arc<ProjectSQLPlan>,
    join: JoinContext<'a>,
    lets: HashMap<
        Arc<Ref>,
        Arc<pietto_plan::_project::project_sql_plan_expressions::ProjectSQLLetValue>,
    >,
    filters: HashMap<
        Arc<Ref>,
        Arc<pietto_plan::_project::project_sql_plan_expressions::ProjectSQLFilter>,
    >,
    projections:
        HashMap<Arc<Ref>, Vec<Arc<pietto_plan::_project::project_sql_plan::ProjectSQLProjection>>>,
    stages: IndexMap<
        Arc<Ref>,
        Arc<pietto_plan::_project::project_sql_plan_aggregation::ProjectSQLAggregation>,
    >,
    aggregate_keys: HashMap<
        Arc<Ref>,
        Vec<Arc<pietto_plan::_project::project_sql_plan_aggregation::ProjectSQLGroupKey>>,
    >,
    aggregate_values: HashMap<
        Arc<Ref>,
        Vec<Arc<pietto_plan::_project::project_sql_plan_aggregation::ProjectSQLAggregate>>,
    >,
    aggregate_projections: HashMap<
        Arc<Ref>,
        Vec<
            Arc<pietto_plan::_project::project_sql_plan_aggregation::ProjectSQLAggregateProjection>,
        >,
    >,
    window_projections: HashMap<
        Arc<Ref>,
        Vec<Arc<pietto_plan::_project::project_sql_plan_windows::ProjectSQLWindowProjection>>,
    >,
    window_blocks: IndexMap<
        Arc<Ref>,
        Vec<Arc<pietto_plan::_project::project_sql_plan_windows::ProjectSQLWindow>>,
    >,
    uses_by_consumer: HashMap<Arc<Ref>, Arc<scopes::ScopeUse>>,
    join_groups: IndexMap<Arc<Ref>, Vec<Arc<ProjectSQLJoin>>>,
    tails:
        HashMap<Arc<Ref>, Arc<pietto_plan::_project::project_sql_plan_joins::ProjectSQLJoinTail>>,
    result_groups: IndexMap<
        Arc<Ref>,
        Vec<Arc<pietto_plan::_project::project_sql_plan_results::ProjectSQLResultBoundary>>,
    >,
    stage_ports: HashMap<
        Arc<Ref>,
        Arc<pietto_plan::_project::project_sql_plan_expressions::ProjectSQLStagePort>,
    >,
    inline: HashSet<*const Ref>,
    inline_blocks: HashMap<Arc<Ref>, DefinitionBlocks>,
}

/// py: `_project/project_sql_emission_verification.py:7427`
/// Independently re-derive every token, range and enclosing expression span.
pub fn verify_row_bytes(
    ast: &Ast,
    query: &crate::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery,
    rendered: &RenderedSQL,
) -> Check<bool> {
    let _frame = crate::frames::enter("verify_row_bytes");
    // Python's `except (AttributeError, TypeError, ValueError, IndexError, KeyError,
    // StopIteration, UnicodeError)`: every raise answers False.
    Ok(row_bytes::verify(ast, query, rendered).unwrap_or(false))
}
