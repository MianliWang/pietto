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

use pyvalue::PyInt;
use pyvalue::json::Value;

use pietto_ast::ast_nodes::{Ast, Expr, NodeKind, SetOperationKind, SetOperationQuantifier};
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
use crate::_project::project_sql_emission_joins::{JoinBody, JoinInput, JoinOutput};
use crate::_project::project_sql_emission_nested::{self as nested, CollectColumn, GroupColumn};
use crate::_project::project_sql_emission_rendering::{RenderedSQL, Subject as RenderSubject};
use crate::_project::project_sql_emission_results::PortObject;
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
use pietto_plan::_project::project_sql_plan_expressions::{
    ProjectSQLExpression as E, ProjectSQLExpressionRole,
};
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
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// py: `_project/project_sql_emission_verification.py:105`
pub const _KNOWN_EXPRESSIONS: &[NodeKind] = &[
    NodeKind::LiteralExpr,
    NodeKind::ParameterRefExpr,
    NodeKind::NameExpr,
    NodeKind::DottedNameExpr,
    NodeKind::CallExpr,
    NodeKind::UnaryExpr,
    NodeKind::ConditionalExpr,
    NodeKind::MembershipExpr,
    NodeKind::CastExpr,
    NodeKind::BinaryExpr,
    NodeKind::ComparisonExpr,
    NodeKind::BetweenExpr,
    NodeKind::IsNullExpr,
    NodeKind::WindowExpr,
    NodeKind::RelationExistsExpr,
    NodeKind::RelationScalarExpr,
    NodeKind::RelationMembershipExpr,
];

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
    use pietto_plan::_project::project_sql_plan_requirements::verify_project_sql_requirement_report;
    use pietto_plan::_project::project_sql_plan_source_maps::verify_project_sql_source_map;
    use pietto_plan::_project::project_sql_plan_target_assessment::verify_project_sql_target_assessment;
    use pietto_plan::_project::project_sql_plan_verification::verify_project_sql_plan;
    use pietto_plan::py::ProjectSQLPlanOrProjectSQLPlanUnavailable as Plan;
    let checked = &request.verification;
    if !bound(ast, request) {
        return Ok(false);
    }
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

/// py: `_project/project_sql_emission_verification.py:271`
pub fn verify_sql_ast(
    ast: &Ast,
    request: &Arc<PreparedEmission>,
    query: &crate::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery,
    _guarded: Option<&dyn crate::ports::GuardPort>,
) -> bool {
    // Python's `except (AttributeError, TypeError, ValueError, IndexError, KeyError)`.
    _verify_sql_ast(ast, request, query, _guarded).unwrap_or(false)
}

/// A projected export's provenance in `verify_sql_ast`: a transported fixed literal, or the
/// source port, field and scan of a column read.
#[derive(Clone)]
enum ColumnProvenance {
    Literal(Arc<parameters::LiteralOrigin>),
    Field(
        Arc<ProjectSQLPort>,
        Arc<crate::_project::project_sql_emission_contract::BoundField>,
        Arc<crate::_project::project_sql_emission_ast::SQLScan>,
    ),
}

/// `a is b` of two literal chains.
fn same_chain(a: &Chain, b: &Chain) -> bool {
    match (a, b) {
        (Chain::SQLNull(a), Chain::SQLNull(b)) => Arc::ptr_eq(a, b),
        (Chain::SQLAnchor(a), Chain::SQLAnchor(b)) => Arc::ptr_eq(a, b),
        (Chain::SQLUnary(a), Chain::SQLUnary(b)) => Arc::ptr_eq(a, b),
        _ => false,
    }
}

/// `origin_port is terminal` of a literal origin's terminal and a definition terminal.
fn origin_is_terminal(port: &parameters::OriginPort, terminal: &scopes::Terminal) -> bool {
    use parameters::OriginPort as O;
    use scopes::Terminal as T;
    match (port, terminal) {
        (O::ProjectSQLPort(a), T::ProjectSQLPort(b)) => Arc::ptr_eq(a, b),
        (O::ProjectSQLResultPort(a), T::ProjectSQLResultPort(b)) => Arc::ptr_eq(a, b),
        _ => false,
    }
}

fn _verify_sql_ast(
    ast: &Ast,
    request: &Arc<PreparedEmission>,
    query: &crate::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery,
    guarded: Option<&dyn crate::ports::GuardPort>,
) -> Check<bool> {
    use crate::_project::project_sql_emission_ast::{SQLCTE, projection_chain_shape, terminal_ref};
    use crate::py::{
        SQLColumnOrSQLLiteralColumn as C, SQLScanOrSQLNamedUse as Scanned,
        SQLSelectOrSQLRowQueryOrSQLJoinQuery as Q,
    };
    use pietto_semantic::semantic::source_connectors::identifier_valid;
    let Q::SQLSelect(select) = query else {
        return Ok(false);
    };
    if !prepared_current(ast, request).map_err(|_| "ValueError")?
        || !Arc::ptr_eq(&select.request, request)
    {
        return Ok(false);
    }
    let plan = request.plan().map_err(|_| "ValueError")?;
    if !projection_chain_shape(ast, &plan)
        || !_structural_blockers(ast, request, guarded)?.is_empty()
    {
        return Ok(false);
    }
    let sources: HashMap<*const Ref, &Arc<ProjectSQLSourceBinding>> = plan
        .sources
        .iter()
        .map(|source| (Arc::as_ptr(&source.r#ref), source))
        .collect();
    let definitions: Vec<&Arc<scopes::ScopeDefinition>> = request
        .layout
        .definitions
        .iter()
        .filter(|d| !sources.contains_key(&Arc::as_ptr(&d.original.r#ref)))
        .collect();
    let last = *definitions.last().ok_or("IndexError")?;
    if select.ctes.len() + 1 != definitions.len()
        || !Arc::ptr_eq(&select.definition, last)
        || !Arc::ptr_eq(&last.original.entry.owner(), &plan.scope.selected_owner)
    {
        return Ok(false);
    }
    let mut available: HashMap<*const Ref, &Arc<SQLCTE>> = HashMap::new();
    let mut provenance: HashMap<*const Ref, ColumnProvenance> = HashMap::new();
    let mut expressions_seen: Vec<ProjectSQLExpression> = Vec::new();
    let mut symbols: Vec<*const SQLSymbol> = Vec::new();
    let mut value_nodes: Vec<ValueNode> = Vec::new();
    let mut nodes = 0usize;
    let bodies: Vec<&Arc<crate::_project::project_sql_emission_ast::SQLSelect>> = select
        .ctes
        .iter()
        .map(|cte| &cte.body)
        .chain(std::iter::once(select))
        .collect();
    for (index, (definition, body)) in definitions.iter().zip(&bodies).enumerate() {
        let r#final = Arc::ptr_eq(body, select);
        if !Arc::ptr_eq(&body.request, request)
            || !Arc::ptr_eq(&body.definition, definition)
            || (!r#final && !body.ctes.is_empty())
        {
            return Ok(false);
        }
        let matches: Vec<_> = request
            .layout
            .uses
            .iter()
            .filter(|u| Arc::ptr_eq(&u.consumer, definition))
            .collect();
        if matches.len() != 1 {
            return Ok(false);
        }
        let binding = matches[0];
        let r#use = binding.original.project();
        let scan = &body.scan;
        let (scan_use, scan_binding, scan_symbol) = match scan {
            Scanned::SQLScan(s) => (&s.r#use, &s.binding, &s.symbol),
            Scanned::SQLNamedUse(s) => (&s.r#use, &s.binding, &s.symbol),
        };
        match sources.get(&Arc::as_ptr(&r#use.producer)) {
            Some(source) => {
                let Scanned::SQLScan(scanned) = scan else {
                    return Ok(false);
                };
                if !Arc::ptr_eq(&scanned.source, source)
                    || !request
                        .sources
                        .iter()
                        .any(|s| Arc::ptr_eq(&scanned.realization, s))
                    || !Arc::ptr_eq(&scanned.realization.owner, &scanned.source.source.owner())
                {
                    return Ok(false);
                }
            }
            None => {
                let Scanned::SQLNamedUse(named) = scan else {
                    return Ok(false);
                };
                if !available
                    .get(&Arc::as_ptr(&r#use.producer))
                    .is_some_and(|cte| Arc::ptr_eq(&named.cte, cte))
                {
                    return Ok(false);
                }
            }
        }
        if !Arc::ptr_eq(scan_use, r#use)
            || !Arc::ptr_eq(scan_binding, binding)
            || scan_symbol.position != 0
            || !scan_symbol.binding.is(&r#use.r#ref)
            || scan_symbol.name != format!("s{}", r#use.r#ref.position)
        {
            return Ok(false);
        }
        symbols.push(Arc::as_ptr(scan_symbol));
        nodes += 2;
        let blocks: Vec<_> = plan
            .blocks
            .iter()
            .filter(|b| Arc::ptr_eq(&b.definition, &definition.original.r#ref))
            .collect();
        if blocks.len() != 1 {
            return Ok(false);
        }
        let projections: Vec<_> = plan
            .projections
            .iter()
            .filter(|p| Arc::ptr_eq(&p.block, &blocks[0].r#ref))
            .collect();
        let exports = &definition.original.exports;
        if body.columns.len() != exports.len() || projections.len() != exports.len() {
            return Ok(false);
        }
        for (position, ((column, projection), export)) in body
            .columns
            .iter()
            .zip(&projections)
            .zip(exports)
            .enumerate()
        {
            let (ordinal, column_scan, column_projection, column_export, label) = match column {
                C::SQLColumn(c) => (c.ordinal, &c.scan, &c.projection, &c.export, &c.label),
                C::SQLLiteralColumn(c) => (c.ordinal, &c.scan, &c.projection, &c.export, &c.label),
            };
            let expected_label = if r#final {
                export.identity.name.clone()
            } else {
                format!("c{position}")
            };
            if ordinal != position as i64
                || column_scan != scan
                || !Arc::ptr_eq(column_projection, projection)
                || !Arc::ptr_eq(column_export, export)
                || *label != expected_label
            {
                return Ok(false);
            }
            let expression = plan
                .expressions
                .get(usize::try_from(projection.expression.position).map_err(|_| "IndexError")?)
                .ok_or("IndexError")?;
            if !Arc::ptr_eq(expression.r#ref(), &projection.expression)
                || !Arc::ptr_eq(&projection.export, &export.r#ref)
                || !projection
                    .input_use
                    .as_ref()
                    .is_some_and(|u| Arc::ptr_eq(u, &r#use.r#ref))
            {
                return Ok(false);
            }
            if let C::SQLLiteralColumn(column) = column
                && let Some(value) = &column.value
            {
                let origin = &column.origin;
                let terminal = definition.terminals.get(position).ok_or("IndexError")?;
                if !same_chain(&origin.value, value)
                    || !matches!(&origin.export, parameters::OriginPort::ProjectSQLPort(p) if Arc::ptr_eq(p, export))
                    || !origin_is_terminal(&origin.terminal, terminal)
                    || projection.source_port.is_some()
                    || projection.input_port.is_some()
                    || column.producer.is_some()
                    || !column.symbol.binding.is(&export.r#ref)
                    || column.symbol.name != column.label
                    || !_verify_value(
                        ast,
                        request,
                        value,
                        expression,
                        &mut expressions_seen,
                        &mut value_nodes,
                    )?
                {
                    return Ok(false);
                }
                if !_literal_ports(ast, origin, &[export]) {
                    return Ok(false);
                }
                if column.symbol.position != position as i64 + 1
                    || !identifier_valid(&column.label, &request.family, r#final, false)
                {
                    return Ok(false);
                }
                symbols.push(Arc::as_ptr(&column.symbol));
                nodes += 2;
                provenance.insert(
                    Arc::as_ptr(&export.r#ref),
                    ColumnProvenance::Literal(origin.clone()),
                );
                continue;
            }
            let pairs: Vec<(usize, &Arc<scopes::TerminalBinding>)> = binding
                .bindings
                .iter()
                .enumerate()
                .filter(|(_, b)| {
                    projection
                        .input_port
                        .as_ref()
                        .is_some_and(|p| Arc::ptr_eq(&b.input_port.r#ref, p))
                })
                .collect();
            if pairs.len() != 1 {
                return Ok(false);
            }
            let (input_position, link) = pairs[0];
            let (canonical, input_port) = (link.canonical.project(), link.input_port.project());
            let (producer_is_link, input_port_ok) = match column {
                C::SQLColumn(c) => (
                    Arc::ptr_eq(&c.producer, link),
                    Arc::ptr_eq(&c.input_port, input_port),
                ),
                C::SQLLiteralColumn(c) => (
                    c.producer.as_ref().is_some_and(|p| Arc::ptr_eq(p, link)),
                    true,
                ),
            };
            if !producer_is_link
                || !input_port_ok
                || !projection
                    .source_port
                    .as_ref()
                    .is_some_and(|p| Arc::ptr_eq(p, &canonical.r#ref))
                || !Arc::ptr_eq(&projection.export, &export.r#ref)
                || !projection
                    .input_use
                    .as_ref()
                    .is_some_and(|u| Arc::ptr_eq(u, &r#use.r#ref))
            {
                return Ok(false);
            }
            if !matches!(expression, E::ProjectSQLReference(_)) {
                return Ok(false);
            }
            expressions_seen.push(expression.clone());
            let column = match column {
                C::SQLLiteralColumn(column) => {
                    let Scanned::SQLNamedUse(named) = scan else {
                        return Ok(false);
                    };
                    let carried = match provenance.get(&Arc::as_ptr(&canonical.r#ref)) {
                        Some(ColumnProvenance::Literal(origin)) => {
                            Arc::ptr_eq(origin, &column.origin)
                        }
                        _ => false,
                    };
                    if column.value.is_some()
                        || !carried
                        || !_literal_ports(ast, &column.origin, &[canonical, input_port, export])
                    {
                        return Ok(false);
                    }
                    let name = &named
                        .cte
                        .columns
                        .get(input_position)
                        .ok_or("IndexError")?
                        .name;
                    let symbol = &column.symbol;
                    if symbol.position != position as i64 + 1
                        || !symbol.binding.is(&input_port.r#ref)
                        || symbol.name != *name
                        || !identifier_valid(name, &request.family, false, false)
                        || !identifier_valid(&column.label, &request.family, r#final, false)
                    {
                        return Ok(false);
                    }
                    symbols.push(Arc::as_ptr(symbol));
                    nodes += 1;
                    provenance.insert(
                        Arc::as_ptr(&export.r#ref),
                        ColumnProvenance::Literal(column.origin.clone()),
                    );
                    continue;
                }
                C::SQLColumn(column) => column,
            };
            let (physical, field, origin, name) = match scan {
                Scanned::SQLScan(scanned) => {
                    let physical = canonical;
                    let fields: Vec<_> = scanned
                        .realization
                        .fields
                        .iter()
                        .filter(|f| Arc::ptr_eq(&f.field, &physical.field))
                        .collect();
                    if fields.len() != 1
                        || !plan.source_ports.iter().any(|p| Arc::ptr_eq(physical, p))
                    {
                        return Ok(false);
                    }
                    (
                        physical.clone(),
                        Arc::clone(fields[0]),
                        Arc::clone(scanned),
                        fields[0].column.clone(),
                    )
                }
                Scanned::SQLNamedUse(named) => {
                    // Python unpacks the recorded triple: a literal there is a TypeError.
                    let ColumnProvenance::Field(physical, field, origin) = provenance
                        .get(&Arc::as_ptr(&canonical.r#ref))
                        .ok_or("KeyError")?
                        .clone()
                    else {
                        return Err("TypeError");
                    };
                    let cte_column = named.cte.columns.get(input_position).ok_or("IndexError")?;
                    if !cte_column.binding.is(terminal_ref(&link.terminal)) {
                        return Ok(false);
                    }
                    (physical, field, origin, cte_column.name.clone())
                }
            };
            if !Arc::ptr_eq(&column.source_port, &physical)
                || !Arc::ptr_eq(&column.source_field, &field)
                || !Arc::ptr_eq(&column.origin, &origin)
            {
                return Ok(false);
            }
            for port in [canonical, input_port, export] {
                let (logical, original_type) = (
                    &port.field.evidence.resolved_type,
                    &field.field.evidence.resolved_type,
                );
                if logical.kind != original_type.kind
                    || logical.name != original_type.name
                    || port.field.effective_nullability != field.field.effective_nullability
                {
                    return Ok(false);
                }
            }
            let expressions: Vec<_> = plan
                .expressions
                .iter()
                .filter(|e| Arc::ptr_eq(e.r#ref(), &projection.expression))
                .collect();
            if expressions.len() != 1 || !matches!(expressions[0], E::ProjectSQLReference(_)) {
                return Ok(false);
            }
            let symbol = &column.symbol;
            if symbol.position != position as i64 + 1
                || !symbol.binding.is(&input_port.r#ref)
                || symbol.name != name
                || !identifier_valid(&name, &request.family, false, false)
                || !identifier_valid(&column.label, &request.family, r#final, false)
            {
                return Ok(false);
            }
            symbols.push(Arc::as_ptr(symbol));
            nodes += 1;
            provenance.insert(
                Arc::as_ptr(&export.r#ref),
                ColumnProvenance::Field(physical, field, origin),
            );
        }
        if !r#final {
            let cte = &select.ctes[index];
            if !Arc::ptr_eq(&cte.definition, definition)
                || cte.symbol.position != index as i64
                || !cte.symbol.binding.is(&definition.original.r#ref)
                || cte.symbol.name != format!("p{index}")
                || cte.columns.len() != exports.len()
            {
                return Ok(false);
            }
            if cte.columns.len() != definition.terminals.len() {
                return Err("ValueError");
            }
            for (i, (symbol, terminal)) in cte.columns.iter().zip(&definition.terminals).enumerate()
            {
                if symbol.position != i as i64
                    || !symbol.binding.is(terminal_ref(terminal))
                    || symbol.name != format!("c{i}")
                {
                    return Ok(false);
                }
            }
            symbols.push(Arc::as_ptr(&cte.symbol));
            symbols.extend(cte.columns.iter().map(Arc::as_ptr));
            nodes += 1;
            available.insert(Arc::as_ptr(&definition.original.r#ref), cte);
        }
    }
    let unique: HashSet<*const SQLSymbol> = symbols.iter().copied().collect();
    if unique.len() != symbols.len()
        || i64::try_from(nodes + value_nodes.len() + symbols.len()).unwrap_or(i64::MAX)
            > checked_limits(request)?.nodes
    {
        return Ok(false);
    }
    let seen: HashSet<*const Ref> = expressions_seen
        .iter()
        .map(|e| Arc::as_ptr(e.r#ref()))
        .collect();
    let all: HashSet<*const Ref> = plan
        .expressions
        .iter()
        .map(|e| Arc::as_ptr(e.r#ref()))
        .collect();
    Ok(expressions_seen.len() == plan.expressions.len()
        && seen == all
        && request
            .verification
            .envelope
            .as_ref()
            .is_some_and(|envelope| Arc::ptr_eq(envelope, &plan.fixed_envelope))
        && request.verification.literal_policy == plan.literal_policy)
}

/// py: `_project/project_sql_emission_verification.py:563`
/// Every port a fixed literal crosses is a non-null builtin field of the literal's own tag.
pub fn _literal_ports(
    ast: &Ast,
    origin: &parameters::LiteralOrigin,
    ports: &[&pietto_plan::_project::project_sql_plan::ProjectSQLPort],
) -> bool {
    use pietto_project_core::_project::model::{
        ProjectResolvedTypeKind, ProjectRowFieldNullability,
    };
    let original = match &origin.value {
        Chain::SQLNull(node) => &node.original,
        Chain::SQLAnchor(node) => &node.original,
        Chain::SQLUnary(node) => &node.original,
    };
    let tag = parameters::tag_of(ast, original);
    ports.iter().all(|port| {
        let resolved = &port.field.evidence.resolved_type;
        resolved.kind == ProjectResolvedTypeKind::Builtin
            && Some(resolved.name.as_str()) == tag
            && port.field.effective_nullability == ProjectRowFieldNullability::NonNull
    })
}

/// py: `_project/project_sql_emission_verification.py:573`
/// Read actual post-aggregate/window filter uses, not retained fact maps: whether `literal` is
/// an expression beneath a SATISFYING or QUALIFY filter of a block the layout defines.
pub fn _active_specialized_literal(
    plan: &ProjectSQLPlan,
    layout: &scopes::EmissionLayout,
    literal: pietto_ast::ast_nodes::Expr,
) -> Result<bool, &'static str> {
    use pietto_plan::py::ProjectSQLExpressionSiteOrProjectSQLJoinedSiteEtceee0e2 as Site;
    let definitions: HashSet<*const Ref> = (layout.definitions.iter())
        .map(|definition| Arc::as_ptr(&definition.original.r#ref))
        .collect();
    let blocks: HashSet<*const Ref> = (plan.blocks.iter())
        .filter(|block| definitions.contains(&Arc::as_ptr(&block.definition)))
        .map(|block| Arc::as_ptr(&block.r#ref))
        .collect();
    let expressions: HashMap<*const Ref, &ProjectSQLExpression> = (plan.expressions.iter())
        .map(|expression| (Arc::as_ptr(expression.r#ref()), expression))
        .collect();
    let children = _operand_children(plan)?;
    let mut pending: Vec<&Arc<Ref>> = Vec::new();
    for item in &plan.filters {
        let (block, role) = match &item.site {
            Site::ProjectSQLExpressionSite(s) => (&s.block, s.role.value()),
            Site::ProjectSQLJoinedSite(s) => (&s.block, s.role.value()),
            Site::ProjectSQLAggregateSite(s) => (&s.block, s.role.value()),
            Site::ProjectSQLQualifySite(s) => (&s.block, s.role.value()),
        };
        if blocks.contains(&Arc::as_ptr(block)) && matches!(role, "satisfying" | "qualify") {
            pending.push(&item.predicate);
        }
    }
    let mut seen = HashSet::new();
    while let Some(reference) = pending.pop() {
        if !seen.insert(Arc::as_ptr(reference)) {
            continue;
        }
        let Some(expression) = expressions.get(&Arc::as_ptr(reference)) else {
            continue;
        };
        if expression.expression() == literal {
            return Ok(true);
        }
        pending.extend(children.get(&Arc::as_ptr(reference)).into_iter().flatten());
    }
    Ok(false)
}

/// py: `_project/project_sql_emission_verification.py:600`
#[allow(clippy::ptr_arg)] // the body appends to both (Python passes the state lists)
pub fn _verify_value(
    ast: &Ast,
    request: &PreparedEmission,
    value: &Chain,
    original: &ProjectSQLExpression,
    expressions_seen: &mut Vec<ProjectSQLExpression>,
    nodes: &mut Vec<ValueNode>,
) -> Check<bool> {
    use pietto_ast::ast_nodes::Expr as Node;
    use pietto_plan::py::{SQLAnchorOrSQLUnary as A, SQLLiteralOrSQLParameter as L};
    let plan = request.plan().map_err(|_| "ValueError")?;
    let is_original = |item: &Original, expected: &ProjectSQLExpression| matches!(item, Original::Expression(e) if e == expected);
    let literal_is = |literal: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::LiteralExpr>,
                      expected: &ProjectSQLExpression| match expected {
        E::ProjectSQLLiteral(e) => e.expression == literal,
        E::ProjectSQLBoundLiteral(e) => e.expression == literal,
        _ => false,
    };
    let known_site = |site: &parameters::Site| matches!(site, parameters::Site::Project(s) if plan.literal_sites.iter().any(|item| Arc::ptr_eq(item, s)));
    let mut original = original.clone();
    let mut value = match value {
        Chain::SQLNull(node) => ValueNode::SQLNull(node.clone()),
        Chain::SQLAnchor(node) => ValueNode::SQLAnchor(node.clone()),
        Chain::SQLUnary(node) => ValueNode::SQLUnary(node.clone()),
    };
    let mut seen: HashSet<*const parameters::SQLUnary> = HashSet::new();
    loop {
        let E::ProjectSQLUnary(unary) = original.clone() else {
            break;
        };
        let ValueNode::SQLUnary(node) = value.clone() else {
            return Ok(false);
        };
        let operator = ast.get(unary.expression).operator.as_str();
        if !seen.insert(Arc::as_ptr(&node))
            || !is_original(&node.original, &original)
            || !(operator == "+" || operator == "-")
        {
            return Ok(false);
        }
        expressions_seen.push(original.clone());
        nodes.push(value.clone());
        original = usize::try_from(unary.operand.position)
            .ok()
            .and_then(|p| plan.expressions.get(p))
            .ok_or("IndexError")?
            .clone();
        if !Arc::ptr_eq(&unary.operand, original.r#ref()) {
            return Ok(false);
        }
        value = match &node.operand {
            A::SQLAnchor(anchor) => ValueNode::SQLAnchor(anchor.clone()),
            A::SQLUnary(inner) => ValueNode::SQLUnary(inner.clone()),
        };
    }
    let wrapped = Original::Expression(original.clone());
    let tag = parameters::tag_of(ast, &wrapped).map(str::to_owned);
    let names_original =
        |site: &pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralSite| {
            site.position
                .expression
                .as_ref()
                .is_some_and(|e| Arc::ptr_eq(e, original.r#ref()))
                && literal_is(site.position.literal, &original)
        };
    if parameters::typed_null(ast, &wrapped) {
        expressions_seen.push(original.clone());
        nodes.push(value.clone());
        let ValueNode::SQLNull(null) = &value else {
            return Ok(false);
        };
        let parameters::Site::Project(site) = &null.site else {
            return Ok(false);
        };
        return Ok(is_original(&null.original, &original)
            && known_site(&null.site)
            && names_original(site)
            && site.disposition.value() == "preserved_with_reason"
            && site.reason.map(|r| r.value()) == Some("contextual_typed_null"));
    }
    let ValueNode::SQLAnchor(anchor) = &value else {
        return Ok(false);
    };
    let Some(tag) = tag else {
        return Ok(false);
    };
    if !is_original(&anchor.original, &original)
        || Some(anchor.physical_type.as_str()) != parameters::physical(&request.family, &tag)
    {
        return Ok(false);
    }
    nodes.push(value.clone());
    // An anchor's leaf is a literal or a parameter (Python also admits a NULL there; the
    // Rust anchor cannot hold one, and a NULL leaf answers False for a non-literal anyway).
    let (leaf_original, leaf_site, leaf) = match &anchor.operand {
        L::SQLLiteral(leaf) => (
            &leaf.original,
            &leaf.site,
            ValueNode::SQLLiteral(leaf.clone()),
        ),
        L::SQLParameter(leaf) => (
            &leaf.original,
            &leaf.site,
            ValueNode::SQLParameter(leaf.clone()),
        ),
    };
    let parameters::Site::Project(site) = leaf_site else {
        return Ok(false);
    };
    let role = site.position.role.value();
    if !is_original(leaf_original, &original)
        || !known_site(leaf_site)
        || !names_original(site)
        || ![
            "select",
            "let",
            "where",
            "on",
            "aggregate_argument",
            "satisfying",
            "qualify",
        ]
        .contains(&role)
    {
        return Ok(false);
    }
    expressions_seen.push(original.clone());
    nodes.push(leaf);
    let policy = request.verification.literal_policy.value();
    let reason = site.reason.map(|r| r.value());
    match &anchor.operand {
        L::SQLLiteral(leaf) => {
            // A literal stays a literal under PRESERVE, and under BIND_SAFE only in a
            // specialized position or a retained call argument the extraction rule never
            // admits as a slot; that eligibility is re-derived from the original role and
            // ancestry, never from the builder's disposition alone.
            let E::ProjectSQLLiteral(literal) = &original else {
                return Ok(false);
            };
            let authored = PyValue::from(&ast.get(literal.expression).value);
            Ok(
                parameters::same_value(&leaf.value, &authored).map_err(|_| "TypeError")?
                    && site.disposition.value() == "preserved_with_reason"
                    && ((reason == Some("preserve_policy") && policy == "preserve_literals")
                        || (reason == Some("specialized_or_structural_context")
                            && policy == "bind_safe_literals"
                            && (!["select", "let", "where", "on", "unknown"].contains(&role)
                                || (matches!(&authored, PyValue::Int(n) if n.digit_count() == 19 && *n == i64::MIN.into())
                                    && ast.replaced_literal(literal.expression.raw()).is_none())
                                || _active_specialized_literal(
                                    &plan,
                                    &request.layout,
                                    Node::LiteralExpr(site.position.literal),
                                )?))
                        || (reason == Some("call_argument_subtree")
                            && policy == "bind_safe_literals"
                            && ["select", "let", "where", "on", "satisfying", "qualify"]
                                .contains(&role)
                            && site
                                .position
                                .ancestry
                                .iter()
                                .any(|(parent, _)| matches!(parent, Node::CallExpr(_))))),
            )
        }
        L::SQLParameter(leaf) => {
            let E::ProjectSQLBoundLiteral(bound) = &original else {
                return Ok(false);
            };
            let slot = &bound.r#use.slot;
            let parameters::Fixed::Project(fixed) = &leaf.fixed else {
                return Ok(false);
            };
            Ok(is_original(&leaf.r#use.original, &original)
                && matches!(&leaf.r#use.slot, Some(parameters::Slot::Project(s)) if Arc::ptr_eq(s, slot))
                && Arc::ptr_eq(&slot.site, site)
                && leaf.r#use.physical_type == anchor.physical_type
                && plan
                    .fixed_envelope
                    .values
                    .iter()
                    .any(|item| Arc::ptr_eq(item, fixed))
                && Arc::ptr_eq(&fixed.slot, slot)
                && fixed.tag == slot.tag
                && parameters::same_value(
                    &leaf.fixed.value(),
                    &PyValue::from(&ast.get(bound.expression).value),
                )
                .map_err(|_| "TypeError")?
                && policy == "bind_safe_literals")
        }
    }
}

/// `event.subject is subject` of two rendering subjects.
pub(crate) fn same_subject(a: &RenderSubject, b: &RenderSubject) -> bool {
    match (a, b) {
        (RenderSubject::Scope(a), RenderSubject::Scope(b)) => Arc::ptr_eq(a, b),
        (
            RenderSubject::Ref(rows::PlanRef::Project(a)),
            RenderSubject::Ref(rows::PlanRef::Project(b)),
        ) => Arc::ptr_eq(a, b),
        (
            RenderSubject::Ref(rows::PlanRef::Compiled(a)),
            RenderSubject::Ref(rows::PlanRef::Compiled(b)),
        ) => Arc::ptr_eq(a, b),
        // One compiled plan scope per statement.
        (RenderSubject::CompiledScope, RenderSubject::CompiledScope) => true,
        _ => false,
    }
}

/// The byte verifiers' token reader (Python's `take` closure over `events`, `offset`, `data`,
/// `subjects` and `quote`): each event must own exactly the next bytes, with its source-map
/// origins and, for an identifier, the quoted spelling of `expected`.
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

impl<'a> Tokens<'a> {
    pub(crate) fn new(request: &'a PreparedEmission, rendered: &'a RenderedSQL) -> Self {
        Self::of(
            &request.family,
            crate::_project::project_sql_emission_contract::emission_origin_subjects(request),
            rendered,
        )
    }

    /// A compiled request's reader: every one of its origin subjects maps to None.
    pub(crate) fn compiled(family: &str, rendered: &'a RenderedSQL) -> Self {
        static NONE: std::sync::LazyLock<
            IndexMap<
                pietto_plan::py::ProjectSQLPlanScopeOrProjectSQLPlanRef,
                Arc<pietto_plan::_project::project_sql_plan_source_maps::ProjectSQLMappedSubject>,
            >,
        > = std::sync::LazyLock::new(IndexMap::new);
        Self::of(family, &NONE, rendered)
    }

    fn of(
        family: &str,
        subjects: &'a IndexMap<
            pietto_plan::py::ProjectSQLPlanScopeOrProjectSQLPlanRef,
            Arc<pietto_plan::_project::project_sql_plan_source_maps::ProjectSQLMappedSubject>,
        >,
        rendered: &'a RenderedSQL,
    ) -> Self {
        Self {
            data: &rendered.sql,
            events: rendered.events.iter(),
            offset: 0,
            subjects,
            quote: if family == "postgres" { '"' } else { '`' },
            spaces: Vec::new(),
            semantic_ranges: Vec::new(),
        }
    }

    /// `getattr(subjects.get(subject), "origins", ())`.
    pub(crate) fn origins(
        &self,
        subject: &RenderSubject,
    ) -> Vec<Arc<pietto_plan::_project::project_sql_plan_source_maps::ProjectSQLSourceMapEntry>>
    {
        use pietto_plan::py::ProjectSQLPlanScopeOrProjectSQLPlanRef as M;
        let key = match subject {
            RenderSubject::Scope(scope) => M::ProjectSQLPlanScope(scope.clone()),
            RenderSubject::Ref(rows::PlanRef::Project(reference)) => {
                M::ProjectSQLPlanRef(reference.clone())
            }
            RenderSubject::Ref(rows::PlanRef::Compiled(_)) | RenderSubject::CompiledScope => {
                return Vec::new();
            }
        };
        self.subjects
            .get(&key)
            .map(|mapped| mapped.origins.clone())
            .unwrap_or_default()
    }

    /// py: `take(kind, role, subject, expected, identifier=...)`: the token, start and end.
    pub(crate) fn take(
        &mut self,
        kind: &str,
        role: &str,
        subject: &RenderSubject,
        expected: Option<&str>,
        identifier: bool,
    ) -> Check<(String, i64, i64)> {
        if role != "value_space"
            && (self.events.as_slice().first()).is_some_and(|event| event.role == "value_space")
        {
            let (_, start, end) = self.take("syntax", "value_space", subject, None, false)?;
            self.spaces.push((start, end));
        }
        let _frame = crate::frames::enter("take");
        let event = self.events.next().ok_or("StopIteration")?;
        let length = i64::try_from(self.data.len()).map_err(|_| "ValueError")?;
        if event.kind != kind
            || event.role != role
            || !same_subject(&event.subject, subject)
            || event.start != self.offset
            || !(event.start < event.end && event.end <= length)
        {
            return Err("ValueError: token range or ownership");
        }
        if !_same(&event.origins, &self.origins(subject)) {
            return Err("ValueError: source map correspondence");
        }
        let token = std::str::from_utf8(
            &self.data[usize::try_from(event.start).map_err(|_| "ValueError")?
                ..usize::try_from(event.end).map_err(|_| "ValueError")?],
        )
        .map_err(|_| "UnicodeError")?
        .to_owned();
        if identifier {
            let quote = self.quote;
            if token.len() < 2 || !token.starts_with(quote) || !token.ends_with(quote) {
                return Err("ValueError: quoting");
            }
            let inner: Vec<char> = token[1..token.len() - 1].chars().collect();
            let (mut i, mut decoded) = (0, String::new());
            while i < inner.len() {
                let char = inner[i];
                if char == quote {
                    if i + 1 >= inner.len() || inner[i + 1] != quote {
                        return Err("ValueError: undoubled identifier quote");
                    }
                    i += 1;
                }
                decoded.push(char);
                i += 1;
            }
            if Some(decoded.as_str()) != expected {
                return Err("ValueError: identifier binding");
            }
        } else if expected.is_some_and(|expected| token != expected) {
            return Err("ValueError: SQL token");
        }
        self.offset = event.end;
        Ok((token, event.start, event.end))
    }

    /// The role of the next token, if any.
    pub(crate) fn peek(&self) -> Option<&str> {
        self.events.clone().next().map(|event| event.role.as_str())
    }

    /// `next(events, None) is None and offset == len(data)`, and the `value_space` tokens are those
    /// that MySQL needs.
    pub(crate) fn finished(&mut self) -> bool {
        let spaces = match self.quote {
            '`' => std::str::from_utf8(self.data).ok().and_then(value_spaces),
            _ => Some(Vec::new()),
        };
        self.events.next().is_none()
            && usize::try_from(self.offset).is_ok_and(|offset| offset == self.data.len())
            && spaces.is_some_and(|spaces| {
                (spaces
                    .iter()
                    .map(|range| (range.start as i64, range.end as i64)))
                .eq(self.spaces.iter().copied())
            })
    }

    /// The expression ranges must be exactly `semantic_ranges`, with their origins.
    pub(crate) fn ranges_match(&self, rendered: &RenderedSQL) -> bool {
        rendered.expression_ranges.len() == self.semantic_ranges.len()
            && rendered
                .expression_ranges
                .iter()
                .zip(&self.semantic_ranges)
                .all(|(event, (role, subject, start, end))| {
                    event.kind == "expression_range"
                        && event.role == *role
                        && same_subject(&event.subject, subject)
                        && (event.start, event.end) == (*start, *end)
                        && _same(&event.origins, &self.origins(subject))
                })
    }

    /// py: `verify_sql_bytes.scalar`: one fixed-literal chain's tokens, leaf checked by value.
    pub(crate) fn scalar(&mut self, ast: &Ast, family: &str, value: &Chain) -> Check<()> {
        let nodes = parameters::value_nodes(value);
        let (leaf, wrappers) = nodes.split_last().ok_or("IndexError")?;
        let mut opened = Vec::new();
        for node in wrappers {
            opened.push((node, self.offset));
            let subject = RenderSubject::from(node.original().r#ref());
            match node {
                ValueNode::SQLUnary(unary) => {
                    let operator = unary.original.operator(ast).ok_or("AttributeError")?;
                    self.take(
                        "syntax",
                        "unary_open",
                        &subject,
                        Some(&format!("({operator}")),
                        false,
                    )?;
                }
                _ => {
                    self.take("syntax", "anchor_open", &subject, Some("CAST("), false)?;
                }
            }
        }
        let tag = parameters::tag_of(ast, leaf.original()).ok_or("TypeError")?;
        match leaf {
            ValueNode::SQLParameter(parameter) => {
                let placeholder = if family == "postgres" {
                    format!("${}", parameter.r#use.server_index)
                } else {
                    "?".to_owned()
                };
                self.take(
                    "parameter",
                    tag,
                    &RenderSubject::from(&parameter.site),
                    Some(&placeholder),
                    false,
                )?;
            }
            ValueNode::SQLNull(null) => {
                let (token, ..) = self.take(
                    "literal",
                    tag,
                    &RenderSubject::from(&null.site),
                    None,
                    false,
                )?;
                if token != "NULL" {
                    return Err("ValueError: typed null token");
                }
                return Ok(());
            }
            ValueNode::SQLLiteral(literal) => {
                let (token, ..) = self.take(
                    "literal",
                    tag,
                    &RenderSubject::from(&literal.site),
                    None,
                    false,
                )?;
                let decoded = decode_literal(&token, tag, family)?;
                if !parameters::same_value(&decoded, &literal.value).map_err(|_| "TypeError")? {
                    return Err("ValueError: literal payload mismatch");
                }
            }
            _ => return Err("AssertionError: a literal chain ends in a leaf"),
        }
        for (node, start) in opened.into_iter().rev() {
            let subject = RenderSubject::from(node.original().r#ref());
            let (role, close) = match node {
                ValueNode::SQLUnary(_) => ("unary", ")".to_owned()),
                ValueNode::SQLAnchor(anchor) => {
                    let sql_type = parameters::SQL_TYPES
                        .iter()
                        .find(|(physical, _)| *physical == anchor.physical_type)
                        .ok_or("KeyError")?
                        .1;
                    let mut close = format!(" AS {sql_type})");
                    if anchor.physical_type == "pg_text" {
                        close.push_str(" COLLATE \"C\"");
                    } else if anchor.physical_type == "my_utf8mb4_text" {
                        close.push_str(" COLLATE utf8mb4_0900_bin");
                    }
                    ("anchor", close)
                }
                _ => return Err("AttributeError"),
            };
            let close_role = if role == "unary" {
                "unary_close"
            } else {
                "anchor_close"
            };
            self.take("syntax", close_role, &subject, Some(&close), false)?;
            self.semantic_ranges
                .push((role, subject, start, self.offset));
        }
        Ok(())
    }
}

/// The extra spaces before each `?` of MySQL text (the plain text has none after `(` and one after
/// anything else), or None when MySQL would bind one value for another, or a space is needless.
///
/// For each read of a CTE but the first, MySQL parses the CTE's text once more, where an offset counts
/// from the `(` of the body. In a condition that it pushes into a derived table, it knows a `?` by its
/// offset: it takes the first value that has this offset in the statement or in such a copy.
pub fn value_spaces(sql: &str) -> Option<Vec<std::ops::Range<usize>>> {
    let mut spaces = Vec::new();
    let opening = ["WITH RECURSIVE ", "WITH "]
        .into_iter()
        .find(|word| sql.starts_with(word));
    let Some(opening) = opening.filter(|_| sql.contains('?')) else {
        return Some(spaces);
    };
    // The text with a quote in place of each byte of a quoted one.
    let mut quote = None;
    let bare = sql.bytes().map(|byte| match quote {
        Some(open) => {
            quote = quote.filter(|_| byte != open);
            b'"'
        }
        None if matches!(byte, b'`' | b'\'') => {
            quote = Some(byte);
            b'"'
        }
        None => byte,
    });
    let bare: Vec<u8> = bare.collect();
    let find = |from: usize, text: &[u8]| {
        let found = bare
            .get(from..)?
            .windows(text.len())
            .position(|w| w == text)?;
        Some(from + found)
    };
    // The CTEs by name, and the range of each body from its `(`.
    let (mut names, mut bodies) = (HashMap::new(), Vec::new());
    let mut at = opening.len();
    loop {
        let name = sql.get(at..find(at, b" (")?)?;
        let open = find(at, b") AS (")? + 5;
        let mut depth = 0;
        let length = bare.get(open..)?.iter().position(|byte| {
            depth += i32::from(*byte == b'(') - i32::from(*byte == b')');
            depth == 0
        })?;
        names.insert(name, bodies.len());
        bodies.push(open..open + length);
        if bare.get(open + length..)?.starts_with(b"), ") {
            at = open + length + 3;
        } else {
            break;
        }
    }
    let body = |at: usize| bodies.iter().position(|body| body.contains(&at));
    // How often MySQL parses each body, up to twice. The reads of a CTE come after it.
    let mut parsed = vec![0; bodies.len()];
    let mut end = bare.len();
    while let Some(last) = bare.get(..end)?.iter().rposition(|byte| *byte == b'"') {
        let start = (bare.get(..last)?.iter()).rposition(|byte| *byte != b'"')? + 1;
        let (before, after) = (sql.get(..start)?, sql.get(last + 1..)?);
        let read = !after.starts_with('.')
            && (["FROM ", "JOIN "].iter().any(|word| before.ends_with(word))
                || before.ends_with('(') && after.starts_with(" AS "));
        if let Some(cte) = names.get(sql.get(start..=last)?).filter(|_| read) {
            let reader = body(start);
            if reader != Some(*cte) {
                parsed[*cte] = 2.min(parsed[*cte] + reader.map_or(1, |reader| parsed[reader]));
            }
        }
        end = start;
    }
    let mut taken = HashSet::new();
    for (at, _) in bare.iter().enumerate().filter(|(_, byte)| **byte == b'?') {
        let words = bare.get(..at)?.iter().rposition(|byte| *byte != b' ')? + 1;
        let from = at.min(words + usize::from(bare.get(words - 1) != Some(&b'(')));
        let copy = (body(at).filter(|cte| parsed[*cte] > 1)).map(|cte| at - bodies[cte].start);
        let right = copy.map_or(from == at, |place| {
            !taken.contains(&place) && (1..=at - from).all(|less| taken.contains(&(place - less)))
        });
        if !right {
            return None;
        }
        taken.extend([at]);
        taken.extend(copy);
        if from < at {
            spaces.push(from..at);
        }
    }
    Some(spaces)
}

/// A literal token's value (Python's per-tag decoding in `scalar`).
fn decode_literal(token: &str, tag: &str, family: &str) -> Check<PyValue> {
    match tag {
        "Bool" => match token {
            "TRUE" => Ok(PyValue::Bool(true)),
            "FALSE" => Ok(PyValue::Bool(false)),
            _ => Err("ValueError: Boolean literal token"),
        },
        "Int" => {
            let digits = token.strip_prefix('-').unwrap_or(token);
            let canonical = !digits.is_empty()
                && digits.bytes().all(|b| b.is_ascii_digit())
                && (digits == "0" || !digits.starts_with('0'));
            if !canonical || token == "-0" {
                return Err("ValueError: integer literal token");
            }
            pyvalue::PyInt::parse(&pyvalue::PyStr::from(token))
                .map(PyValue::Int)
                .map_err(|_| "ValueError")
        }
        "Float" => {
            let spelling = if family == "postgres" {
                token
                    .strip_prefix('\'')
                    .and_then(|t| t.strip_suffix('\''))
                    .ok_or("ValueError: double input must be a string token")?
            } else {
                if !token.contains('e') {
                    return Err("ValueError: double requires approximate numeric spelling");
                }
                token.strip_suffix("e0").unwrap_or(token)
            };
            let decoded: f64 = spelling.parse().map_err(|_| "ValueError")?;
            if !decoded.is_finite() || pyvalue::float::repr(decoded) != spelling {
                return Err("ValueError: noncanonical binary64 spelling");
            }
            Ok(PyValue::Float(decoded))
        }
        _ if family == "postgres" => {
            let body = token
                .strip_prefix("E'")
                .and_then(|t| t.strip_suffix('\''))
                .ok_or("ValueError: explicit UTF8 string escape")?;
            let bytes = body.as_bytes();
            if bytes.len() % 4 != 0 {
                return Err("ValueError: explicit UTF8 string escape");
            }
            let mut decoded = Vec::with_capacity(bytes.len() / 4);
            for chunk in bytes.chunks(4) {
                let valid = chunk[0] == b'\\'
                    && (b'0'..=b'3').contains(&chunk[1])
                    && (b'0'..=b'7').contains(&chunk[2])
                    && (b'0'..=b'7').contains(&chunk[3]);
                if !valid {
                    return Err("ValueError: explicit UTF8 string escape");
                }
                decoded.push((chunk[1] - b'0') * 64 + (chunk[2] - b'0') * 8 + (chunk[3] - b'0'));
            }
            let text = String::from_utf8(decoded).map_err(|_| "UnicodeError")?;
            Ok(PyValue::Str(pyvalue::PyStr::from(text.as_str())))
        }
        _ => {
            let body = token
                .strip_prefix("X'")
                .and_then(|t| t.strip_suffix('\''))
                .ok_or("ValueError: UTF8 hexadecimal string")?;
            let bytes = body.as_bytes();
            if bytes.len() % 2 != 0
                || !bytes
                    .iter()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(b))
            {
                return Err("ValueError: UTF8 hexadecimal string");
            }
            let decoded: Vec<u8> = bytes
                .chunks(2)
                .map(|pair| {
                    let nibble = |b: u8| {
                        if b.is_ascii_digit() {
                            b - b'0'
                        } else {
                            b - b'a' + 10
                        }
                    };
                    nibble(pair[0]) * 16 + nibble(pair[1])
                })
                .collect();
            let text = String::from_utf8(decoded).map_err(|_| "UnicodeError")?;
            Ok(PyValue::Str(pyvalue::PyStr::from(text.as_str())))
        }
    }
}

/// py: `_project/project_sql_emission_verification.py:724`
pub fn verify_sql_bytes(
    ast: &Ast,
    query: &crate::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery,
    rendered: &RenderedSQL,
) -> Check<bool> {
    // Python's `except (..., StopIteration, UnicodeError)`: every raise answers False.
    Ok(_verify_sql_bytes(ast, query, rendered).unwrap_or(false))
}

fn _verify_sql_bytes(
    ast: &Ast,
    query: &crate::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery,
    rendered: &RenderedSQL,
) -> Check<bool> {
    use crate::_project::project_sql_emission_ast::SQLSelect;
    use crate::py::{
        SQLColumnOrSQLLiteralColumn as C, SQLScanOrSQLNamedUse as Scanned,
        SQLSelectOrSQLRowQueryOrSQLJoinQuery as Q,
    };
    let Q::SQLSelect(select) = query else {
        return Err("AttributeError");
    };
    if rendered.ast != *query {
        return Ok(false);
    }
    let request = &select.request;
    std::str::from_utf8(&rendered.sql).map_err(|_| "UnicodeError")?;
    if i64::try_from(rendered.sql.len()).unwrap_or(i64::MAX) > checked_limits(request)?.sql_bytes {
        return Ok(false);
    }
    let family = request.family.as_str();
    let plan = request.plan().map_err(|_| "ValueError")?;
    let scope = RenderSubject::Scope(plan.scope.clone());
    let mut tokens = Tokens::new(request, rendered);
    let select_body =
        |tokens: &mut Tokens<'_>, body: &SQLSelect, owner: &RenderSubject| -> Check<()> {
            let scan = &body.scan;
            let (scan_use, scan_symbol) = match scan {
                Scanned::SQLScan(s) => (&s.r#use, &s.symbol),
                Scanned::SQLNamedUse(s) => (&s.r#use, &s.symbol),
            };
            tokens.take("syntax", "select", owner, Some("SELECT "), false)?;
            for (position, column) in body.columns.iter().enumerate() {
                let (projection, export, label, symbol) = match column {
                    C::SQLColumn(c) => (&c.projection, &c.export, &c.label, &c.symbol),
                    C::SQLLiteralColumn(c) => (&c.projection, &c.export, &c.label, &c.symbol),
                };
                let projection_ref = RenderSubject::from(&projection.r#ref);
                if position > 0 {
                    tokens.take("syntax", "separator", &projection_ref, Some(", "), false)?;
                }
                match column {
                    C::SQLLiteralColumn(c) if c.value.is_some() => {
                        tokens.scalar(ast, family, c.value.as_ref().expect("checked"))?;
                    }
                    _ => {
                        let (input_port, port) = match column {
                            C::SQLLiteralColumn(c) => {
                                let producer = c
                                    .producer
                                    .as_ref()
                                    .ok_or("ValueError: literal terminal link missing")?;
                                (
                                    producer.input_port.project().r#ref.clone(),
                                    crate::_project::project_sql_emission_ast::terminal_ref(
                                        &producer.terminal,
                                    )
                                    .clone(),
                                )
                            }
                            C::SQLColumn(c) => (
                                c.input_port.r#ref.clone(),
                                match scan {
                                    Scanned::SQLScan(_) => c.source_port.r#ref.clone(),
                                    Scanned::SQLNamedUse(_) => {
                                        crate::_project::project_sql_emission_ast::terminal_ref(
                                            &c.producer.terminal,
                                        )
                                        .clone()
                                    }
                                },
                            ),
                        };
                        tokens.take(
                            "identifier",
                            "column_scope",
                            &RenderSubject::from(&input_port),
                            Some(&scan_symbol.name),
                            true,
                        )?;
                        tokens.take("syntax", "qualifier", &projection_ref, Some("."), false)?;
                        tokens.take(
                            "identifier",
                            "column",
                            &RenderSubject::from(&port),
                            Some(&symbol.name),
                            true,
                        )?;
                    }
                }
                tokens.take("syntax", "alias", &projection_ref, Some(" AS "), false)?;
                tokens.take(
                    "identifier",
                    "label",
                    &RenderSubject::from(&export.r#ref),
                    Some(label),
                    true,
                )?;
            }
            match scan {
                Scanned::SQLScan(scanned) => {
                    let reference = RenderSubject::from(&scanned.source.r#ref);
                    tokens.take("syntax", "from", &reference, Some(" FROM "), false)?;
                    tokens.take(
                        "identifier",
                        "namespace",
                        &reference,
                        Some(&scanned.realization.namespace),
                        true,
                    )?;
                    tokens.take("syntax", "qualifier", &reference, Some("."), false)?;
                    tokens.take(
                        "identifier",
                        "relation",
                        &reference,
                        Some(&scanned.realization.name),
                        true,
                    )?;
                }
                Scanned::SQLNamedUse(named) => {
                    let reference = RenderSubject::from(&named.cte.definition.original.r#ref);
                    tokens.take("syntax", "from", &reference, Some(" FROM "), false)?;
                    tokens.take(
                        "identifier",
                        "cte_reference",
                        &reference,
                        Some(&named.cte.symbol.name),
                        true,
                    )?;
                }
            }
            let use_ref = RenderSubject::from(&scan_use.r#ref);
            tokens.take("syntax", "alias", &use_ref, Some(" AS "), false)?;
            tokens.take(
                "identifier",
                "relation_scope",
                &use_ref,
                Some(&scan_symbol.name),
                true,
            )?;
            Ok(())
        };
    if !select.ctes.is_empty() {
        tokens.take("syntax", "with", &scope, Some("WITH "), false)?;
        for (i, cte) in select.ctes.iter().enumerate() {
            let reference = RenderSubject::from(&cte.definition.original.r#ref);
            if i > 0 {
                tokens.take("syntax", "cte_separator", &reference, Some(", "), false)?;
            }
            tokens.take(
                "identifier",
                "cte_name",
                &reference,
                Some(&cte.symbol.name),
                true,
            )?;
            tokens.take("syntax", "cte_columns_open", &reference, Some(" ("), false)?;
            for (j, symbol) in cte.columns.iter().enumerate() {
                let binding = RenderSubject::from(&symbol.binding);
                if j > 0 {
                    tokens.take("syntax", "terminal_separator", &binding, Some(", "), false)?;
                }
                tokens.take(
                    "identifier",
                    "terminal_column",
                    &binding,
                    Some(&symbol.name),
                    true,
                )?;
            }
            tokens.take("syntax", "cte_body_open", &reference, Some(") AS ("), false)?;
            select_body(&mut tokens, &cte.body, &reference)?;
            tokens.take("syntax", "cte_body_close", &reference, Some(")"), false)?;
        }
        tokens.take(
            "syntax",
            "with_body",
            &RenderSubject::from(&select.definition.original.r#ref),
            Some(" "),
            false,
        )?;
    }
    select_body(&mut tokens, select, &scope)?;
    Ok(tokens.finished() && tokens.ranges_match(rendered))
}

/// py: `_project/project_sql_emission_verification.py:1009`
pub fn verify_requirements(
    ast: &Ast,
    request: &PreparedEmission,
    query: &crate::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery,
    original: &[OriginalRequirement],
    generated: &[GeneratedRequirement],
) -> Check<bool> {
    use crate::_project::project_sql_emission_ast::{Subject, applicable_premises};
    use crate::_project::project_sql_emission_contract::{Premise, PremiseScope};
    use crate::py::{
        SQLColumnOrSQLLiteralColumn as C, SQLScanOrSQLNamedUse as Scanned,
        SQLSelectOrSQLRowQueryOrSQLJoinQuery as Q,
    };
    let Q::SQLSelect(select) = query else {
        return Err("AttributeError");
    };
    let plan = request.plan().map_err(|_| "ValueError")?;
    let entries = &request.report.report.entries;
    if original.len() != plan.demands.len() || entries.len() != plan.demands.len() {
        return Ok(false);
    }
    for ((item, entry), demand) in original.iter().zip(entries).zip(&plan.demands) {
        let family = entry.family.value();
        let computed = || -> Check<bool> {
            let at = usize::try_from(entry.subject.position).map_err(|_| "IndexError")?;
            Ok(!matches!(
                plan.expressions.get(at).ok_or("IndexError")?,
                E::ProjectSQLReference(_)
            ))
        };
        let rule = if family == "fixed_literal_transport" || (family == "expression" && computed()?)
        {
            "R04"
        } else if !select.ctes.is_empty() && family == "scope" {
            "R03"
        } else if matches!(family, "source_realization" | "expression" | "scope") {
            "R01"
        } else {
            "R02"
        };
        if !Arc::ptr_eq(&item.entry, entry) || entry.demand != *demand || item.rule != rule {
            return Ok(false);
        }
    }
    // The denominator comes from every actual definition/header/reference/body, not from the
    // supplied requirement list or a construction success tag.
    let statement = |keys: &[&str]| -> Vec<Arc<Premise>> {
        request
            .premises
            .iter()
            .filter(|p| {
                matches!(p.scope, PremiseScope::Statement) && keys.contains(&p.key.as_str())
            })
            .cloned()
            .collect()
    };
    let naming = statement(&["identifier_case"]);
    let mut expected: Vec<(&str, Subject, &str, Vec<Arc<Premise>>)> = Vec::new();
    for cte in &select.ctes {
        expected.push((
            "cte_definition",
            (&cte.definition.original.r#ref).into(),
            "R03",
            naming.clone(),
        ));
        for column in &cte.columns {
            expected.push((
                "terminal_column",
                Subject::Ref(column.binding.clone()),
                "R03",
                naming.clone(),
            ));
        }
    }
    for body in select
        .ctes
        .iter()
        .map(|cte| &cte.body)
        .chain(std::iter::once(select))
    {
        match &body.scan {
            Scanned::SQLScan(scan) => {
                let owner = &scan.realization.owner;
                expected.push((
                    "qualified_scan",
                    Subject::SQLScan(scan.clone()),
                    "R01",
                    applicable_premises(request, owner, None),
                ));
                for field in &scan.realization.fields {
                    expected.push((
                        "source_representation",
                        Subject::Field(field.clone()),
                        "R02",
                        applicable_premises(request, owner, Some(field)),
                    ));
                }
            }
            Scanned::SQLNamedUse(scan) => {
                expected.push((
                    "named_use",
                    (&scan.r#use.r#ref).into(),
                    "R03",
                    naming.clone(),
                ));
                for symbol in &scan.cte.columns {
                    expected.push((
                        "immediate_terminal",
                        Subject::Ref(symbol.binding.clone()),
                        "R03",
                        naming.clone(),
                    ));
                }
            }
        }
        for column in &body.columns {
            match column {
                C::SQLLiteralColumn(column) => {
                    expected.push((
                        "value_projection",
                        (&column.projection.r#ref).into(),
                        "R04",
                        Vec::new(),
                    ));
                    for node in column.value.iter().flat_map(parameters::value_nodes) {
                        let kind = match node {
                            ValueNode::SQLUnary(_) => "unary",
                            ValueNode::SQLAnchor(_) => "type_anchor",
                            ValueNode::SQLParameter(_) => "parameter",
                            _ => "literal",
                        };
                        let mut keys = vec!["operator_environment"];
                        if parameters::tag_of(ast, node.original()) == Some("Text") {
                            keys.push("client_encoding");
                        }
                        if kind == "parameter" {
                            keys.push("parameter_protocol");
                        }
                        expected.push((
                            kind,
                            node.original().r#ref().into(),
                            "R04",
                            statement(&keys),
                        ));
                    }
                }
                C::SQLColumn(column) => expected.push((
                    "field_projection",
                    Subject::Column(column.clone()),
                    "R02",
                    applicable_premises(
                        request,
                        &column.origin.realization.owner,
                        Some(&column.source_field),
                    ),
                )),
            }
        }
        expected.push((
            "read_only_select_bytes",
            Subject::Query(Q::SQLSelect(body.clone())),
            "R23",
            Vec::new(),
        ));
    }
    if !select.ctes.is_empty() {
        expected.push((
            "nonrecursive_with_bytes",
            Subject::Query(query.clone()),
            "R23",
            Vec::new(),
        ));
    }
    Ok(expected.len() == generated.len()
        && generated
            .iter()
            .zip(&expected)
            .all(|(requirement, (kind, subject, rule, premises))| {
                requirement.subject == *subject
                    && requirement.kind == *kind
                    && requirement.rule == *rule
                    && requirement.premises.len() == premises.len()
                    && requirement
                        .premises
                        .iter()
                        .zip(premises)
                        .all(|(a, b)| Arc::ptr_eq(a, b))
                    && requirement.evidence.is_empty()
            }))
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
    use crate::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery as Q;
    let mut issues = Vec::new();
    let Some(base) = base else {
        // Not accepted: Python's AttributeError on a foreign object's fields ends the same.
        return vec!["plan_ast_correspondence", "artifact_structure"];
    };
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

/// `leaf.original.use.slot` of a bound literal leaf, or `leaf.original.parameter` of a
/// header-parameter read (`named`); Python's AttributeError otherwise.
#[derive(Clone)]
enum LeafOwner {
    Slot(parameters::Slot),
    Parameter(parameters::Parameter),
}
impl LeafOwner {
    fn of(original: &Original, named: bool) -> Check<Self> {
        use pietto_plan::_project::project_sql_plan_expressions::CompiledPlanValue as CV;
        Ok(match (named, original) {
            (true, Original::Expression(E::ProjectSQLParameterRead(read))) => {
                Self::Parameter(Parameter::Project(read.parameter.clone()))
            }
            (true, Original::WindowArgument(argument)) => Self::Parameter(Parameter::Project(
                argument.parameter.clone().ok_or("AttributeError")?,
            )),
            (true, Original::Compiled(CV::CompiledParameterRead(read))) => {
                Self::Parameter(Parameter::Compiled(read.parameter.clone()))
            }
            (false, Original::Expression(E::ProjectSQLBoundLiteral(literal))) => {
                Self::Slot(parameters::Slot::Project(literal.r#use.slot.clone()))
            }
            (false, Original::Compiled(CV::CompiledBoundLiteral(literal))) => {
                Self::Slot(parameters::Slot::Compiled(literal.r#use.slot.clone()))
            }
            _ => return Err("AttributeError"),
        })
    }
    /// Python `is`.
    fn is(&self, other: &Self) -> bool {
        use parameters::Slot as S;
        match (self, other) {
            (Self::Slot(S::Project(a)), Self::Slot(S::Project(b))) => Arc::ptr_eq(a, b),
            (Self::Slot(S::Compiled(a)), Self::Slot(S::Compiled(b))) => Arc::ptr_eq(a, b),
            (Self::Parameter(Parameter::Project(a)), Self::Parameter(Parameter::Project(b))) => {
                Arc::ptr_eq(a, b)
            }
            (Self::Parameter(Parameter::Compiled(a)), Self::Parameter(Parameter::Compiled(b))) => {
                Arc::ptr_eq(a, b)
            }
            _ => false,
        }
    }
    /// `use.slot is owner` (or None for a parameter owner).
    fn slot_is(&self, slot: Option<&parameters::Slot>) -> bool {
        match (self, slot) {
            (Self::Slot(_), Some(slot)) => self.is(&Self::Slot(slot.clone())),
            (Self::Parameter(_), None) => true,
            _ => false,
        }
    }
    /// `use.parameter is owner` (or None for a slot owner).
    fn parameter_is(&self, parameter: Option<&Parameter>) -> bool {
        match (self, parameter) {
            (Self::Parameter(_), Some(parameter)) => self.is(&Self::Parameter(parameter.clone())),
            (Self::Slot(_), None) => true,
            _ => false,
        }
    }
}

/// The shared per-leaf law of `verify_parameters` and `verify_row_parameters`: each leaf's use
/// is its own native use, ordinal and server index; one owner keeps one physical type.
fn parameter_leaves_correspond(
    artifact: &EmissionArtifactBase,
    leaves: &[(
        LeafOwner,
        bool,
        &Arc<parameters::NativeUse>,
        &Original,
        PlanRefOrRef,
    )],
) -> Check<Option<Vec<LeafOwner>>> {
    let tokens: Vec<_> = artifact
        .rendered
        .events
        .iter()
        .filter(|event| event.kind == "parameter")
        .collect();
    if artifact.parameter_uses.len() != leaves.len()
        || tokens.len() != leaves.len()
        || i64::try_from(leaves.len()).unwrap_or(i64::MAX)
            > checked_limits(&artifact.request)?.parameters
    {
        return Ok(None);
    }
    let mysql = artifact.request.family == "mysql";
    let mut seen: Vec<(LeafOwner, (i64, String))> = Vec::new();
    for (ordinal, ((use_, (owner, named, leaf_use, original, subject)), token)) in artifact
        .parameter_uses
        .iter()
        .zip(leaves)
        .zip(tokens)
        .enumerate()
    {
        let index = match seen.iter().position(|(seen_owner, _)| seen_owner.is(owner)) {
            Some(at) => at,
            None => {
                seen.push((
                    owner.clone(),
                    (seen.len() as i64 + 1, use_.physical_type.clone()),
                ));
                seen.len() - 1
            }
        };
        let (index, physical) = &seen[index].1;
        let ordinal = ordinal as i64;
        let token_subject = match &token.subject {
            crate::_project::project_sql_emission_rendering::Subject::Ref(reference) => {
                Some(reference)
            }
            crate::_project::project_sql_emission_rendering::Subject::Scope(_)
            | crate::_project::project_sql_emission_rendering::Subject::CompiledScope => None,
        };
        if !Arc::ptr_eq(use_, leaf_use)
            || !same_original(&use_.original, original)
            || !(if *named {
                owner.parameter_is(use_.parameter.as_ref()) && use_.slot.is_none()
            } else {
                owner.slot_is(use_.slot.as_ref()) && use_.parameter.is_none()
            })
            || use_.ordinal != ordinal
            || use_.server_index != (if mysql { ordinal + 1 } else { *index })
            || use_.physical_type != *physical
            || !token_subject.is_some_and(|reference| subject.is(reference))
        {
            return Ok(None);
        }
    }
    Ok(Some(seen.into_iter().map(|(owner, _)| owner).collect()))
}

/// `a is b` of two originals (by their plan refs' identity).
fn same_original(a: &Original, b: &Original) -> bool {
    match (a.r#ref(), b.r#ref()) {
        (parameters::OriginalRef::Project(a), parameters::OriginalRef::Project(b)) => {
            Arc::ptr_eq(&a, &b)
        }
        (parameters::OriginalRef::Compiled(a), parameters::OriginalRef::Compiled(b)) => {
            Arc::ptr_eq(&a, &b)
        }
        _ => false,
    }
}

/// A token's expected subject: a plan ref (`leaf.site.ref`, `leaf.original.ref`).
enum PlanRefOrRef {
    Ref(Arc<Ref>),
    Original(parameters::OriginalRef),
}
impl PlanRefOrRef {
    fn is(&self, reference: &rows::PlanRef) -> bool {
        match (self, reference) {
            (Self::Ref(a), rows::PlanRef::Project(b)) => Arc::ptr_eq(a, b),
            (Self::Original(parameters::OriginalRef::Project(a)), rows::PlanRef::Project(b)) => {
                Arc::ptr_eq(a, b)
            }
            (Self::Original(parameters::OriginalRef::Compiled(a)), rows::PlanRef::Compiled(b)) => {
                Arc::ptr_eq(a, b)
            }
            _ => false,
        }
    }
}

/// `leaf.site.ref`.
fn site_ref(site: &parameters::Site) -> PlanRefOrRef {
    match site {
        parameters::Site::Project(site) => PlanRefOrRef::Ref(site.r#ref.clone()),
        parameters::Site::Compiled(site) => {
            PlanRefOrRef::Original(parameters::OriginalRef::Compiled(site.r#ref.clone()))
        }
    }
}

/// py: `_project/project_sql_emission_verification.py:1228`
pub fn verify_parameters(artifact: &EmissionArtifactBase) -> Check<bool> {
    use crate::py::{SQLColumnOrSQLLiteralColumn as C, SQLSelectOrSQLRowQueryOrSQLJoinQuery as Q};
    let plan = artifact.request.plan().map_err(|_| "ValueError")?;
    if !_same(&artifact.fixed_values, &plan.fixed_envelope.values) {
        return Ok(false);
    }
    let Q::SQLSelect(select) = &artifact.ast else {
        return Err("AttributeError");
    };
    let mut leaves = Vec::new();
    for body in select
        .ctes
        .iter()
        .map(|cte| &cte.body)
        .chain(std::iter::once(select))
    {
        for column in &body.columns {
            let C::SQLLiteralColumn(column) = column else {
                continue;
            };
            let Some(value) = &column.value else {
                continue;
            };
            for node in parameters::value_nodes(value) {
                if let ValueNode::SQLParameter(leaf) = node {
                    leaves.push(leaf);
                }
            }
        }
    }
    let described = leaves
        .iter()
        .map(|leaf| {
            Ok((
                LeafOwner::of(&leaf.original, false)?,
                false,
                &leaf.r#use,
                &leaf.original,
                site_ref(&leaf.site),
            ))
        })
        .collect::<Check<Vec<_>>>()?;
    let Some(seen) = parameter_leaves_correspond(artifact, &described)? else {
        return Ok(false);
    };
    Ok(seen.len() == plan.literal_slots.len()
        && plan.literal_slots.iter().all(|slot| {
            seen.iter()
                .any(|owner| owner.is(&LeafOwner::Slot(parameters::Slot::Project(slot.clone()))))
        }))
}

/// py: `_project/project_sql_emission_verification.py:1275`
/// Independent child order from the retained operand links, not node fields: each parent's
/// children by operand position (keyed by the parent ref's identity).
pub fn _operand_children(
    plan: &ProjectSQLPlan,
) -> Result<IndexMap<*const Ref, Vec<Arc<Ref>>>, &'static str> {
    let mut children: IndexMap<*const Ref, Vec<(i64, &Arc<Ref>)>> = IndexMap::new();
    for operand in &plan.operands {
        children
            .entry(Arc::as_ptr(&operand.parent))
            .or_default()
            .push((operand.position, &operand.child));
    }
    let mut result = IndexMap::new();
    for (parent, mut items) in children {
        // Python sorts (position, child) pairs: a repeated position compares the refs, which
        // raises TypeError; either way the positions are not 0..n.
        items.sort_by_key(|(position, _)| *position);
        if !items
            .iter()
            .enumerate()
            .all(|(i, (position, _))| *position == i as i64)
        {
            return Err("operand positions");
        }
        result.insert(
            parent,
            items.into_iter().map(|(_, child)| child.clone()).collect(),
        );
    }
    Ok(result)
}

/// py: `_project/project_sql_emission_verification.py:1291`
/// Independently recover the E9 source class from the retained value tree.
pub fn _decimal_operand_origin(ast: &Ast, value: &RowValue, family: &str) -> Option<&'static str> {
    let realization = rows::realization_of(ast, value, family);
    let source_field = matches!(
        value,
        RowValue::SQLStageReference(r) if r.column.field.is_some() && r.column.source_port.is_some()
    );
    let computed = family == "postgres"
        && matches!(
            value,
            RowValue::SQLStageReference(_) | RowValue::SQLOperation(_)
        );
    let parameter = matches!(value, RowValue::SQLParameterRead(_));
    match realization.tag.as_str() {
        "Decimal" if parameter => Some("decimal_parameter"),
        "Decimal" => (source_field
            || computed && rows::_decimal_parameters(family, &realization).is_some())
        .then_some("decimal"),
        "Int" => {
            if let Some((tag, PyValue::Int(_))) = rows::_static_literal_value(ast, value)
                && tag == "Int"
            {
                return Some("int_literal");
            }
            if parameter {
                return Some("int_parameter");
            }
            (source_field || computed && rows::proven_int_bounds(&realization).is_some())
                .then_some("int")
        }
        _ => None,
    }
}

/// py: `_project/project_sql_emission_verification.py:1327`
pub fn _float_literal_value(ast: &Ast, value: &RowValue) -> Option<f64> {
    // `parameters.value_nodes` reads a literal chain only: any other value raises
    // AttributeError, which reads as None.
    let chain = chain_of(value)?;
    let nodes = parameters::value_nodes(&chain);
    let leaf = nodes.last()?;
    if !matches!(leaf, ValueNode::SQLLiteral(_) | ValueNode::SQLParameter(_))
        || parameters::tag_of(ast, leaf.original()) != Some("Float")
    {
        return None;
    }
    match parameters::result_value(ast, &chain) {
        Ok(PyValue::Float(result)) if result.is_finite() => Some(result),
        _ => None,
    }
}

/// `value.original.expression.operator` of an operation's original node.
fn operator<'a>(ast: &'a Ast, original: &ProjectSQLExpression) -> Option<&'a str> {
    match original {
        ProjectSQLExpression::ProjectSQLBinary(e) => Some(&ast.get(e.expression).operator),
        ProjectSQLExpression::ProjectSQLUnary(e) => Some(&ast.get(e.expression).operator),
        ProjectSQLExpression::ProjectSQLComparison(e) => Some(&ast.get(e.expression).operator),
        _ => None,
    }
}

/// `value.original.callee_symbol.name` of a scalar call.
fn callee(original: &ProjectSQLExpression) -> Option<&str> {
    match original {
        ProjectSQLExpression::ProjectSQLScalarCall(e) => Some(&e.callee_symbol.name),
        _ => None,
    }
}

/// py: `_project/project_sql_emission_verification.py:1342`
pub fn _row_realization(
    ast: &Ast,
    request: &PreparedEmission,
    expression: &ProjectSQLExpression,
    operands: &[Arc<Realization>],
    operand_values: &[RowValue],
) -> Check<Arc<Realization>> {
    #[cfg(feature = "forge-hooks")]
    let _caller = pietto_project_core::_project::forge_hooks::frame(
        "project_sql_emission_verification._row_realization",
    );
    let _frame = crate::frames::enter("_row_realization");
    let kind = match expression {
        E::ProjectSQLIsNull(_) => "null_test",
        E::ProjectSQLComparison(_) => "comparison",
        E::ProjectSQLBetween(_) => "between",
        E::ProjectSQLUnary(_) => "unary",
        E::ProjectSQLBinary(_) => "binary",
        E::ProjectSQLConditional(_) => "conditional",
        E::ProjectSQLMembership(_) => "membership",
        E::ProjectSQLCast(_) => "cast",
        E::ProjectSQLScalarCall(_) | E::ProjectSQLAggregateArgumentCall(_) => "scalar_call",
        _ => return Err("logical expression kind"),
    };
    let (Some(tag), Some(nullable)) = (
        rows::value_tag(expression),
        rows::value_nullable(expression),
    ) else {
        return Err("logical type evidence");
    };
    let tag = tag.as_str();
    let family = request.family.as_str();
    let mysql = family == "mysql";
    let operator = if matches!(kind, "unary" | "binary" | "comparison") {
        operator(ast, expression)
    } else {
        None
    };
    let at = |index: usize| operands.get(index).ok_or("IndexError");
    let rows_both_sides = crate::frames::genexpr(|| operand_values.iter().all(_reads_row));
    let float_cell = (mysql
        && rows_both_sides
        && (matches!(operator, Some("==" | "!="))
            || kind == "scalar_call" && callee(expression) == Some("same_value")))
    .then(|| rows::mysql_float_cell(ast, request, expression))
    .flatten();
    let resolved = match kind {
        "scalar_call" => {
            let symbol = match expression {
                E::ProjectSQLScalarCall(call) => &call.callee_symbol,
                E::ProjectSQLAggregateArgumentCall(call) => &call.callee_symbol,
                _ => unreachable!("a scalar call"),
            };
            let statics: Vec<_> = operand_values
                .iter()
                .map(|value| rows::_static_literal_value(ast, value))
                .collect();
            // S01: emission's blockers, which verification re-derives first, leave a MySQL
            // target-checked `abs` only in its cell.
            rows::resolved_scalar_call_realization(
                family,
                symbol,
                tag,
                &nullable,
                operands,
                Some(statics.as_slice()),
                rows_both_sides,
                float_cell.as_ref(),
                rows::repeatable_scalar_operands(ast, operand_values),
                mysql,
            )
        }
        "conditional" => rows::resolved_conditional_realization(family, tag, &nullable, operands),
        "membership" => {
            let row_option_pair = _reads_row(operand_values.first().ok_or("IndexError")?)
                && crate::frames::genexpr(|| operand_values[1..].iter().any(_reads_row));
            rows::resolved_membership_realization(family, tag, &nullable, operands, row_option_pair)
        }
        "cast" => rows::resolved_cast_realization(family, tag, &nullable, at(0)?),
        "unary" if operator == Some("not") => {
            if tag != "Bool"
                || operands.len() != 1
                || operands[0].tag != "Bool"
                || !rows::kind_is(&operands[0].domain, "bool01")
            {
                return Err("unary not domain");
            }
            return Ok(rows::_bool(family, &nullable));
        }
        "comparison" if matches!(operator, Some("like" | "not like")) => {
            rows::resolved_like_realization(family, tag, &nullable, at(0)?, at(1)?)
        }
        "comparison" => rows::resolved_comparison_realization(
            family,
            tag,
            &nullable,
            at(0)?,
            at(1)?,
            operator,
            rows_both_sides,
            float_cell.as_ref(),
        ),
        _ => {
            let binary = kind == "binary";
            let floats: Option<Vec<f64>> = operand_values
                .iter()
                .map(|value| _float_literal_value(ast, value))
                .collect();
            // A unary passes its one value, which the law reads as no pair.
            let float_values = match floats.as_deref() {
                Some(&[left, right]) => Some((left, right)),
                _ => None,
            };
            let origins: Vec<Option<String>> = operand_values
                .iter()
                .map(|value| _decimal_operand_origin(ast, value, family).map(str::to_owned))
                .collect();
            let mysql_float = mysql && {
                let plan = request.plan().map_err(|_| "ValueError")?;
                rows::mysql_float_arithmetic_cell(ast, &plan, expression, operand_values)
                    && _mysql_float_shape(ast, operand_values, false)
                    // E4B P7: `*` beside a header parameter stays refused (MC.05's guard would
                    // repeat its one read).
                    && !(operator == Some("*")
                        && operand_values
                            .iter()
                            .any(|value| matches!(value, RowValue::SQLParameterRead(_))))
                    // E4B P9: the JOIN, its inputs and `on`, and the operation's place.
                    && _mysql_float_join(ast, &plan, expression)
            };
            let operands: Vec<&Realization> = operands.iter().map(Arc::as_ref).collect();
            return resolved_row_realization(
                family,
                kind,
                operator,
                tag,
                &nullable,
                &operands,
                binary
                    && origins
                        .iter()
                        .all(|origin| origin.as_deref() == Some("decimal")),
                (binary && origins.len() == 2).then_some(origins.as_slice()),
                float_values,
                None,
                None,
                // S01, S15 and R08: emission's blockers leave a MySQL target-checked sign or
                // arithmetic, a `%` and an Int `/` only in their cells.
                mysql && matches!(kind, "unary" | "binary"),
                mysql && binary,
                mysql && binary,
                mysql_float,
            )
            .map(Arc::new);
        }
    };
    resolved.map_err(|problem| problem.1)
}

/// The constant chain a row value is, or None (`parameters.value_nodes` reads no other value).
fn chain_of(value: &RowValue) -> Option<Chain> {
    match value {
        RowValue::SQLNull(v) => Some(Chain::SQLNull(v.clone())),
        RowValue::SQLAnchor(v) => Some(Chain::SQLAnchor(v.clone())),
        RowValue::SQLUnary(v) => Some(Chain::SQLUnary(v.clone())),
        _ => None,
    }
}

/// py: `_project/project_sql_emission_verification.py:1541`
/// Independent E4 and E4B operand shape: a source field read, or one level deep a Float `+`,
/// `-`, `*` or `-` sign of this shape, and beside it a field read, one literal chain of at most
/// one sign over a Float literal or, beside a field read only, a Float header parameter read.
pub fn _mysql_float_shape(ast: &Ast, values: &[RowValue], inner: bool) -> bool {
    #[cfg(feature = "forge-hooks")]
    if let Some(replaced) = crate::_project::forge_hooks::hook::<fn(&Ast, &[RowValue], bool) -> bool>(
        "verification._mysql_float_shape",
    ) {
        return replaced(ast, values, inner);
    }
    let field = |value: &RowValue| {
        matches!(value, RowValue::SQLStageReference(read)
            if read.column.field.is_some() && read.column.source_port.is_some())
    };
    let literal = |value: &RowValue| {
        _float_literal_value(ast, value).is_some()
            && chain_of(value).is_some_and(|chain| {
                let nodes = parameters::value_nodes(&chain);
                let signs: Vec<Option<&str>> = nodes[..nodes.len().saturating_sub(2)]
                    .iter()
                    .map(|node| node.original().operator(ast))
                    .collect();
                signs.is_empty() || signs == [Some("-")]
            })
    };
    let float_parameter = |value: &RowValue| matches!(value, RowValue::SQLParameterRead(read) if read.realization.tag == "Float");
    // shortcut: an operation without an operator reads as not nested (Python raises
    // AttributeError there); an E4 cell's operations are all arithmetic or signs.
    let nested: Vec<&Arc<rows::SQLOperation>> = values
        .iter()
        .filter_map(|value| match value {
            RowValue::SQLOperation(operation)
                if !inner
                    && operation.realization.tag == "Float"
                    && matches!(
                        (operation.kind.as_str(), operator(ast, &operation.original)),
                        ("arithmetic", Some("+" | "-" | "*")) | ("sign", Some("-"))
                    )
                    && _mysql_float_shape(ast, &operation.operands, true) =>
            {
                Some(operation)
            }
            _ => None,
        })
        .collect();
    let others: Vec<&RowValue> = values
        .iter()
        .filter(|value| {
            !field(value)
                && !matches!(value, RowValue::SQLOperation(operation)
                    if nested.iter().any(|item| Arc::ptr_eq(item, operation)))
        })
        .collect();
    let parameter = others
        .iter()
        .any(|value| matches!(value, RowValue::SQLParameterRead(_)));
    nested.len() + values.iter().filter(|value| field(value)).count() > 0
        && nested.len() <= 1
        && others
            .iter()
            .all(|value| literal(value) || float_parameter(value))
        && !(values.len() == 1 && !others.is_empty())
        // P7: a parameter stands beside a field, its operation under a sign.
        && !(parameter && !nested.is_empty())
        && !(values.len() == 2
            && nested.iter().any(|value| {
                value
                    .operands
                    .iter()
                    .any(|item| matches!(item, RowValue::SQLParameterRead(_)))
            }))
}

/// py: `_project/project_sql_emission_verification.py:1606`
/// Independent E4B P9 law: no JOIN, or one INNER or LEFT JOIN of two inputs that each read a
/// source binding of the plan directly, every binding of the query's own module, in a body
/// with no `let` and no block read, where `operation` is the whole value of a SELECT item; its
/// `on` is one `==` of an Int or a Text field of each input, or, with no WHERE, S06's tree.
pub fn _mysql_float_join(
    ast: &Ast,
    plan: &ProjectSQLPlan,
    operation: &ProjectSQLExpression,
) -> bool {
    #[cfg(feature = "forge-hooks")]
    if let Some(replaced) = crate::_project::forge_hooks::hook::<
        fn(&Ast, &ProjectSQLPlan, &ProjectSQLExpression) -> bool,
    >("verification._mysql_float_join")
    {
        return replaced(ast, plan, operation);
    }
    use pietto_ast::ast_nodes::AuthoredJoinKind;
    use pietto_project_core::_project::module_catalog::authored_definitions;
    let Some(join) = plan.joins.first() else {
        return true;
    };
    let owner = &plan.scope.selected_owner;
    let module = &plan.scope.completed.semantic_result.modules[owner.module_position as usize];
    let authored = authored_definitions(ast, module)[owner.declaration_position as usize];
    if plan.joins.len() != 1
        || !matches!(join.kind, AuthoredJoinKind::Inner | AuthoredJoinKind::Left)
        || !plan.join_inputs.iter().all(|item| {
            item.producer
                .as_ref()
                .is_some_and(|producer| plan.sources.iter().any(|binding| Arc::ptr_eq(&binding.r#ref, producer)))
        })
        || plan
            .sources
            .iter()
            .any(|binding| !Arc::ptr_eq(&binding.module, module))
        // `getattr(authored, "naming_declarations", None) != ()`.
        || rows::authored_body(ast, authored)
            .is_none_or(|body| !body.naming_declarations.is_empty())
        || !plan.expression_block_uses.is_empty()
        || plan
            .projections
            .iter()
            .all(|item| !Arc::ptr_eq(&item.expression, operation.r#ref()))
    {
        return false;
    }
    let inner = join.kind == AuthoredJoinKind::Inner;
    let at = |reference: &Arc<Ref>| rows::_planned(plan, reference);
    let pair = |expression: Option<&E>, wanted: &str, tags: &[&str]| -> bool {
        let Some(E::ProjectSQLComparison(comparison)) = expression else {
            return false;
        };
        if ast.get(comparison.expression).operator != wanted {
            return false;
        }
        let sides = [at(&comparison.left), at(&comparison.right)];
        let inputs: Vec<&Arc<Ref>> = sides
            .iter()
            .filter_map(|side| match side {
                Some(E::ProjectSQLMatchReference(side)) => plan
                    .join_ports
                    .iter()
                    .find(|port| Arc::ptr_eq(&port.r#ref, &side.port))
                    .and_then(|port| port.input.as_ref()),
                _ => None,
            })
            .collect();
        let tag = |side: Option<&E>| side.and_then(rows::value_tag);
        inputs.len() == 2
            && !Arc::ptr_eq(inputs[0], inputs[1])
            && tag(sides[0]) == tag(sides[1])
            && tag(sides[0]).is_some_and(|tag| tags.contains(&tag.as_str()))
    };
    let float_key = |expression: Option<&E>| match expression {
        Some(E::ProjectSQLUnary(unary)) if ast.get(unary.expression).operator == "not" => {
            inner && pair(at(&unary.operand), "!=", &["Float"])
        }
        other => pair(other, "==", &["Float"]),
    };
    let on = join.on.as_ref().and_then(at);
    pair(on, "==", &["Int", "Text"])
        || plan.filters.is_empty()
            && (float_key(on)
                || matches!(on, Some(E::ProjectSQLBinary(binary))
                    if ast.get(binary.expression).operator == "and"
                        && float_key(at(&binary.left))
                        && pair(at(&binary.right), "==", &["Text"])))
}

/// py: `_project/project_sql_emission_verification.py:1693`
/// Independent S15 operand carrier: two BIGINT (Int) or DOUBLE (Float) fields of the result's
/// tag.
pub fn _mysql_remainder_operands(tag: &str, operands: &[&Realization]) -> bool {
    #[cfg(feature = "forge-hooks")]
    if let Some(replaced) = crate::_project::forge_hooks::hook::<fn(&str, &[&Realization]) -> bool>(
        "verification._mysql_remainder_operands",
    ) {
        return replaced(tag, operands);
    }
    let storage = match tag {
        "Int" => "my_bigint",
        "Float" => "my_double",
        _ => return false,
    };
    operands.len() == 2
        && operands.iter().all(|item| {
            item.tag == tag && dict_eq(&item.storage, &dict(&[("kind", storage)])) && !item.binding
        })
}

/// py: `_project/project_sql_emission_verification.py:1705`
/// Independent R08 law (D77.27): a literal dividend of 0 or more over an Int field of a
/// SMALLINT, INT or BIGINT storage, or such a field over a literal divisor of 2 or more; a
/// literal is the single SIGNED value an Int literal token realizes, and no field proves
/// anything.
pub fn _mysql_division_operands(operands: &[&Realization]) -> bool {
    #[cfg(feature = "forge-hooks")]
    if let Some(replaced) = crate::_project::forge_hooks::hook::<fn(&[&Realization]) -> bool>(
        "verification._mysql_division_operands",
    ) {
        return replaced(operands);
    }
    let literal = |item: &Realization, low: i64| {
        dict_eq(&item.storage, &dict(&[("kind", "my_signed_int")]))
            && !item.binding
            && item
                .proven_int_range
                .is_some_and(|(a, b)| low <= a && a == b)
    };
    let field = |item: &Realization| {
        ["my_smallint", "my_int", "my_bigint"]
            .iter()
            .any(|kind| dict_eq(&item.storage, &dict(&[("kind", kind)])))
            && !item.binding
    };
    let [left, right] = operands else {
        return false;
    };
    literal(left, 0) && field(right) || field(left) && literal(right, 2)
}

/// py: `_project/project_sql_emission_verification.py:1735`
/// Existing independent physical-law checker over closed resolved inputs.
///
/// A comparison requires `rows_both_sides` and takes `float_cell` (see the shared comparison
/// law). The former S01 flag is ignored: the operands supply the signed check.
/// `mysql_remainder` marks an S15 cell, `mysql_division` an
/// R08 one and `mysql_float` an MC E4 one, which its caller derives. `Err` is the
/// raised exception: a `ValueError`'s message (a comparison's problem detail), or the name of
/// another one.
pub fn resolved_row_realization(
    family: &str,
    kind: &str,
    operator: Option<&str>,
    tag: &str,
    nullable: &BoolOrStr,
    operands: &[&Realization],
    direct_decimal_sources: bool,
    decimal_operand_origins: Option<&[Option<String>]>,
    float_values: Option<(f64, f64)>,
    rows_both_sides: Option<bool>,
    float_cell: Option<&rows::Cell>,
    _mysql_checked: bool,
    mysql_remainder: bool,
    mysql_division: bool,
    mysql_float: bool,
) -> Result<Realization, &'static str> {
    // Test seam: installed, Python's `_folding(law)` (every pair of Float literals as 1.0 * 1.0).
    #[cfg(feature = "forge-hooks")]
    let float_values =
        match crate::_project::forge_hooks::hook::<fn()>("verification.resolved_row_realization") {
            Some(_) => float_values.map(|_| (1.0, 1.0)),
            None => float_values,
        };
    let nullable_false = matches!(nullable, BoolOrStr::Bool(false));
    let binary = kind == "binary";
    // S15: a MySQL `%` over two fields of one BIGINT or DOUBLE carrier, NULL for a zero divisor.
    let signed = || !operands.is_empty() && operands.iter().all(|v| grouping::mysql_signed_int(v));
    let remainder = family == "mysql"
        && binary
        && operator == Some("%")
        && !nullable_false
        && (mysql_remainder && _mysql_remainder_operands(tag, operands)
            || tag == "Int" && operands.len() == 2 && signed());
    // R08: a MySQL Int `/` that its literal operand proves, NULL for a zero divisor.
    let division = mysql_division
        && family == "mysql"
        && binary
        && operator == Some("/")
        && tag == "Int"
        && !nullable_false
        && _mysql_division_operands(operands);
    let boolean = || {
        let kind = rows::BOOL_RESULT
            .iter()
            .find(|(f, _)| *f == family)
            .ok_or("KeyError")?
            .1;
        Ok(Realization::new(
            "Bool",
            dict(&[("kind", kind)]),
            nullable.clone(),
            dict(&[("kind", "bool01")]),
            None,
        ))
    };
    let float_result = || {
        Realization::new(
            "Float",
            dict(&[(
                "kind",
                if family == "postgres" {
                    "pg_float8"
                } else {
                    "my_double"
                },
            )]),
            nullable.clone(),
            dict(&[("kind", "finite_float"), ("format", "binary64")]),
            None,
        )
    };
    if kind == "null_test" {
        if tag != "Bool" || !nullable_false {
            return Err("null test result");
        }
        return boolean();
    }
    if kind == "comparison" {
        let Some(rows_both_sides) = rows_both_sides else {
            return Err("comparison row reads");
        };
        let [left, right] = operands else {
            return Err("unpack");
        };
        return rows::resolved_comparison_realization(
            family,
            tag,
            nullable,
            left,
            right,
            operator,
            rows_both_sides,
            float_cell,
        )
        .map(|result| (*result).clone())
        .map_err(|problem| problem.1);
    }
    if kind == "between" {
        let [first, lower, upper] = operands else {
            return Err("unpack");
        };
        if tag != "Bool"
            || !rows::COMPARABLE.contains(&first.tag.as_str())
                && !matches!(first.tag.as_str(), "UUID" | "Bool")
            || lower.tag != first.tag
            || upper.tag != first.tag
            || rows::_typed_null(first)
            || rows::_typed_null(lower) && rows::_typed_null(upper)
        {
            return Err("between domain");
        }
        let bounds: Vec<_> = [lower, upper]
            .into_iter()
            .filter(|v| !rows::_typed_null(v))
            .collect();
        if first.tag == "Bool"
            && (!rows::bool_carrier(family, first)
                || bounds.iter().any(|v| !rows::bool_carrier(family, v)))
        {
            return Err("between domain");
        }
        let keys = |r: &Realization, names: &[&str]| -> Vec<Option<Value>> {
            names.iter().map(|k| r.domain.get(*k).cloned()).collect()
        };
        let text = ["encoding", "collation", "padding"];
        if first.tag == "Text" && bounds.iter().any(|v| keys(first, &text) != keys(v, &text)) {
            return Err("text between domain");
        }
        let decimal = ["precision", "scale"];
        if first.tag == "Decimal"
            && bounds.iter().any(|v| {
                !dict_eq(&first.storage, &v.storage) || keys(first, &decimal) != keys(v, &decimal)
            })
        {
            return Err("decimal between parameters");
        }
        if ["Timestamp", "Date", "UUID"].contains(&first.tag.as_str())
            && bounds
                .iter()
                .any(|v| !dict_eq(&first.storage, &v.storage) || !dict_eq(&first.domain, &v.domain))
        {
            return Err("temporal or UUID between carrier");
        }
        if first.tag == "Float"
            && !std::iter::once(first)
                .chain(bounds.iter().copied())
                .all(|v| _float_carrier(v, Some(family), true))
        {
            return Err("float between carrier");
        }
        return boolean();
    }
    if binary && operator.is_some_and(|o| rows::LOGICAL.contains(&o)) {
        if tag != "Bool"
            || operands.iter().any(|item| {
                item.tag != "Bool"
                    || !item
                        .domain
                        .get("kind")
                        .is_some_and(|k| rows::str_is(k, "bool01"))
            })
        {
            return Err("logical domain");
        }
        return boolean();
    }
    if binary
        && tag == "Decimal"
        && operands
            .iter()
            .all(|item| matches!(item.tag.as_str(), "Decimal" | "Int"))
    {
        let defaults = [None, None];
        let direct = [Some("decimal".to_owned()), Some("decimal".to_owned())];
        let origins = decimal_operand_origins.unwrap_or(if direct_decimal_sources {
            &direct
        } else {
            &defaults
        });
        if origins.len() != 2 || origins.iter().any(Option::is_none) {
            return Err("decimal direct source operands");
        }
        let mut parameters = Vec::new();
        // Python's strict zip fails only once the shorter side runs out.
        for (item, origin) in operands.iter().zip(origins) {
            parameters.push(
                rows::decimal_operand_parameters(family, item, origin.as_deref())
                    .ok_or("decimal source carrier")?,
            );
        }
        let [left, _] = operands else {
            return Err("zip() arguments differ in length");
        };
        let [(left_precision, left_scale), (right_precision, right_scale)] = parameters[..] else {
            unreachable!("two operands")
        };
        let from_parameter = origins
            .iter()
            .any(|o| o.as_deref() == Some("decimal_parameter"));
        let all_decimal = operands.iter().all(|item| item.tag == "Decimal");
        let (precision, scale) = match operator {
            Some("+" | "-") => {
                if all_decimal && from_parameter && left_scale == right_scale {
                    return Err("decimal direct source operands");
                }
                let other = !matches!(family, "postgres" | "mysql");
                if other && operands.iter().any(|item| item.tag == "Int") {
                    return Err("decimal int target");
                }
                if other && left_scale != right_scale {
                    return Err("decimal scale mismatch");
                }
                let scale = left_scale.max(right_scale);
                (
                    (left_precision - left_scale).max(right_precision - right_scale) + 1 + scale,
                    scale,
                )
            }
            Some("*") if !all_decimal && operands.iter().any(|item| item.tag == "Decimal") => {
                if !matches!(family, "postgres" | "mysql") {
                    return Err("decimal int target");
                }
                let (precision, scale, digits) = if left.tag == "Decimal" {
                    (left_precision, left_scale, right_precision)
                } else {
                    (right_precision, right_scale, left_precision)
                };
                (
                    precision + if family == "mysql" { digits } else { 19 },
                    scale,
                )
            }
            Some("*") if from_parameter => return Err("decimal direct source operands"),
            Some("*") if all_decimal => {
                (left_precision + right_precision, left_scale + right_scale)
            }
            _ => return Err("decimal operator"),
        };
        if precision > 65 || (family != "postgres" && scale > 30) {
            return Err("decimal result outside physical range");
        }
        let storage_kind = if family == "postgres" {
            "pg_numeric"
        } else {
            "my_decimal"
        };
        let number = |n: i64| Value::Int(PyInt::from(n));
        return Ok(Realization::new(
            "Decimal",
            dict_pairs(&[
                ("kind", rows::str_value(storage_kind)),
                ("precision", number(precision)),
                ("scale", number(scale)),
            ]),
            nullable.clone(),
            dict_pairs(&[
                ("kind", rows::str_value("decimal")),
                ("precision", number(precision)),
                ("scale", number(scale)),
            ]),
            None,
        ));
    }
    if kind == "unary" && tag == "Decimal" {
        let inner = match operands {
            [inner]
                if matches!(family, "postgres" | "mysql")
                    && matches!(operator, Some("+" | "-"))
                    && rows::_decimal_parameters(family, inner).is_some() =>
            {
                inner
            }
            _ => return Err("decimal sign carrier"),
        };
        return Ok(Realization::new(
            "Decimal",
            inner.storage.clone(),
            nullable.clone(),
            inner.domain.clone(),
            None,
        ));
    }
    if matches!(kind, "binary" | "unary")
        && tag == "Float"
        && operands.iter().all(|item| item.tag == "Float")
    {
        if binary && matches!(operator, Some("/" | "%")) {
            if !remainder
                && (family != "postgres"
                    || !operands
                        .iter()
                        .all(|item| _float_carrier(item, Some("postgres"), false)))
            {
                return Err("float division or remainder");
            }
            return Ok(float_result());
        }
        match float_values {
            Some((left, right)) if kind != "unary" => {
                let result = match operator {
                    Some("+") => Some(left + right),
                    Some("-") => Some(left - right),
                    Some("*") => Some(left * right),
                    _ => None,
                };
                // PostgreSQL's float8 `*` also fails a product of two non-zero values that
                // rounds to zero (22003 underflow); MySQL returns 0.0.
                if result.is_none_or(|result| {
                    !result.is_finite()
                        || operator == Some("*") && result == 0.0 && left != 0.0 && right != 0.0
                }) {
                    return Err("float result outside finite range");
                }
            }
            _ => {
                // E4: PostgreSQL's float8 sign is exact and its checked +, - and * refuse a
                // non-finite result (SQLSTATE 22003); in an MC E4 cell so do MySQL's DOUBLE `-`
                // and +, - and * (`*` guarded).
                let unary = kind == "unary";
                let postgres = family == "postgres"
                    && (if unary {
                        matches!(operator, Some("+" | "-"))
                    } else {
                        matches!(operator, Some("+" | "-" | "*"))
                    })
                    && operands
                        .iter()
                        .all(|item| _float_carrier(item, Some("postgres"), false));
                let mysql = family == "mysql"
                    && mysql_float
                    && (if unary {
                        operator == Some("-")
                    } else {
                        matches!(operator, Some("+" | "-" | "*"))
                    })
                    && operands
                        .iter()
                        .all(|item| _float_carrier(item, Some("mysql"), false) && !item.binding);
                if !(postgres || mysql) {
                    return Err("float literal operands");
                }
            }
        }
        return Ok(float_result());
    }
    if tag != "Int" || operands.iter().any(|item| item.tag != "Int") {
        return Err("arithmetic domain");
    }
    let int_range = |low: i128, high: i128| {
        let mut domain = dict(&[("kind", "int_range")]);
        domain.insert("min".to_owned(), rows::str_value(&low.to_string()));
        domain.insert("max".to_owned(), rows::str_value(&high.to_string()));
        domain
    };
    if binary && matches!(operator, Some("/" | "%")) {
        if family != "postgres" && !remainder && !division {
            return Err("integer division or remainder");
        }
        let (low, high) = rows::SIGNED64;
        return Ok(Realization::new(
            "Int",
            dict(&[(
                "kind",
                if family == "postgres" {
                    "pg_int8"
                } else {
                    "my_bigint"
                },
            )]),
            nullable.clone(),
            int_range(low.into(), high.into()),
            Some(rows::SIGNED64),
        ));
    }
    let typed_null = dict(&[("kind", "typed_null")]);
    let nulls: Vec<bool> = operands
        .iter()
        .map(|item| {
            item.nullable_true()
                && dict_eq(&item.storage, &typed_null)
                && dict_eq(&item.domain, &typed_null)
        })
        .collect();
    if binary && nulls.iter().filter(|n| **n).count() == 1 {
        // A typed NULL operand nulls every row; rendered as a CAST to the target's Int carrier,
        // which types the result beside any integer operand, it claims the single value 0,
        // which holds for no row.
        let other = operands[nulls
            .iter()
            .position(|n| !n)
            .ok_or("False is not in list")?];
        if rows::_arithmetic_storage(family, other, other).is_none() {
            return Err("typed null arithmetic carrier");
        }
        return Ok(Realization::new(
            "Int",
            dict(&[(
                "kind",
                if family == "postgres" {
                    "pg_int8"
                } else {
                    "my_signed_int"
                },
            )]),
            nullable.clone(),
            int_range(0, 0),
            Some((0, 0)),
        ));
    }
    let mut bounds: Vec<(i128, i128)> = Vec::new();
    for item in operands {
        let (low, high) = rows::proven_int_bounds(item).ok_or("int range proof")?;
        bounds.push((low.into(), high.into()));
    }
    let operand = |k: usize| operands.get(k).copied().ok_or("IndexError");
    let bound = |k: usize| bounds.get(k).copied().ok_or("IndexError");
    let (mut low, mut high, storage) = if kind == "unary" {
        if !matches!(operator, Some("+" | "-")) {
            return Err("unary operator");
        }
        let (a, b) = bound(0)?;
        let (low, high) = if operator == Some("-") {
            (-b, -a)
        } else {
            (a, b)
        };
        (
            low,
            high,
            rows::_arithmetic_storage(family, operand(0)?, operand(0)?),
        )
    } else {
        if !operator.is_some_and(|o| rows::ARITHMETIC.contains(&o)) {
            return Err("arithmetic operator");
        }
        let ((a0, a1), (b0, b1)) = (bound(0)?, bound(1)?);
        let (low, high) = match operator {
            Some("+") => (a0 + b0, a1 + b1),
            Some("-") => (a0 - b1, a1 - b0),
            _ => {
                let products = [a0 * b0, a0 * b1, a1 * b0, a1 * b1];
                (
                    *products.iter().min().expect("four"),
                    *products.iter().max().expect("four"),
                )
            }
        };
        (
            low,
            high,
            rows::_arithmetic_storage(family, operand(0)?, operand(1)?),
        )
    };
    let mut storage = storage.ok_or("integer result has no physical type")?;
    let binding = operands.iter().any(|item| item.binding);
    let (mut min, mut max) = rows::signed_range(&storage)
        .map(|(a, b)| (i128::from(a), i128::from(b)))
        .ok_or("integer result outside its physical range")?;
    let kind_is = |storage: &rows::Dict, name: &str| {
        storage.get("kind").is_some_and(|k| rows::str_is(k, name))
    };
    if (low < min || high > max)
        && family == "postgres"
        && (kind_is(&storage, "pg_int2") || kind_is(&storage, "pg_int4"))
    {
        // PostgreSQL computes a narrow operation that may leave its type in bigint; every
        // narrow exact range fits signed 64 bits.
        storage = dict(&[("kind", "pg_int8")]);
        (min, max) = (i64::MIN.into(), i64::MAX.into());
    }
    let checked = family == "postgres" && dict_eq(&storage, &dict(&[("kind", "pg_int8")]))
        // MySQL signed arithmetic raises 1690 (SQLSTATE 22003) on overflow.
        || family == "mysql" && signed();
    if (low < min || high > max) && !binding && checked && low <= max && high >= min {
        // Q2: PostgreSQL's checked bigint operators refuse a value outside signed 64 bits
        // (SQLSTATE 22003), so the result keeps the part of its exact range that meets them. A
        // disjoint range stays refused.
        (low, high) = (low.max(min), high.min(max));
    }
    let narrow = |n: i128| i64::try_from(n).expect("within a signed storage");
    if low < min || high > max {
        if !binding {
            return Err("integer result outside its physical range");
        }
        // The range is proved per binding; the template keeps its carrier.
        let mut result = Realization::new(
            "Int",
            storage,
            nullable.clone(),
            int_range(min, max),
            Some((narrow(min), narrow(max))),
        );
        result.binding = true;
        result.obligation = Some(rows::INT_RANGE_OBLIGATION.to_owned());
        return Ok(result);
    }
    let mut result = Realization::new(
        "Int",
        storage,
        nullable.clone(),
        int_range(low, high),
        Some((narrow(low), narrow(high))),
    );
    result.binding = binding;
    Ok(result)
}

/// py: `_project/project_sql_emission_verification.py:2108`
/// Independent R14/R19 order-key domain: exact Int/Bool/Text/Decimal, one Timestamp/Date
/// carrier of its reviewed representation, or a UUID, which orders by its 16 bytes as
/// unsigned big-endian values (a partition key too). A PostgreSQL Float, a window
/// distribution result too, compares by Float equality and orders by real value (E6).
pub fn _order_key(realization: &Realization, family: &str) -> bool {
    match realization.tag.as_str() {
        "Int" | "Bool" | "Text" | "Decimal" => true,
        "Float" => family == "postgres" && _float_carrier(realization, Some(family), true),
        "UUID" => _uuid_carrier(realization, family),
        _ => _temporal_carrier(realization),
    }
}

/// py: `_project/project_sql_emission_verification.py:2125`
pub fn _uuid_carrier(realization: &Realization, family: &str) -> bool {
    let storage = if family == "postgres" {
        "pg_uuid"
    } else {
        "my_uuid_bytes"
    };
    realization.tag == "UUID"
        && dict_eq(&realization.storage, &dict(&[("kind", storage)]))
        && dict_eq(
            &realization.domain,
            &dict(&[("kind", "uuid"), ("encoding", "standard_bytes")]),
        )
}

/// py: `_project/project_sql_emission_verification.py:2134`
/// Independent finite binary64 carrier of one family (either without one); `distribution`
/// also admits a window distribution result (comparisons).
pub fn _float_carrier(realization: &Realization, family: Option<&str>, distribution: bool) -> bool {
    let storages: &[&str] = match family {
        None => &["pg_float8", "my_double"],
        Some("postgres") => &["pg_float8"],
        Some(_) => &["my_double"],
    };
    let finite = dict(&[("kind", "finite_float"), ("format", "binary64")]);
    realization.tag == "Float"
        && storages
            .iter()
            .any(|kind| dict_eq(&realization.storage, &dict(&[("kind", kind)])))
        && (dict_eq(&realization.domain, &finite)
            || (distribution && dict_eq(&realization.domain, &dict(&[("kind", "float64")]))))
}

/// py: `_project/project_sql_emission_verification.py:2152`
/// Independent row-read test: only a literal chain, a header parameter or an operation over
/// those reads no row.
pub fn _reads_row(value: &RowValue) -> bool {
    let _frame = crate::frames::enter("_reads_row");
    match value {
        RowValue::SQLOperation(operation) => {
            operation.operands.is_empty()
                || crate::frames::genexpr(|| operation.operands.iter().any(_reads_row))
        }
        RowValue::SQLParameterRead(_)
        | RowValue::SQLAnchor(_)
        | RowValue::SQLUnary(_)
        | RowValue::SQLNull(_) => false,
        _ => true,
    }
}

/// py: `_project/project_sql_emission_verification.py:2165`
pub fn _temporal_carrier(realization: &Realization) -> bool {
    let storage = |pairs: &[(&str, &str)], fractional: bool| {
        let mut expected = dict(pairs);
        if fractional {
            expected.insert("fractional_seconds".to_owned(), Value::Int(PyInt::from(6)));
        }
        dict_eq(&realization.storage, &expected)
    };
    match realization.tag.as_str() {
        "Timestamp" => {
            dict_eq(&realization.domain, &dict(&[("kind", "timestamp")]))
                && (storage(&[("kind", "pg_timestamp")], true)
                    || storage(&[("kind", "my_datetime")], true))
        }
        "Date" => {
            dict_eq(&realization.domain, &dict(&[("kind", "date")]))
                && (storage(&[("kind", "pg_date")], false)
                    || storage(&[("kind", "my_date")], false))
        }
        _ => false,
    }
}

/// py: `_project/project_sql_emission_verification.py:2178`
pub const TARGET_CHECKED: &str = "target_checked_signed64_narrowing";

/// py: `_project/project_sql_emission_verification.py:2181`
/// Independent E4 image: a Float `+`, `-` or `*` with an operand no literal fold reads, whose
/// finite result the target's checked float8 or DOUBLE operator bounds (SQLSTATE 22003);
/// MySQL admits one only in an MC E4 cell.
pub fn _float_checked(ast: &Ast, _family: &str, value: &RowValue) -> bool {
    let RowValue::SQLOperation(value) = value else {
        return false;
    };
    value.kind == "arithmetic"
        && operator(ast, &value.original) != Some("%")
        && value.realization.tag == "Float"
        && (value.operands.iter()).any(|operand| _float_literal_value(ast, operand).is_none())
}

/// py: `_project/project_sql_emission_verification.py:2195`
/// Independent Q2 image: a static PostgreSQL bigint sign, arithmetic or `abs` whose exact
/// range, from its operands' proven ranges, leaves signed 64 bits, so the target's checked
/// operator bounds it; on MySQL a my_signed_int result, which only an S01 cell admits beyond
/// its range.
pub fn _target_checked(ast: &Ast, family: &str, value: &RowValue) -> bool {
    let RowValue::SQLOperation(value) = value else {
        return false;
    };
    let storage = match family {
        "postgres" => "pg_int8",
        "mysql" => "my_signed_int",
        _ => return false,
    };
    if value.realization.tag != "Int"
        || value.realization.binding
        || !dict_eq(&value.realization.storage, &dict(&[("kind", storage)]))
    {
        return false;
    }
    let mut bounds = Vec::new();
    for operand in &value.operands {
        let Some((low, high)) =
            rows::proven_int_bounds(&rows::realization_of(ast, operand, family))
        else {
            return false;
        };
        bounds.push((i128::from(low), i128::from(high)));
    }
    let operator = operator(ast, &value.original);
    let (low, high) = match (value.kind.as_str(), bounds.as_slice()) {
        ("scalar_call", [(low, high)]) if value.original.callee_name() == Some("abs") => {
            ((*low).max(-*high).max(0), (-*low).max(*high))
        }
        ("scalar_call", _) => return false,
        ("sign", [(low, high)]) if operator == Some("-") => (-*high, -*low),
        ("sign", [(low, high)]) => (*low, *high),
        ("arithmetic", [(a, b), (c, d)]) => match operator {
            Some("/" | "%") => return false,
            Some("+") => (a + c, b + d),
            Some("-") => (a - d, b - c),
            _ => {
                let products = [a * c, a * d, b * c, b * d];
                (
                    products.into_iter().min().expect("four"),
                    products.into_iter().max().expect("four"),
                )
            }
        },
        _ => return false,
    };
    low < -(1_i128 << 63) || high > (1_i128 << 63) - 1
}

/// py: `_project/project_sql_emission_verification.py:2242`
/// An Int arithmetic operand that is a typed NULL: rendered as a CAST to the target's Int
/// carrier, as the checked realization requires.
pub fn _null_cast(value: &RowValue, position: usize) -> bool {
    let RowValue::SQLOperation(value) = value else {
        return false;
    };
    value.kind == "arithmetic"
        && value.realization.tag == "Int"
        && matches!(value.operands.get(position), Some(RowValue::SQLNull(_)))
}

/// py: `_project/project_sql_emission_verification.py:2253`
/// Check that the first operand requires the target's signed bigint cast.
pub fn _int8_widened(ast: &Ast, family: &str, value: &RowValue) -> bool {
    let RowValue::SQLOperation(value) = value else {
        return false;
    };
    if family == "mysql" {
        return value.kind == "arithmetic"
            && value.original.operator(ast) == Some("%")
            && value.realization.tag == "Int"
            && value.operands.len() == 2
            && value.operands.iter().all(|operand| {
                matches!(rows::realization_of(ast, operand, family).storage.get("kind"),
                    Some(Value::Str(kind)) if matches!(kind.as_str(), Some("my_smallint" | "my_signed_int")))
            });
    }
    if family != "postgres" {
        return false;
    }
    match value.kind.as_str() {
        "scalar_call" if value.original.callee_name() != Some("abs") => return false,
        "scalar_call" | "sign" | "arithmetic" => {}
        _ => return false,
    }
    value.realization.tag == "Int"
        && dict_eq(&value.realization.storage, &dict(&[("kind", "pg_int8")]))
        && matches!(value.operands.len(), 1 | 2)
        && value.operands.iter().all(|item| {
            let realization = rows::realization_of(ast, item, family);
            matches!(
                realization.storage.get("kind"),
                Some(Value::Str(kind)) if matches!(kind.as_str(), Some("pg_int2" | "pg_int4"))
            )
        })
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

/// py: `_project/project_sql_emission_verification.py:2329`
/// Independently re-derive one window result's own physical realization.
pub fn _window_result_realization(
    family: &str,
    function: &str,
    arguments: &[Arc<windowing::WindowArgument>],
    retained: &(String, BoolOrStr),
) -> Result<Realization, &'static str> {
    let (tag, nullable) = (retained.0.as_str(), &retained.1);
    let lookup = |table: &[(&str, &'static str)]| {
        table
            .iter()
            .find(|(f, _)| *f == family)
            .map(|(_, kind)| *kind)
            .ok_or("KeyError")
    };
    if windowing::AGGREGATE.contains(&function) {
        let reads: Option<Vec<&Arc<StageColumn>>> =
            arguments.iter().map(|item| item.read.as_ref()).collect();
        let Some(reads) = reads.filter(|reads| reads.len() <= 1) else {
            return Err("aggregate window argument");
        };
        let argument = reads.first().map(|read| read.realization().as_ref());
        return _aggregate_result_realization(family, function, argument, retained, true);
    }
    if windowing::RANKING.contains(&function) || function == "ntile" {
        if tag != "Int" || !matches!(nullable, BoolOrStr::Bool(false)) {
            return Err("window rank result domain");
        }
        let (storage, bound) = if function == "ntile" {
            windowing::BUCKET_REALIZATION
                .iter()
                .find(|(f, _)| *f == family)
                .ok_or("KeyError")?
                .1
        } else {
            (lookup(windowing::RANK_STORAGE)?, windowing::RANK_MAX)
        };
        let mut domain = dict(&[("kind", "int_range"), ("min", "0")]);
        domain.insert("max".to_owned(), rows::str_value(&bound.to_string()));
        return Ok(Realization::new(
            "Int",
            dict(&[("kind", storage)]),
            BoolOrStr::Bool(false),
            domain,
            Some((0, bound)),
        ));
    }
    if windowing::DISTRIBUTION.contains(&function) {
        if tag != "Float" {
            return Err("window distribution result domain");
        }
        return Ok(Realization::new(
            "Float",
            dict(&[("kind", lookup(windowing::FLOAT_STORAGE)?)]),
            BoolOrStr::Bool(rows::truthy(nullable)),
            dict(&[("kind", "float64")]),
            None,
        ));
    }
    let values: Vec<&Arc<windowing::WindowArgument>> = arguments
        .iter()
        .filter(|item| item.role == "value")
        .collect();
    let [value] = values[..] else {
        return Err("window value result argument");
    };
    let default = arguments
        .iter()
        .find(|item| item.role == "default")
        .and_then(|item| match item.parameter {
            Some(_) => Some(windowing::BINDING_DEFAULT),
            None => item.literal.as_deref(),
        });
    if let Some(leaf) = &value.parameter {
        // A parameter value is its own anchor: a SIGNED anchor displays 21.
        let origin = if leaf.physical_type == "my_signed_int" {
            "literal"
        } else {
            "unsupported"
        };
        return resolved_window_value_result(family, &leaf.realization, origin, default, retained);
    }
    let read = value.read.as_ref().ok_or("window value result argument")?;
    // Keep the independent width check's own origin projection.
    resolved_window_value_result(
        family,
        read.realization(),
        _window_origin(read),
        default,
        retained,
    )
}

/// The origin class of a window value read: `aggregate`, `literal`, `field`, `window` or
/// `unsupported`.
fn _window_origin(read: &StageColumn) -> &'static str {
    use pietto_plan::py::SQLAnchorOrSQLUnary as Signed;
    if let Some(aggregate) = &read.aggregate {
        return if matches!(aggregate.kind.as_str(), "group_key" | "aggregate_result") {
            "aggregate"
        } else {
            "unsupported"
        };
    }
    if let Some(literal) = &read.literal {
        let mut value = match &literal.value {
            Chain::SQLNull(_) => return "unsupported",
            Chain::SQLAnchor(anchor) => Signed::SQLAnchor(anchor.clone()),
            Chain::SQLUnary(unary) => unary.operand.clone(),
        };
        loop {
            match value {
                Signed::SQLUnary(unary) => value = unary.operand.clone(),
                Signed::SQLAnchor(anchor) => {
                    return if anchor.physical_type == "my_signed_int" {
                        "literal"
                    } else {
                        "unsupported"
                    };
                }
            }
        }
    }
    match (&read.field, &read.window) {
        (Some(_), None) => "field",
        (None, Some(_)) => "window",
        _ => "unsupported",
    }
}

/// py: `_project/project_sql_emission_verification.py:2411`
/// Independent original value-result rule on resolved physical evidence. `Err` is the raised
/// exception: a `ValueError`'s message, or `KeyError`/`TypeError`.
pub fn resolved_window_value_result(
    family: &str,
    carrier: &Realization,
    origin: &str,
    default: Option<&str>,
    retained: &(String, BoolOrStr),
) -> Result<Realization, &'static str> {
    let (tag, nullable) = (
        retained.0.as_str(),
        BoolOrStr::Bool(rows::truthy(&retained.1)),
    );
    if tag != carrier.tag {
        return Err("window value result logical type");
    }
    if family == "mysql" && tag == "Bool" {
        return Err("MySQL Bool window value result outside Phase66");
    }
    if tag == "Text" {
        let width = windowing::text_default_width(default, family);
        if default.is_some_and(|d| d != "NULL") && width.is_none() {
            return Err("window Text default");
        }
        let mut storage = carrier.storage.clone();
        if family == "mysql"
            && let Some(token) = default.filter(|d| *d != "NULL")
        {
            let length =
                windowing::mysql_default_length(carrier, token).ok_or("window Text default")?;
            storage.insert("length".to_owned(), rows::int_value(length));
        }
        let mut domain = carrier.domain.clone();
        if let Some(width) = width
            && !matches!(domain.get("max_characters"), Some(Value::Null))
        {
            let current = match domain.get("max_characters") {
                None => return Err("KeyError"),
                Some(value) => py_number(value).ok_or("TypeError")?,
            };
            domain.insert(
                "max_characters".to_owned(),
                int_value(current.max(width.into())),
            );
        }
        return Ok(Realization::new(tag, storage, nullable, domain, None));
    }
    if tag != "Int" {
        return Ok(Realization::new(
            tag,
            carrier.storage.clone(),
            nullable,
            carrier.domain.clone(),
            None,
        ));
    }
    let (storage, domain) = resolved_window_integer_result(family, carrier, origin, default)?;
    let mut proof = rows::proven_int_bounds(carrier).ok_or("window value proof")?;
    if default == Some(windowing::BINDING_DEFAULT) {
        proof = (_I64_MIN, _I64_MAX);
    } else if let Some(default) = default.filter(|d| *d != "NULL") {
        // resolved_window_integer_result admitted it: a signed 64-bit decimal.
        let number: i64 = default.parse().expect("a signed64 default");
        proof = (proof.0.min(number), proof.1.max(number));
    }
    Ok(Realization::new(
        "Int",
        storage,
        nullable,
        domain,
        Some(proof),
    ))
}

/// py: `_project/project_sql_emission_verification.py:2441`
pub const _PG_INT_BITS: &[(&str, i64)] = &[("pg_int2", 16), ("pg_int4", 32), ("pg_int8", 64)];

/// py: `_project/project_sql_emission_verification.py:2442`
pub const _PG_INT_OF_BITS: &[(i64, &str)] = &[(16, "pg_int2"), (32, "pg_int4"), (64, "pg_int8")];

/// py: `_project/project_sql_emission_verification.py:2443`
pub const _MYSQL_FIELD_DISPLAY: &[(&str, i64)] =
    &[("my_smallint", 6), ("my_int", 11), ("my_bigint", 20)];

/// py: `_project/project_sql_emission_verification.py:2446`
/// Re-derive one Int navigation/frame-value result's width and enclosure.
///
/// PostgreSQL's anycompatible lag/lead default joins the width choice through its own literal
/// type; MySQL's is INT below ten display characters of the reviewed carrier column or
/// non-negative default literal, BIGINT from ten.
pub fn _window_integer_result(
    family: &str,
    read: &StageColumn,
    default: Option<&str>,
) -> Result<(rows::Dict, rows::Dict), &'static str> {
    resolved_window_integer_result(family, read.realization(), _window_origin(read), default)
}

/// py: `_project/project_sql_emission_verification.py:2479`
/// Independent original integer-width verifier on resolved origin evidence: the result's
/// `(storage, domain)`.
pub fn resolved_window_integer_result(
    family: &str,
    realization: &Realization,
    origin: &str,
    default: Option<&str>,
) -> Result<(rows::Dict, rows::Dict), &'static str> {
    let kind = realization.storage.get("kind");
    let kind_in = |table: &[(&str, i64)]| {
        table
            .iter()
            .find(|(name, _)| kind.is_some_and(|k| rows::str_is(k, name)))
            .map(|(_, value)| *value)
    };
    let domain = &realization.domain;
    let proof = rows::proven_int_bounds(realization);
    let (false, Some(proof)) = (
        domain
            .get("kind")
            .is_none_or(|k| !rows::str_is(k, "int_range")),
        proof,
    ) else {
        return Err("window value interval");
    };
    let bound_of = |name: &str| match domain.get(name) {
        None => Err("KeyError"),
        Some(Value::Str(text)) => PyInt::parse(text)
            .map(|n| {
                n.decimal_unlimited()
                    .parse::<i128>()
                    .expect("an i128 domain bound")
            })
            .map_err(|_| "invalid literal for int()"),
        Some(other) => py_number(other).ok_or("TypeError"),
    };
    let (mut low, mut high) = (bound_of("min")?, bound_of("max")?);
    let (mut proof_low, mut proof_high) = (i128::from(proof.0), i128::from(proof.1));
    let mut number = None;
    // An Int parameter default may be any signed64 binding: PostgreSQL types its int8 anchor
    // int8 and MySQL displays its SIGNED anchor as 21.
    let bound = default == Some(windowing::BINDING_DEFAULT);
    let (min64, max64) = (i128::from(_I64_MIN), i128::from(_I64_MAX));
    if bound {
        (low, high, proof_low, proof_high) = (min64, max64, min64, max64);
    } else if let Some(default) = default.filter(|d| *d != "NULL") {
        let digits = default.strip_prefix('-').unwrap_or(default);
        if digits.is_empty()
            || !digits.bytes().all(|b| b.is_ascii_digit())
            || (digits.len() > 1 && digits.starts_with('0'))
        {
            return Err("window default literal form");
        }
        let value = default.parse::<i128>().unwrap_or(i128::MAX);
        if !(min64 <= value && value <= max64) {
            return Err("window default outside signed64");
        }
        number = Some(value);
        (low, high) = (low.min(value), high.max(value));
        (proof_low, proof_high) = (proof_low.min(value), proof_high.max(value));
    }
    let storage = if family == "postgres" {
        let Some(mut bits) = kind_in(_PG_INT_BITS) else {
            return Err("PostgreSQL window value width");
        };
        if bound {
            bits = 64;
        } else if let Some(number) = number {
            bits = bits.max(if (-(1i128 << 31)..1i128 << 31).contains(&number) {
                32
            } else {
                64
            });
        }
        _PG_INT_OF_BITS
            .iter()
            .find(|(b, _)| *b == bits)
            .expect("a reviewed width")
            .1
    } else {
        let display = match origin {
            "aggregate" => {
                kind_in(_MYSQL_FIELD_DISPLAY).or_else(|| kind_in(&[("my_signed_int", 20)]))
            }
            "literal" => kind_in(&[("my_signed_int", 21)]),
            "field" | "window" => kind_in(_MYSQL_FIELD_DISPLAY),
            _ => None,
        };
        let Some(mut display) = display else {
            return Err("MySQL window value carrier outside the reviewed classes");
        };
        if bound {
            display = display.max(21);
        } else if let Some(number) = number {
            if number < 0 {
                return Err("MySQL window default literal form");
            }
            display = display.max(number.to_string().len() as i64 + 1);
        }
        if display < 10 { "my_int" } else { "my_bigint" }
    };
    let storage = dict(&[("kind", storage)]);
    let limits = rows::signed_range(&storage);
    match limits {
        Some((min, max)) if i128::from(min) <= proof_low && proof_high <= i128::from(max) => {}
        _ => return Err("window value interval outside its storage"),
    }
    let mut domain = dict(&[("kind", "int_range")]);
    domain.insert("min".to_owned(), rows::str_value(&low.to_string()));
    domain.insert("max".to_owned(), rows::str_value(&high.to_string()));
    Ok((storage, domain))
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

fn int_value(value: i128) -> Value {
    Value::Int(PyInt::from(i64::try_from(value).expect("an i64 width")))
}

/// py: `_project/project_sql_emission_verification.py:2537`
/// Independent image of a MySQL guarded SUM's argument: a BIGINT or INT of a source field
/// (MC G1), a count or a guarded SUM, never per binding; emission's blockers, which
/// verification re-derives first, pin each cell's own.
pub fn _mysql_guarded_argument(realization: &Realization) -> bool {
    realization.tag == "Int"
        && ["my_bigint", "my_int", "my_signed_int"]
            .iter()
            .any(|kind| dict_eq(&realization.storage, &dict(&[("kind", kind)])))
        && !realization.binding
}

/// py: `_project/project_sql_emission_verification.py:2550`
/// Independently re-derive one aggregate result's own physical realization; `window`: it is an
/// aggregate over a window, not a grouped one. `argument` is the argument's realization.
pub fn _aggregate_result_realization(
    family: &str,
    function: &str,
    argument: Option<&Realization>,
    retained: &(String, BoolOrStr),
    window: bool,
) -> Result<Realization, &'static str> {
    let (tag, nullable) = (retained.0.as_str(), &retained.1);
    let nullable_true = matches!(nullable, BoolOrStr::Bool(true));
    let nullable_false = matches!(nullable, BoolOrStr::Bool(false));
    let float = || {
        dict_pairs(&[
            ("kind", Value::Str("finite_float".into())),
            ("format", Value::Str("binary64".into())),
        ])
    };
    let int_range = |low: i64, high: i64| {
        let mut domain = dict(&[("kind", "int_range")]);
        domain.insert("min".to_owned(), rows::str_value(&low.to_string()));
        domain.insert("max".to_owned(), rows::str_value(&high.to_string()));
        domain
    };
    let lookup = |table: &[(&str, &'static str)]| {
        table
            .iter()
            .find(|(f, _)| *f == family)
            .map(|(_, kind)| *kind)
    };
    let int_tag = |r: Option<&Realization>, want: &str| r.is_some_and(|r| r.tag == want);
    if grouping::ORDERED_VALUE_FUNCTIONS.contains(&function) {
        // One row's value as it is: the argument's carrier, NULL where that value is or,
        // without GROUP BY, for an empty input; on MySQL only a carrier the S13 qualification
        // kept (`ranked_value`).
        let Some(carrier) = argument.filter(|carrier| {
            matches!(family, "postgres" | "mysql")
                && !(family == "mysql" && !grouping::ranked_value(Some(carrier)))
                && tag == carrier.tag
                && matches!(nullable, BoolOrStr::Bool(_))
                && (carrier.nullable_false() || nullable_true)
        }) else {
            return Err("first or last result domain");
        };
        let mut result = Realization::new(
            &carrier.tag,
            carrier.storage.clone(),
            nullable.clone(),
            carrier.domain.clone(),
            carrier.proven_int_range,
        );
        result.binding = carrier.binding;
        return Ok(result);
    }
    if function == "string_agg" {
        if family != "postgres" || argument.is_none() || tag != "Text" || !nullable_true {
            return Err("string_agg result domain");
        }
        let domain = dict_pairs(&[
            ("kind", Value::Str("text".into())),
            ("max_characters", Value::Null),
            ("encoding", Value::Str("UTF8".into())),
            ("collation", Value::Str("C".into())),
            ("padding", Value::Str("NO PAD".into())),
        ]);
        return Ok(Realization::new(
            "Text",
            dict(&[("kind", "pg_text")]),
            BoolOrStr::Bool(true),
            domain,
            None,
        ));
    }
    if grouping::GROUP_TEST_FUNCTIONS.contains(&function) {
        // A target count compared with 0 gives a computed Bool, never NULL.
        let Some(kind) = lookup(rows::BOOL_RESULT).filter(|_| tag == "Bool" && nullable_false)
        else {
            return Err("group test result domain");
        };
        return Ok(Realization::new(
            "Bool",
            dict(&[("kind", kind)]),
            BoolOrStr::Bool(false),
            dict(&[("kind", "bool01")]),
            None,
        ));
    }
    if grouping::FILTERED_FUNCTIONS.contains(&function) {
        // A conditional count, the target's own (on MySQL as its argument law admits it), or a
        // conditional sum narrowed by its checked CAST (on MySQL, S03's guarded SUM of a BIGINT
        // or INT, MC G1): never NULL, 0 when no row matches.
        let count = lookup(grouping::COUNT_STORAGE);
        if count.is_none()
            || family == "mysql"
                && function != "filtered_count"
                && !(function == "filtered_sum" && argument.is_some_and(_mysql_guarded_argument))
            || tag != "Int"
            || !nullable_false
        {
            return Err("conditional aggregate result domain");
        }
        let (low, high) = if function == "filtered_count" {
            (0, grouping::COUNT_MAX)
        } else {
            (i64::MIN, i64::MAX)
        };
        let kind = if family == "mysql" && function == "filtered_sum" {
            "my_signed_int"
        } else {
            count.expect("checked")
        };
        return Ok(Realization::new(
            "Int",
            dict(&[("kind", kind)]),
            BoolOrStr::Bool(false),
            int_range(low, high),
            Some((low, high)),
        ));
    }
    if grouping::COUNTING_FUNCTIONS.contains(&function) {
        if tag != "Int" || !nullable_false {
            return Err("count result domain");
        }
        let kind = lookup(grouping::COUNT_STORAGE).ok_or("KeyError")?;
        return Ok(Realization::new(
            "Int",
            dict(&[("kind", kind)]),
            BoolOrStr::Bool(false),
            int_range(0, grouping::COUNT_MAX),
            Some((0, grouping::COUNT_MAX)),
        ));
    }
    if matches!(function, "sum" | "avg") && grouping::float_argument(argument) {
        // A PostgreSQL float8 SUM or AVG, checked for overflow by the target.
        if family != "postgres" || tag != "Float" || !nullable_true {
            return Err("float sum or avg result domain");
        }
        return Ok(Realization::new(
            "Float",
            dict(&[("kind", "pg_float8")]),
            BoolOrStr::Bool(true),
            float(),
            None,
        ));
    }
    if function == "sum" {
        // Q1: a PostgreSQL bigint narrowed by its checked CAST, NULL when empty.
        if (family == "postgres" || family == "mysql" && !window)
            && int_tag(argument, "Decimal")
            && tag == "Decimal"
            && nullable_true
        {
            let argument = argument.expect("checked");
            if let Some(result) =
                rows::decimal_sum_realization(family, argument, &BoolOrStr::Bool(true))
            {
                return Ok((*result).clone());
            }
            if family == "postgres" {
                return Err("decimal sum result domain");
            }
        }
        if !int_tag(argument, "Int")
            || tag != "Int"
            || !nullable_true
            || family != "postgres"
                // S02, S03: the guarded SUM of a BIGINT or INT (MC G1).
                && !(family == "mysql" && argument.is_some_and(|a| _mysql_guarded_argument(a)
                    || window && !a.binding && a.storage == dict(&[("kind", "my_smallint")])))
        {
            return Err("sum result domain");
        }
        let kind = if family == "postgres" {
            "pg_int8"
        } else {
            "my_signed_int"
        };
        return Ok(Realization::new(
            "Int",
            dict(&[("kind", kind)]),
            BoolOrStr::Bool(true),
            int_range(i64::MIN, i64::MAX),
            Some((i64::MIN, i64::MAX)),
        ));
    }
    let float_result = |kind: &str| {
        Ok(Realization::new(
            "Float",
            dict(&[("kind", kind)]),
            BoolOrStr::Bool(true),
            float(),
            None,
        ))
    };
    let pg_or_my = if family == "postgres" {
        "pg_float8"
    } else {
        "my_double"
    };
    if grouping::SPREAD_FUNCTIONS.contains(&function) {
        // CAST(VAR_SAMP(x) AS pg_catalog.float8) (or VAR_POP), under SQRT for a deviation; NULL
        // below two values (sample) or for none (population). A MySQL one (S05) is a DOUBLE of
        // a DOUBLE argument.
        let admitted = argument.is_some_and(|argument| {
            family == "postgres" && matches!(argument.tag.as_str(), "Int" | "Float")
                || family == "mysql" && rows::float_carrier(argument, Some(family), false)
        });
        if !admitted || tag != "Float" || !nullable_true {
            return Err("stddev result domain");
        }
        return float_result(pg_or_my);
    }
    if grouping::QUANTILE_FUNCTIONS.contains(&function) {
        // PERCENTILE_CONT between float8 images of signed 64-bit values.
        if family != "postgres" || !int_tag(argument, "Int") || tag != "Float" || !nullable_true {
            return Err("quantile result domain");
        }
        return float_result("pg_float8");
    }
    if function == "avg" {
        if !int_tag(argument, "Int") || tag != "Float" || !nullable_true {
            return Err("avg result domain");
        }
        return float_result(pg_or_my);
    }
    let Some(carrier) = argument.filter(|_| grouping::EXTREMA_FUNCTIONS.contains(&function)) else {
        return Err("aggregate function outside the promised domain");
    };
    if tag != carrier.tag || !nullable_true {
        return Err("extrema result domain");
    }
    // Both grouped and windowed MySQL extrema of narrow integers use SIGNED.
    let widened = family == "mysql"
        && carrier.tag == "Int"
        && ["my_smallint", "my_int"]
            .iter()
            .any(|kind| dict_eq(&carrier.storage, &dict(&[("kind", kind)])));
    let mut result = Realization::new(
        &carrier.tag,
        if widened {
            dict(&[("kind", "my_signed_int")])
        } else {
            carrier.storage.clone()
        },
        BoolOrStr::Bool(true),
        carrier.domain.clone(),
        carrier.proven_int_range,
    );
    result.binding = carrier.binding;
    Ok(result)
}

/// A dict of JSON values in this insertion order.
fn dict_pairs(pairs: &[(&str, Value)]) -> rows::Dict {
    pairs
        .iter()
        .map(|(key, value)| ((*key).to_owned(), value.clone()))
        .collect()
}

/// py: `_project/project_sql_emission_verification.py:2769`
pub fn _verify_body_scope(
    body: &Unit,
    position: i64,
    state: &mut State,
    inline: bool,
) -> Check<()> {
    let symbol = body.symbol();
    let cte_columns = body.cte_columns();
    if inline {
        if body.r#final() || symbol.is_some() || !cte_columns.is_empty() {
            return Err("an inline body publishes no generated scope");
        }
        return Ok(());
    }
    if body.r#final() {
        if symbol.is_some() || !cte_columns.is_empty() {
            return Err("final body publishes no generated scope");
        }
        return Ok(());
    }
    let terminals = unit_terminal_refs(body)?;
    // The CTE is named by its unit index, not its body index.
    let binding = body.checked_block_ref().ok_or("generated stage scope")?;
    let Some(symbol) = symbol.filter(|s| {
        s.position == position && s.binding == binding && s.name == format!("p{position}")
    }) else {
        return Err("generated stage scope");
    };
    if cte_columns.len() != terminals.len() {
        return Err("generated stage scope");
    }
    for (index, (column, terminal)) in cte_columns.iter().zip(&terminals).enumerate() {
        if column.position != index as i64
            || !column.binding.is(terminal)
            || column.name != format!("c{index}")
        {
            return Err("generated terminal column");
        }
    }
    state.symbols.push(symbol.clone());
    state.symbols.extend(cte_columns.iter().cloned());
    Ok(())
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

/// `a is b` of two plan group-key sources.
fn group_key_is(
    a: &pietto_plan::_project::project_sql_plan_aggregation::GroupKey,
    b: &pietto_plan::_project::project_sql_plan_aggregation::GroupKey,
) -> bool {
    use pietto_plan::_project::project_sql_plan_aggregation::GroupKey as K;
    match (a, b) {
        (K::ProjectGroupKeyFact(a), K::ProjectGroupKeyFact(b)) => Arc::ptr_eq(a, b),
        (K::ProjectComputedGroupKeyFact(a), K::ProjectComputedGroupKeyFact(b)) => Arc::ptr_eq(a, b),
        (K::ProjectJoinedGroupKeyOccurrence(a), K::ProjectJoinedGroupKeyOccurrence(b)) => {
            Arc::ptr_eq(a, b)
        }
        (
            K::ProjectJoinedComputedGroupKeyOccurrence(a),
            K::ProjectJoinedComputedGroupKeyOccurrence(b),
        ) => Arc::ptr_eq(a, b),
        _ => false,
    }
}

/// `a is b` of two plan aggregate sources.
fn aggregate_is(
    a: &pietto_plan::_project::project_sql_plan_aggregation::Aggregate,
    b: &pietto_plan::_project::project_sql_plan_aggregation::Aggregate,
) -> bool {
    use pietto_plan::_project::project_sql_plan_aggregation::Aggregate as A;
    match (a, b) {
        (A::ProjectAggregateExpressionAnalysis(a), A::ProjectAggregateExpressionAnalysis(b)) => {
            Arc::ptr_eq(a, b)
        }
        (A::ProjectJoinedAggregateOccurrence(a), A::ProjectJoinedAggregateOccurrence(b)) => {
            Arc::ptr_eq(a, b)
        }
        _ => false,
    }
}

/// The verifier's readable scope over one stage's input reads.
fn readables_of(columns: &crate::_project::project_sql_emission_ast::Available) -> Readables {
    (columns.iter())
        .map(|(reference, column)| {
            let readable = match column {
                ReadColumn::StageColumn(c) => Readable::Column(c.clone()),
                ReadColumn::NestedRead(c) => Readable::Nested(c.clone()),
            };
            (ReadKey::of(reference), readable)
        })
        .collect()
}

/// py: `_project/project_sql_emission_verification.py:2799`
/// Independently rebuild one aggregation stage from its retained products. `columns` are the
/// stage's input reads by input port (Python's `columns` dict).
pub fn _verify_aggregate_body(
    ast: &Ast,
    request: &PreparedEmission,
    body: &crate::_project::project_sql_emission_ast::RowBody,
    block: &pietto_plan::_project::project_sql_plan::ProjectSQLSelectBlock,
    stage: &Arc<pietto_plan::_project::project_sql_plan_aggregation::ProjectSQLAggregation>,
    keys: &[Arc<pietto_plan::_project::project_sql_plan_aggregation::ProjectSQLGroupKey>],
    values: &[Arc<pietto_plan::_project::project_sql_plan_aggregation::ProjectSQLAggregate>],
    columns: &crate::_project::project_sql_emission_ast::Available,
    children: &Children,
    state: &mut State,
    reference_type: rows::ReferenceNode,
) -> Check<()> {
    #[cfg(feature = "forge-hooks")]
    let _caller = pietto_project_core::_project::forge_hooks::frame(
        "project_sql_emission_verification._verify_aggregate_body",
    );
    use crate::_project::project_sql_emission_aggregation::{AggregateOrigin, StageKey};
    use crate::_project::project_sql_emission_ast::RowColumn;
    use pietto_plan::_project::project_sql_plan_aggregation::{self as plan_aggregation, GroupKey};
    use pietto_plan::py::ProjectRowFieldOrLetBindingEtc4210bf as StageKeyOf;
    use pietto_semantic::semantic::source_connectors::identifier_valid;
    let plan = request.plan().map_err(|_| "ValueError")?;
    let family = request.family.as_str();
    let readable = readables_of(columns);
    let Some(realized) = &body.aggregation else {
        return Err("aggregate stage inventory");
    };
    let split = keys.len();
    if !Arc::ptr_eq(&realized.aggregation, stage)
        || realized.mode != stage.mode.value()
        || realized.empty_input != stage.empty_input.value()
        || body.columns.len() != keys.len() + values.len()
        || realized.keys.len() != split
        || (body.columns[..split].iter().zip(&realized.keys)).any(|pair| match pair {
            (RowColumn::AggregateKey(a), StageKey::Key(b)) => !Arc::ptr_eq(a, b),
            (RowColumn::ResultGroup(a), StageKey::Group(b)) => !Arc::ptr_eq(a, b),
            _ => true,
        })
        || realized.values.len() != values.len()
        || (body.columns[split..].iter().zip(&realized.values))
            .any(|pair| !matches!(pair, (RowColumn::AggregateValue(a), b) if Arc::ptr_eq(a, b)))
        || block.exports.len() != body.columns.len()
        || keys.len() != stage.authority.keys.len()
        || values.len() != stage.authority.aggregates.len()
        // An aggregation stage filters nothing: satisfying is its own later stage.
        || body.predicate.is_some()
        || body.r#final
    {
        return Err("aggregate stage inventory");
    }
    let ports: IndexMap<
        &Arc<Ref>,
        &Arc<pietto_plan::_project::project_sql_plan_expressions::ProjectSQLStagePort>,
    > = plan
        .stage_ports
        .iter()
        .map(|port| (&port.r#ref, port))
        .collect();
    for (index, (key, column)) in keys.iter().zip(&realized.keys).enumerate() {
        let at = index as i64;
        let export = ports.get(&block.exports[index]).copied();
        let read = columns.get(&key.input);
        if let Some(ReadColumn::NestedRead(read)) = read {
            // A nested key (D73.05) carries its whole group, which GROUP BY compares carrier
            // by carrier, on PostgreSQL only.
            let row_column = match column {
                StageKey::Key(c) => RowColumn::AggregateKey(c.clone()),
                StageKey::Group(c) => RowColumn::ResultGroup(c.clone()),
            };
            let port = export.map(|e| PortObject::Stage(e.clone()));
            let (StageKey::Group(group), Some(port), Some(export)) = (column, &port, export) else {
                return Err("nested group determinant");
            };
            if family != "postgres"
                || !group_key_is(&key.source, &stage.authority.keys[index])
                || !Arc::ptr_eq(&export.source, &key.r#ref)
                || !_same_carried_group(
                    &plan,
                    &row_column,
                    Some(&Readable::Nested(read.clone())),
                    port,
                    port,
                    at,
                    false,
                    None,
                )
            {
                return Err("nested group determinant");
            }
            state.nodes += group.carriers.len() as i64;
            state.symbols.push(group.symbol.clone());
            continue;
        }
        let read = match read {
            Some(ReadColumn::StageColumn(read)) => Some(read),
            _ => None,
        };
        let retained = grouping::key_logical(&key.source);
        let label = format!("c{index}");
        let incoming = ports.get(&key.input).copied();
        let own = match &key.source {
            GroupKey::ProjectComputedGroupKeyFact(fact) => {
                Some(StageKeyOf::LetBinding(fact.binding))
            }
            GroupKey::ProjectJoinedComputedGroupKeyOccurrence(occurrence) => Some(
                StageKeyOf::ProjectJoinedLetOccurrence(occurrence.let_value().occurrence.clone()),
            ),
            _ => None,
        };
        if let Some(own) = own {
            let own_is = |key: &StageKeyOf| match (key, &own) {
                (StageKeyOf::LetBinding(a), StageKeyOf::LetBinding(b)) => a == b,
                (
                    StageKeyOf::ProjectJoinedLetOccurrence(a),
                    StageKeyOf::ProjectJoinedLetOccurrence(b),
                ) => Arc::ptr_eq(a, b),
                _ => false,
            };
            // A computed determinant reads exactly its own established LET value.
            if !incoming.is_some_and(|incoming| own_is(&incoming.key))
                || !read.is_some_and(|read| read.field.is_none())
            {
                return Err("computed group determinant");
            }
        }
        let StageKey::Key(column) = column else {
            return Err("group determinant");
        };
        let (Some(export), Some(read), Some(retained)) = (export, read, retained) else {
            return Err("group determinant");
        };
        let realization = read.realization.as_ref().ok_or("AttributeError")?;
        let mut expected =
            StageColumn::new(at, &label, export.r#ref.clone().into(), realization.clone());
        expected.field = read.field.clone();
        expected.source_port = read.source_port.clone();
        expected.literal = read.literal.clone();
        expected.aggregate = Some(Arc::new(AggregateOrigin {
            kind: "group_key".to_owned(),
            aggregation: stage.clone().into(),
            result: export.r#ref.clone().into(),
            inputs: vec![read.terminal.clone()],
            key: Some(key.clone().into()),
            aggregate: None,
            function: None,
        }));
        // A key over another relation's window result is still it.
        expected.window = read.window.clone();
        if column.ordinal != at
            || !Arc::ptr_eq(&column.key, key)
            || !column.input_port.is(&key.input)
            || !group_key_is(&key.source, &stage.authority.keys[index])
            || !Arc::ptr_eq(&export.source, &key.r#ref)
            || !Arc::ptr_eq(&column.export, export)
            || !_same_read(&column.read, read)
            || (realization.tag.clone(), realization.nullable.clone()) != retained
            || grouping::group_key_problem(
                realization,
                true,
                rows::mysql_float_key_admitted(ast, request, realization),
            )
            .is_some()
            || column.label != label
            || column.symbol.position != at + 1
            || !column.symbol.binding.is(&export.r#ref)
            || column.symbol.name != label
            || !identifier_valid(&label, family, false, false)
            || !identifier_valid(&read.name, family, false, false)
            || !_same_read(&column.column, &expected)
            || column.column.scope.is_some()
        {
            return Err("group determinant");
        }
        state.nodes += 1;
        state.symbols.push(column.symbol.clone());
    }
    // A MySQL `first` or `last` only in the S13 statement and carrier classes, derived again
    // from the plan and this verifier's own stage columns.
    let ranked = family == "mysql"
        && grouping::ranked_statement(ast, &plan)
        && grouping::ranked_inputs(ast, &plan, columns, keys, values, reference_type);
    let verify = |state: &mut State, value: &RowValue, reference: &Arc<Ref>| {
        _verify_row_value(
            ast,
            request,
            value,
            reference,
            &readable,
            children,
            state,
            reference_type,
        )
    };
    fn argument_at(
        value: &pietto_plan::_project::project_sql_plan_aggregation::ProjectSQLAggregate,
        i: usize,
    ) -> Check<&Arc<Ref>> {
        value.arguments.get(i).ok_or("IndexError")
    }
    for (offset, (value, column)) in values.iter().zip(&realized.values).enumerate() {
        let index = split + offset;
        let at = index as i64;
        let export = ports.get(&block.exports[index]).copied();
        let label = format!("c{index}");
        let arguments =
            plan_aggregation::arguments(ast, &value.source).map_err(|_| "ValueError")?;
        let mut function = grouping::function_name(ast, &value.source);
        if function.as_deref() == Some("count_distinct") && arguments.len() > 1 {
            function = Some("count_distinct_tuple".to_owned());
        }
        let Some(function) = function.filter(|f| grouping::SPELLING.iter().any(|(k, _)| k == f))
        else {
            return Err("aggregate function outside the promised domain");
        };
        let function = function.as_str();
        let ordered = &ast
            .get(plan_aggregation::aggregate_call(ast, &value.source))
            .aggregate_order_by;
        if arguments.len() != value.arguments.len()
            || ordered.len() != value.order_by.len()
            || grouping::ORDERED_FUNCTIONS.contains(&function) != !ordered.is_empty()
            || !grouping::signature_arity(function, arguments.len() as i64)
        {
            return Err("aggregate argument signature");
        }
        let argument = column.argument.as_ref();
        if function == "count_distinct_tuple" {
            let Some(argument) = argument else {
                return Err("AttributeError");
            };
            let members: Vec<&RowValue> = std::iter::once(argument)
                .chain(&column.extra_arguments)
                .collect();
            if members.len() != value.arguments.len() {
                return Err("count_distinct_tuple arguments");
            }
            for (member, expected) in members.iter().zip(&value.arguments) {
                verify(state, member, expected)?;
                if grouping::argument_problem(function, member, family, false, false, false, false)
                    .is_some()
                {
                    return Err("count_distinct_tuple argument domain");
                }
            }
        } else if function == "string_agg" {
            let (Some(argument), Some(delimiter)) = (argument, &column.delimiter) else {
                return Err("string_agg arguments missing");
            };
            verify(state, argument, argument_at(value, 0)?)?;
            verify(state, delimiter, argument_at(value, 1)?)?;
            let problem = |value: &RowValue| {
                grouping::string_agg_argument_problem(&rows::realization_of(ast, value, "postgres"))
                    .is_some()
            };
            if problem(argument) || problem(delimiter) {
                return Err("string_agg argument domain");
            }
        } else if !value.arguments.is_empty() {
            let Some(argument) = argument else {
                return Err("aggregate argument missing");
            };
            verify(state, argument, argument_at(value, 0)?)?;
            if function == "filtered_sum" {
                let Some(delimiter) = &column.delimiter else {
                    return Err("conditional sum test missing");
                };
                verify(state, delimiter, argument_at(value, 1)?)?;
            }
            let problem = if grouping::FILTERED_FUNCTIONS.contains(&function) {
                grouping::filtered_problem(
                    ast,
                    function,
                    argument,
                    column.delimiter.as_ref().unwrap_or(argument),
                    family,
                    // S03: emission's blockers, which verification re-derives first, leave a
                    // MySQL conditional sum only in its cell.
                    family == "mysql",
                    false,
                )
            } else {
                let mysql_sum = family == "mysql" && function == "sum";
                // S02, S03: emission's blockers, which verification re-derives first, leave a
                // MySQL sum(Int) only in its cell.
                grouping::argument_problem(
                    function,
                    argument,
                    family,
                    mysql_sum,
                    family == "mysql"
                        && grouping::mysql_global_cell(ast, &plan, value, function, argument),
                    ranked,
                    mysql_sum,
                )
            };
            if problem.is_some() {
                return Err("aggregate argument outside its admitted domain");
            }
            if function == "quantile" {
                let Some(delimiter) = &column.delimiter else {
                    return Err("quantile fraction missing");
                };
                verify(state, delimiter, argument_at(value, 1)?)?;
                if !grouping::_input_terminals(delimiter).is_empty()
                    || rows::realization_of(ast, delimiter, family).tag != "Float"
                {
                    return Err("quantile fraction domain");
                }
            }
        } else if argument.is_some() || function != "count" {
            return Err("row count keeps no scalar argument");
        }
        if column.order_by.len() != value.order_by.len() {
            return Err("internal order denominator");
        }
        for ((actual, expected), authored) in
            column.order_by.iter().zip(&value.order_by).zip(ordered)
        {
            verify(state, &actual.value, expected)?;
            let direction = ast.get(*authored).direction.as_deref().unwrap_or("asc");
            if actual.direction != direction
                || grouping::order_key_problem(
                    function,
                    family,
                    &rows::realization_of(ast, &actual.value, family),
                )
                .is_some()
            {
                return Err("internal order domain");
            }
        }
        let retained = grouping::result_value(&value.source)
            .ok_or("aggregate result logical type evidence")?;
        let argument_realization = argument.and_then(value_realization);
        let expected = _aggregate_result_realization(
            family,
            function,
            argument_realization,
            &retained,
            false,
        )?;
        let Some(export) = export else {
            return Err("aggregate occurrence");
        };
        let inputs: Vec<rows::PlanRef> = if let Some(argument) = argument {
            (std::iter::once(argument)
                .chain(&column.delimiter)
                .chain(&column.extra_arguments))
            .flat_map(grouping::_input_terminals)
            .chain(
                column
                    .order_by
                    .iter()
                    .flat_map(|order| grouping::_input_terminals(&order.value)),
            )
            .collect()
        } else {
            (block.inputs.iter())
                .map(|reference| match columns.get(reference) {
                    Some(ReadColumn::NestedRead(n)) => Ok(n.group.column().terminal.clone()),
                    Some(ReadColumn::StageColumn(c)) => Ok(c.terminal.clone()),
                    None => Err("KeyError"),
                })
                .collect::<Check<_>>()?
        };
        let mut image =
            StageColumn::new(at, &label, export.r#ref.clone().into(), Arc::new(expected));
        image.aggregate = Some(Arc::new(AggregateOrigin {
            kind: "aggregate_result".to_owned(),
            aggregation: stage.clone().into(),
            result: export.r#ref.clone().into(),
            inputs,
            key: None,
            aggregate: Some(value.clone().into()),
            function: Some(function.to_owned()),
        }));
        if column.ordinal != at
            || !Arc::ptr_eq(&column.aggregate, value)
            || !aggregate_is(&value.source, &stage.authority.aggregates[offset])
            || column.function != function
            || column.spelling != grouping::spelling(family, function)
            || column.distinct != grouping::DISTINCT_FUNCTIONS.contains(&function)
            || column.argument_cast != grouping::argument_cast(family, function, argument_realization)
            // Q1: SUM(Int) is cast to bigint before and after it accumulates; a VAR_SAMP is
            // cast to float8 once, under its SQRT; a float8 SUM is not cast.
            || column.result_cast
                != grouping::result_cast(family, function, argument_realization, false)
            || column.delimiter.is_some()
                != ["string_agg", "quantile", "filtered_sum"].contains(&function)
            || !column.order_by.is_empty() != grouping::ORDERED_FUNCTIONS.contains(&function)
            || function != "count_distinct_tuple" && !column.extra_arguments.is_empty()
            || !Arc::ptr_eq(&export.source, &value.r#ref)
            || !Arc::ptr_eq(&column.export, export)
            || column.label != label
            || column.symbol.position != at + 1
            || !column.symbol.binding.is(&export.r#ref)
            || column.symbol.name != label
            || !identifier_valid(&label, family, false, false)
            || !_same_read(&column.column, &image)
        {
            return Err("aggregate occurrence");
        }
        state.nodes += 1;
        state.symbols.push(column.symbol.clone());
    }
    Ok(())
}

/// py: `_project/project_sql_emission_verification.py:3157`
pub const _I64_MIN: i64 = i64::MIN;

/// py: `_project/project_sql_emission_verification.py:3158`
pub const _I64_MAX: i64 = i64::MAX;

/// py: `_project/project_sql_emission_verification.py:3161`
/// The retained frame re-derived from its policy alone.
///
/// Returns the unit, both exact bounds and the exclusion, plus every finite offset in retained
/// order, or None without a frame. A finite offset must be an exact non-negative integer inside
/// signed64 (R15-INT-OFFSET-V1).
pub fn _window_frame_expectation(
    ast: &Ast,
    policy: &ProjectSQLWindowPolicy,
) -> Result<(Option<FrameExpectation>, Vec<(String, i64)>), &'static str> {
    use pietto_ast::ast_nodes::{Expr, LiteralValue};
    use pietto_semantic::py::ValidatedFrameOrValidatedFrameNotApplicable as Frame;
    let resolved = match &policy.specification.frame {
        Frame::ValidatedFrame(frame) => &frame.resolved,
        Frame::ValidatedFrameNotApplicable(frame) => &frame.resolved,
    };
    let Some(unit) = resolved.unit else {
        return Ok((None, Vec::new()));
    };
    let (mut bounds, mut offsets) = (Vec::new(), Vec::new());
    for bound in [resolved.start, resolved.end] {
        let bound = ast.get(bound.ok_or("window frame bound evidence")?);
        let kind = bound.kind.value();
        if let Some((_, spelling)) = windowing::BOUND_SPELLING.iter().find(|(k, _)| *k == kind) {
            bounds.push((kind.to_owned(), (*spelling).to_owned()));
            continue;
        }
        let suffix = windowing::OFFSET_BOUNDS.iter().find(|(k, _)| *k == kind);
        let value = match bound.offset {
            Some(Expr::LiteralExpr(literal)) => match &ast.get(literal).value {
                LiteralValue::Int(value) => value.decimal_unlimited().parse::<i64>().ok(),
                _ => None,
            },
            _ => None,
        };
        let (Some((_, suffix)), Some(value @ 0..)) = (suffix, value) else {
            return Err("window frame offset domain");
        };
        bounds.push((kind.to_owned(), format!("{value} {suffix}")));
        offsets.push((kind.to_owned(), value));
    }
    let end = bounds.pop().expect("two bounds");
    let start = bounds.pop().expect("two bounds");
    Ok((
        Some((unit.value().to_owned(), start, end, resolved.exclusion)),
        offsets,
    ))
}

/// A frame's unit, both bounds as (kind, spelling) and its exclusion.
pub type FrameExpectation = (
    String,
    (String, String),
    (String, String),
    Option<pietto_semantic::semantic::window_semantics::WindowFrameExclusion>,
);

/// py: `_project/project_sql_emission_verification.py:3193`
/// Each finite RANGE threshold re-checked from the occurrence's own key read.
///
/// The key's retained domain must sit inside its reviewed signed storage, and every endpoint's
/// direction-sensitive translation of that whole domain must stay inside signed64; the
/// threshold itself may be wider than the key.
pub fn _range_thresholds_exact(
    unit: &str,
    offsets: &[(String, i64)],
    orders: &[Arc<windowing::WindowOrderItem>],
) -> bool {
    if unit != "range" || offsets.is_empty() {
        return true;
    }
    let [key] = orders else {
        return false;
    };
    let realization = key.read.realization();
    let bits = realization.storage.get("kind").and_then(|kind| {
        rows::INT_WIDTHS
            .iter()
            .find(|(name, _)| rows::str_is(kind, name))
            .map(|(_, b)| *b)
    });
    let (Some(bits), Some((low, high))) = (bits, rows::proven_int_bounds(realization)) else {
        return false;
    };
    let half = 1i128 << (bits - 1);
    let (low, high) = (i128::from(low), i128::from(high));
    if !(-half <= low && low <= high && high < half) {
        return false;
    }
    offsets.iter().all(|(kind, offset)| {
        let offset = i128::from(*offset);
        let below = (kind == "offset_preceding") == (key.direction == "asc");
        let (lower, upper) = if below {
            (low - offset, high - offset)
        } else {
            (low + offset, high + offset)
        };
        i128::from(_I64_MIN) <= lower && upper <= i128::from(_I64_MAX)
    })
}

/// py: `_project/project_sql_emission_verification.py:3227`
pub const _COUNT_LOWER: &[(&str, i64)] = &[("offset", 0), ("bucket", 1), ("position", 1)];

/// py: `_project/project_sql_emission_verification.py:3228`
pub const _COUNT_UPPER: &[(&str, i64)] = &[("postgres", (1 << 31) - 1), ("mysql", i64::MAX)];

/// py: `_project/project_sql_emission_verification.py:3229`
pub const _COUNT_STORAGE: &[(&str, &str)] = &[("postgres", "pg_int4"), ("mysql", "my_signed_int")];

/// py: `_project/project_sql_emission_verification.py:3232`
pub fn _window_parameter_argument(
    request: &PreparedEmission,
    item: &Arc<pietto_plan::_project::project_sql_plan_windows::ProjectSQLWindowArgument>,
    leaf: &rows::SQLParameterRead,
    control: &rows::SQLParameterRead,
) -> Result<bool, Raised> {
    use parameters::{Original, Parameter};
    let family = request.family.as_str();
    let is_item = |original: &Original| matches!(original, Original::WindowArgument(found) if Arc::ptr_eq(found, item));
    let Some(parameter) = &item.parameter else {
        return Ok(false);
    };
    let physical = || {
        parameters::parameter_physical(family, &parameter.tag)
            .ok_or_else(|| Raised::new("KeyError", &format!("'{}'", parameter.tag)))
    };
    if !matches!(item.expression, Expr::ParameterRefExpr(_)) {
        return Ok(false);
    }
    if !request
        .plan()?
        .parameters
        .iter()
        .any(|p| Arc::ptr_eq(p, parameter))
        || !is_item(&leaf.original)
        || !is_item(&control.original)
        || !Arc::ptr_eq(&leaf.r#use, &control.r#use)
        || !is_item(&leaf.r#use.original)
        || leaf.r#use.slot.is_some()
        || !matches!(&leaf.r#use.parameter, Some(Parameter::Project(p)) if Arc::ptr_eq(p, parameter))
        || leaf.physical_type != physical()?
        || leaf.r#use.physical_type != leaf.physical_type
    {
        return Ok(false);
    }
    let nullable = parameter.value_type.nullability
        == pietto_semantic::semantic::model::EffectiveNullability::Nullable;
    let role = item.role.value();
    let lookup = |table: &[(&str, i64)], key: &str| {
        table
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, v)| *v)
            .ok_or_else(|| Raised::new("KeyError", &format!("'{key}'")))
    };
    let expected = if _COUNT_LOWER.iter().any(|(k, _)| *k == role) {
        let (low, high) = (lookup(_COUNT_LOWER, role)?, lookup(_COUNT_UPPER, family)?);
        let storage = _COUNT_STORAGE
            .iter()
            .find(|(k, _)| *k == family)
            .map(|(_, v)| *v)
            .expect("the families of _COUNT_UPPER");
        let mut domain = dict(&[("kind", "int_range")]);
        domain.insert("min".to_owned(), rows::str_value(&low.to_string()));
        domain.insert("max".to_owned(), rows::str_value(&high.to_string()));
        let mut expected = Realization::new(
            "Int",
            dict(&[("kind", storage)]),
            BoolOrStr::Bool(false),
            domain,
            Some((low, high)),
        );
        expected.binding = true;
        expected.obligation = Some("structural_count_interval".to_owned());
        if parameter.tag != "Int" || nullable {
            return Ok(false);
        }
        Arc::new(expected)
    } else if matches!(
        (role, parameter.tag.as_str()),
        ("value", "Int") | ("value", "Float") | ("default", "Int")
    ) {
        rows::parameter_realization(
            family,
            &parameter.tag,
            nullable,
            false,
            &PyValue::None,
            None,
        )?
    } else {
        return Ok(false);
    };
    Ok(_same_realization(&leaf.realization, &expected)
        && _same_realization(&control.realization, &expected))
}

/// py: `_project/project_sql_emission_verification.py:3280`
/// Re-derive one window result column from the retained plan alone. `columns` are the stage's
/// input reads by input port; `definitions` the body's generated WINDOW definitions. `Err` is
/// an exception Python raises here (the caller answers False for both).
pub fn _verify_window_column(
    ast: &Ast,
    request: &PreparedEmission,
    column: &crate::_project::project_sql_emission_ast::RowColumn,
    window: &Arc<pietto_plan::_project::project_sql_plan_windows::ProjectSQLWindow>,
    export: &pietto_plan::_project::project_sql_plan_expressions::ProjectSQLStagePort,
    columns: &crate::_project::project_sql_emission_ast::Available,
    definitions: &[Arc<windowing::WindowDefinition>],
    state: &mut State,
) -> Check<bool> {
    #[cfg(feature = "forge-hooks")]
    let _caller = pietto_project_core::_project::forge_hooks::frame(
        "project_sql_emission_verification._verify_window_column",
    );
    use crate::_project::project_sql_emission_ast::{RowColumn, scalar_columns};
    use pietto_plan::_project::project_sql_plan_windows::{
        FrameValue, Navigation, ProjectSQLWindowArgumentRole as ArgumentRole,
    };
    use pietto_project_core::_project::window_semantics::WindowDependencyRole as UseRole;
    let plan = request.plan().map_err(|_| "ValueError")?;
    let family = request.family.as_str();
    let policies = windowing::window_policies(&plan);
    let uses = windowing::window_uses(&plan);
    let arguments = windowing::window_arguments(&plan);
    let RowColumn::Window(column) = column else {
        return Ok(false);
    };
    if !Arc::ptr_eq(&column.window, window) || !Arc::ptr_eq(&export.source, &window.r#ref) {
        return Ok(false);
    }
    let Some(function) = windowing::function_identity(ast, window)
        .filter(|f| windowing::SPELLING.iter().any(|(k, _)| k == f))
    else {
        return Ok(false);
    };
    let function = function.as_str();
    if column.function != function || column.selected != window.selected.is_some() {
        return Ok(false);
    }
    let aggregate = windowing::AGGREGATE.contains(&function);
    if aggregate && !windowing::aggregate_target(family, function) {
        return Ok(false);
    }
    let Some(policy) = policies.get(&window.r#ref) else {
        return Ok(false);
    };
    if windowing::unsupported_modifier(policy.modifiers.as_deref()).is_some() {
        return Ok(false);
    }
    let items: &[_] = arguments.get(&window.r#ref).map_or(&[], Vec::as_slice);
    let window_uses: &[_] = uses.get(&window.r#ref).map_or(&[], Vec::as_slice);
    let arity = (windowing::ARITY.iter())
        .find(|(name, _)| *name == function)
        .map(|(_, arity)| *arity)
        .ok_or("KeyError")?;
    let (low, high) = (arity[0], arity[1]);
    if !(low..=high).contains(&(items.len() as i64))
        || items.len() != window.arguments.len()
        || column.arguments.len() != items.len()
    {
        return Ok(false);
    }
    // Independently recheck the selected native signature from retained structural facts,
    // before consuming any builder argument reconstruction.
    if family == "postgres" {
        let mut native_value = None;
        let mut minimum = 1;
        if function == "ntile" {
            native_value = policy.bucket_count.clone();
        } else if function == "nth_value" {
            let fact = match policy.frame_value.as_ref().ok_or("AttributeError")? {
                FrameValue::FrameValueWindowSemanticFact(f) => f.position_fact.as_ref(),
                FrameValue::FrameValueWindowComputation(f) => f.position_fact.as_ref(),
            };
            native_value = fact.ok_or("AttributeError")?.effective_value.clone();
        } else if ["lag", "lead"].contains(&function)
            && items.iter().any(|item| item.role == ArgumentRole::Offset)
        {
            native_value = match policy.navigation.as_ref().ok_or("AttributeError")? {
                Navigation::NavigationWindowSemanticFact(n) => {
                    n.offset_fact.effective_value.clone()
                }
                Navigation::NavigationWindowComputation(n) => n.offset_fact.effective_value.clone(),
            };
            minimum = 0;
        }
        if native_value.is_some_and(|value| {
            !(PyInt::from(minimum)..=PyInt::from(2_147_483_647)).contains(&value)
        }) {
            return Ok(false);
        }
    }
    // A placeholder's use (order, index) is checked by verify_row_parameters; here the
    // control takes the same use and re-derives everything else.
    let allocated: Vec<_> = (column.arguments.iter())
        .filter_map(|argument| argument.parameter.as_ref().map(|p| p.r#use.clone()))
        .collect();
    let mut native = parameters::occurrence_uses(&allocated);
    let Ok(expected) = windowing::independent_arguments(
        ast,
        policy,
        items,
        window_uses,
        &scalar_columns(columns),
        Some(family),
        Some(&mut native),
    ) else {
        return Ok(false);
    };
    // An aggregate over a window keeps R13's argument law and casts (Q1).
    let control_read = if aggregate {
        expected.first().and_then(|argument| argument.read.clone())
    } else {
        None
    };
    if aggregate
        && (control_read.is_none() == !expected.is_empty()
            || control_read.is_none() && function != "count"
            || windowing::aggregate_argument_problem(family, function, &expected).is_some())
    {
        return Ok(false);
    }
    let control_realization = control_read
        .as_ref()
        .and_then(|read| read.realization.as_deref());
    let argument_cast = if function == "avg" || function == "sum" && family == "postgres" {
        grouping::argument_cast(family, function, control_realization)
    } else {
        None
    };
    // MySQL sends a rank or bucket as BIGINT UNSIGNED; it is cast to SIGNED.
    let result_cast = if family == "mysql"
        && ["row_number", "rank", "dense_rank", "ntile"].contains(&function)
        || grouping::mysql_widened_extremum(family, function, control_realization)
    {
        Some("SIGNED".to_owned())
    } else if function == "sum" && family == "postgres" {
        grouping::result_cast(family, function, control_realization, true)
    } else {
        None
    };
    if column.argument_cast != argument_cast || column.result_cast != result_cast {
        return Ok(false);
    }
    for ((item, realized), control) in items.iter().zip(&column.arguments).zip(&expected) {
        let reads_ok = match (&realized.read, &control.read) {
            (Some(actual), Some(expected)) => _same_read(actual, expected),
            (None, None) => true,
            _ => false,
        };
        let parameters_ok = match (&realized.parameter, &control.parameter) {
            (Some(leaf), Some(control)) => _window_parameter_argument(request, item, leaf, control)
                .map_err(|_| "ValueError")?,
            (None, None) => true,
            _ => false,
        };
        if realized.position != control.position
            || realized.role != control.role
            || realized.literal != control.literal
            || !reads_ok
            || !parameters_ok
        {
            return Ok(false);
        }
    }
    let specification = &column.specification;
    if specification.parent.is_some() {
        return Ok(false);
    }
    let mut referenced = None;
    match &policy.named_use {
        None => {
            if specification.symbol.is_some() {
                return Ok(false);
            }
        }
        Some(named) => {
            // The occurrence's own complete specification is the authority: the one generated
            // definition its symbol names must be that same specification, not merely a
            // definition of the same declaration.
            let declaration = named.composed.base.target_declaration;
            let Some(symbol) = &specification.symbol else {
                return Ok(false);
            };
            let matches: Vec<_> = (definitions.iter())
                .filter(|item| Arc::ptr_eq(&item.symbol, symbol))
                .collect();
            let [only] = matches.as_slice() else {
                return Ok(false);
            };
            if only.named_use.composed.base.target_declaration != declaration
                || only.specification.symbol.is_some()
                || only.specification.parent.is_some()
            {
                return Ok(false);
            }
            referenced = Some(only.specification.clone());
        }
    }
    let partitions: Vec<_> = (window_uses.iter())
        .filter(|u| u.role == UseRole::WindowPartition)
        .collect();
    let orders: Vec<_> = (window_uses.iter())
        .filter(|u| u.role == UseRole::WindowOrder)
        .collect();
    let Ok((frame_expected, offsets)) = _window_frame_expectation(ast, policy) else {
        return Ok(false);
    };
    // `columns[use.input]` as a scan column (a nested read has no scalar image).
    let input = |reference: &Option<Arc<Ref>>| -> Check<&Arc<StageColumn>> {
        match reference.as_ref().and_then(|r| columns.get(r)) {
            Some(ReadColumn::StageColumn(column)) => Ok(column),
            Some(ReadColumn::NestedRead(_)) => Err("AttributeError"),
            None => Err("KeyError"),
        }
    };
    for candidate in std::iter::once(specification).chain(referenced.as_ref()) {
        let own = Arc::ptr_eq(candidate, specification);
        if candidate.partitions.len() != partitions.len() || candidate.orders.len() != orders.len()
        {
            return Ok(false);
        }
        for ((binding, read), r#use) in candidate.partitions.iter().zip(&partitions) {
            let position = usize::try_from(r#use.role_position).map_err(|_| "IndexError")?;
            if own
                && !Arc::ptr_eq(
                    binding,
                    policy.partitions.get(position).ok_or("IndexError")?,
                )
                || !_same_read(read, input(&r#use.input)?)
                || !read
                    .realization
                    .as_ref()
                    .is_some_and(|r| _order_key(r, family))
            {
                return Ok(false);
            }
        }
        for (item, r#use) in candidate.orders.iter().zip(&orders) {
            let position = usize::try_from(r#use.role_position).map_err(|_| "IndexError")?;
            let binding = policy.orders.get(position).ok_or("IndexError")?;
            if own && !Arc::ptr_eq(&item.binding, binding)
                || item.direction != binding.effective_direction
                || !["asc", "desc"].contains(&item.direction.as_str())
                || item.nulls.is_some()
                || !_same_read(&item.read, input(&r#use.input)?)
                || !item
                    .read
                    .realization
                    .as_ref()
                    .is_some_and(|r| _order_key(r, family))
            {
                return Ok(false);
            }
        }
        let frame = candidate.frame.as_deref();
        match (&frame_expected, frame) {
            (None, None) => {}
            (Some((unit, start, end, exclusion)), Some(frame)) => {
                if (&frame.unit, &frame.start, &frame.end) != (unit, start, end)
                    || frame.exclusion != *exclusion
                    || windowing::frame_problem(Some(frame), family).is_some()
                    || windowing::excluded_ties_problem(family, function, &expected, Some(frame))
                        .is_some()
                    || windowing::offset_range_problem(Some(frame), &candidate.orders).is_some()
                    || !_range_thresholds_exact(&frame.unit, &offsets, &candidate.orders)
                {
                    return Ok(false);
                }
            }
            _ => return Ok(false),
        }
    }
    if column.column.window.is_none() || !column.column.terminal.is(&export.r#ref) {
        return Ok(false);
    }
    let Some(retained) = windowing::result_value(window) else {
        return Ok(false);
    };
    // The control arguments read the verifier's own stage columns, so a carrier's origin
    // class is never taken from the artifact's own claim.
    let Ok(realization) = _window_result_realization(family, function, &expected, &retained) else {
        return Ok(false);
    };
    if !(column.column.realization.as_ref())
        .is_some_and(|actual| _same_realization(actual, &realization))
    {
        return Ok(false);
    }
    state.nodes += windowing::column_nodes(column);
    Ok(true)
}

/// py: `_project/project_sql_emission_verification.py:3482`
pub fn _verify_helper_carry(
    column: &crate::_project::project_sql_emission_ast::RowColumn,
    ordinal: i64,
    helper: &Arc<ProjectSQLResultPort>,
    columns: &Readables,
) -> bool {
    use crate::_project::project_sql_emission_ast::RowColumn;
    let label = format!("c{ordinal}");
    let Some(Readable::Column(read)) = columns.get(&ReadKey::of(&helper.source)) else {
        // A missing read is False; a NestedRead fails `_same_read` (AttributeError: False too).
        return false;
    };
    let RowColumn::Carry(column) = column else {
        return false;
    };
    let mut expected = (**read).clone();
    expected.position = ordinal;
    expected.name = label.clone();
    expected.terminal = helper.r#ref.clone().into();
    helper.canonical.is_none()
        && column.ordinal == ordinal
        && matches!(
            &column.export,
            crate::_project::project_sql_emission_results::PortObject::Result(port) if Arc::ptr_eq(port, helper)
        )
        && column.input_port.is(&helper.source)
        && column.label == label
        && column.symbol.position == ordinal + 1
        && column.symbol.binding.is(&helper.r#ref)
        && column.symbol.name == label
        && _same_read(&column.read, read)
        && _same_read(&column.column, &expected)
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

/// py: `_project/project_sql_emission_verification.py:3510`
/// The exact canonical visible mapping; a hidden determinant stays hidden. `terminals` defaults
/// to the definition's own; `columns` are the stage's input reads by input port.
pub fn _verify_aggregate_projection(
    request: &PreparedEmission,
    body: &crate::_project::project_sql_emission_ast::RowBody,
    block: &pietto_plan::_project::project_sql_plan::ProjectSQLSelectBlock,
    stage: &pietto_plan::_project::project_sql_plan_aggregation::ProjectSQLAggregation,
    projections: &[Arc<
        pietto_plan::_project::project_sql_plan_aggregation::ProjectSQLAggregateProjection,
    >],
    columns: &crate::_project::project_sql_emission_ast::Available,
    state: &mut State,
    terminals: Option<&[scopes::Terminal]>,
) -> Check<()> {
    use crate::_project::project_sql_emission_ast::RowColumn;
    use crate::_project::project_sql_emission_scopes::Terminal as T;
    use pietto_semantic::semantic::source_connectors::identifier_valid;
    let plan = request.plan().map_err(|_| "ValueError")?;
    let family = request.family.as_str();
    let exports = &body.definition.original.exports;
    let terminals = terminals.unwrap_or(&body.definition.terminals);
    let helpers = terminals.get(exports.len()..).unwrap_or(&[]);
    if body.aggregation.is_some()
        || body.columns.len() != exports.len() + helpers.len()
        || projections.len() != exports.len()
        || terminals.len() < exports.len()
        || body.terminals.len() != terminals.len()
        || (body.terminals.iter().zip(terminals)).any(|(actual, expected)| {
            !matches!(
                (actual, expected),
                (PortObject::Port(a), T::ProjectSQLPort(b)) if Arc::ptr_eq(a, b)
            ) && !matches!(
                (actual, expected),
                (PortObject::Result(a), T::ProjectSQLResultPort(b)) if Arc::ptr_eq(a, b)
            )
        })
    {
        return Err("aggregate projection denominator");
    }
    let readable = readables_of(columns);
    for (offset, (column, helper)) in body.columns[exports.len()..]
        .iter()
        .zip(helpers)
        .enumerate()
    {
        // A canonical port has no `source` (AttributeError in Python).
        let T::ProjectSQLResultPort(helper) = helper else {
            return Err("AttributeError");
        };
        if body.r#final
            || !_verify_helper_carry(column, (exports.len() + offset) as i64, helper, &readable)
        {
            return Err("aggregate projection helper carry");
        }
        if let RowColumn::Carry(carry) = column {
            state.symbols.push(carry.symbol.clone());
        }
    }
    for (position, (((column, projection), export), terminal)) in (body.columns.iter())
        .zip(projections)
        .zip(exports)
        .zip(terminals)
        .enumerate()
    {
        let at = position as i64;
        let read = columns.get(&projection.input);
        if let Some(ReadColumn::NestedRead(read)) = read {
            if !Arc::ptr_eq(&projection.block, &block.r#ref)
                || !Arc::ptr_eq(&projection.aggregation, &stage.r#ref)
                || !Arc::ptr_eq(&projection.export, &export.r#ref)
                || !_same_carried_group(
                    &plan,
                    column,
                    Some(&Readable::Nested(read.clone())),
                    &PortObject::Port(export.clone()),
                    &terminal_port(terminal),
                    at,
                    body.r#final,
                    None,
                )
            {
                return Err("nested aggregate result projection");
            }
            let RowColumn::ResultGroup(group) = column else {
                return Err("nested aggregate result projection");
            };
            state.nodes += 2 * (group.carriers.len() as i64 - 1);
            state.symbols.push(group.symbol.clone());
            continue;
        }
        let label = if body.r#final {
            export.identity.name.clone()
        } else {
            format!("c{position}")
        };
        let (RowColumn::AggregateProjection(column), Some(ReadColumn::StageColumn(read))) =
            (column, read)
        else {
            return Err("aggregate result projection");
        };
        let realization = read
            .realization
            .clone()
            .ok_or("aggregate result projection")?;
        let mut expected = StageColumn::new(
            at,
            &label,
            terminal_ref(terminal).clone().into(),
            realization,
        );
        expected.field = read.field.clone();
        expected.source_port = read.source_port.clone();
        expected.literal = read.literal.clone();
        expected.scope = read.scope.clone();
        expected.aggregate = read.aggregate.clone();
        expected.window = read.window.clone();
        if column.ordinal != at
            || !Arc::ptr_eq(&column.projection, projection)
            || !Arc::ptr_eq(&projection.block, &block.r#ref)
            || !Arc::ptr_eq(&projection.aggregation, &stage.r#ref)
            || !Arc::ptr_eq(&projection.export, &export.r#ref)
            || !Arc::ptr_eq(&column.export, export)
            || !Arc::ptr_eq(&column.input_port, &projection.input)
            || !_same_read(&column.read, read)
            || column.label != label
            || column.symbol.position != at + 1
            || !column.symbol.binding.is(&export.r#ref)
            || column.symbol.name != label
            || !identifier_valid(&label, family, body.r#final, false)
            || !identifier_valid(&read.name, family, false, false)
            || !_same_read(&column.column, &expected)
        {
            return Err("aggregate result projection");
        }
        state.symbols.push(column.symbol.clone());
    }
    Ok(())
}

/// py: `_project/project_sql_emission_verification.py:3601`
pub fn _same_realization(actual: &Realization, expected: &Realization) -> bool {
    (actual.tag == expected.tag && actual.nullable == expected.nullable)
        && dict_eq(&actual.storage, &expected.storage)
        && dict_eq(&actual.domain, &expected.domain)
        && actual.proven_int_range == expected.proven_int_range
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
}

/// py: `_project/project_sql_emission_verification.py:3614`
/// `producer` is the bound source when `source` is set, else the producer's terminal unit.
pub struct _BlockScope {
    pub r#use: Arc<ProjectSQLExpressionBlockUse>,
    pub producer: Producer,
    pub source: Option<Arc<ProjectSQLSourceBinding>>,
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

/// `getattr(expression.site, "role", None)`: every site kind has one.
fn site_role(expression: &ProjectSQLExpression) -> ProjectSQLExpressionRole {
    use pietto_plan::_project::project_sql_plan_expressions::ProjectSQLSite as S;
    match expression.site() {
        S::ProjectSQLExpressionSite(s) => s.role,
        S::ProjectSQLJoinedSite(s) => s.role,
        S::ProjectSQLMatchSite(s) => s.role,
        S::ProjectSQLAggregateSite(s) => s.role,
        S::ProjectSQLQualifySite(s) => s.role,
    }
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

/// `Realization(tag, {"kind": BOOL_RESULT[family]}, nullable, {"kind": "bool01"})`.
fn bool_result(family: &str, nullable: BoolOrStr) -> Check<Realization> {
    let kind = rows::BOOL_RESULT
        .iter()
        .find(|(name, _)| *name == family)
        .ok_or("KeyError")?
        .1;
    Ok(Realization::new(
        "Bool",
        dict(&[("kind", kind)]),
        nullable,
        dict(&[("kind", "bool01")]),
        None,
    ))
}

/// `Realization("Int", {"kind": "pg_int8"}, nullable, int_range(low, high), (low, high))`.
fn int8_result(nullable: BoolOrStr, low: i64, high: i64) -> Realization {
    Realization::new(
        "Int",
        dict(&[("kind", "pg_int8")]),
        nullable,
        dict(&[
            ("kind", "int_range"),
            ("min", &low.to_string()),
            ("max", &high.to_string()),
        ]),
        Some((low, high)),
    )
}

/// `replace(realization, nullable=True)`.
fn widened(realization: &Realization) -> Arc<Realization> {
    Arc::new(Realization {
        nullable: BoolOrStr::Bool(true),
        ..realization.clone()
    })
}

/// py: `_project/project_sql_emission_verification.py:3654`
/// Each block use this definition reads, bound to its realized producer (`produced`: each
/// definition's terminal unit); an inline let is bound where its read is verified.
pub fn _block_scopes(
    request: &PreparedEmission,
    definition: &scopes::ScopeDefinition,
    produced: &IndexMap<Arc<Ref>, Unit>,
    source_refs: &IndexMap<Arc<Ref>, Arc<ProjectSQLSourceBinding>>,
    inline: &HashSet<*const Ref>,
) -> Check<IndexMap<Arc<Ref>, Arc<_BlockScope>>> {
    let plan = request.plan().map_err(|_| "ValueError")?;
    let mut result = IndexMap::new();
    for r#use in &plan.expression_block_uses {
        if !Arc::ptr_eq(&r#use.consumer, &definition.original.r#ref)
            || inline.contains(&Arc::as_ptr(&r#use.producer))
        {
            continue;
        }
        let scope = if let Some(source) = source_refs.get(&r#use.producer) {
            let matches: Vec<_> = request
                .sources
                .iter()
                .filter(|item| Arc::ptr_eq(&item.owner, &source.source.owner()))
                .collect();
            if matches.len() != 1 {
                return Err("block read source");
            }
            _BlockScope {
                r#use: r#use.clone(),
                producer: Producer::Source(matches[0].clone()),
                source: Some(source.clone()),
            }
        } else {
            let producer = produced.get(&r#use.producer).ok_or("block read producer")?;
            _BlockScope {
                r#use: r#use.clone(),
                producer: Producer::Unit(producer.clone()),
                source: None,
            }
        };
        result.insert(r#use.r#ref.clone(), Arc::new(scope));
    }
    Ok(result)
}

/// py: `_project/project_sql_emission_verification.py:3677`
/// The realization of one output of a readable block, from the scope image.
pub fn _block_scope_column(scope: &_BlockScope, column: Option<i64>) -> Option<Arc<Realization>> {
    let column = column?;
    match (&scope.source, &scope.producer) {
        (Some(_), Producer::Source(bound)) => {
            let fields: Vec<_> = bound
                .fields
                .iter()
                .filter(|f| f.ordinal == column)
                .collect();
            if fields.len() != 1 {
                return None;
            }
            rows::field_realization(fields[0])
        }
        (None, Producer::Unit(unit)) => {
            let position = usize::try_from(column)
                .ok()
                .filter(|p| *p < unit_len(unit))?;
            unit_column(unit, position).realization.clone()
        }
        // shortcut: Python raises AttributeError here (a scope is built one of the two ways
        // above); None makes the caller raise its own ValueError, the same False.
        _ => None,
    }
}

/// py: `_project/project_sql_emission_verification.py:3690`
/// `v [NOT] IN` the one column of the block use's own realized producer.
pub fn _verify_block_membership(
    ast: &Ast,
    request: &PreparedEmission,
    value: &rows::SQLBlockRead,
    expression: &ProjectSQLExpression,
    columns: &Readables,
    children: &Children,
    state: &mut State,
    reference_type: rows::ReferenceNode,
) -> Check<Arc<Realization>> {
    let plan = request.plan().map_err(|_| "ValueError")?;
    let expected = expression_use(expression).and_then(|r| columns.get(&ReadKey::of(r)));
    let target = &value.target;
    let E::ProjectSQLRelationMembership(membership) = expression else {
        return Err("membership read");
    };
    let Some(Readable::Block(expected)) = expected else {
        return Err("membership read");
    };
    let negated = ast.get(membership.expression).negated;
    let links = children.get(&Arc::as_ptr(&membership.r#ref));
    if *value.original != *expression
        || value.kind != if negated { "not_in" } else { "in" }
        || !links.is_some_and(|l| l.len() == 1 && Arc::ptr_eq(&l[0], &membership.value))
        || value.operands.len() != 1
        || !Arc::ptr_eq(
            rows::root_expression(&value.operands[0]).r#ref(),
            &membership.value,
        )
        || !Arc::ptr_eq(&target.r#use, &expected.r#use)
        || !Arc::ptr_eq(&expected.r#use.r#ref, &membership.r#use)
        || expected.r#use.edge.column != Some(0)
        || value.column != Some(0)
        || target.producer != expected.producer
        || !is(
            &target.source.as_ref().and_then(|s| s.as_project().cloned()),
            &expected.source,
        )
        || !target.symbol.binding.is(&expected.r#use.r#ref)
        || target.symbol.position != 0
        || target.symbol.name != format!("e{}", expected.r#use.r#ref.position)
        || rows::value_tag(expression).as_deref() != Some("Bool")
        || rows::value_nullable(expression) != Some(BoolOrStr::Bool(true))
    {
        return Err("membership read");
    }
    let candidate = match (&expected.source, &expected.producer) {
        (Some(_), Producer::Source(bound)) => {
            if bound.fields.len() == 1 {
                rows::field_realization(&bound.fields[0])
            } else {
                None
            }
        }
        (None, Producer::Unit(unit)) => {
            if unit_len(unit) == 1 && unit.cte_columns().len() == usize::from(!_inline_body(unit)) {
                unit_column(unit, 0).realization.clone()
            } else {
                None
            }
        }
        _ => return Err("AttributeError"),
    };
    state.expressions.push(expression.clone());
    state.nodes += 1;
    state.symbols.push(target.symbol.clone());
    state.block_reads.push(expected.r#use.clone());
    let before_operand = state.nodes;
    let left = _verify_row_value(
        ast,
        request,
        &value.operands[0],
        &membership.value,
        columns,
        children,
        state,
        reference_type,
    )?;
    if request
        .rewrite
        .as_ref()
        .is_some_and(|rewrite| rewrite.rewrites(ProjectSQLRewriteRule::R1, &membership.r#ref))
    {
        // Check against the verified operand's own size, plus two additional
        // reads and two field references, three comparisons and three connectives.
        state.nodes += (state.nodes - before_operand) + 10;
    }
    let Some(candidate) = candidate.filter(|c| c.tag == left.tag) else {
        return Err("membership read column");
    };
    match rows::resolved_membership_realization(
        &request.family,
        "Bool",
        &BoolOrStr::Bool(true),
        &[left.clone(), candidate],
        false,
    ) {
        Ok(checked) if _same_realization(&value.realization, &checked) => {}
        _ => return Err("membership read realization"),
    }
    // R01 (rows.mysql_float_memberships), read again from the plan: MySQL emits a Float read
    // of a let with capture lines only as a SELECT item, unless emission derives as main.
    if request.family == "mysql"
        && !rows::AS_MAIN.with(std::cell::Cell::get)
        && left.tag == "Float"
        && plan
            .captures
            .iter()
            .any(|c| Arc::ptr_eq(&c.inner, &expected.r#use.producer))
        && site_role(expression) != ProjectSQLExpressionRole::Select
    {
        return Err("membership read correlated Float");
    }
    Ok(value.realization.clone())
}

/// py: `_project/project_sql_emission_verification.py:3764`
/// Walk the supplied tree against retained operand links and stage ports.
pub fn _verify_row_value(
    ast: &Ast,
    request: &PreparedEmission,
    value: &RowValue,
    reference: &Arc<Ref>,
    columns: &Readables,
    children: &Children,
    state: &mut State,
    reference_type: rows::ReferenceNode,
) -> Check<Arc<Realization>> {
    let _frame = crate::frames::enter("_verify_row_value");
    let plan = request.plan().map_err(|_| "ValueError")?;
    let expression = usize::try_from(reference.position)
        .ok()
        .and_then(|p| plan.expressions.get(p))
        .ok_or("IndexError")?
        .clone();
    if !Arc::ptr_eq(expression.r#ref(), reference) {
        return Err("expression identity");
    }
    let linked = children.contains_key(&Arc::as_ptr(reference));
    let tag = rows::value_tag(&expression);
    let nullable = rows::value_nullable(&expression);
    match value {
        RowValue::SQLBlockRead(read) if read.kind == "in" || read.kind == "not_in" => {
            _verify_block_membership(
                ast,
                request,
                read,
                &expression,
                columns,
                children,
                state,
                reference_type,
            )
        }
        RowValue::SQLCapturedReference(captured) => {
            // The independent capture image names the outer row of this read.
            let E::ProjectSQLCapturedField(field) = &expression else {
                return Err("captured reference");
            };
            let Some(Readable::Capture(scope)) = columns.get(&ReadKey::of(&field.capture)) else {
                return Err("captured reference");
            };
            let index = scope
                .capture
                .edge
                .fields
                .iter()
                .position(|f| *f == field.position);
            if *captured.original != expression
                || linked
                || !Arc::ptr_eq(&captured.capture, &scope.capture)
                || !Arc::ptr_eq(&scope.capture.r#ref, &field.capture)
                || index.is_none()
                || !Arc::ptr_eq(&captured.scope, &scope.alias)
            {
                return Err("captured reference");
            }
            let Readable::Column(column) = scope
                .reads
                .get(index.expect("checked"))
                .ok_or("IndexError")?
            else {
                return Err("AttributeError");
            };
            let read = column.realization.clone().ok_or("AttributeError")?;
            let mut expected = read.clone();
            if Some(&expected.nullable) != nullable.as_ref()
                && nullable == Some(BoolOrStr::Bool(true))
            {
                expected = widened(&expected);
            }
            if !_same_read(&captured.column, column)
                || Some(&expected.tag) != tag.as_ref()
                || Some(&expected.nullable) != nullable.as_ref()
                || !_same_realization(&captured.realization, &expected)
            {
                return Err("captured reference realization");
            }
            state.expressions.push(expression.clone());
            state.nodes += 1;
            Ok(captured.realization.clone())
        }
        RowValue::SQLBlockRead(read) => {
            // The independent scope image names each readable block use's producer.
            let target = &read.target;
            let scalar = matches!(expression, E::ProjectSQLRelationScalar(_));
            let any_value = match &expression {
                E::ProjectSQLAny(any) => Some(any),
                _ => None,
            };
            let use_ref = match &expression {
                E::ProjectSQLRelationExists(e) => &e.r#use,
                E::ProjectSQLRelationScalar(e) => &e.r#use,
                E::ProjectSQLAny(e) => &e.r#use,
                _ => return Err("block read"),
            };
            let Some(Readable::Block(expected)) = columns.get(&ReadKey::of(use_ref)) else {
                return Err("block read");
            };
            let links: &[Arc<Ref>] = children
                .get(&Arc::as_ptr(reference))
                .map_or(&[], Vec::as_slice);
            let links_hold = match any_value {
                Some(any) => links.len() == 1 && Arc::ptr_eq(&links[0], &any.predicate),
                None => links.is_empty(),
            };
            if *read.original != expression
                || read.kind != if scalar { "scalar" } else { "exists" }
                || !links_hold
                || read.predicate.is_some() != any_value.is_some()
                || !read.operands.is_empty()
                || !target.r#use.is(&expected.r#use)
                || !Arc::ptr_eq(&expected.r#use.r#ref, use_ref)
                || target.producer != expected.producer
                || !is(
                    &target.source.as_ref().and_then(|s| s.as_project().cloned()),
                    &expected.source,
                )
                || !target.symbol.binding.is(&expected.r#use.r#ref)
                || target.symbol.position != 0
                || target.symbol.name != format!("e{}", expected.r#use.r#ref.position)
                || read.column
                    != if scalar {
                        expected.r#use.edge.column
                    } else {
                        None
                    }
            {
                return Err("block read");
            }
            let expected_realization = if scalar {
                // The read producer's own output realization, NULL for no row.
                match _block_scope_column(expected, read.column) {
                    Some(column)
                        if tag.as_ref() == Some(&column.tag)
                            && nullable == Some(BoolOrStr::Bool(true)) =>
                    {
                        Arc::new(Realization::new(
                            &column.tag,
                            column.storage.clone(),
                            BoolOrStr::Bool(true),
                            column.domain.clone(),
                            column.proven_int_range,
                        ))
                    }
                    _ => return Err("scalar read"),
                }
            } else if tag.as_deref() != Some("Bool") || nullable != Some(BoolOrStr::Bool(false)) {
                return Err("block read");
            } else {
                Arc::new(bool_result(&request.family, BoolOrStr::Bool(false))?)
            };
            if !_same_realization(&read.realization, &expected_realization) {
                return Err("block read realization");
            }
            state.expressions.push(expression.clone());
            state.nodes += 1;
            state.symbols.push(target.symbol.clone());
            state.block_reads.push(expected.r#use.clone());
            if let Some(any) = any_value {
                let mut scoped = columns.clone();
                scoped.insert(
                    ReadKey::Any(Arc::as_ptr(&any.r#use)),
                    Readable::Symbol(target.symbol.clone()),
                );
                let predicate = _verify_row_value(
                    ast,
                    request,
                    read.predicate.as_ref().expect("checked"),
                    &any.predicate,
                    &scoped,
                    children,
                    state,
                    reference_type,
                )?;
                if predicate.tag != "Bool" {
                    return Err("ANY predicate type");
                }
            }
            Ok(read.realization.clone())
        }
        RowValue::SQLListOperation(list) => _verify_list_operation(
            ast,
            request,
            list,
            &expression,
            columns,
            children,
            state,
            reference_type,
        ),
        RowValue::SQLStageReference(stage) => {
            if let E::ProjectSQLElementReference(element) = &expression {
                // `o.f`: one element column of the list operation that reads it.
                let (operation, group) =
                    match columns.get(&ReadKey::List(Arc::as_ptr(&element.operation))) {
                        Some(Readable::List(operation)) => {
                            (Some(operation), _original_collect(&operation.read.group))
                        }
                        _ => (None, None),
                    };
                let position = element.position;
                let (Some(operation), Some(group)) = (operation, group) else {
                    return Err("element reference");
                };
                if *stage.original != expression
                    || linked
                    || !Arc::ptr_eq(operation.original.r#ref(), &element.operation)
                    || operation.symbol.is_none()
                    || !stage.port.is(&element.operation)
                    || !is(&stage.scope, &operation.symbol)
                    || usize::try_from(position).map_or(true, |p| p >= group.collect.children.len())
                {
                    return Err("element reference");
                }
                let at = position as usize;
                let Producer::Unit(producer) = &group.lateral.target.producer else {
                    return Err("AttributeError");
                };
                if at >= unit_len(producer) {
                    return Err("IndexError");
                }
                let child = unit_column(producer, at);
                let mut expected = (*child).clone();
                expected.position = position;
                expected.name = format!("c{position}");
                expected.terminal = group.collect.children[at].clone().into();
                expected.scope = operation.symbol.clone();
                let child_realization = child.realization.clone().ok_or("AttributeError")?;
                let mut realization = child_realization.clone();
                if Some(&realization.nullable) != nullable.as_ref()
                    && nullable == Some(BoolOrStr::Bool(true))
                {
                    realization = widened(&realization);
                }
                expected.realization = Some(child_realization);
                if !_same_read(&stage.column, &expected)
                    || Some(&realization.tag) != tag.as_ref()
                    || Some(&realization.nullable) != nullable.as_ref()
                    || !_same_realization(&stage.realization, &realization)
                {
                    return Err("element reference realization");
                }
                state.expressions.push(expression.clone());
                state.nodes += 1;
                return Ok(stage.realization.clone());
            }
            if let E::ProjectSQLAnyReference(any) = &expression {
                if *stage.original != expression || linked {
                    return Err("ANY reference node");
                }
                let (expected, port): (Option<Arc<StageColumn>>, Option<rows::PlanRef>) =
                    match &any.r#use {
                        None => (
                            match any.port.as_ref().and_then(|p| columns.get(&ReadKey::of(p))) {
                                Some(Readable::Column(column)) => Some(column.clone()),
                                _ => None,
                            },
                            any.port.clone().map(Into::into),
                        ),
                        Some(use_ref) => {
                            let scope = columns.get(&ReadKey::of(use_ref));
                            let alias = columns.get(&ReadKey::Any(Arc::as_ptr(use_ref)));
                            let (Some(Readable::Block(scope)), Some(Readable::Symbol(alias))) =
                                (scope, alias)
                            else {
                                return Err("ANY lexical input");
                            };
                            if !alias.binding.is(use_ref) {
                                return Err("ANY lexical input");
                            }
                            let Some(position) = any.position.filter(|p| *p >= 0) else {
                                return Err("ANY field position");
                            };
                            let at = position as usize;
                            match (&scope.source, &scope.producer) {
                                (Some(_), Producer::Source(bound)) => {
                                    let definitions: Vec<_> = plan
                                        .bindings
                                        .definitions
                                        .iter()
                                        .filter(|d| Arc::ptr_eq(&d.r#ref, &scope.r#use.producer))
                                        .collect();
                                    let fields: Vec<_> = bound
                                        .fields
                                        .iter()
                                        .filter(|f| f.ordinal == position)
                                        .collect();
                                    if definitions.len() != 1
                                        || fields.len() != 1
                                        || at >= definitions[0].exports.len()
                                    {
                                        return Err("ANY source field");
                                    }
                                    let port = definitions[0].exports[at].r#ref.clone();
                                    let realization = rows::field_realization(fields[0])
                                        .ok_or("ANY source realization")?;
                                    let mut column = StageColumn::new(
                                        position,
                                        &fields[0].column,
                                        port.clone().into(),
                                        realization,
                                    );
                                    column.field = Some(fields[0].clone());
                                    column.source_port = Some(port.clone().into());
                                    column.scope = Some(alias.clone());
                                    (Some(Arc::new(column)), Some(port.into()))
                                }
                                (None, Producer::Unit(producer)) => {
                                    if at >= unit_len(producer) {
                                        return Err("ANY output field");
                                    }
                                    let column = unit_column(producer, at);
                                    let name = if _inline_body(producer) {
                                        unit_label(producer, at)?
                                    } else {
                                        producer
                                            .cte_columns()
                                            .get(at)
                                            .ok_or("IndexError")?
                                            .name
                                            .clone()
                                    };
                                    let port = column.terminal.clone();
                                    let mut expected = (*column).clone();
                                    expected.name = name;
                                    expected.scope = Some(alias.clone());
                                    (Some(Arc::new(expected)), Some(port))
                                }
                                _ => return Err("AttributeError"),
                            }
                        }
                    };
                let Some(expected) = expected else {
                    return Err("ANY reference correspondence");
                };
                let realization = expected.realization.clone().ok_or("AttributeError")?;
                if port.as_ref() != Some(&stage.port)
                    || !_same_read(&stage.column, &expected)
                    || !is(&stage.scope, &expected.scope)
                    || !_same_realization(&stage.realization, &realization)
                    || Some(&realization.tag) != tag.as_ref()
                    || Some(&realization.nullable) != nullable.as_ref()
                {
                    return Err("ANY reference correspondence");
                }
                state.expressions.push(expression.clone());
                state.nodes += 1;
                return Ok(stage.realization.clone());
            }
            let port = reference_port(&expression);
            if !(reference_type.is_type_of(&expression)
                || matches!(expression, E::ProjectSQLWindowReference(_)))
                || *stage.original != expression
                || !port.is_some_and(|p| stage.port.is(p))
                || linked
            {
                return Err("reference node");
            }
            let Some(Readable::Column(column)) = port.and_then(|p| columns.get(&ReadKey::of(p)))
            else {
                return Err("reference stage column");
            };
            if !_same_read(&stage.column, column) {
                return Err("reference stage column");
            }
            let realization = column.realization.clone().ok_or("AttributeError")?;
            if Some(&realization.tag) != tag.as_ref()
                || Some(&realization.nullable) != nullable.as_ref()
            {
                return Err("reference type or NULL drift");
            }
            if !_same_realization(&stage.realization, &realization) {
                return Err("reference realization");
            }
            if !is(&stage.scope, &column.scope) {
                return Err("reference scope");
            }
            state.expressions.push(expression.clone());
            state.nodes += 1;
            Ok(stage.realization.clone())
        }
        RowValue::SQLParameterRead(read) => {
            let E::ProjectSQLParameterRead(parameter_read) = &expression else {
                return Err("parameter read node");
            };
            let parameter = &parameter_read.parameter;
            let use_ = &read.r#use;
            if !matches!(&read.original, Original::Expression(e) if *e == expression)
                || linked
                || !plan
                    .parameters
                    .iter()
                    .any(|item| Arc::ptr_eq(item, parameter))
                || tag.as_deref() != Some(parameter.tag.as_str())
                || !matches!(nullable, Some(BoolOrStr::Bool(_)))
                || Some(read.physical_type.as_str())
                    != parameters::parameter_physical(&request.family, &parameter.tag)
                || !matches!(&use_.original, Original::Expression(e) if *e == expression)
                || use_.slot.is_some()
                || !matches!(&use_.parameter, Some(Parameter::Project(p)) if Arc::ptr_eq(p, parameter))
                || use_.physical_type != read.physical_type
            {
                return Err("parameter read correspondence");
            }
            // A Decimal carrier is re-read from the authored declaration.
            let decimal = pietto_project_core::_project::query_parameters::declared_decimal(
                ast,
                ast.get(parameter.declaration).r#type,
            );
            let Some(BoolOrStr::Bool(nullable)) = nullable else {
                unreachable!("checked")
            };
            let expected = rows::parameter_realization(
                &request.family,
                &parameter.tag,
                nullable,
                false,
                &PyValue::None,
                decimal,
            );
            if parameter.decimal != decimal
                || request.family == "mysql" && decimal.is_some_and(|(_, s)| s > 30)
                || !expected.is_ok_and(|e| _same_realization(&read.realization, &e))
            {
                return Err("parameter read realization");
            }
            state.expressions.push(expression.clone());
            state.nodes += 2;
            Ok(read.realization.clone())
        }
        RowValue::SQLOperation(operation) => {
            if *operation.original != expression {
                return Err("operation identity");
            }
            let expected_kind = match &expression {
                E::ProjectSQLIsNull(_) => "null_test",
                E::ProjectSQLComparison(_) => "comparison",
                E::ProjectSQLBetween(_) => "between",
                E::ProjectSQLConditional(_) => "conditional",
                E::ProjectSQLMembership(_) => "membership",
                E::ProjectSQLCast(_) => "cast",
                E::ProjectSQLScalarCall(_) | E::ProjectSQLAggregateArgumentCall(_) => "scalar_call",
                E::ProjectSQLUnary(unary) => {
                    if ast.get(unary.expression).operator == "not" {
                        "not"
                    } else {
                        "sign"
                    }
                }
                E::ProjectSQLBinary(binary) => {
                    if rows::LOGICAL.contains(&ast.get(binary.expression).operator.as_str()) {
                        "logical"
                    } else {
                        "arithmetic"
                    }
                }
                _ => return Err("operator node"),
            };
            if operation.kind != expected_kind {
                return Err("operator kind");
            }
            let links = children
                .get(&Arc::as_ptr(reference))
                .cloned()
                .unwrap_or_default();
            if links.len() != operation.operands.len() {
                return Err("operand denominator");
            }
            state.expressions.push(expression.clone());
            state.nodes += 1;
            let mut operands = Vec::with_capacity(links.len());
            for (link, operand) in links.iter().zip(&operation.operands) {
                if !Arc::ptr_eq(rows::root_expression(operand).r#ref(), link) {
                    return Err("operand order");
                }
                operands.push(_verify_row_value(
                    ast,
                    request,
                    operand,
                    link,
                    columns,
                    children,
                    state,
                    reference_type,
                )?);
            }
            let expected =
                _row_realization(ast, request, &expression, &operands, &operation.operands)?;
            if !_same_realization(&operation.realization, &expected) {
                return Err("operator realization");
            }
            Ok(operation.realization.clone())
        }
        RowValue::SQLNull(_) | RowValue::SQLAnchor(_) | RowValue::SQLUnary(_) => {
            let chain = match value {
                RowValue::SQLNull(node) => Chain::SQLNull(node.clone()),
                RowValue::SQLAnchor(node) => Chain::SQLAnchor(node.clone()),
                RowValue::SQLUnary(node) => Chain::SQLUnary(node.clone()),
                _ => unreachable!("matched above"),
            };
            if !_verify_value(
                ast,
                request,
                &chain,
                &expression,
                &mut state.expressions,
                &mut state.value_nodes,
            )? {
                return Err("constant chain");
            }
            state.nodes += parameters::value_nodes(&chain).len() as i64;
            rows::constant_realization(ast, value, &request.family).map_err(|_| "ValueError")
        }
    }
}

/// py: `_project/project_sql_emission_verification.py:4132`
/// A list operation (S06) reads the independent image of its port's whole group and realizes
/// its result from its operation alone.
pub fn _verify_list_operation(
    ast: &Ast,
    request: &PreparedEmission,
    value: &Arc<rows::SQLListOperation>,
    expression: &ProjectSQLExpression,
    columns: &Readables,
    children: &Children,
    state: &mut State,
    reference_type: rows::ReferenceNode,
) -> Check<Arc<Realization>> {
    let reference = expression.r#ref();
    let E::ProjectSQLListOperation(list) = expression else {
        return Err("list operation");
    };
    let operands: Vec<Arc<Ref>> = [&list.body, &list.condition]
        .into_iter()
        .flatten()
        .cloned()
        .collect();
    let links: &[Arc<Ref>] = children
        .get(&Arc::as_ptr(reference))
        .map_or(&[], Vec::as_slice);
    let same_read = match columns.get(&ReadKey::of(&list.port)) {
        Some(Readable::Nested(expected)) => _same_nested_read(&value.read, expected),
        _ => false,
    };
    if *value.original != *expression
        || value.operation != list.operation
        || !value.port.is(&list.port)
        || request.family != "postgres"
        || !same_read
        || value.read.arrays.is_empty()
        || !_same(links, &operands)
        || value.operands.len() != operands.len()
    {
        return Err("list operation");
    }
    let tag = rows::value_tag(expression);
    let nullable = rows::value_nullable(expression).ok_or("list operation nullability")?;
    let expected = match list.operation.as_str() {
        "len" => {
            if value.symbol.is_some() || !operands.is_empty() || tag.as_deref() != Some("Int") {
                return Err("list length");
            }
            int8_result(nullable, 0, i64::MAX)
        }
        operation @ ("sum" | "any") => {
            let symbol_holds = value.symbol.as_ref().is_some_and(|symbol| {
                symbol.position == 0
                    && symbol.binding.is(reference)
                    && symbol.name == rows::LIST_ALIAS
            });
            if !symbol_holds
                || tag.as_deref() != Some(if operation == "sum" { "Int" } else { "Bool" })
                || list.body.is_none()
                || (operation == "any" && list.condition.is_some())
            {
                return Err("list reduction");
            }
            if operation == "any" {
                bool_result(&request.family, nullable)?
            } else {
                int8_result(nullable, i64::MIN, i64::MAX)
            }
        }
        _ => return Err("list operation kind"),
    };
    if !_same_realization(&value.realization, &expected) {
        return Err("list operation realization");
    }
    state.expressions.push(expression.clone());
    state.nodes += rows::list_node_count(value);
    let mut scoped = columns.clone();
    scoped.insert(
        ReadKey::List(Arc::as_ptr(reference)),
        Readable::List(value.clone()),
    );
    for (position, (operand, child)) in value.operands.iter().zip(&operands).enumerate() {
        let realized = _verify_row_value(
            ast,
            request,
            operand,
            child,
            &scoped,
            children,
            state,
            reference_type,
        )?;
        let wanted = if list.operation == "sum" && position == 0 {
            "Int"
        } else {
            "Bool"
        };
        if realized.tag != wanted
            || (wanted == "Bool"
                && !realized
                    .domain
                    .get("kind")
                    .is_some_and(|k| rows::str_is(k, "bool01")))
        {
            return Err("list operation operand");
        }
    }
    Ok(value.realization.clone())
}

/// py: `_project/project_sql_emission_verification.py:4230`
/// The one Collect authority beneath carried whole-group columns (emit's `ResultGroupColumn`
/// keeps that Collect column itself, so the chain is one step).
pub fn _original_collect(column: &GroupColumn) -> Option<Arc<CollectColumn>> {
    nested::original_group(column)
}

/// py: `_project/project_sql_emission_verification.py:4241`
/// Independently rebuild a non-scalar JOIN input's exact group read.
pub fn _nested_group_read(
    column: &GroupColumn,
    position: i64,
    port: &crate::_project::project_sql_emission_results::PortObject,
    scope: &Arc<SQLSymbol>,
) -> Option<Arc<NestedRead>> {
    let group = _original_collect(column)?;
    let Producer::Unit(producer) = &group.lateral.target.producer else {
        return None;
    };
    let children: Vec<_> = (0..unit_len(producer))
        .map(|i| unit_column(producer, i).realization.clone())
        .collect();
    let carriers = column.carriers();
    if carriers.len() != children.len() + 1 {
        return None;
    }
    Some(Arc::new(NestedRead {
        position,
        port: port.clone(),
        scope: Some(scope.clone()),
        group: column.clone(),
        count: carriers[0].1.clone(),
        arrays: carriers[1..].iter().map(|c| c.1.clone()).collect(),
        children,
    }))
}

/// `actual.group is expected.group`.
fn same_group(actual: &GroupColumn, expected: &GroupColumn) -> bool {
    match (actual, expected) {
        (GroupColumn::Collect(a), GroupColumn::Collect(b)) => Arc::ptr_eq(a, b),
        (GroupColumn::Result(a), GroupColumn::Result(b)) => Arc::ptr_eq(a, b),
        _ => false,
    }
}

/// py: `_project/project_sql_emission_verification.py:4262`
/// Exact independent image of one whole-group JOIN input.
pub fn _same_nested_read(actual: &NestedRead, expected: &NestedRead) -> bool {
    let scope = match (&actual.scope, &expected.scope) {
        (Some(a), Some(b)) => {
            Arc::ptr_eq(a, b)
                || a.position == b.position && a.name == b.name && a.binding == b.binding
        }
        (a, b) => a.is_none() && b.is_none(),
    };
    actual.position == expected.position
        // `plan_ref` reads the port on either path (the compiled lowering's list reads).
        && actual.port.plan_ref() == expected.port.plan_ref()
        && scope
        && same_group(&actual.group, &expected.group)
        && actual.count == expected.count
        && actual.arrays == expected.arrays
        && actual.children.len() == expected.children.len()
        // A child without a scalar realization raises AttributeError in Python: False here.
        && actual
            .children
            .iter()
            .zip(&expected.children)
            .all(|pair| match pair {
                (Some(left), Some(right)) => _same_realization(left, right),
                _ => false,
            })
}

/// py: `_project/project_sql_emission_verification.py:4288`
/// Verify a whole-group image from exact plan children and its input. (Where Python raises,
/// as for a final export without an identity, this answers False; every caller fails then.)
pub fn _same_carried_group(
    plan: &ProjectSQLPlan,
    column: &crate::_project::project_sql_emission_ast::RowColumn,
    read: Option<&Readable>,
    export: &PortObject,
    terminal: &PortObject,
    position: i64,
    r#final: bool,
    expression: Option<&Arc<Ref>>,
) -> bool {
    use crate::_project::project_sql_emission_ast::RowColumn;
    let (Some(Readable::Nested(read)), RowColumn::ResultGroup(column)) = (read, column) else {
        return false;
    };
    let Some(group) = _original_collect(&read.group) else {
        return false;
    };
    let definitions: Vec<_> = plan
        .bindings
        .definitions
        .iter()
        .filter(|item| Arc::ptr_eq(&item.r#ref, &group.collect.producer))
        .collect();
    let [definition] = definitions.as_slice() else {
        return false;
    };
    let children = &definition.exports;
    if !refs_eq(
        children.iter().map(|item| &item.r#ref),
        &group.collect.children,
    ) {
        return false;
    }
    let label = match (r#final, export) {
        (true, PortObject::Port(port)) => port.identity.name.clone(),
        (true, _) => return false,
        (false, _) => format!("c{position}"),
    };
    let labels: Vec<String> = std::iter::once(label.clone())
        .chain((0..children.len()).map(|i| {
            if r#final {
                children[i].identity.name.clone()
            } else {
                format!("c{position}_{i}")
            }
        }))
        .collect();
    let names: Vec<&String> = std::iter::once(&read.count).chain(&read.arrays).collect();
    let refs: Vec<&Arc<Ref>> = std::iter::once(export.r#ref())
        .chain(&group.collect.children)
        .collect();
    // `zip(..., strict=True)` raises on a length mismatch.
    if names.len() != labels.len() || names.len() != refs.len() {
        return false;
    }
    let mut source = (**read.group.column()).clone();
    source.position = position;
    source.name = read.count.clone();
    source.scope = read.scope.clone();
    let mut image = source.clone();
    image.name = label.clone();
    image.terminal = terminal.r#ref().clone().into();
    image.scope = None;
    column.ordinal == position
        && same_port(&column.export, export)
        && same_port(&column.output, terminal)
        && same_port(&column.projection_port, &read.port)
        && column
            .group
            .as_ref()
            .is_some_and(|actual| Arc::ptr_eq(actual, &group))
        && column.stages.is_empty()
        && match (&column.expression, expression) {
            (None, None) => true,
            (Some(a), Some(b)) => a.is(b),
            _ => false,
        }
        && column.symbol.position == position + 1
        && column.symbol.name == label
        && column.symbol.binding.is(export.r#ref())
        && column.label == label
        && _same_group_read(&column.read, &source)
        && _same_group_read(&column.column, &image)
        && column.carriers.len() == names.len()
        && column
            .carriers
            .iter()
            .zip(names.iter().zip(&labels).zip(&refs))
            .all(
                |((count, name, reference), ((want_count, want_name), want_ref))| {
                    count == *want_count && name == want_name && reference.is(want_ref)
                },
            )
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

/// Python's `join_context` (`verify_row_query`): the plan's JOIN maps and the scopes one JOIN
/// unit reads. `produced`, `by_join` and `lateral` are `_verify_join_unit`'s own arguments (the
/// caller keeps filling the first two).
pub struct JoinContext<'a> {
    pub inputs: IndexMap<Arc<Ref>, Arc<ProjectSQLJoinInput>>,
    pub ports: IndexMap<Arc<Ref>, Arc<ProjectSQLJoinPort>>,
    pub equalities: IndexMap<Arc<Ref>, Arc<ProjectSQLRelationshipMatch>>,
    pub uses_by_ref: IndexMap<Arc<Ref>, Arc<scopes::ScopeUse>>,
    pub source_refs: IndexMap<Arc<Ref>, Arc<ProjectSQLSourceBinding>>,
    pub children: &'a Children,
}

/// `join_context["lateral"]` (`verify_lateral`): the capturing let a JOIN's right input executes
/// LATERAL, verified over that JOIN's verified left input; its terminal unit, or None for any
/// other input.
pub type JoinLateral<'a> = dyn FnMut(&Arc<ProjectSQLJoinInput>, &Arc<JoinInput>, &Producer, &mut State) -> Check<Option<Unit>>
    + 'a;

/// What `_join_reads` rebuilds: the input's alias, producer, bound use, pre-match columns and
/// source binding ref.
pub type JoinReads = (
    Arc<SQLSymbol>,
    Producer,
    Option<Arc<scopes::ScopeUse>>,
    Vec<ReadColumn>,
    Option<Arc<Ref>>,
);

/// A nested group column of a named producer at `position` (`type(column) in (CollectColumn,
/// ResultGroupColumn)`), or None; IndexError past the end.
fn unit_group_at(unit: &Unit, position: usize) -> Check<Option<GroupColumn>> {
    use crate::_project::project_sql_emission_ast::RowColumn;
    use crate::_project::project_sql_emission_joins::JoinOutput;
    use crate::py::ResultColumnOrResultGroupColumn as R;
    Ok(match unit {
        Unit::Row(u) => match u.columns.get(position).ok_or("IndexError")? {
            RowColumn::Collect(c) => Some(GroupColumn::Collect(c.clone())),
            RowColumn::ResultGroup(c) => Some(GroupColumn::Result(c.clone())),
            _ => None,
        },
        Unit::Result(u) => match u.columns.get(position).ok_or("IndexError")? {
            R::ResultGroupColumn(c) => Some(GroupColumn::Result(c.clone())),
            R::ResultColumn(_) => None,
        },
        Unit::Join(u) => match u.columns.get(position).ok_or("IndexError")? {
            JoinOutput::Group(c) => Some(GroupColumn::Result(c.clone())),
            _ => None,
        },
        _ => {
            if position >= unit_len(unit) {
                return Err("IndexError");
            }
            None
        }
    })
}

/// `producer.columns[position]` as a nested group column (a source has no columns).
fn producer_group_at(producer: &Producer, position: usize) -> Check<Option<GroupColumn>> {
    match producer {
        Producer::Unit(unit) => unit_group_at(unit, position),
        Producer::Unnest(rows) => rows.columns.get(position).map(|_| None).ok_or("IndexError"),
        Producer::Source(_) => Err("AttributeError"),
    }
}

/// `producer.columns[position].column` (a source has no columns).
fn producer_column_at(producer: &Producer, position: usize) -> Check<Arc<StageColumn>> {
    match producer {
        Producer::Unit(unit) => unit_column_at(unit, position),
        Producer::Unnest(rows) => Ok(rows
            .columns
            .get(position)
            .ok_or("IndexError")?
            .column
            .clone()),
        Producer::Source(_) => Err("AttributeError"),
    }
}

/// `port is <a JOIN port object>`.
fn is_join_port(port: &PortObject, expected: &Arc<ProjectSQLJoinPort>) -> bool {
    matches!(port, PortObject::Join(p) if Arc::ptr_eq(p, expected))
}

/// `column.position` of a JOIN unit output.
fn output_position(column: &JoinOutput) -> i64 {
    match column {
        JoinOutput::Column(c) => c.position,
        JoinOutput::Withheld(c) => c.position,
        JoinOutput::Group(c) => c.ordinal,
    }
}

/// `column.port is port` of a JOIN unit output.
fn output_port_is(column: &JoinOutput, port: &Arc<ProjectSQLJoinPort>) -> bool {
    match column {
        JoinOutput::Column(c) => Arc::ptr_eq(&c.port, port),
        JoinOutput::Withheld(c) => is_join_port(&c.port, port),
        JoinOutput::Group(c) => is_join_port(c.port(), port),
    }
}

/// `column.label` of a published JOIN unit output (a withheld port has none).
fn output_label(column: &JoinOutput) -> Check<&str> {
    match column {
        JoinOutput::Column(c) => Ok(&c.label),
        JoinOutput::Group(c) => Ok(&c.label),
        JoinOutput::Withheld(_) => Err("AttributeError"),
    }
}

/// `column.scope` of a JOIN input column.
fn read_scope(column: &ReadColumn) -> Option<&Arc<SQLSymbol>> {
    match column {
        ReadColumn::StageColumn(c) => c.scope.as_ref(),
        ReadColumn::NestedRead(c) => c.scope.as_ref(),
    }
}

/// `replace(read, position=position, port=port, scope=scope)` of a nested read.
fn moved_nested(
    read: &NestedRead,
    position: usize,
    port: PortObject,
    scope: &Arc<SQLSymbol>,
) -> Arc<NestedRead> {
    Arc::new(NestedRead {
        position: position as i64,
        port,
        scope: Some(scope.clone()),
        group: read.group.clone(),
        count: read.count.clone(),
        arrays: read.arrays.clone(),
        children: read.children.clone(),
    })
}

/// `value.field.evidence.resolved_type.nested is not None` and `collect_of(plan, value.ref).ref
/// is collect` (the second only when the first holds).
fn port_collects(
    plan: &ProjectSQLPlan,
    value: &ProjectSQLPort,
    collect: &Arc<Ref>,
) -> Result<bool, Raised> {
    use pietto_plan::_project::project_sql_plan_nested::collect_of;
    Ok(value.field.evidence.resolved_type.nested.is_some()
        && Arc::ptr_eq(&collect_of(plan, &value.r#ref)?.r#ref, collect))
}

/// Whether one JOIN's definition reads past its projection (`block.definition is
/// join.definition and block.kind.value != "projection"` for some block).
fn reads_past_projection(plan: &ProjectSQLPlan, join: &ProjectSQLJoin) -> bool {
    plan.blocks.iter().any(|block| {
        Arc::ptr_eq(&block.definition, &join.definition) && block.kind.value() != "projection"
    })
}

/// py: `_project/project_sql_emission_verification.py:4351`
/// Independently rebuild one JOIN input's pre-match columns and alias; `inline` is the verified
/// capturing let a LATERAL right input executes.
pub fn _join_reads(
    request: &PreparedEmission,
    original: &ProjectSQLJoinInput,
    uses_by_ref: &IndexMap<Arc<Ref>, Arc<scopes::ScopeUse>>,
    source_refs: &IndexMap<Arc<Ref>, Arc<ProjectSQLSourceBinding>>,
    produced: &IndexMap<Arc<Ref>, Unit>,
    by_join: &IndexMap<Arc<Ref>, Arc<JoinBody>>,
    ports: &IndexMap<Arc<Ref>, Arc<ProjectSQLJoinPort>>,
    inline: Option<&Unit>,
    unnest: Option<&Arc<ProjectSQLUnnest>>,
) -> Check<JoinReads> {
    use crate::_project::project_sql_emission_joins as joining;
    use scopes::Terminal;
    let port_at = |reference: &Arc<Ref>| ports.get(reference).ok_or("KeyError");
    let alias = SQLSymbol::new(
        0,
        original.r#ref.clone(),
        format!("m{}", original.r#ref.position),
    );
    let mut reads: Vec<ReadColumn> = Vec::new();
    let mut source_ref = None;
    let mut r#use = None;
    let producer;
    if let Some(binding_use) = &original.binding_use {
        let bound = uses_by_ref
            .get(binding_use)
            .ok_or("join input use")?
            .clone();
        r#use = Some(bound.clone());
        if let Some(source) = source_refs.get(&bound.original.producer) {
            let owner = source.source.owner();
            let matches: Vec<_> = (request.sources.iter())
                .filter(|item| Arc::ptr_eq(&item.owner, &owner))
                .collect();
            let [table] = matches.as_slice() else {
                return Err("join input source mapping");
            };
            source_ref = Some(source.r#ref.clone());
            for position in 0..original.ports.len() {
                let link = bound.bindings.get(position).ok_or("IndexError")?;
                let fields: Vec<_> = (table.fields.iter())
                    .filter(|item| Arc::ptr_eq(&item.field, &link.canonical.field))
                    .collect();
                if fields.len() != 1
                    || !matches!(&link.terminal, Terminal::ProjectSQLPort(p) if Arc::ptr_eq(p, &link.canonical))
                {
                    return Err("join input source field");
                }
                let realization =
                    rows::field_realization(fields[0]).ok_or("join input representation")?;
                let mut column = StageColumn::new(
                    position as i64,
                    &fields[0].column,
                    link.canonical.r#ref.clone().into(),
                    realization,
                );
                column.field = Some(fields[0].clone());
                column.source_port = Some(link.canonical.r#ref.clone().into());
                column.scope = Some(alias.clone());
                reads.push(ReadColumn::StageColumn(Arc::new(column)));
            }
            producer = Producer::Source((*table).clone());
        } else {
            let named = match inline {
                Some(unit) => unit.clone(),
                None => (produced.get(&bound.original.producer))
                    .ok_or("join input producer")?
                    .clone(),
            };
            for (position, reference) in original.ports.iter().enumerate() {
                if let Some(group) = unit_group_at(&named, position)? {
                    let port = PortObject::Join(port_at(reference)?.clone());
                    let read = _nested_group_read(&group, position as i64, &port, &alias)
                        .ok_or("join input nested group")?;
                    reads.push(ReadColumn::NestedRead(read));
                    continue;
                }
                let column = unit_column_at(&named, position)?;
                let binding = bound.bindings.get(position).ok_or("IndexError")?;
                if !column.terminal.is(terminal_ref(&binding.terminal)) {
                    return Err("join input terminal");
                }
                let mut read = (*column).clone();
                read.position = position as i64;
                read.name = format!("c{position}");
                read.scope = Some(alias.clone());
                reads.push(ReadColumn::StageColumn(Arc::new(read)));
            }
            producer = Producer::Unit(named);
        }
    } else {
        let body = (original.predecessor.as_ref())
            .and_then(|predecessor| by_join.get(predecessor))
            .ok_or("join predecessor")?;
        for (position, reference) in original.ports.iter().enumerate() {
            let column = body.columns.get(position).ok_or("IndexError")?;
            let port = port_at(reference)?;
            if !Arc::ptr_eq(column.port_ref(), &port.source) {
                return Err("join predecessor port");
            }
            match column {
                JoinOutput::Group(group) => {
                    let read = _nested_group_read(
                        &GroupColumn::Result(group.clone()),
                        position as i64,
                        &PortObject::Join(port.clone()),
                        &alias,
                    )
                    .ok_or("join predecessor nested group")?;
                    reads.push(ReadColumn::NestedRead(read));
                }
                JoinOutput::Withheld(withheld) => {
                    let read = (withheld.read.as_ref()).ok_or("join predecessor nested source")?;
                    reads.push(ReadColumn::NestedRead(moved_nested(
                        read,
                        position,
                        PortObject::Join(port.clone()),
                        &alias,
                    )));
                }
                JoinOutput::Column(item) => {
                    let mut read = (*item.column).clone();
                    read.position = position as i64;
                    read.name = item.label.clone();
                    read.scope = Some(alias.clone());
                    reads.push(ReadColumn::StageColumn(Arc::new(read)));
                }
            }
        }
        producer = Producer::Unit(Unit::Join(body.clone()));
    }
    let mut columns = Vec::with_capacity(original.ports.len());
    for (position, reference) in original.ports.iter().enumerate() {
        let read = reads.get(position).ok_or("IndexError")?;
        if let Some(unnest) = unnest
            && original.ordinal == 0
            && Arc::ptr_eq(reference, &unnest.source)
        {
            if !matches!(read, ReadColumn::NestedRead(_)) {
                return Err("unnest nested source");
            }
            columns.push(read.clone());
            continue;
        }
        match read {
            ReadColumn::NestedRead(_) => columns.push(read.clone()),
            ReadColumn::StageColumn(column) => {
                let realization =
                    joining::port_realization(port_at(reference)?, column, false, false)
                        .map_err(|_| "pre-match realization")?;
                let mut column = (**column).clone();
                column.realization = Some(realization);
                columns.push(ReadColumn::StageColumn(Arc::new(column)));
            }
        }
    }
    Ok((alias, producer, r#use, columns, source_ref))
}

/// py: `_project/project_sql_emission_verification.py:4487`
/// Independent JOIN inventory, scopes, condition and published ports. `produced` and `by_join`
/// are the units verified so far (`join_context`'s two growing maps).
pub fn _verify_join_unit(
    ast: &Ast,
    request: &PreparedEmission,
    unit: &Unit,
    join: &Arc<ProjectSQLJoin>,
    index: i64,
    context: &JoinContext<'_>,
    produced: &IndexMap<Arc<Ref>, Unit>,
    by_join: &IndexMap<Arc<Ref>, Arc<JoinBody>>,
    lateral: &mut JoinLateral<'_>,
    state: &mut State,
) -> Check<()> {
    use crate::_project::project_sql_emission_contract::site_block;
    use crate::_project::project_sql_emission_joins as joining;
    use pietto_ast::ast_nodes::AuthoredJoinKind;
    use pietto_plan::_project::project_sql_plan_expressions::ProjectSQLSite;
    use pietto_plan::_project::project_sql_plan_joins::ProjectSQLJoinPortKind as PortKind;
    use pietto_plan::py::ProjectIROutputFieldOccurrenceOrProjectIRJoinedRowField as F;
    let plan = request.plan().map_err(|_| "ValueError")?;
    let Unit::Join(unit) = unit else {
        return Err("join unit identity");
    };
    if !Arc::ptr_eq(&unit.join, join)
        || unit.index != index
        || unit.symbol.name != format!("p{index}")
        || !unit.symbol.binding.is(&join.r#ref)
        || join.rows != joining::EXPECTED_ROWS(join.kind)
        || unit.membership != joining::MEMBERSHIP(join.kind)
        || unit.sentinel.is_none() != unit.membership.is_none()
        || (unit.sentinel.as_ref()).is_some_and(|sentinel| !sentinel.is(&join.r#ref))
    {
        return Err("join unit identity");
    }
    let ports = &context.ports;
    let port_at = |reference: &Arc<Ref>| ports.get(reference).ok_or("KeyError");
    let unnests: Vec<_> = (plan.unnests.iter())
        .filter(|value| Arc::ptr_eq(&value.join, &join.r#ref))
        .collect();
    if unnests.len() > 1 {
        return Err("unnest inventory");
    }
    let unnest = unnests.first().copied();
    if let Some(unnest) = unnest
        && !_unnest_problems(request, unit, unnest).is_empty()
    {
        return Err("unnest correspondence");
    }
    state.nodes += joining_node_count(unit);
    let mut available = Readables::new();
    let pairs = [
        (&join.inputs.0, &unit.inputs.0),
        (&join.inputs.1, &unit.inputs.1),
    ];
    for (ordinal, (reference, item)) in pairs.into_iter().enumerate() {
        let original = context.inputs.get(reference).ok_or("KeyError")?;
        if !Arc::ptr_eq(&item.original, original)
            || item.ordinal != ordinal as i64
            || original.ordinal != ordinal as i64
            || item.ports.len() != original.ports.len()
            || (item.ports.iter().zip(&original.ports)).any(|(a, b)| !a.is(b))
            || original.producer.is_none() == original.predecessor.is_none()
            || original.binding_use.is_none() != original.producer.is_none()
        {
            return Err("join input identity");
        }
        let inline = if ordinal == 1 {
            lateral(original, &unit.inputs.0, &item.producer, state)?
        } else {
            None
        };
        let (alias, producer, r#use, columns, source_ref) = if let Some(unnest) = unnest
            && ordinal == 1
        {
            let r#use = (original.binding_use.as_ref())
                .and_then(|binding| context.uses_by_ref.get(binding))
                .filter(|r#use| Arc::ptr_eq(&r#use.original.producer, &unnest.definition))
                .ok_or("unnest binding use")?;
            let alias = SQLSymbol::new(
                0,
                original.r#ref.clone(),
                format!("m{}", original.r#ref.position),
            );
            let left = &unit.inputs.0;
            // `tuple.index` compares refs by value.
            let at = (left.ports.iter())
                .position(|port| **port.project_ref() == *unnest.source)
                .ok_or("ValueError")?;
            let ReadColumn::NestedRead(nested_read) = left.columns.get(at).ok_or("IndexError")?
            else {
                return Err("unnest nested input");
            };
            let group = _original_collect(&nested_read.group).ok_or("AttributeError")?;
            let Producer::Unit(target) = &group.lateral.target.producer else {
                return Err("AttributeError");
            };
            let children = (0..unit_len(target))
                .map(|i| unit_column_at(target, i))
                .collect::<Check<Vec<_>>>()?;
            // `zip(..., strict=True)` raises on a length mismatch.
            if original.ports.len() != children.len() || children.len() != r#use.bindings.len() {
                return Err("ValueError");
            }
            let mut columns = Vec::with_capacity(children.len());
            for (position, ((reference_port, child), binding)) in
                (original.ports.iter().zip(&children).zip(&r#use.bindings)).enumerate()
            {
                let mut element = (**child).clone();
                element.position = position as i64;
                element.name = format!("c{position}");
                element.terminal = terminal_ref(&binding.terminal).clone().into();
                element.scope = None;
                if !_same_read(&*producer_column_at(&item.producer, position)?, &element) {
                    return Err("unnest element column");
                }
                let realization =
                    joining::port_realization(port_at(reference_port)?, &element, false, false)
                        .map_err(|_| "unnest pre-match realization")?;
                element.scope = Some(alias.clone());
                element.realization = Some(realization);
                columns.push(ReadColumn::StageColumn(Arc::new(element)));
            }
            (
                alias,
                item.producer.clone(),
                Some(r#use.clone()),
                columns,
                None,
            )
        } else {
            _join_reads(
                request,
                original,
                &context.uses_by_ref,
                &context.source_refs,
                produced,
                by_join,
                ports,
                inline.as_ref(),
                unnest,
            )?
        };
        if item.symbol.name != alias.name
            || !item.symbol.binding.is(&original.r#ref)
            || item.producer != producer
            || !is(&item.r#use, &r#use)
            || !is(
                &item.source.as_ref().map(|s| s.project_ref().clone()),
                &source_ref,
            )
            || item.columns.len() != columns.len()
            || item.columns.iter().zip(&columns).any(|pair| match pair {
                (ReadColumn::NestedRead(actual), ReadColumn::NestedRead(expected)) => {
                    !_same_nested_read(actual, expected)
                }
                (ReadColumn::StageColumn(actual), ReadColumn::StageColumn(expected)) => {
                    !_same_read(actual, expected)
                }
                _ => true,
            })
            || (item.columns.iter())
                .any(|column| !read_scope(column).is_some_and(|s| Arc::ptr_eq(s, &item.symbol)))
        {
            return Err("join input columns");
        }
        state.symbols.push(item.symbol.clone());
        for (reference_port, column) in item.ports.iter().zip(&item.columns) {
            let readable = match column {
                ReadColumn::StageColumn(c) => Readable::Column(c.clone()),
                ReadColumn::NestedRead(c) => Readable::Nested(c.clone()),
            };
            available.insert(ReadKey::of(reference_port.project_ref()), readable);
        }
    }
    let (left, right) = (&unit.inputs.0, &unit.inputs.1);
    // `available[port]` as a scan column (a nested read has no scalar image).
    let scalar_at = |available: &Readables, reference: &Arc<Ref>| -> Check<Arc<StageColumn>> {
        match available.get(&ReadKey::of(reference)) {
            Some(Readable::Column(column)) => Ok(column.clone()),
            Some(_) => Err("AttributeError"),
            None => Err("KeyError"),
        }
    };
    if unit.equalities.len() != join.equalities.len() {
        return Err("relationship equality denominator");
    }
    for (reference, item) in join.equalities.iter().zip(&unit.equalities) {
        let original = context.equalities.get(reference).ok_or("KeyError")?;
        if !Arc::ptr_eq(&item.original, original)
            || !Arc::ptr_eq(&original.join, &join.r#ref)
            || !item.left_port.is(&original.left)
            || !item.right_port.is(&original.right)
            || !_same_read(&item.left, &*scalar_at(&available, &original.left)?)
            || !_same_read(&item.right, &*scalar_at(&available, &original.right)?)
            || !(item.left_scope.as_ref()).is_some_and(|s| Arc::ptr_eq(s, &left.symbol))
            || !(item.right_scope.as_ref()).is_some_and(|s| Arc::ptr_eq(s, &right.symbol))
        {
            return Err("relationship equality image");
        }
    }
    if unit.predicate.is_none() != join.on.is_none() {
        return Err("match condition presence");
    }
    if let (Some(on), Some(predicate)) = (&join.on, &unit.predicate) {
        let local_reads: HashSet<&Arc<Ref>> = (plan.expressions.iter())
            .filter_map(|expression| match expression {
                E::ProjectSQLAny(any) if Arc::ptr_eq(&site_block(&any.site), &join.r#ref) => {
                    Some(&any.r#use)
                }
                _ => None,
            })
            .collect();
        for block_use in &plan.expression_block_uses {
            if !local_reads.contains(&block_use.r#ref) {
                continue;
            }
            let scope = if let Some(source) = context.source_refs.get(&block_use.producer) {
                let owner = source.source.owner();
                let candidates: Vec<_> = (request.sources.iter())
                    .filter(|item| Arc::ptr_eq(&item.owner, &owner))
                    .collect();
                let [candidate] = candidates.as_slice() else {
                    return Err("ANY source scope");
                };
                _BlockScope {
                    r#use: block_use.clone(),
                    producer: Producer::Source((*candidate).clone()),
                    source: Some(source.clone()),
                }
            } else {
                let producer = produced
                    .get(&block_use.producer)
                    .ok_or("ANY producer scope")?;
                _BlockScope {
                    r#use: block_use.clone(),
                    producer: Producer::Unit(producer.clone()),
                    source: None,
                }
            };
            available.insert(
                ReadKey::of(&block_use.r#ref),
                Readable::Block(Arc::new(scope)),
            );
        }
        let realization = _verify_row_value(
            ast,
            request,
            predicate,
            on,
            &available,
            context.children,
            state,
            rows::ReferenceNode::Match,
        )?;
        if realization.tag != "Bool" || !rows::kind_is(&realization.domain, "bool01") {
            return Err("match condition root");
        }
        let site = join.site.as_ref().ok_or("match condition site")?;
        let expression = (usize::try_from(on.position).ok())
            .and_then(|position| plan.expressions.get(position))
            .ok_or("IndexError")?;
        if !matches!(expression.site(), ProjectSQLSite::ProjectSQLMatchSite(s) if Arc::ptr_eq(&s, site))
        {
            return Err("match condition site");
        }
    }
    let conditioned = !unit.equalities.is_empty() || unit.predicate.is_some();
    if join.kind == AuthoredJoinKind::Cross && conditioned {
        return Err("cross join invented a condition");
    }
    if join.kind != AuthoredJoinKind::Cross && !conditioned {
        return Err("missing match condition");
    }
    if join.kind == AuthoredJoinKind::Full
        && joining::full_admissible(
            ast,
            &unit.equalities,
            unit.predicate.as_ref(),
            &request.family,
        )
        .is_some()
    {
        return Err("full join outside its restricted domain");
    }
    let match_refs: Vec<&Arc<Ref>> = (left.ports.iter().chain(&right.ports))
        .map(rows::PlanRef::project_ref)
        .collect();
    let matched = (match_refs.iter())
        .map(|reference| port_at(reference))
        .collect::<Check<Vec<_>>>()?;
    let expected = if unit.membership.is_some() {
        left.ports.len()
    } else {
        matched.len()
    };
    if join.outputs.len() != expected || unit.columns.len() != expected {
        return Err("join output arity");
    }
    let carriers: Vec<&ReadColumn> = left.columns.iter().chain(&right.columns).collect();
    let rejected =
        joining::null_rejected_ports(ast, join.kind, &unit.equalities, unit.predicate.as_ref());
    for (position, (reference, column)) in join.outputs.iter().zip(&unit.columns).enumerate() {
        let port = port_at(reference)?;
        let at = position as i64;
        match *carriers.get(position).ok_or("IndexError")? {
            ReadColumn::NestedRead(scalar) => {
                let group = _original_collect(&scalar.group).ok_or("nested join source")?;
                let collect = &group.collect.r#ref;
                let retained = (|| -> Result<bool, Raised> {
                    if reads_past_projection(&plan, join) {
                        return Ok(true);
                    }
                    for value in &plan.exports {
                        if port_collects(&plan, value, collect)? {
                            return Ok(true);
                        }
                    }
                    for value in &plan.all_exports {
                        if Arc::ptr_eq(&value.owner, &join.definition)
                            && port_collects(&plan, value, collect)?
                        {
                            return Ok(true);
                        }
                    }
                    Ok(plan.unnests.iter().any(|value| {
                        Arc::ptr_eq(&value.collect, collect)
                            && !Arc::ptr_eq(&value.join, &join.r#ref)
                            && !by_join.contains_key(&value.join)
                    }))
                })()
                .map_err(|_| "nested join retention")?;
                if !retained {
                    let JoinOutput::Withheld(withheld) = column else {
                        return Err("unexpected withheld join output");
                    };
                    if withheld.position != at
                        || !is_join_port(&withheld.port, port)
                        || (withheld.read.as_ref())
                            .is_some_and(|read| !_same_nested_read(read, scalar))
                    {
                        return Err("unexpected withheld join output");
                    }
                    continue;
                }
                let labels: Vec<String> = std::iter::once(format!("c{position}"))
                    .chain((0..scalar.arrays.len()).map(|i| format!("c{position}_{i}")))
                    .collect();
                let subjects: Vec<&Arc<Ref>> = std::iter::once(&port.r#ref)
                    .chain(&group.collect.children)
                    .collect();
                let reads: Vec<&String> = std::iter::once(&scalar.count)
                    .chain(&scalar.arrays)
                    .collect();
                let mut source = (**scalar.group.column()).clone();
                source.position = at;
                source.name = scalar.count.clone();
                source.scope = scalar.scope.clone();
                let mut image = source.clone();
                image.name = labels[0].clone();
                image.terminal = port.r#ref.clone().into();
                image.scope = None;
                let JoinOutput::Group(column) = column else {
                    return Err("nested join output");
                };
                if column.position() != at
                    || !is_join_port(column.port(), port)
                    || !is_join_port(&column.export, port)
                    || !same_port(&column.projection_port, &scalar.port)
                    || !_same_group_read(&column.read, &source)
                    || !is_join_port(&column.output, port)
                    || column.label != labels[0]
                    || column.symbol.position != at + 1
                    || !column.symbol.binding.is(&port.r#ref)
                    || column.symbol.name != labels[0]
                    || !_same_group_read(&column.column, &image)
                    || !(column.group.as_ref()).is_some_and(|g| Arc::ptr_eq(g, &group))
                    || column.expression.is_some()
                    || column.carriers.len() != labels.len()
                    // `zip(..., strict=True)` raises on a length mismatch.
                    || subjects.len() != labels.len()
                    || (column.carriers.iter().zip(reads.iter().zip(&labels).zip(&subjects))).any(
                        |((count, name, subject), ((read, label), want))| {
                            count != *read || name != label || !subject.is(want)
                        },
                    )
                    || !Arc::ptr_eq(&port.source, scalar.port.r#ref())
                    || port.kind != PortKind::Output
                    || !Arc::ptr_eq(&port.block, &join.r#ref)
                    || port.position != at
                {
                    return Err("nested join output");
                }
                state.symbols.push(column.symbol.clone());
            }
            ReadColumn::StageColumn(scalar) => {
                if matches!(column, JoinOutput::Withheld(_)) {
                    return Err("unexpected withheld join output");
                }
                let proved = (match_refs.get(position))
                    .is_some_and(|r| rejected.contains(&rows::PlanRef::Project((*r).clone())));
                let realization = joining::port_realization(port, scalar, true, proved);
                let (Ok(realization), JoinOutput::Column(column)) = (realization, column) else {
                    return Err("join output column");
                };
                let nulling: &[_] = match &port.field {
                    F::ProjectIRJoinedRowField(field) => &field.nulling_joins,
                    F::ProjectIROutputFieldOccurrence(_) => &[],
                };
                // An output field occurrence has no `nulling_joins` (AttributeError in Python).
                let nulling_known = matches!(&port.field, F::ProjectIRJoinedRowField(_));
                if column.position != at
                    || !Arc::ptr_eq(&column.port, port)
                    || !Arc::ptr_eq(&column.r#match, matched[position])
                    || !Arc::ptr_eq(&port.source, &matched[position].r#ref)
                    || port.kind != PortKind::Output
                    || !Arc::ptr_eq(&port.block, &join.r#ref)
                    || port.position != at
                    || column.label != format!("c{position}")
                    || column.symbol.position != at + 1
                    || !column.symbol.binding.is(&port.r#ref)
                    || column.symbol.name != column.label
                    || !_same_read(&column.read, scalar)
                    || !is(&column.scope, &scalar.scope)
                    || !(column.column.realization.as_ref())
                        .is_some_and(|actual| _same_realization(actual, &realization))
                    || !column.column.terminal.is(&port.r#ref)
                    || column.column.name != column.label
                    || !nulling_known
                    || port.nulling.as_slice() != nulling
                {
                    return Err("join output column");
                }
                state.symbols.push(column.symbol.clone());
            }
        }
    }
    let published: Vec<&JoinOutput> = (unit.columns.iter())
        .filter(|column| !matches!(column, JoinOutput::Withheld(_)))
        .collect();
    if unit.cte_columns.len() != published.len() {
        return Err("join cte columns");
    }
    for (symbol, column) in unit.cte_columns.iter().zip(&published) {
        if symbol.position != output_position(column)
            || !symbol.binding.is(column.port_ref())
            || symbol.name != output_label(column)?
        {
            return Err("join cte column symbol");
        }
    }
    state.symbols.push(unit.symbol.clone());
    state.symbols.extend(unit.cte_columns.iter().cloned());
    Ok(())
}

/// py: `_project/project_sql_emission_verification.py:4833`
/// This unit's own structural nodes; its condition is counted by the walk.
pub fn joining_node_count(unit: &crate::_project::project_sql_emission_joins::JoinBody) -> i64 {
    use crate::_project::project_sql_emission_ast::Producer;
    use crate::_project::project_sql_emission_joins::JoinOutput;
    let count = |n: usize| n as i64;
    let mut total = 4 + 3 * count(unit.columns.len()) + 2 * count(unit.equalities.len());
    total += 3
        * (unit.columns.iter())
            .map(|column| match column {
                JoinOutput::Group(group) => count(group.carriers.len()) - 1,
                _ => 0,
            })
            .sum::<i64>();
    total += [&unit.inputs.0, &unit.inputs.1]
        .iter()
        .map(|item| match &item.producer {
            Producer::Unnest(rows) => 4 + 4 * count(rows.arrays.len()),
            _ => 0,
        })
        .sum::<i64>();
    if unit.membership.is_some() {
        total += 3;
    }
    total
}

/// py: `_project/project_sql_emission_verification.py:4851`
/// The plan's result ports of one (boundary, role), in position order; positions must be 0..n.
pub fn _result_ports(
    plan: &ProjectSQLPlan,
) -> impl Fn(&Arc<Ref>, ProjectSQLResultPortRole) -> Result<Vec<Arc<ProjectSQLResultPort>>, &'static str>
+ '_ {
    move |boundary, role| {
        let mut items: Vec<Arc<ProjectSQLResultPort>> = (plan.result_ports.iter())
            .filter(|port| Arc::ptr_eq(&port.boundary, boundary) && port.role == role)
            .cloned()
            .collect();
        items.sort_by_key(|port| port.position);
        if !items
            .iter()
            .enumerate()
            .all(|(i, port)| port.position == i as i64)
        {
            return Err("result port positions");
        }
        Ok(items)
    }
}

/// py: `_project/project_sql_emission_verification.py:4865`
/// Independently classify the ORDER carrier from the entry's own authority. `Err` is Python's
/// ValueError (or the AttributeError of an entry or properties kind without the field read).
/// `active.items is source.clause.items` compares the item lists by value: both are the
/// clause's own tuple, and `tuple(t) is t` keeps identity in Python.
pub fn _result_carrier(
    ast: &Ast,
    entry: &pietto_qbir::_project::project_query_block_ir::ProjectIRConcreteQueryBlockEntry,
    boundary: &pietto_plan::_project::project_sql_plan_results::ProjectSQLResultBoundary,
    order: &ProjectSQLOrder,
) -> Check<&'static str> {
    use crate::_project::project_sql_emission_results as resulting;
    use pietto_plan::py::ProjectIRLogicalOperatorOccurrenceOrProjectIRQueryBlockOperatorOccurrenceEtcacc49c as Operator;
    use pietto_plan::py::ProjectIRQueryBlockResultPropertiesOrProjectIRPropertyStage as Properties;
    use pietto_project_core::_project::project_ir_properties::ProjectIRProvidedProperty as Provided;
    use pietto_project_core::_project::project_ir_relational_properties::ProjectIRRelationalRowOutput as RowOutput;
    use pietto_qbir::_project::project_query_block_ir::{
        ProjectIRConcreteQueryBlockEntry as Entry, ProjectIRQueryBlockOperatorEvidence as Evidence,
        ProjectIRQueryBlockRelationOrdering as Ordering,
    };
    let source = &order.source;
    if source.inputs.is_none() {
        return Err("relation ordering authority");
    }
    let items = &ast.get(source.clause).items;
    let properties = &boundary.properties;
    let node = match &boundary.operator {
        Operator::ProjectIRLogicalOperatorOccurrence(o) => &o.node,
        Operator::ProjectIRQueryBlockOperatorOccurrence(o) => &o.node,
    };
    let (active_properties, active_output) = match entry {
        Entry::ProjectIRCompletedQueryBlockOutput(_) => {
            let evidence = matches!(&boundary.operator,
                Operator::ProjectIRQueryBlockOperatorOccurrence(o)
                    if matches!(&o.evidence, Evidence::ProjectRelationOrdering(e) if Arc::ptr_eq(e, source)));
            let ordered = matches!(properties, Properties::ProjectIRQueryBlockResultProperties(p)
                if matches!(&p.ordering, Some(Ordering::ProjectRelationOrdering(o)) if Arc::ptr_eq(o, source)));
            return if evidence && ordered {
                Ok(resulting::COMPLETED)
            } else {
                Err("completed ORDER carrier")
            };
        }
        Entry::ProjectIRReusedEffectiveOutput(e) => (&e.active_properties, &e.active_output),
        Entry::ProjectIRReboundExistingOutput(e) => (&e.active_properties, &e.active_output),
        // No `active_properties`: AttributeError.
        Entry::ProjectIRCompletedSetOperationOutput(_)
        | Entry::ProjectIRCompletedValuesOutput(_) => {
            return Err("AttributeError: active_properties");
        }
    };
    match &active_properties.ordering {
        Some(Ordering::ProjectIRProvidedRelationOrdering(active))
            if Arc::ptr_eq(&active.output, active_output) && active.items == *items => {}
        _ => return Err("active ORDER authority"),
    }
    match entry {
        Entry::ProjectIRReusedEffectiveOutput(entry) => {
            let stage = &entry.semantic_entry.fragment.property_stage;
            let provided: Vec<_> = (stage.provided.iter())
                .filter_map(|p| match p {
                    Provided::ProjectIRProvidedRelationOrdering(p)
                        if Arc::ptr_eq(&p.output.occurrence.producer, node) =>
                    {
                        Some(p)
                    }
                    _ => None,
                })
                .collect();
            match (properties, &provided[..]) {
                (Properties::ProjectIRPropertyStage(at), [only])
                    if Arc::ptr_eq(at, stage) && only.items == *items =>
                {
                    Ok(resulting::ORDINARY)
                }
                _ => Err("ordinary ORDER carrier"),
            }
        }
        Entry::ProjectIRReboundExistingOutput(entry) => {
            // `properties.ordering` and `.relational` of a property stage: AttributeError.
            let Properties::ProjectIRQueryBlockResultProperties(row) = properties else {
                return Err("AttributeError: ordering");
            };
            let Some(Ordering::ProjectIRProvidedRelationOrdering(provided)) = &row.ordering else {
                return Err("rebound ORDER carrier");
            };
            if provided.items == *items
                && matches!(&row.relational.output, RowOutput::ProjectIRRelationRowOutput(o)
                    if Arc::ptr_eq(&provided.output, o))
                && entry.row_properties.iter().any(|p| Arc::ptr_eq(p, row))
                && !Arc::ptr_eq(&entry.active_output, &entry.semantic_entry.output)
            {
                Ok(resulting::REBOUND)
            } else {
                Err("rebound ORDER carrier")
            }
        }
        _ => unreachable!("returned above"),
    }
}

/// py: `_project/project_sql_emission_verification.py:4923`: independently match a computed
/// ORDER key to a visible projection; `Err` is the raised `ValueError`.
pub fn _same_order_expression(ast: &Ast, left: Expr, right: Expr) -> Result<bool, &'static str> {
    use pietto_ast::ast_nodes::{LiteralValue as L, NameOrDotted};
    let known = |expression: Expr| _KNOWN_EXPRESSIONS.contains(&ast.kind(expression.raw()));
    if !known(left) || !known(right) {
        return Err("Unknown ORDER expression");
    }
    let callee = |name: NameOrDotted| match name {
        NameOrDotted::NameExpr(id) => Expr::NameExpr(id),
        NameOrDotted::DottedNameExpr(id) => Expr::DottedNameExpr(id),
    };
    let all = |left: &[Expr], right: &[Expr]| -> Result<bool, &'static str> {
        if left.len() != right.len() {
            return Ok(false);
        }
        for (a, b) in left.iter().zip(right) {
            if !_same_order_expression(ast, *a, *b)? {
                return Ok(false);
            }
        }
        Ok(true)
    };
    let same = |a: Expr, b: Expr| _same_order_expression(ast, a, b);
    Ok(match (left, right) {
        (Expr::NameExpr(l), Expr::NameExpr(r)) => ast.get(l).name == ast.get(r).name,
        (Expr::DottedNameExpr(l), Expr::DottedNameExpr(r)) => ast.get(l).parts == ast.get(r).parts,
        // `type(left.value) is type(right.value) and left.value == right.value`.
        (Expr::LiteralExpr(l), Expr::LiteralExpr(r)) => {
            match (&ast.get(l).value, &ast.get(r).value) {
                (L::None, L::None) => true,
                (L::Bool(a), L::Bool(b)) => a == b,
                (L::Int(a), L::Int(b)) => a == b,
                (L::Float(a), L::Float(b)) => a == b,
                (L::Str(a), L::Str(b)) => a == b,
                (L::Date(a), L::Date(b)) => a == b,
                (L::DateTime(a), L::DateTime(b)) => a == b,
                _ => false,
            }
        }
        // Matching only: one header parameter is one value, never a new use.
        (Expr::ParameterRefExpr(l), Expr::ParameterRefExpr(r)) => {
            let (l, r) = (ast.get(l), ast.get(r));
            l.name == r.name && l.ordinal == r.ordinal
        }
        (Expr::UnaryExpr(l), Expr::UnaryExpr(r)) => {
            let (l, r) = (ast.get(l), ast.get(r));
            l.operator == r.operator && same(l.operand, r.operand)?
        }
        (Expr::BinaryExpr(l), Expr::BinaryExpr(r)) => {
            let (l, r) = (ast.get(l), ast.get(r));
            l.operator == r.operator && same(l.left, r.left)? && same(l.right, r.right)?
        }
        (Expr::ComparisonExpr(l), Expr::ComparisonExpr(r)) => {
            let (l, r) = (ast.get(l), ast.get(r));
            l.operator == r.operator && same(l.left, r.left)? && same(l.right, r.right)?
        }
        (Expr::IsNullExpr(l), Expr::IsNullExpr(r)) => {
            let (l, r) = (ast.get(l), ast.get(r));
            l.negated == r.negated && same(l.value, r.value)?
        }
        (Expr::BetweenExpr(l), Expr::BetweenExpr(r)) => {
            let (l, r) = (ast.get(l), ast.get(r));
            same(l.value, r.value)? && same(l.lower, r.lower)? && same(l.upper, r.upper)?
        }
        (Expr::CallExpr(l), Expr::CallExpr(r)) => {
            let (l, r) = (ast.get(l), ast.get(r));
            same(callee(l.callee), callee(r.callee))? && all(&l.arguments, &r.arguments)?
        }
        (Expr::ConditionalExpr(l), Expr::ConditionalExpr(r)) => {
            let (l, r) = (ast.get(l), ast.get(r));
            same(l.when_true, r.when_true)?
                && same(l.condition, r.condition)?
                && same(l.when_false, r.when_false)?
        }
        (Expr::MembershipExpr(l), Expr::MembershipExpr(r)) => {
            let (l, r) = (ast.get(l), ast.get(r));
            l.negated == r.negated && same(l.value, r.value)? && all(&l.options, &r.options)?
        }
        // `left.target == right.target`: dataclass `==`, span included.
        (Expr::CastExpr(l), Expr::CastExpr(r)) => {
            let (l, r) = (ast.get(l), ast.get(r));
            let encoded = |id: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::TypeExpr>| {
                pietto_ast::codec::encode_document(ast, Some(id.raw())).ok()
            };
            (l.target == r.target || encoded(l.target) == encoded(r.target))
                && same(l.value, r.value)?
        }
        _ => false,
    })
}

/// py: `_project/project_sql_emission_verification.py:4990`: independently require every
/// computed key leaf to be result-visible. `expressions` is keyed by each ref's identity.
pub fn _computed_order_inputs_visible(
    ast: &Ast,
    root: &Arc<pietto_plan::_project::project_sql_plan_results::ProjectSQLOrderExpression>,
    expressions: &IndexMap<
        *const Ref,
        Arc<pietto_plan::_project::project_sql_plan_results::ProjectSQLOrderExpression>,
    >,
    previous: &crate::_project::project_sql_emission_ast::RowBody,
    plan: &ProjectSQLPlan,
) -> Result<bool, &'static str> {
    use crate::_project::project_sql_emission_ast::RowColumn;
    let mut pending = vec![Some(root.clone())];
    let mut seen = HashSet::new();
    while let Some(node) = pending.pop() {
        let Some(node) = node else {
            return Ok(false);
        };
        if !seen.insert(Arc::as_ptr(&node.r#ref)) {
            return Ok(false);
        }
        if node.r#use.is_some() {
            let mut visible = false;
            for column in &previous.columns {
                if let RowColumn::Value(column) = column {
                    let position = usize::try_from(column.expression.position()).expect("position");
                    if _same_order_expression(
                        ast,
                        plan.expressions[position].expression(),
                        node.expression,
                    )? {
                        visible = true;
                        break;
                    }
                }
            }
            if !visible {
                return Ok(false);
            }
            continue;
        }
        pending.extend(
            node.operands
                .iter()
                .map(|operand| expressions.get(&Arc::as_ptr(operand)).cloned()),
        );
    }
    Ok(true)
}

/// One ResultStage a terminal column's trace expects: (boundary, input port, output port,
/// quotient field).
type ResultTrace = (
    Arc<pietto_plan::_project::project_sql_plan_results::ProjectSQLResultBoundary>,
    Arc<ProjectSQLResultPort>,
    Arc<ProjectSQLResultPort>,
    Option<Arc<pietto_plan::_project::project_sql_plan_results::ProjectSQLQuotientField>>,
);

/// `port.key is key` (a stage key's members compare by identity).
fn same_result_key(
    a: &pietto_plan::_project::project_sql_plan_results::ProjectSQLResultPortKey,
    b: &pietto_plan::_project::project_sql_plan_results::ProjectSQLResultPortKey,
) -> bool {
    use pietto_plan::_project::project_sql_plan_results::ProjectSQLResultPortKey as Key;
    match (a, b) {
        (Key::Port(a), Key::Port(b)) => Arc::ptr_eq(a, b),
        (Key::Stage(a), Key::Stage(b)) => a == b,
        (Key::ValuesField(a), Key::ValuesField(b)) => Arc::ptr_eq(a, b),
        (Key::SetField(a), Key::SetField(b)) => Arc::ptr_eq(a, b),
        _ => false,
    }
}

/// py: `_project/project_sql_emission_verification.py:5014`
/// Independent result-boundary correspondence from the retained plan alone: the visible tuple,
/// the DISTINCT quotient, every ORDER key's exact port and direction, the static LIMIT and the
/// terminal image. `inline`: a capturing let's ORDER BY and LIMIT, an unnamed body over its
/// unnamed projection inside its read, at `position` = the let's block count.
pub fn _verify_result_body(
    ast: &Ast,
    request: &PreparedEmission,
    body: &Unit,
    definition: &Arc<scopes::ScopeDefinition>,
    boundaries: &[Arc<pietto_plan::_project::project_sql_plan_results::ProjectSQLResultBoundary>],
    position: i64,
    previous: Option<&Unit>,
    last: bool,
    state: &mut State,
    inline: bool,
) -> Check<()> {
    use crate::_project::project_sql_emission_ast::RowColumn;
    use crate::_project::project_sql_emission_results as resulting;
    use crate::_project::project_sql_emission_scopes::Terminal as T;
    use crate::py::ResultColumnOrResultGroupColumn as R;
    use pietto_ast::ast_nodes::{Definition as D, LiteralValue as V};
    use pietto_plan::_project::project_sql_plan_results::{
        ProjectSQLResultKind as Kind, ProjectSQLResultPortRole as Role,
    };
    use pietto_project_core::py::DefinitionOrValuesRelationDefEtcab6652 as O;
    use pietto_semantic::semantic::source_connectors::identifier_valid;
    type Port = Arc<ProjectSQLResultPort>;
    let by = |reference: &Arc<Ref>| Arc::as_ptr(reference);
    let plan = request.plan().map_err(|_| "ValueError")?;
    let family = request.family.as_str();
    let entry = &definition.original.entry;
    let exports = &definition.original.exports;
    let owner = entry.owner();
    let unit = body;
    let (Unit::Result(body), Some(Unit::Row(previous))) = (body, previous) else {
        return Err("result body placement");
    };
    if !Arc::ptr_eq(&body.definition, definition)
        || !_same_project(&body.boundaries, boundaries, OrCompiled::as_project)
        || body.index != position
        || body.r#final != last
        || body.r#final != Arc::ptr_eq(&owner, &plan.scope.selected_owner)
        || !Arc::ptr_eq(&previous.definition, definition)
        || previous.block.kind().value() != "projection"
        || previous.r#final
        || previous.symbol.is_none() != inline
        || inline
            && (last || !_captured_lets(&plan).contains(&Arc::as_ptr(&definition.original.r#ref)))
    {
        return Err("result body placement");
    }
    let scan = &body.scan;
    let first = boundaries.first().ok_or("IndexError")?;
    if !Arc::ptr_eq(&scan.body, previous)
        || !scan.boundary.is(first)
        || scan.symbol.position != 0
        || !scan.symbol.binding.is(&first.r#ref)
        || scan.symbol.name != format!("t{}", first.r#ref.position)
    {
        return Err("result scan");
    }
    state.symbols.push(scan.symbol.clone());
    let ordered = _result_ports(&plan);
    let mut carried: Vec<Port> = ordered(&previous.block.project().r#ref, Role::Projection)?;
    if carried.len() != previous.columns.len()
        || previous.terminals.len() != carried.len()
        || (previous.terminals.iter().zip(&carried)).any(
            |(terminal, port)| !matches!(terminal, PortObject::Result(p) if Arc::ptr_eq(p, port)),
        )
    {
        return Err("result projection inventory");
    }
    let mut reads: HashMap<*const Ref, (Port, Arc<StageColumn>)> = HashMap::new();
    for (port, column) in carried.iter().zip(&previous.columns) {
        if !column.column().terminal.is(&port.r#ref)
            || !Arc::ptr_eq(&port.definition, &definition.original.r#ref)
        {
            return Err("result projection port");
        }
        reads.insert(by(&port.r#ref), (port.clone(), column.column().clone()));
    }
    let mut traces: HashMap<*const Ref, Vec<ResultTrace>> = (carried.iter())
        .filter(|port| port.canonical.is_some())
        .map(|port| (by(&port.r#ref), Vec::new()))
        .collect();
    let mut seen: Vec<Kind> = Vec::new();
    let mut predecessor = previous.block.project().r#ref.clone();
    let (mut distinct, mut order, mut limit) = (None, None, None);
    for (index, boundary) in boundaries.iter().enumerate() {
        if !Arc::ptr_eq(&boundary.definition, &definition.original.r#ref)
            || boundary.position != index as i64
            || !Arc::ptr_eq(&boundary.predecessor, &predecessor)
            || seen.contains(&boundary.kind)
        {
            return Err("result boundary chain");
        }
        seen.push(boundary.kind);
        let inputs = ordered(&boundary.r#ref, Role::Input)?;
        let outputs = ordered(&boundary.r#ref, Role::Output)?;
        if inputs.len() != carried.len()
            || inputs.iter().zip(&carried).any(|(port, previous_port)| {
                !Arc::ptr_eq(&port.source, &previous_port.r#ref)
                    || !is(&port.canonical, &previous_port.canonical)
                    || !same_result_key(&port.key, &previous_port.key)
                    || !Arc::ptr_eq(&port.definition, &definition.original.r#ref)
            })
        {
            return Err("result boundary inputs");
        }
        let visible: Vec<&Port> = inputs
            .iter()
            .filter(|port| port.canonical.is_some())
            .collect();
        if outputs.len() != visible.len()
            || outputs.iter().zip(&visible).any(|(port, previous_port)| {
                !Arc::ptr_eq(&port.source, &previous_port.r#ref)
                    || !is(&port.canonical, &previous_port.canonical)
            })
            || visible.len() != exports.len()
            || (visible.iter().zip(exports)).any(|(port, export)| {
                !port
                    .canonical
                    .as_ref()
                    .is_some_and(|c| Arc::ptr_eq(c, export))
            })
        {
            return Err("result boundary outputs");
        }
        for (port, previous_port) in inputs.iter().zip(&carried) {
            let read = reads
                .get(&by(&previous_port.r#ref))
                .ok_or("KeyError")?
                .clone();
            reads.insert(by(&port.r#ref), read);
            if let Some(trace) = traces.get(&by(&previous_port.r#ref)).cloned() {
                traces.insert(by(&port.r#ref), trace);
            }
        }
        let mut fields_by_input = HashMap::new();
        match boundary.kind {
            Kind::Distinct => {
                let values: Vec<_> = (plan.distincts.iter())
                    .filter(|d| Arc::ptr_eq(&d.boundary, &boundary.r#ref))
                    .collect();
                let [value] = values.as_slice() else {
                    return Err("ValueError");
                };
                let mut fields: Vec<_> = (plan.quotient_fields.iter())
                    .filter(|f| Arc::ptr_eq(&f.distinct, &value.r#ref))
                    .cloned()
                    .collect();
                fields.sort_by_key(|f| f.position);
                if distinct.is_some()
                    || visible.len() != inputs.len()
                    || fields.len() != inputs.len()
                    || !fields.iter().map(|f| &f.r#ref).eq(value.fields.iter())
                {
                    return Err("distinct quotient");
                }
                for (i, f) in fields.iter().enumerate() {
                    let previous_column = previous.columns.get(i).ok_or("IndexError")?;
                    if f.position != i as i64
                        || !Arc::ptr_eq(&f.input, &inputs[i].r#ref)
                        || !Arc::ptr_eq(&f.output, &outputs[i].r#ref)
                        || !Arc::ptr_eq(&f.canonical, exports.get(i).ok_or("IndexError")?)
                        || f.equivalence.reason.is_some()
                    {
                        return Err("distinct quotient");
                    }
                    // A nested DISTINCT field (D73.05) on PostgreSQL.
                    let refused = match previous_column {
                        RowColumn::ResultGroup(_) => family != "postgres",
                        RowColumn::Collect(_) => true,
                        _ => {
                            let read = &reads.get(&by(&inputs[i].r#ref)).ok_or("KeyError")?.1;
                            let realization = read.realization.as_ref().ok_or("AttributeError")?;
                            resulting::distinct_key_problem(family, realization, fields.len())
                                .is_some()
                        }
                    };
                    if refused {
                        return Err("distinct quotient");
                    }
                }
                let image = body.distinct.as_ref().ok_or("distinct image")?;
                if !image.distinct.is(value)
                    || !image.boundary.is(boundary)
                    || !_same_project(&image.fields, &fields, OrCompiled::as_project)
                {
                    return Err("distinct image");
                }
                distinct = Some(image.clone());
                fields_by_input = (inputs.iter().zip(&fields))
                    .map(|(port, f)| (by(&port.r#ref), f.clone()))
                    .collect();
                state.nodes += 1;
            }
            Kind::Order => {
                let values: Vec<_> = (plan.orders.iter())
                    .filter(|o| Arc::ptr_eq(&o.boundary, &boundary.r#ref))
                    .collect();
                let [value] = values.as_slice() else {
                    return Err("ValueError");
                };
                let carrier = _result_carrier(ast, entry, boundary, value)?;
                let mut items: Vec<_> = (plan.order_items.iter())
                    .filter(|i| Arc::ptr_eq(&i.ordering, &value.r#ref))
                    .collect();
                items.sort_by_key(|i| i.position);
                let hidden: HashSet<*const Ref> = plan
                    .hidden_order_requirements
                    .iter()
                    .map(|h| by(&h.item))
                    .collect();
                let image = match (&order, &body.order) {
                    (None, Some(image)) => image.clone(),
                    _ => return Err("order image"),
                };
                if !image.order.is(value)
                    || !image.boundary.is(boundary)
                    || image.carrier != carrier
                    || !items.iter().map(|i| &i.r#ref).eq(value.items.iter())
                    || image.items.len() != items.len()
                    || items.is_empty()
                {
                    return Err("order inventory");
                }
                order = Some(image.clone());
                let expressions: IndexMap<*const Ref, Arc<_>> = (plan.order_expressions.iter())
                    .map(|e| (by(&e.r#ref), e.clone()))
                    .collect();
                let uses: IndexMap<*const Ref, &Arc<_>> =
                    plan.order_uses.iter().map(|u| (by(&u.r#ref), u)).collect();
                let by_ref: IndexMap<*const Ref, &Port> =
                    inputs.iter().map(|port| (by(&port.r#ref), port)).collect();
                for (position_, (item, realized)) in items.iter().zip(&image.items).enumerate() {
                    let at = position_ as i64;
                    let root = expressions.get(&by(&item.expression));
                    let mut r#use = root
                        .and_then(|root| root.r#use.as_ref())
                        .and_then(|reference| uses.get(&by(reference)).copied());
                    let mut operation = None;
                    let mut computed_position = None;
                    if let Some(root) = root
                        && (root.r#use.is_none() || !root.operands.is_empty())
                    {
                        let mut matches = Vec::new();
                        for (index, column) in previous.columns.iter().enumerate() {
                            let RowColumn::Value(column) = column else {
                                continue;
                            };
                            let expression = (usize::try_from(column.expression.position()).ok())
                                .and_then(|p| plan.expressions.get(p))
                                .ok_or("IndexError")?;
                            if _same_order_expression(
                                ast,
                                expression.expression(),
                                item.source.expression,
                            )? {
                                matches.push(index);
                            }
                        }
                        if let [only] = matches[..] {
                            computed_position = Some(only);
                        } else if matches.is_empty()
                            && !inline
                            && last
                            && let Some((op, usage)) = resulting::bound_int_key(ast, &plan, item)
                        {
                            operation = Some(op);
                            r#use = Some(usage);
                        }
                    }
                    if let (Some(_), Some(root)) = (computed_position, root)
                        && !_computed_order_inputs_visible(
                            ast,
                            root,
                            &expressions,
                            previous,
                            &plan,
                        )?
                    {
                        computed_position = None;
                    }
                    let authority = (|| {
                        let Some(root) = root else {
                            return false;
                        };
                        let use_ok = |r#use: Option<
                            &&Arc<
                                pietto_plan::_project::project_sql_plan_results::ProjectSQLOrderUse,
                            >,
                        >| {
                            r#use.is_some_and(|u| {
                                Arc::ptr_eq(&u.item, &item.r#ref)
                                    && Arc::ptr_eq(&u.scope, &boundary.r#ref)
                                    && u.requirement.is_none()
                                    && (operation.is_some()
                                        || u.source.expression == root.expression)
                            })
                        };
                        realized.item.is(item)
                            && realized.position == at
                            && item.position == at
                            && Arc::ptr_eq(&item.value, &item.expression)
                            && !hidden.contains(&by(&item.r#ref))
                            && Arc::ptr_eq(&root.item, &item.r#ref)
                            && root.expression == item.source.expression
                            && (computed_position.is_some()
                                || (operation.is_some() || root.operands.is_empty())
                                    && use_ok(r#use.as_ref()))
                            && realized.expression.is(root)
                            && realized.integer_key == operation
                            && match (&realized.r#use, r#use) {
                                (Some(a), Some(b)) => a.is(b),
                                (a, b) => a.is_none() && b.is_none(),
                            }
                            && (computed_position.is_some()
                                || r#use.is_some_and(|u| {
                                    !u.ports.is_empty()
                                        && u.ports.iter().all(|r| by_ref.contains_key(&by(r)))
                                }))
                    })();
                    if !authority {
                        return Err("order item authority");
                    }
                    let port: Port = match computed_position {
                        Some(index) => inputs[index].clone(),
                        None => {
                            let r#use = r#use.expect("AssertionError: use is not None");
                            (r#use.ports.iter())
                                .map(|r| by_ref[&by(r)])
                                .min_by_key(|p| p.position)
                                .expect("non-empty ports")
                                .clone()
                        }
                    };
                    let read = reads.get(&by(&port.r#ref)).ok_or("KeyError")?.1.clone();
                    let realization = read.realization.as_ref().ok_or("AttributeError")?;
                    let direction = item.source.direction.value();
                    let tag = {
                        use pietto_semantic::semantic::model::{TypeKind, ValueTypeKind};
                        let value_type = &item.source.value_type;
                        (value_type.kind == ValueTypeKind::Known
                            && value_type.resolved_type.kind == TypeKind::Builtin)
                            .then_some(value_type.resolved_type.name.as_str())
                    };
                    if !realized.port.is_result(&port)
                        || !_same_read(&realized.read, &read)
                        || realized.direction != direction
                        || !["asc", "desc"].contains(&direction)
                        || (ast.get(item.source.item).direction.as_deref())
                            .is_some_and(|authored| authored != direction)
                        || realized.nulls.is_some()
                        || realized.carrier != carrier
                        || !(_order_key(realization, family)
                            || _float_carrier(realization, Some(family), false))
                        // A Float orders by real value on both targets, where MySQL still
                        // refuses its DISTINCT.
                        || realization.tag != "Float"
                            && resulting::distinct_problem(family, realization).is_some()
                        || tag != Some(realization.tag.as_str())
                    {
                        return Err("order item binding");
                    }
                    state.nodes += 1;
                }
            }
            Kind::Limit => {
                let values: Vec<_> = (plan.result_limits.iter())
                    .filter(|v| Arc::ptr_eq(&v.boundary, &boundary.r#ref))
                    .collect();
                let [value] = values.as_slice() else {
                    return Err("ValueError");
                };
                if limit.is_some() {
                    return Err("limit image");
                }
                let authored = match &owner.definition {
                    O::Definition(D::TableDef(id)) => ast.get(*id).limit_clause,
                    O::Definition(D::QueryDef(id)) => ast.get(*id).limit_clause,
                    _ => return Err("AttributeError"),
                };
                // `value.value != value.literal.value` (a Python int against the literal).
                let literal_equal = match &ast.get(value.literal).value {
                    V::Int(i) => i.decimal_unlimited() == value.value.to_string(),
                    V::Bool(b) => i64::from(*b) == value.value,
                    V::Float(f) => *f == value.value as f64,
                    _ => false,
                };
                let image = body.limit.as_ref().ok_or("static limit")?;
                if !image.limit.is(value)
                    || !image.boundary.is(boundary)
                    || authored != Some(value.clause)
                    || ast.get(value.clause).expression
                        != pietto_ast::ast_nodes::Expr::LiteralExpr(value.literal)
                    || image.value != value.value
                    || !literal_equal
                    || !(0..=value.maximum).contains(&value.value)
                    || value.row_count_upper_bound != value.value
                {
                    return Err("static limit");
                }
                limit = Some(image.clone());
                state.nodes += 1;
            }
        }
        for (port, previous_port) in outputs.iter().zip(&visible) {
            let read = reads
                .get(&by(&previous_port.r#ref))
                .ok_or("KeyError")?
                .clone();
            reads.insert(by(&port.r#ref), read);
            let mut trace = traces
                .get(&by(&previous_port.r#ref))
                .ok_or("KeyError")?
                .clone();
            trace.push((
                boundary.clone(),
                (*previous_port).clone(),
                port.clone(),
                fields_by_input.get(&by(&previous_port.r#ref)).cloned(),
            ));
            traces.insert(by(&port.r#ref), trace);
        }
        carried = outputs;
        predecessor = boundary.r#ref.clone();
    }
    if body.distinct.is_none() != distinct.is_none()
        || body.order.is_none() != order.is_none()
        || body.limit.is_none() != limit.is_none()
    {
        return Err("result stage denominator");
    }
    // A terminal some Collect reads without DISTINCT carries one private ordinal: ROW_NUMBER
    // over exactly its verified ORDER items (D-S08-2).
    let collected =
        (plan.collects.iter()).any(|c| Arc::ptr_eq(&c.producer, &definition.original.r#ref));
    if body.ordinal.is_some() != (collected && distinct.is_none()) {
        return Err("collect ordinal placement");
    }
    if let Some(value) = &body.ordinal {
        let order = order.as_ref().expect("AssertionError: order is not None");
        let width = body.columns.len();
        if !Arc::ptr_eq(&value.order, order)
            || !Arc::ptr_eq(&value.scope, &scan.symbol)
            || value.symbol.position != width as i64
            || value.symbol.binding != order.order.r#ref()
            || value.symbol.name != format!("c{width}")
            || value.keys.len() != order.items.len()
            || (value.keys.iter().zip(&order.items)).any(|((key, name, direction), item)| {
                !Arc::ptr_eq(key, item) || *name != item.read.name || *direction != item.direction
            })
        {
            return Err("collect ordinal");
        }
        state.symbols.push(value.symbol.clone());
        state.nodes += 1 + value.keys.len() as i64;
    }
    if carried.len() != definition.terminals.len()
        || (carried.iter().zip(&definition.terminals))
            .any(|(port, terminal)| !matches!(terminal, T::ProjectSQLResultPort(p) if Arc::ptr_eq(p, port)))
        || !_same_project(&body.terminals, &carried, PortObject::as_result)
        || body.columns.len() != carried.len()
        || carried.len() != exports.len()
    {
        return Err("result terminal inventory");
    }
    for (ordinal, ((column, port), export)) in
        body.columns.iter().zip(&carried).zip(exports).enumerate()
    {
        let at = ordinal as i64;
        let (projection_port, read) = reads.get(&by(&port.r#ref)).ok_or("KeyError")?;
        let label = if body.r#final {
            export.identity.name.clone()
        } else {
            format!("c{ordinal}")
        };
        let trace = traces.get(&by(&port.r#ref)).ok_or("KeyError")?;
        // A nested group is carried whole: its read is the projection's Collect column itself,
        // which has no scalar realization.
        let group = matches!(column, R::ResultGroupColumn(_));
        if let R::ResultGroupColumn(column) = column
            && (body.distinct.is_some() && family != "postgres"
                || !_collect_group_problems(request, body, column).is_empty()
                || !Arc::ptr_eq(&column.read, read)
                || column.column.realization.is_some()
                || (column.column.position, &column.column.name) != (at, &label)
                || !column.column.terminal.is(&port.r#ref))
        {
            return Err("result group");
        }
        let (
            c_ordinal,
            c_export,
            c_projection,
            c_read,
            c_output,
            c_stages,
            c_symbol,
            c_label,
            c_column,
        ) = match column {
            R::ResultColumn(c) => (
                c.ordinal,
                &c.export,
                &c.projection_port,
                &c.read,
                &c.output,
                &c.stages,
                &c.symbol,
                &c.label,
                &c.column,
            ),
            R::ResultGroupColumn(c) => (
                c.ordinal,
                &c.export,
                &c.projection_port,
                &c.read,
                &c.output,
                &c.stages,
                &c.symbol,
                &c.label,
                &c.column,
            ),
        };
        let image = || {
            let mut image = (**read).clone();
            image.position = at;
            image.name = label.clone();
            image.terminal = port.r#ref.clone().into();
            image
        };
        if c_ordinal != at
            || !matches!(c_export, PortObject::Port(p) if Arc::ptr_eq(p, export))
            || !port
                .canonical
                .as_ref()
                .is_some_and(|c| Arc::ptr_eq(c, export))
            || !matches!(c_projection, PortObject::Result(p) if Arc::ptr_eq(p, projection_port))
            || !matches!(c_output, PortObject::Result(p) if Arc::ptr_eq(p, port))
            || !(group || _same_read(c_read, read))
            || !(group || _same_read(c_column, &image()))
            || *c_label != label
            || c_symbol.position != at + 1
            || !c_symbol.binding.is(&export.r#ref)
            || c_symbol.name != label
            || !identifier_valid(&label, family, body.r#final, false)
            || !identifier_valid(&read.name, family, false, false)
            || c_stages.len() != trace.len()
            || (c_stages.iter().zip(trace)).any(|(stage, (boundary, input, output, field))| {
                !stage.boundary.is(boundary)
                    || !stage.input_port.is_result(input)
                    || !stage.output_port.is_result(output)
                    || !match (&stage.quotient_field, field) {
                        (Some(a), Some(b)) => a.is(b),
                        (a, b) => a.is_none() && b.is_none(),
                    }
            })
        {
            return Err("result column");
        }
        state.symbols.push(c_symbol.clone());
        if let R::ResultGroupColumn(column) = column {
            state.nodes += column.carriers.len() as i64 - 1;
        }
    }
    if inline {
        // An inline body's own structure counts like any other body.
        state.nodes += 3 + 2 * body.columns.len() as i64;
    }
    _verify_body_scope(unit, position, state, inline)
}

/// py: `_project/project_sql_emission_verification.py:5408`
/// Independently re-derive one SET output's realization from operand reads (`reasons`: each
/// operand input's `evidence.reason`).
pub fn _set_column_realization(
    kind: SetOperationKind,
    quantifier: SetOperationQuantifier,
    column: &ProjectSQLSetColumn,
    reads: &[Arc<StageColumn>],
    reasons: &[Option<ProjectRowEquivalenceReason>],
) -> Check<Realization> {
    let reads = reads
        .iter()
        .map(|read| read.realization.as_deref().ok_or("AttributeError"))
        .collect::<Check<Vec<&Realization>>>()?;
    resolved_set_column_realization(
        kind,
        quantifier,
        &crate::_project::project_sql_emission_sets::NULLABILITY(column.source.nullability),
        &reads,
        reasons,
    )
}

/// py: `_project/project_sql_emission_verification.py:5419`
/// Independent original R22 check over resolved operand evidence (`reads`: each operand read's
/// realization at this position).
pub fn resolved_set_column_realization(
    kind: SetOperationKind,
    quantifier: SetOperationQuantifier,
    expected_nullability: &BoolOrStr,
    reads: &[&Realization],
    equivalence_reasons: &[Option<ProjectRowEquivalenceReason>],
) -> Result<Realization, &'static str> {
    let Some(first) = reads
        .first()
        .filter(|first| reads.iter().all(|r| r.tag == first.tag))
    else {
        return Err("set column tags");
    };
    let tag = first.tag.as_str();
    let union_all = (kind, quantifier) == (SetOperationKind::Union, SetOperationQuantifier::All);
    if !["Int", "Bool", "Text", "Decimal", "Float"].contains(&tag)
        && !(kind == SetOperationKind::Union && tag == "Timestamp")
    {
        return Err("set comparison domain");
    }
    if tag == "Float"
        && !union_all
        && !reads
            .iter()
            .all(|r| _float_carrier(r, Some("postgres"), true))
    {
        return Err("set comparison domain");
    }
    if !union_all && equivalence_reasons.iter().any(Option::is_some) {
        return Err("set equivalence evidence");
    }
    let mut storage = first.storage.clone();
    let mut domain = first.domain.clone();
    let mut proofs = Vec::new();
    if tag == "Int" {
        let mut kinds: Vec<&Value> = Vec::new();
        for r in reads {
            let kind = r.storage.get("kind").ok_or("KeyError")?;
            if !kinds.contains(&kind) {
                kinds.push(kind);
            }
        }
        // On MySQL a my_signed_int joins SMALLINT, INT or BIGINT operands of one width as
        // itself, in any order; MySQL types the column BIGINT.
        let mysql = ["my_signed_int", "my_smallint", "my_int", "my_bigint"];
        if kinds.iter().any(|k| rows::str_is(k, "my_signed_int"))
            && kinds
                .iter()
                .all(|k| mysql.iter().any(|m| rows::str_is(k, m)))
        {
            kinds.retain(|k| !rows::str_is(k, "my_signed_int"));
            storage = dict(&[("kind", "my_signed_int")]);
        }
        let mut widths: Vec<Option<i64>> = kinds
            .iter()
            .map(|k| {
                rows::INT_WIDTHS
                    .iter()
                    .find(|(n, _)| rows::str_is(k, n))
                    .map(|(_, w)| *w)
            })
            .collect();
        widths.sort();
        widths.dedup();
        let bounds: Option<Vec<(i64, i64)>> = reads.iter().map(|r| rows::int_bounds(r)).collect();
        proofs = reads.iter().map(|r| rows::proven_int_bounds(r)).collect();
        let (false, Some(bounds)) = (widths.contains(&None) || widths.len() > 1, bounds) else {
            return Err("set int width");
        };
        let low = bounds.iter().map(|b| b.0).min().expect("reads");
        let high = bounds.iter().map(|b| b.1).max().expect("reads");
        domain = dict(&[("kind", "int_range")]);
        domain.insert("min".to_owned(), rows::str_value(&low.to_string()));
        domain.insert("max".to_owned(), rows::str_value(&high.to_string()));
    } else {
        if reads.iter().any(|r| !dict_eq(&r.storage, &storage)) {
            return Err("set storage");
        }
        if tag == "Text" {
            let keys = |r: &Realization| {
                ["encoding", "collation", "padding"].map(|k| r.domain.get(k).cloned())
            };
            if reads.iter().any(|r| keys(r) != keys(first)) {
                return Err("set text domain");
            }
            let mut widest = i128::MIN;
            let mut unbounded = false;
            for r in reads {
                widest = widest.max(match r.domain.get("max_characters") {
                    None => 0,
                    Some(Value::Null) => {
                        unbounded = true;
                        continue;
                    }
                    Some(Value::Str(text)) => PyInt::parse(text)
                        .map_err(|_| "invalid literal for int()")?
                        .decimal_unlimited()
                        .parse()
                        .expect("an i128 width"),
                    Some(other) => py_number(other).ok_or("TypeError")?,
                });
            }
            domain.insert(
                "max_characters".to_owned(),
                if unbounded {
                    Value::Null
                } else {
                    int_value(widest)
                },
            );
        } else if tag == "Decimal" {
            fn pair(r: &Realization) -> (Option<&Value>, Option<&Value>) {
                (r.domain.get("precision"), r.domain.get("scale"))
            }
            let (precision, scale) = pair(first);
            if reads.iter().any(|r| pair(r) != pair(first))
                || [precision, scale]
                    .iter()
                    .any(|v| v.is_none_or(|v| matches!(v, Value::Null)))
            {
                return Err("set decimal parameters");
            }
        } else if reads.iter().any(|r| !dict_eq(&r.domain, &first.domain)) {
            return Err("set domain");
        }
    }
    let states: Vec<&BoolOrStr> = reads.iter().map(|r| &r.nullable).collect();
    let is_false = |state: &&BoolOrStr| matches!(state, BoolOrStr::Bool(false));
    let nullable = if kind == SetOperationKind::Except {
        states[0].clone()
    } else if kind == SetOperationKind::Intersect && states.iter().any(is_false)
        || states.iter().all(is_false)
    {
        BoolOrStr::Bool(false)
    } else if states
        .iter()
        .any(|s| matches!(s, BoolOrStr::Str(s) if s == "unknown"))
    {
        BoolOrStr::Str("unknown".to_owned())
    } else {
        BoolOrStr::Bool(true)
    };
    if nullable != *expected_nullability {
        return Err("set nullability");
    }
    let proof = match proofs.iter().copied().collect::<Option<Vec<_>>>() {
        Some(proofs) if tag == "Int" => Some((
            proofs.iter().map(|b| b.0).min().expect("reads"),
            proofs.iter().map(|b| b.1).max().expect("reads"),
        )),
        _ => None,
    };
    Ok(Realization::new(tag, storage, nullable, domain, proof))
}

/// py: `_project/project_sql_emission_verification.py:5520`
/// Independent SET correspondence from the retained plan alone: the operand inventory, each
/// operand's complete terminal read, the positional column map, every output's realization and
/// the terminal image are re-derived here from the plan collections.
pub fn _verify_set_unit(
    request: &PreparedEmission,
    unit: &Unit,
    definition: &Arc<scopes::ScopeDefinition>,
    body: &Arc<ProjectSQLSetBody>,
    position: i64,
    produced: &IndexMap<Arc<Ref>, Unit>,
    last: bool,
    state: &mut State,
) -> Check<()> {
    use crate::_project::project_sql_emission_ast::{canonical_is, terminal_ref};
    use crate::_project::project_sql_emission_sets as setting;
    use pietto_semantic::semantic::source_connectors::identifier_valid;
    use scopes::Terminal;
    let plan = request.plan().map_err(|_| "ValueError")?;
    let family = request.family.as_str();
    let exports = &definition.original.exports;
    let uses_by_ref: IndexMap<&Arc<Ref>, &Arc<scopes::ScopeUse>> = request
        .layout
        .uses
        .iter()
        .map(|u| (&u.original.r#ref, u))
        .collect();
    let source_refs: IndexMap<&Arc<Ref>, &Arc<ProjectSQLSourceBinding>> =
        plan.sources.iter().map(|s| (&s.r#ref, s)).collect();
    let Unit::Set(set) = unit else {
        return Err("set unit placement");
    };
    if !Arc::ptr_eq(&set.definition, definition)
        || !Arc::ptr_eq(&set.body, body)
        || set.index != position
        || set.r#final != last
        || set.r#final
            != Arc::ptr_eq(
                &definition.original.entry.owner(),
                &plan.scope.selected_owner,
            )
        || set.kind != body.kind
        || set.quantifier != body.quantifier
        || body.fold != "source_order_left_fold"
    {
        return Err("set unit placement");
    }
    let mut operands: Vec<&Arc<ProjectSQLSetOperand>> = plan
        .set_operands
        .iter()
        .filter(|o| Arc::ptr_eq(&o.body, &body.r#ref))
        .collect();
    operands.sort_by_key(|o| o.position);
    let inputs: IndexMap<&Arc<Ref>, &Arc<ProjectSQLSetInput>> =
        plan.set_inputs.iter().map(|i| (&i.r#ref, i)).collect();
    let mut columns: Vec<&Arc<ProjectSQLSetColumn>> = plan
        .set_columns
        .iter()
        .filter(|c| Arc::ptr_eq(&c.body, &body.r#ref))
        .collect();
    columns.sort_by_key(|c| c.position);
    if !refs_eq(operands.iter().map(|o| &o.r#ref), &body.operands)
        || !refs_eq(columns.iter().map(|c| &c.r#ref), &body.columns)
        || operands.len() < 2
        || set.operands.len() != operands.len()
        || set.columns.len() != columns.len()
        || columns.len() != exports.len()
    {
        return Err("set inventory");
    }
    let mut reads_by_operand: Vec<Vec<Arc<StageColumn>>> = Vec::new();
    for (realized, operand) in set.operands.iter().zip(&operands) {
        let r#use = *uses_by_ref.get(&operand.r#use.r#ref).ok_or("KeyError")?;
        if !Arc::ptr_eq(&realized.operand, operand)
            || realized.position != operand.position
            || !Arc::ptr_eq(&realized.r#use, r#use)
            || !Arc::ptr_eq(&r#use.original.consumer, &definition.original.r#ref)
            || realized.symbol.position != 0
            || !realized.symbol.binding.is(&operand.r#ref)
            || realized.symbol.name != format!("o{}", operand.r#ref.position)
            || !refs_eq(realized.inputs.iter().map(|f| &f.r#ref), &operand.fields)
            || realized.columns.len() != operand.fields.len()
            || r#use.bindings.len() != operand.fields.len()
        {
            return Err("set operand");
        }
        state.symbols.push(realized.symbol.clone());
        let mut reads = Vec::new();
        if let Some(source) = source_refs.get(&r#use.original.producer) {
            let owner = source.source.owner();
            let bound: Vec<&Arc<BoundSource>> = request
                .sources
                .iter()
                .filter(|item| Arc::ptr_eq(&item.owner, &owner))
                .collect();
            if bound.len() != 1
                || !matches!(&realized.producer, Producer::Source(p) if Arc::ptr_eq(p, bound[0]))
                || !realized
                    .source
                    .as_ref()
                    .is_some_and(|s| Arc::ptr_eq(s, source))
            {
                return Err("set operand source");
            }
            for (slot, (reference, link)) in operand.fields.iter().zip(&r#use.bindings).enumerate()
            {
                let field = inputs.get(reference).ok_or("KeyError")?;
                let matches: Vec<_> = bound[0]
                    .fields
                    .iter()
                    .filter(|item| Arc::ptr_eq(&item.field, &link.canonical.field))
                    .collect();
                if matches.len() != 1
                    || !matches!(&link.terminal, Terminal::ProjectSQLPort(p) if Arc::ptr_eq(p, &link.canonical))
                    || !scopes::same_terminal(&field.terminal.clone().into(), &link.terminal)
                    || !Arc::ptr_eq(&field.binding, &link.input_port)
                    || !Arc::ptr_eq(&field.operand, &operand.r#ref)
                    || field.position != slot as i64
                {
                    return Err("set operand field");
                }
                let realization =
                    rows::field_realization(matches[0]).ok_or("set operand representation")?;
                let mut column = StageColumn::new(
                    slot as i64,
                    &matches[0].column,
                    link.canonical.r#ref.clone().into(),
                    realization,
                );
                column.field = Some(matches[0].clone());
                column.source_port = Some(link.canonical.r#ref.clone().into());
                reads.push(Arc::new(column));
            }
        } else {
            // `getattr(producer, "final", True)`: a JOIN unit has no `final`.
            let Some(producer) = produced.get(&r#use.original.producer).filter(|producer| {
                matches!(&realized.producer, Producer::Unit(unit) if unit == *producer)
                    && realized.source.is_none()
                    && !matches!(producer, Unit::Join(_))
                    && !producer.r#final()
            }) else {
                return Err("set operand producer");
            };
            for (slot, (reference, link)) in operand.fields.iter().zip(&r#use.bindings).enumerate()
            {
                let field = inputs.get(reference).ok_or("KeyError")?;
                let column = unit_column_at(producer, slot)?;
                if !column.terminal.is(terminal_ref(&link.terminal))
                    || !scopes::same_terminal(&field.terminal.clone().into(), &link.terminal)
                    || !Arc::ptr_eq(&field.binding, &link.input_port)
                    || !Arc::ptr_eq(&field.operand, &operand.r#ref)
                    || field.position != slot as i64
                {
                    return Err("set operand terminal");
                }
                let mut read = (*column).clone();
                read.position = slot as i64;
                read.name = format!("c{slot}");
                reads.push(Arc::new(read));
            }
        }
        if realized
            .columns
            .iter()
            .zip(&reads)
            .any(|(actual, expected)| !_same_read(actual, expected))
        {
            return Err("set operand columns");
        }
        reads_by_operand.push(reads);
    }
    if definition.terminals.len() != columns.len() {
        return Err("ValueError: zip() arguments differ in length");
    }
    for (ordinal, (((realized, column), export), terminal)) in set
        .columns
        .iter()
        .zip(&columns)
        .zip(exports)
        .zip(&definition.terminals)
        .enumerate()
    {
        let reads = reads_by_operand
            .iter()
            .map(|item| item.get(ordinal).cloned().ok_or("IndexError"))
            .collect::<Check<Vec<_>>>()?;
        let reasons = column
            .inputs
            .iter()
            .map(|reference| {
                inputs
                    .get(reference)
                    .map(|i| i.evidence.reason)
                    .ok_or("KeyError")
            })
            .collect::<Check<Vec<_>>>()?;
        let realization =
            _set_column_realization(body.kind, body.quantifier, column, &reads, &reasons)?;
        let expected_inputs = operands
            .iter()
            .map(|o| o.fields.get(ordinal).ok_or("IndexError"))
            .collect::<Check<Vec<_>>>()?;
        let label = if set.r#final {
            export.identity.name.clone()
        } else {
            format!("c{ordinal}")
        };
        let image = StageColumn::new(
            ordinal as i64,
            &label,
            terminal_ref(terminal).clone().into(),
            Arc::new(realization.clone()),
        );
        if !Arc::ptr_eq(&realized.source, column)
            || realized.ordinal != ordinal as i64
            || !Arc::ptr_eq(&realized.export, export)
            || !scopes::same_terminal(&realized.output, terminal)
            || !Arc::ptr_eq(&column.output, terminal_ref(terminal))
            || !canonical_is(terminal, export)
            || column.position != ordinal as i64
            || !refs_eq(column.inputs.iter(), expected_inputs.iter().copied())
            || realized
                .inputs
                .iter()
                .zip(&reads)
                .any(|(actual, expected)| !_same_read(actual, expected))
            || realized.inputs.len() != reads.len()
            || !_same_realization(&realized.realization, &realization)
            || realized.label != label
            || realized.symbol.position != ordinal as i64 + 1
            || !realized.symbol.binding.is(&export.r#ref)
            || realized.symbol.name != label
            || !identifier_valid(&label, family, set.r#final, false)
            || !_same_read(&realized.column, &image)
        {
            return Err("set column");
        }
        state.symbols.push(realized.symbol.clone());
    }
    if !same_terminals(&set.terminals, &definition.terminals) {
        return Err("set terminals");
    }
    _verify_body_scope(unit, position, state, false)?;
    state.nodes += setting::node_count(set);
    Ok(())
}

/// Two sequences of plan refs are the same objects in the same order (`tuple(a) == tuple(b)`).
fn refs_eq<'a>(
    actual: impl IntoIterator<Item = &'a Arc<Ref>>,
    expected: impl IntoIterator<Item = &'a Arc<Ref>>,
) -> bool {
    let (actual, expected): (Vec<_>, Vec<_>) =
        (actual.into_iter().collect(), expected.into_iter().collect());
    actual.len() == expected.len() && actual.iter().zip(&expected).all(|(a, b)| Arc::ptr_eq(a, b))
}

/// `unit.columns[position].column` (IndexError or AttributeError past it, or for a JOIN unit).
fn unit_column_at(unit: &Unit, position: usize) -> Check<Arc<StageColumn>> {
    let len = match unit {
        Unit::Row(u) => u.columns.len(),
        Unit::Result(u) => u.columns.len(),
        Unit::Set(u) => u.columns.len(),
        Unit::Values(u) => u.columns.len(),
        Unit::Join(_) => 0,
    };
    if position < len {
        Ok(unit_column(unit, position))
    } else {
        Err("IndexError")
    }
}

/// py: `_project/project_sql_emission_verification.py:5696`
/// Independent declared-type realization of one VALUES column's fixed cells (`PyValue::None` a
/// NULL cell): the storage kind and the realization.
pub fn _values_column_realization(
    tag: &str,
    nullable: &BoolOrStr,
    cells: &[PyValue],
    family: &str,
) -> Result<(&'static str, Realization), &'static str> {
    let present: Vec<&PyValue> = cells
        .iter()
        .filter(|c| !matches!(c, PyValue::None))
        .collect();
    let int64 = |n: &PyInt| n.decimal_unlimited().parse::<i64>().ok();
    let valid = |v: &PyValue| match (tag, v) {
        ("Bool", PyValue::Bool(_)) => Ok(true),
        ("Int", PyValue::Int(n)) => Ok(int64(n).is_some()),
        ("Float", PyValue::Float(x)) => Ok(x.is_finite()),
        // A lone surrogate fails `encode("utf-8")` (UnicodeEncodeError, a ValueError).
        ("Text", PyValue::Str(s)) => {
            Ok((family != "postgres" || !s.code_points().any(|c| c == 0)) && s.as_str().is_some())
        }
        ("Bool" | "Int" | "Float" | "Text", _) => Ok(false),
        _ => Err("KeyError"),
    };
    for v in &present {
        if !valid(v)? {
            return Err("values cell domain");
        }
    }
    if present.is_empty() && !["Bool", "Int", "Float", "Text"].contains(&tag) {
        return Err("KeyError");
    }
    let storage = match (family, tag) {
        ("postgres", "Bool") => "pg_bool",
        ("postgres", "Int") => "pg_int8",
        ("postgres", "Float") => "pg_float8",
        ("postgres", "Text") => "pg_text",
        ("mysql", "Bool") => "my_signed_bool",
        ("mysql", "Int") => "my_signed_int",
        ("mysql", "Float") => "my_double",
        ("mysql", "Text") => "my_utf8mb4_text",
        _ => return Err("KeyError"),
    };
    let mut proven = None;
    let domain = match tag {
        "Int" => {
            let numbers: Vec<i64> = (present.iter())
                .map(|v| match v {
                    PyValue::Int(n) => int64(n).expect("checked"),
                    _ => unreachable!("checked"),
                })
                .collect();
            let low = numbers.iter().min().copied().unwrap_or(i64::MIN);
            let high = numbers.iter().max().copied().unwrap_or(i64::MAX);
            proven = Some((i64::MIN, i64::MAX));
            let mut domain = dict(&[("kind", "int_range")]);
            domain.insert("min".to_owned(), rows::str_value(&low.to_string()));
            domain.insert("max".to_owned(), rows::str_value(&high.to_string()));
            domain
        }
        "Text" => {
            let widest = (present.iter())
                .map(|v| match v {
                    PyValue::Str(s) => s.len(),
                    _ => unreachable!("checked"),
                })
                .max()
                .unwrap_or(0);
            let postgres = family == "postgres";
            dict_pairs(&[
                ("kind", Value::Str("text".into())),
                ("max_characters", Value::Int(PyInt::from(widest as i64))),
                (
                    "encoding",
                    Value::Str((if postgres { "UTF8" } else { "utf8mb4" }).into()),
                ),
                (
                    "collation",
                    Value::Str((if postgres { "C" } else { "utf8mb4_0900_bin" }).into()),
                ),
                ("padding", Value::Str("NO PAD".into())),
            ])
        }
        "Bool" => dict(&[("kind", "bool01")]),
        _ => dict(&[("kind", "finite_float"), ("format", "binary64")]),
    };
    Ok((
        storage,
        Realization::new(
            tag,
            dict(&[("kind", storage)]),
            nullable.clone(),
            domain,
            proven,
        ),
    ))
}

/// py: `_project/project_sql_emission_verification.py:5743`
/// Independent VALUES correspondence from the retained plan alone: the column inventory, each
/// declared column's type, nullability and fixed cells, every output's realization and the
/// terminal image are re-derived from the plan collections and the authored body.
pub fn _verify_values_unit(
    ast: &Ast,
    request: &PreparedEmission,
    unit: &Unit,
    definition: &Arc<scopes::ScopeDefinition>,
    body: &Arc<ProjectSQLValuesBody>,
    position: i64,
    last: bool,
    state: &mut State,
) -> Check<()> {
    use crate::_project::project_sql_emission_ast::{canonical_is, terminal_ref};
    use crate::_project::project_sql_emission_values as valuing;
    use pietto_plan::py::ProjectValuesRelationOrProjectTableFunctionRelation as Relation;
    use pietto_project_core::_project::module_catalog::occ_def_raw;
    use pietto_project_core::_project::project_values::ProjectValuesLiteral;
    use pietto_semantic::semantic::source_connectors::identifier_valid;
    let plan = request.plan().map_err(|_| "ValueError")?;
    let family = request.family.as_str();
    let exports = &definition.original.exports;
    let mut columns: Vec<&Arc<ProjectSQLValuesColumn>> = plan
        .values_columns
        .iter()
        .filter(|c| Arc::ptr_eq(&c.body, &body.r#ref))
        .collect();
    columns.sort_by_key(|c| c.position);
    let relation = match &body.relation {
        Relation::ProjectValuesRelation(relation) if body.function.is_none() => relation,
        _ => {
            return _verify_function_unit(
                ast, request, unit, definition, body, &columns, position, last, state,
            );
        }
    };
    let authored = ast.get(ast.get(relation.definition).body);
    let owner = definition.original.entry.owner();
    let Unit::Values(values) = unit else {
        return Err("values unit placement");
    };
    // shortcut: Python's `unit.rows is body.rows is relation.rows` reads as equal rows here (the
    // builder copies them); a drifted copy still fails.
    if !Arc::ptr_eq(&values.definition, definition)
        || !Arc::ptr_eq(&values.body, body)
        || values.index != position
        || values.r#final != last
        || values.r#final != Arc::ptr_eq(&owner, &plan.scope.selected_owner)
        // A VALUES unit is never a table function, whatever its rows look like.
        || values.function.is_some()
        || !values.arguments.is_empty()
        || !body.arguments.is_empty()
        || body.row_count.is_some()
        || relation.definition.raw() != occ_def_raw(&owner.definition)
        || !relation.diagnostics.is_empty()
        || values.rows != body.rows
        || body.rows != relation.rows
        || body.rows.len() != authored.rows.len()
        || !refs_eq(columns.iter().map(|c| &c.r#ref), &body.columns)
        || columns.len() != authored.columns.len()
        || values.columns.len() != columns.len()
        || exports.len() != columns.len()
        || definition.terminals.len() != columns.len()
        || body.rows.iter().any(|row| row.len() != columns.len())
        || request
            .layout
            .uses
            .iter()
            .any(|u| Arc::ptr_eq(&u.original.consumer, &definition.original.r#ref))
        || values.scope.position != 0
        || !values.scope.binding.is(&body.r#ref)
        || values.scope.name != format!("v{}", body.r#ref.position)
    {
        return Err("values unit placement");
    }
    for (ordinal, ((((realized, column), export), terminal), declared)) in values
        .columns
        .iter()
        .zip(&columns)
        .zip(exports)
        .zip(&definition.terminals)
        .zip(&authored.columns)
        .enumerate()
    {
        let declared = ast.get(*declared);
        let declared_type = ast.get(declared.r#type);
        let nullability = declared_type.nullability.value();
        let nullable = nullability == "nullable";
        if !matches!(
            declared_type.name.as_str(),
            "Bool" | "Int" | "Float" | "Text"
        ) || !declared_type.arguments.is_empty()
            || !matches!(nullability, "nullable" | "not_null")
            || column.source.name != declared.name
            || column.source.logical_type != declared_type.name
            || column.source.nullable != nullable
            || body
                .rows
                .iter()
                .any(|row| matches!(row[ordinal], ProjectValuesLiteral::None) && !nullable)
        {
            return Err("values declared column");
        }
        let cells: Vec<PyValue> = body
            .rows
            .iter()
            .map(|row| valuing::literal(&row[ordinal]))
            .collect();
        let (storage, realization) = _values_column_realization(
            &declared_type.name,
            &BoolOrStr::Bool(nullable),
            &cells,
            family,
        )?;
        let label = if values.r#final {
            export.identity.name.clone()
        } else {
            format!("c{ordinal}")
        };
        let image = StageColumn::new(
            ordinal as i64,
            &label,
            terminal_ref(terminal).clone().into(),
            Arc::new(realization.clone()),
        );
        if realized.ordinal != ordinal as i64
            || !Arc::ptr_eq(&realized.source, column)
            || !Arc::ptr_eq(&realized.export, export)
            || !scopes::same_terminal(&realized.output, terminal)
            || !Arc::ptr_eq(&column.output, terminal_ref(terminal))
            || !canonical_is(terminal, export)
            || column.position != ordinal as i64
            || realized.physical != storage
            || !_same_realization(&realized.realization, &realization)
            || realized.label != label
            || realized.symbol.position != ordinal as i64 + 1
            || !realized.symbol.binding.is(&export.r#ref)
            || realized.symbol.name != label
            || !identifier_valid(&label, family, values.r#final, false)
            || !_same_read(&realized.column, &image)
        {
            return Err("values column");
        }
        state.symbols.push(realized.symbol.clone());
    }
    if !same_terminals(&values.terminals, &definition.terminals) {
        return Err("values terminals");
    }
    _verify_body_scope(unit, position, state, false)?;
    state.nodes += 2 + values.columns.len() as i64 * (1 + values.rows.len() as i64);
    Ok(())
}

/// `tuple(a) == tuple(b)` of two terminal sequences (each element by identity).
fn same_terminals(actual: &[scopes::Terminal], expected: &[scopes::Terminal]) -> bool {
    actual.len() == expected.len()
        && actual
            .iter()
            .zip(expected)
            .all(|(a, b)| scopes::same_terminal(a, b))
}

/// py: `_project/project_sql_emission_verification.py:5856`
/// Independent table-function correspondence from the authored call: the function identity,
/// three values and row bound are re-derived from the AST; the unit is one PostgreSQL CTE of
/// exactly one non-null Int column.
pub fn _verify_function_unit(
    ast: &Ast,
    request: &PreparedEmission,
    unit: &Unit,
    definition: &Arc<scopes::ScopeDefinition>,
    body: &Arc<ProjectSQLValuesBody>,
    columns: &[&Arc<ProjectSQLValuesColumn>],
    position: i64,
    last: bool,
    state: &mut State,
) -> Check<()> {
    use crate::_project::project_sql_emission_ast::{canonical_is, terminal_ref};
    use crate::_project::project_sql_emission_values as valuing;
    use pietto_plan::py::ProjectValuesRelationOrProjectTableFunctionRelation as Relation;
    use pietto_project_core::_project::module_catalog::occ_def_raw;
    use pietto_qbir::_project::project_query_block_ir_verification::table_function_facts;
    use pietto_semantic::semantic::source_connectors::identifier_valid;
    // A VALUES relation has no table-function facts (Python: `facts is None`).
    let Relation::ProjectTableFunctionRelation(relation) = &body.relation else {
        return Err("table function unit placement");
    };
    let plan = request.plan().map_err(|_| "ValueError")?;
    let authored = ast.get(relation.definition);
    let exports = &definition.original.exports;
    let owner = definition.original.entry.owner();
    let (Some((function, (start, stop, step), row_count)), Unit::Values(values)) =
        (table_function_facts(ast, relation.definition), unit)
    else {
        return Err("table function unit placement");
    };
    let arguments = [start, stop, step];
    if relation.definition.raw() != occ_def_raw(&owner.definition)
        || request.family != "postgres"
        || !Arc::ptr_eq(&values.definition, definition)
        || !Arc::ptr_eq(&values.body, body)
        || values.index != position
        || values.r#final
        || last
        || Arc::ptr_eq(&owner, &plan.scope.selected_owner)
        || !values.rows.is_empty()
        || !body.rows.is_empty()
        || values.function.as_deref() != Some(function)
        || body.function.as_deref() != Some(function)
        || values.function.as_deref() != Some(valuing::SERIES_IDENTITY)
        || values.arguments != arguments
        || body.arguments != arguments
        || body.row_count != Some(row_count)
        || !refs_eq(columns.iter().map(|c| &c.r#ref), &body.columns)
        || columns.len() != 1
        || values.columns.len() != 1
        || exports.len() != 1
        || definition.terminals.len() != 1
        || request
            .layout
            .uses
            .iter()
            .any(|u| Arc::ptr_eq(&u.original.consumer, &definition.original.r#ref))
        || values.scope.position != 0
        || !values.scope.binding.is(&body.r#ref)
        || values.scope.name != authored.name
        || !identifier_valid(&authored.name, "postgres", false, false)
    {
        return Err("table function unit placement");
    }
    let (realized, column, export, terminal) = (
        &values.columns[0],
        columns[0],
        &exports[0],
        &definition.terminals[0],
    );
    let (storage, realization) =
        _values_column_realization("Int", &BoolOrStr::Bool(false), &[], "postgres")?;
    let image = StageColumn::new(
        0,
        "c0",
        terminal_ref(terminal).clone().into(),
        Arc::new(realization.clone()),
    );
    if realized.ordinal != 0
        || !Arc::ptr_eq(&realized.source, column)
        || !Arc::ptr_eq(&realized.export, export)
        || !scopes::same_terminal(&realized.output, terminal)
        || !Arc::ptr_eq(&column.output, terminal_ref(terminal))
        || !canonical_is(terminal, export)
        || column.position != 0
        || column.source.name != authored.name
        || column.source.logical_type != "Int"
        || column.source.nullable
        || storage != valuing::SERIES_PHYSICAL
        || realized.physical != storage
        || !_same_realization(&realized.realization, &realization)
        || realized.label != "c0"
        || realized.symbol.position != 1
        || !realized.symbol.binding.is(&export.r#ref)
        || realized.symbol.name != "c0"
        || !_same_read(&realized.column, &image)
    {
        return Err("table function column");
    }
    state.symbols.push(realized.symbol.clone());
    if !same_terminals(&values.terminals, &definition.terminals) {
        return Err("table function terminals");
    }
    _verify_body_scope(unit, position, state, false)?;
    state.nodes += 2 + values.columns.len() as i64 + values.arguments.len() as i64;
    Ok(())
}

/// py: `_project/project_sql_emission_verification.py:5947`
/// Every rule one Collect column of `body` breaks, in a fixed order; `order` and `limit` are the
/// plan's own ORDER and LIMIT records of the collected let, given by the caller. Empty when the
/// column corresponds; `["collect_structure"]` where Python catches an exception.
pub fn _collect_problems(
    request: &PreparedEmission,
    body: &crate::_project::project_sql_emission_ast::RowBody,
    column: &Arc<CollectColumn>,
    order: Option<&Arc<ProjectSQLOrder>>,
    limit: Option<&Arc<ProjectSQLResultLimit>>,
) -> Vec<&'static str> {
    collect_problems(request, body, column, order, limit)
        .unwrap_or_else(|_| vec!["collect_structure"])
}

fn collect_problems(
    request: &PreparedEmission,
    body: &crate::_project::project_sql_emission_ast::RowBody,
    column: &Arc<CollectColumn>,
    order: Option<&Arc<ProjectSQLOrder>>,
    limit: Option<&Arc<ProjectSQLResultLimit>>,
) -> Check<Vec<&'static str>> {
    use crate::_project::project_sql_emission_ast::RowColumn;
    use pietto_semantic::semantic::source_connectors::identifier_valid;
    use scopes::Terminal;
    let plan = request.plan().map_err(|_| "ValueError")?;
    let collect = &column.collect;
    let lateral = &column.lateral;
    let target = &lateral.target;
    let parent = &body.definition.original;
    // Python's dicts keep the last item of a repeated key.
    let r#use = (plan.expression_block_uses.iter().rev())
        .find(|item| Arc::ptr_eq(&item.r#ref, &collect.r#use));
    let producer = (plan.bindings.definitions.iter().rev())
        .find(|item| Arc::ptr_eq(&item.r#ref, &collect.producer));
    let (Some(r#use), Some(producer)) = (r#use, producer) else {
        return Ok(vec!["collect_foreign"]);
    };
    if !plan
        .blocks
        .iter()
        .any(|block| Arc::ptr_eq(&block.r#ref, &collect.block))
        || !(plan.all_exports.iter()).any(|port| Arc::ptr_eq(&port.r#ref, &collect.export))
    {
        return Ok(vec!["collect_foreign"]);
    }
    let position = column.ordinal;
    let slot = usize::try_from(position).ok();
    let mut issues = Vec::new();
    let placed = Arc::ptr_eq(&r#use.producer, &collect.producer)
        && Arc::ptr_eq(&r#use.consumer, &parent.r#ref)
        && body.block.r#ref().is(&collect.block)
        && slot.is_some_and(|slot| slot < parent.exports.len())
        && matches!(&column.export, PortObject::Port(export)
            if Arc::ptr_eq(export, &parent.exports[slot.unwrap_or_default()]))
        && Arc::ptr_eq(column.export.r#ref(), &collect.export)
        && matches!(body.columns.get(slot.unwrap_or_default()).ok_or("IndexError")?,
            RowColumn::Collect(at) if Arc::ptr_eq(at, column))
        && Arc::ptr_eq(&lateral.collect, collect);
    if !placed {
        issues.push("collect_placement");
    }
    // The arrays and carriers below follow the let's own exports.
    let ports: Vec<&Arc<Ref>> = producer.exports.iter().map(|port| &port.r#ref).collect();
    let children = &collect.children;
    if children.is_empty() || !refs_eq(children, ports.iter().copied()) {
        issues.push("collect_children");
    }
    let terminals: Vec<&Vec<Terminal>> = (request.layout.definitions.iter())
        .filter(|d| Arc::ptr_eq(&d.original, producer))
        .map(|d| &d.terminals)
        .collect();
    let unit = match &target.producer {
        Producer::Unit(Unit::Result(unit))
            if Arc::ptr_eq(&target.r#use, r#use)
                && target.source.is_none()
                && Arc::ptr_eq(&unit.definition.original, producer)
                && terminals.len() == 1
                && unit.terminals.len() == terminals[0].len()
                && unit.terminals.iter().zip(terminals[0]).all(
                    |(a, b)| matches!(b, Terminal::ProjectSQLResultPort(b) if a.is_result(b)),
                ) =>
        {
            unit
        }
        _ => {
            issues.push("collect_terminal");
            return Ok(issues);
        }
    };
    let closed = unit.symbol.is_some();
    // A captured let is read once: this read completes every capture line of the let, in
    // capture order, and a closed let has none.
    let captures: Vec<&Arc<ProjectSQLCapture>> = (plan.captures.iter())
        .filter(|c| Arc::ptr_eq(&c.inner, &collect.producer))
        .collect();
    if !captures.is_empty() == closed
        || collect.captures.len() != captures.len()
        || collect
            .captures
            .iter()
            .zip(&captures)
            .any(|(reference, capture)| {
                !Arc::ptr_eq(reference, &capture.r#ref)
                    || !Arc::ptr_eq(&capture.read, &collect.r#ref)
                    || !Arc::ptr_eq(&capture.block, &collect.block)
            })
    {
        issues.push("collect_capture");
    }
    let (Some(order), Some(unit_order)) = (order, unit.order.as_ref()) else {
        issues.push("collect_order");
        return Ok(issues);
    };
    if !unit_order.order.is(order) {
        issues.push("collect_order");
        return Ok(issues);
    }
    let same_limit = match (unit.limit.as_ref().map(|l| &l.limit), limit) {
        (None, None) => true,
        (Some(a), Some(b)) => a.is(b),
        _ => false,
    };
    if !same_limit {
        issues.push("collect_limit");
    }
    let n = r#use.r#ref.position;
    let width = unit.columns.len();
    let wrapper = lateral.wrapper.as_ref();
    if target.symbol.name != format!("e{n}")
        || lateral.symbol.name != format!("g{n}")
        || wrapper.is_some_and(|wrapper| wrapper.name != format!("d{n}"))
    {
        issues.push("collect_symbols");
    }
    let visible: Vec<String> = (0..width)
        .map(|j| {
            if closed {
                (unit.cte_columns.get(j).map(|s| s.name.clone())).ok_or("IndexError")
            } else {
                Ok(result_column_parts(&unit.columns[j]).0.to_owned())
            }
        })
        .collect::<Check<_>>()?;
    let ordinal = &lateral.ordinal;
    if unit.distinct.is_none() && unit.ordinal.is_none() {
        issues.push("collect_ordinal_missing");
    } else if unit.distinct.is_none()
        && (wrapper.is_some()
            || !unit
                .ordinal
                .as_ref()
                .is_some_and(|o| Arc::ptr_eq(o, ordinal)))
        || unit.distinct.is_some() && (unit.ordinal.is_some() || wrapper.is_none())
    {
        issues.push("collect_ordinal_placement");
    } else {
        // The ordinal restates exactly the let's ORDER items: the same reads under its own
        // scope, the same directions, in order.
        let items: IndexMap<&Arc<Ref>, &Arc<ProjectSQLOrderItem>> = plan
            .order_items
            .iter()
            .map(|item| (&item.r#ref, item))
            .collect();
        let scope = wrapper.unwrap_or(&unit.scan.symbol);
        let mut expected = Vec::new();
        for (k, reference) in order.items.iter().enumerate() {
            let Some(written) = unit_order.items.get(k) else {
                break;
            };
            if !items
                .get(reference)
                .is_some_and(|item| written.item.is(item))
            {
                break;
            }
            if wrapper.is_none() {
                expected.push((written, written.read.name.clone()));
                continue;
            }
            let at: Vec<usize> = (unit.columns.iter().enumerate())
                .filter(|(_, c)| Arc::ptr_eq(result_column_parts(c).1, &written.read))
                .map(|(j, _)| j)
                .collect();
            let [at] = at.as_slice() else {
                break;
            };
            expected.push((written, visible[*at].clone()));
        }
        let keys = &ordinal.keys;
        if expected.len() != order.items.len()
            || keys.len() != expected.len()
            || !Arc::ptr_eq(&ordinal.order, unit_order)
            || !Arc::ptr_eq(&ordinal.scope, scope)
            || ordinal.symbol.name != format!("c{width}")
            || keys.iter().zip(&expected).zip(&order.items).any(
                |((key, (item, name)), reference)| {
                    !Arc::ptr_eq(&key.0, item)
                        || key.1 != *name
                        || key.2 != items[reference].source.direction.value()
                },
            )
        {
            issues.push("collect_ordinal");
        }
    }
    let reads: Vec<String> = if wrapper.is_none() {
        visible.clone()
    } else {
        (0..width).map(|j| format!("c{j}")).collect()
    };
    let arrays = &lateral.arrays;
    if lateral.sources != visible
        || arrays.len() != ports.len()
        || arrays.len() != width
        || (arrays.iter().zip(&ports).zip(&reads).enumerate()).any(|(j, ((array, port), read))| {
            !array.0.is(port) || array.1 != *read || array.3 != format!("a{j}")
        })
    {
        issues.push("collect_arrays");
    } else if arrays.iter().any(|array| array.2 != ordinal.symbol.name) {
        issues.push("collect_array_order");
    }
    // The count column under the field's label, then each child's array under the child's
    // label; a closed stage names them c<i>, c<i>_<j>.
    let labels: Vec<String> = if body.r#final {
        let first = slot
            .and_then(|slot| parent.exports.get(slot))
            .ok_or("IndexError")?;
        std::iter::once(first.identity.name.clone())
            .chain(
                producer
                    .exports
                    .iter()
                    .map(|port| port.identity.name.clone()),
            )
            .collect()
    } else {
        std::iter::once(format!("c{position}"))
            .chain((0..width).map(|j| format!("c{position}_{j}")))
            .collect()
    };
    let names: Vec<String> = std::iter::once("n".to_owned())
        .chain((0..width).map(|j| format!("a{j}")))
        .collect();
    let subjects: Vec<&Arc<Ref>> = std::iter::once(&collect.export)
        .chain(ports.iter().copied())
        .collect();
    if names.len() != labels.len() || names.len() != subjects.len() {
        return Err("ValueError: zip() arguments differ in length");
    }
    let carried = column.carriers.len() == names.len()
        && (column
            .carriers
            .iter()
            .zip(names.iter().zip(&labels).zip(&subjects)))
        .all(
            |((read, label, subject), ((want_read, want_label), want_subject))| {
                read == want_read && label == want_label && subject.is(want_subject)
            },
        )
        && column.label == labels[0]
        && column
            .column
            .terminal
            .is((slot.and_then(|slot| body.terminals.get(slot)))
                .ok_or("IndexError")?
                .r#ref());
    if !carried {
        issues.push("collect_carriers");
    }
    // A final body writes the children's labels as output labels.
    if (labels.iter()).any(|label| !identifier_valid(label, &request.family, body.r#final, false)) {
        issues.push("collect_label");
    }
    // One lateral per nested column, in column order: siblings are never joined before they
    // are collected.
    let collected: Vec<&Arc<CollectColumn>> = (body.columns.iter())
        .filter_map(|c| match c {
            RowColumn::Collect(c) => Some(c),
            _ => None,
        })
        .collect();
    let laterals: Vec<&Arc<nested::CollectLateral>> =
        collected.iter().map(|c| &c.lateral).collect();
    let repeated =
        (laterals.iter().enumerate()).any(|(i, a)| laterals[..i].iter().any(|b| Arc::ptr_eq(a, b)));
    if repeated
        || body.laterals.len() != laterals.len()
        || body
            .laterals
            .iter()
            .zip(&laterals)
            .any(|(a, b)| !Arc::ptr_eq(a, b))
        || !collected.iter().any(|c| Arc::ptr_eq(c, column))
    {
        issues.push("collect_laterals");
    }
    Ok(issues)
}

/// `(column.label, column.read)` of a result body column.
fn result_column_parts(
    column: &crate::py::ResultColumnOrResultGroupColumn,
) -> (&str, &Arc<StageColumn>) {
    use crate::py::ResultColumnOrResultGroupColumn as R;
    match column {
        R::ResultColumn(c) => (&c.label, &c.read),
        R::ResultGroupColumn(c) => (&c.label, &c.read),
    }
}

/// py: `_project/project_sql_emission_verification.py:6152`
/// The rule one nested group of result body `body` breaks, if any: `column` carries the
/// projection's Collect column read at its position whole; its carriers are re-derived from
/// the plan's exports and the let's child order. Empty when the group corresponds.
pub fn _collect_group_problems(
    request: &PreparedEmission,
    body: &crate::_project::project_sql_emission_results::RowResultBody,
    column: &Arc<crate::_project::project_sql_emission_results::ResultGroupColumn>,
) -> Vec<&'static str> {
    collect_group_problems(request, body, column).unwrap_or_else(|_| vec!["collect_structure"])
}

fn collect_group_problems(
    request: &PreparedEmission,
    body: &crate::_project::project_sql_emission_results::RowResultBody,
    column: &Arc<crate::_project::project_sql_emission_results::ResultGroupColumn>,
) -> Check<Vec<&'static str>> {
    use crate::_project::project_sql_emission_ast::RowColumn;
    use crate::py::ResultColumnOrResultGroupColumn as R;
    use pietto_semantic::semantic::source_connectors::identifier_valid;
    let plan = request.plan().map_err(|_| "ValueError")?;
    let projection = &body.scan.body;
    let position = usize::try_from(column.ordinal).map_err(|_| "IndexError")?;
    let exports = &body.definition.original.exports;
    let ports = _result_ports(&plan)(
        &projection.block.project().r#ref,
        ProjectSQLResultPortRole::Projection,
    )?;
    let export = exports.get(position).ok_or("IndexError")?;
    let at: Vec<usize> = (ports.iter().enumerate())
        .filter(|(_, port)| {
            port.canonical
                .as_ref()
                .is_some_and(|c| Arc::ptr_eq(c, export))
        })
        .map(|(index, _)| index)
        .collect();
    let [source] = at.as_slice() else {
        return Ok(vec!["collect_group"]);
    };
    let source = *source;
    let projected = match projection.columns.get(source).ok_or("IndexError")? {
        RowColumn::Collect(c) => GroupColumn::Collect(c.clone()),
        RowColumn::ResultGroup(c) => GroupColumn::Result(c.clone()),
        _ => return Ok(vec!["collect_group"]),
    };
    let Some(group) = _original_collect(&projected) else {
        return Ok(vec!["collect_group"]);
    };
    let port = &ports[source];
    if projection.columns.len() != ports.len()
        || !projected.column().terminal.is(&port.r#ref)
        || !matches!(&column.projection_port, PortObject::Result(p) if Arc::ptr_eq(p, port))
        || !column
            .group
            .as_ref()
            .is_some_and(|g| Arc::ptr_eq(g, &group))
        || column.expression.is_some()
        || !matches!(&column.export, PortObject::Port(p) if Arc::ptr_eq(p, export))
        || !matches!(body.columns.get(position).ok_or("IndexError")?,
            R::ResultGroupColumn(at) if Arc::ptr_eq(at, column))
    {
        return Ok(vec!["collect_group"]);
    }
    let children = &(plan.bindings.definitions.iter().rev())
        .find(|item| Arc::ptr_eq(&item.r#ref, &group.collect.producer))
        .ok_or("KeyError")?
        .exports;
    let labels = |r#final: bool, index: usize| -> Check<Vec<String>> {
        Ok(if r#final {
            std::iter::once(
                exports
                    .get(index)
                    .ok_or("IndexError")?
                    .identity
                    .name
                    .clone(),
            )
            .chain(children.iter().map(|port| port.identity.name.clone()))
            .collect()
        } else {
            std::iter::once(format!("c{index}"))
                .chain((0..children.len()).map(|j| format!("c{index}_{j}")))
                .collect()
        })
    };
    let reads = labels(projection.r#final, source)?;
    let mut read = (**projected.column()).clone();
    read.position = column.ordinal;
    read.name = reads[0].clone();
    read.scope = column.read.scope.clone();
    if !_same_group_read(&column.read, &read) {
        return Ok(vec!["collect_group"]);
    }
    let written = labels(body.r#final, position)?;
    let subjects: Vec<&Arc<Ref>> = std::iter::once(&export.r#ref)
        .chain(children.iter().map(|port| &port.r#ref))
        .collect();
    if column.carriers.len() != reads.len()
        || (column
            .carriers
            .iter()
            .zip(reads.iter().zip(&written).zip(&subjects)))
        .any(
            |((read, label, subject), ((want_read, want_label), want_subject))| {
                read != want_read || label != want_label || !subject.is(want_subject)
            },
        )
    {
        return Ok(vec!["collect_group"]);
    }
    if (written.iter()).any(|label| !identifier_valid(label, &request.family, body.r#final, false))
    {
        return Ok(vec!["collect_label"]);
    }
    Ok(Vec::new())
}

/// py: `_project/project_sql_emission_verification.py:6239`
/// Every rule one Unnest JOIN body breaks, in a fixed order; empty when the body corresponds.
/// `unnest` is the plan's own Unnest record, given by the caller. An exception Python catches
/// reads as the one issue `unnest_structure`. (shortcut: a missing child realization compares
/// unequal where Python may raise; the only caller reads truthiness, so both fail it.)
pub fn _unnest_problems(
    request: &PreparedEmission,
    unit: &JoinBody,
    unnest: &Arc<ProjectSQLUnnest>,
) -> Vec<&'static str> {
    unnest_problems(request, unit, unnest).unwrap_or_else(|_| vec!["unnest_structure"])
}

fn unnest_problems(
    request: &PreparedEmission,
    unit: &JoinBody,
    unnest: &Arc<ProjectSQLUnnest>,
) -> Check<Vec<&'static str>> {
    use crate::_project::project_sql_emission_joins as joining;
    use crate::_project::project_sql_emission_unnest as unnesting;
    use pietto_plan::_project::project_sql_plan_joins::ProjectSQLJoinPortKind as PortKind;
    let plan = request.plan().map_err(|_| "ValueError")?;
    let mut issues = Vec::new();
    if request.family != "postgres" {
        issues.push("unnest_target");
    }
    let joins: Vec<_> = (plan.joins.iter())
        .filter(|join| Arc::ptr_eq(&join.r#ref, &unnest.join))
        .collect();
    if joins.len() != 1
        || !Arc::ptr_eq(&unit.join, joins[0])
        || !unnesting::KINDS.contains(&unit.join.kind)
        || unit.join.rows != joining::EXPECTED_ROWS(unit.join.kind)
        || unit.membership.is_some()
    {
        issues.push("unnest_join");
        return Ok(issues);
    }
    let join = joins[0];
    let inputs: IndexMap<&Arc<Ref>, &Arc<ProjectSQLJoinInput>> = plan
        .join_inputs
        .iter()
        .map(|item| (&item.r#ref, item))
        .collect();
    let ports: IndexMap<&Arc<Ref>, &Arc<ProjectSQLJoinPort>> = plan
        .join_ports
        .iter()
        .map(|item| (&item.r#ref, item))
        .collect();
    let port_at = |reference: &Arc<Ref>| ports.get(reference).copied().ok_or("KeyError");
    let (left, right) = (&unit.inputs.0, &unit.inputs.1);
    let rows_from = match &right.producer {
        Producer::Unnest(rows_from) if rows_from.unnest.is(unnest) => Some(rows_from),
        _ => None,
    };
    let Some(rows_from) = rows_from.filter(|_| {
        Arc::ptr_eq(&join.inputs.0, &left.original.r#ref)
            && Arc::ptr_eq(&join.inputs.1, &right.original.r#ref)
            && Arc::ptr_eq(&right.original.r#ref, &unnest.input)
            && inputs
                .get(&unnest.input)
                .is_some_and(|item| Arc::ptr_eq(item, &right.original))
            && right.original.ordinal == 1
    }) else {
        issues.push("unnest_input");
        return Ok(issues);
    };
    // The arrays are qualified by the JOIN's own left input alone.
    if !Arc::ptr_eq(&rows_from.scope, &left.symbol) {
        issues.push("unnest_scope");
    }
    let producer = &left.producer;
    let at: Vec<usize> = (left.ports.iter().enumerate())
        .filter(|(_, port)| port.is(&unnest.source))
        .map(|(i, _)| i)
        .collect();
    let source = ports.get(&unnest.source).copied();
    let read = match at.as_slice() {
        [position] => Some(left.columns.get(*position).ok_or("IndexError")?),
        _ => None,
    };
    let read = match read {
        Some(ReadColumn::NestedRead(read)) => Some(read),
        _ => None,
    };
    let collected = read.and_then(|read| _original_collect(&read.group));
    let (Some(source), Some(read), Some(collected), [position]) =
        (source, read, collected, at.as_slice())
    else {
        issues.push("unnest_source");
        return Ok(issues);
    };
    let position = *position;
    if source.kind != PortKind::Match
        || !(source.input.as_ref()).is_some_and(|input| Arc::ptr_eq(input, &left.original.r#ref))
        || read.position != position as i64
        || !is_join_port(&read.port, source)
        || !(read.scope.as_ref()).is_some_and(|scope| Arc::ptr_eq(scope, &left.symbol))
        || !producer_group_at(producer, position)?
            .is_some_and(|group| same_group(&group, &read.group))
        || !Arc::ptr_eq(&collected.collect.r#ref, &unnest.collect)
    {
        issues.push("unnest_source");
        return Ok(issues);
    }
    let Producer::Unit(producer) = producer else {
        return Err("AttributeError");
    };
    let width = collected.lateral.arrays.len();
    // Exactly one group's arrays, in child order: the producer's header names them after the
    // group's count column, c<i>_<j>.
    let header = producer.cte_columns().len() == unit_len(producer);
    let name = if header {
        Some(
            producer
                .cte_columns()
                .get(position)
                .ok_or("IndexError")?
                .name
                .clone(),
        )
    } else {
        None
    };
    let expected: Vec<String> = (0..width)
        .map(|j| format!("{}_{j}", name.as_deref().unwrap_or("None")))
        .collect();
    if !header
        || Some(&read.count) != name.as_ref()
        || read.arrays != expected
        || rows_from.arrays != expected
    {
        issues.push("unnest_arrays");
    }
    let elements = &rows_from.columns;
    let columns_ok = (|| -> Check<bool> {
        if width == 0
            || elements.len() != width
            || right.columns.len() != width
            || right.ports.len() != width
        {
            return Ok(false);
        }
        let bindings = &right.r#use.as_ref().ok_or("AttributeError")?.bindings;
        if bindings.len() != width {
            return Ok(false);
        }
        for (j, element) in elements.iter().enumerate() {
            if element.position != j as i64
                || element.column.position != j as i64
                || element.column.name != format!("c{j}")
                || !element
                    .column
                    .terminal
                    .is(terminal_ref(&bindings[j].terminal))
            {
                return Ok(false);
            }
            let ReadColumn::StageColumn(column) = &right.columns[j] else {
                return Err("AttributeError");
            };
            if column.name != format!("c{j}")
                || column.terminal != element.column.terminal
                || !(column.scope.as_ref()).is_some_and(|scope| Arc::ptr_eq(scope, &right.symbol))
            {
                return Ok(false);
            }
        }
        Ok(true)
    })()?;
    if !columns_ok {
        issues.push("unnest_columns");
        return Ok(issues);
    }
    // Each element keeps its child terminal's realization (its JOIN output gains NULL only by
    // the JOIN kind). The right input reads it as any JOIN input reads its producer: by the
    // pre-match port law, which keeps no binding mark or deferred obligation.
    let Producer::Unit(target) = &collected.lateral.target.producer else {
        return Err("AttributeError");
    };
    let children = (0..unit_len(target))
        .map(|i| Ok(unit_column_at(target, i)?.realization.clone()))
        .collect::<Check<Vec<_>>>()?;
    let same = |actual: Option<&Arc<Realization>>, expected: Option<&Arc<Realization>>| match (
        actual, expected,
    ) {
        (Some(a), Some(b)) => _same_realization(a, b),
        _ => false,
    };
    let mut realized = children.len() == width && read.children.len() == width;
    if realized {
        for (j, (element, child)) in elements.iter().zip(&children).enumerate() {
            let pre_match = || -> Check<bool> {
                let ReadColumn::StageColumn(column) = &right.columns[j] else {
                    return Err("AttributeError");
                };
                let expected = joining::port_realization(
                    port_at(right.ports[j].project_ref())?,
                    &element.column,
                    false,
                    false,
                );
                Ok(expected.is_ok_and(|e| same(column.realization.as_ref(), Some(&e))))
            };
            if !same(element.column.realization.as_ref(), child.as_ref())
                || !pre_match()?
                || !same(read.children[j].as_ref(), child.as_ref())
            {
                realized = false;
                break;
            }
        }
    }
    if !realized {
        issues.push("unnest_realization");
    }
    let split = left.ports.len();
    let tail = join.outputs.get(split..).unwrap_or(&[]);
    let mut outputs_ok = unnest.outputs.len() == tail.len()
        && unnest
            .outputs
            .iter()
            .zip(tail)
            .all(|(a, b)| Arc::ptr_eq(a, b));
    if outputs_ok {
        for (j, output) in unnest.outputs.iter().enumerate() {
            let port = port_at(output)?;
            if port.kind != PortKind::Output
                || !Arc::ptr_eq(
                    &port.source,
                    right.ports.get(j).ok_or("IndexError")?.project_ref(),
                )
            {
                outputs_ok = false;
                break;
            }
        }
    }
    if !outputs_ok {
        issues.push("unnest_outputs");
    }
    // Only unused nested groups are withheld; selected or later-read groups retain their
    // whole count/array carrier.
    let mut nested_positions = HashSet::new();
    let mut carried = HashSet::new();
    for i in 0..split {
        let Some(group) = unit_group_at(producer, i)?.and_then(|g| nested::original_group(&g))
        else {
            continue;
        };
        nested_positions.insert(i);
        let mut keep = reads_past_projection(&plan, join);
        if !keep {
            for value in &plan.all_exports {
                if port_collects(&plan, value, &group.collect.r#ref).map_err(|_| "ValueError")?
                    && (plan.exports.contains(value) || Arc::ptr_eq(&value.owner, &join.definition))
                {
                    keep = true;
                    break;
                }
            }
        }
        if keep {
            carried.insert(i);
        }
    }
    let withheld: HashSet<usize> = nested_positions.difference(&carried).copied().collect();
    let published: Vec<&JoinOutput> = (unit.columns.iter())
        .filter(|column| !matches!(column, JoinOutput::Withheld(_)))
        .collect();
    let mut withheld_ok =
        unit.columns.len() == join.outputs.len() && join.outputs.len() == split + width;
    if withheld_ok {
        for (i, column) in unit.columns.iter().enumerate() {
            let is_withheld = matches!(column, JoinOutput::Withheld(_));
            let typed = match column {
                JoinOutput::Withheld(_) => true,
                JoinOutput::Group(c) => carried.contains(&i) && c.label == format!("c{i}"),
                JoinOutput::Column(c) => !carried.contains(&i) && c.label == format!("c{i}"),
            };
            if is_withheld != withheld.contains(&i)
                || output_position(column) != i as i64
                || !output_port_is(column, port_at(&join.outputs[i])?)
                || !typed
            {
                withheld_ok = false;
                break;
            }
        }
    }
    withheld_ok = withheld_ok
        && unit.cte_columns.len() == published.len()
        && (unit.cte_columns.iter().zip(&published)).all(|(symbol, column)| {
            output_label(column).is_ok_and(|label| symbol.name == label)
                && symbol.binding.is(column.port_ref())
        });
    if !withheld_ok {
        issues.push("unnest_withheld");
    }
    Ok(issues)
}

/// py: `_project/project_sql_emission_verification.py:6428`
/// Independent stage schedule, scope, column and expression correspondence.
pub fn verify_row_query(
    ast: &Ast,
    request: &Arc<PreparedEmission>,
    query: &crate::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery,
    _guarded: Option<&dyn crate::ports::GuardPort>,
) -> bool {
    let _frame = crate::frames::enter("verify_row_query");
    // Python's `except (AttributeError, TypeError, ValueError, IndexError, KeyError)`; each of
    // its `return False` is an `Err` here too (nothing in between tells the two apart).
    _verify_row_query(ast, request, query, _guarded).is_ok()
}

/// `condition`, else Python's `return False` (an `Err`, like the exceptions it catches).
fn ensure(condition: bool, why: &'static str) -> Check<()> {
    if condition { Ok(()) } else { Err(why) }
}

/// `mapping.get(key, ())`.
fn listed<T>(items: Option<&Vec<T>>) -> &[T] {
    items.map_or(&[], Vec::as_slice)
}

/// `{key(item): [item, ...]}` in item order (Python's `setdefault(key, []).append(item)`).
fn group_by<T>(
    items: impl IntoIterator<Item = Arc<T>>,
    key: impl Fn(&T) -> &Arc<Ref>,
) -> HashMap<Arc<Ref>, Vec<Arc<T>>> {
    let mut result: HashMap<Arc<Ref>, Vec<Arc<T>>> = HashMap::new();
    for item in items {
        result.entry(key(&item).clone()).or_default().push(item);
    }
    result
}

/// A stage read as the verifier's readable scope value.
fn readable_of(column: &ReadColumn) -> Readable {
    match column {
        ReadColumn::StageColumn(c) => Readable::Column(c.clone()),
        ReadColumn::NestedRead(c) => Readable::Nested(c.clone()),
    }
}

/// Element-wise `is` of two port tuples.
fn ports_are(actual: &[PortObject], expected: &[PortObject]) -> bool {
    actual.len() == expected.len() && actual.iter().zip(expected).all(|(a, b)| same_port(a, b))
}

/// `origin is port` of a literal origin's port and a plan port.
fn origin_port_is(origin: &parameters::OriginPort, port: &PortObject) -> bool {
    use parameters::OriginPort as O;
    match (origin, port) {
        (O::ProjectSQLPort(a), PortObject::Port(b)) => Arc::ptr_eq(a, b),
        (O::ProjectSQLResultPort(a), PortObject::Result(b)) => Arc::ptr_eq(a, b),
        (O::ProjectSQLStagePort(a), PortObject::Stage(b)) => Arc::ptr_eq(a, b),
        _ => false,
    }
}

/// `(column.ordinal, column.export, column.label, column.symbol)` of one stage column.
fn column_head(
    column: &crate::_project::project_sql_emission_ast::RowColumn,
) -> (i64, PortObject, &str, &Arc<SQLSymbol>) {
    use crate::_project::project_sql_emission_ast::RowColumn as C;
    match column {
        C::Carry(c) => (c.ordinal, c.export.clone(), &c.label, &c.symbol),
        C::Value(c) => (c.ordinal, c.export.clone(), &c.label, &c.symbol),
        C::AggregateKey(c) => (
            c.ordinal,
            PortObject::Stage(c.export.project().clone()),
            &c.label,
            &c.symbol,
        ),
        C::AggregateValue(c) => (
            c.ordinal,
            PortObject::Stage(c.export.project().clone()),
            &c.label,
            &c.symbol,
        ),
        C::AggregateProjection(c) => (
            c.ordinal,
            PortObject::Port(c.export.clone()),
            &c.label,
            &c.symbol,
        ),
        C::Window(c) => (
            c.ordinal,
            PortObject::Stage(c.export.project().clone()),
            &c.label,
            &c.symbol,
        ),
        C::WindowProjection(c) => (
            c.ordinal,
            PortObject::Port(c.export.clone()),
            &c.label,
            &c.symbol,
        ),
        C::Collect(c) => (c.ordinal, c.export.clone(), &c.label, &c.symbol),
        C::ResultGroup(c) => (c.ordinal, c.export.clone(), &c.label, &c.symbol),
    }
}

/// One plan item a stage column realizes (`verify_stage`'s `items`).
#[derive(Clone)]
enum StageItem {
    Projection(Arc<pietto_plan::_project::project_sql_plan::ProjectSQLProjection>),
    AggregateProjection(
        Arc<pietto_plan::_project::project_sql_plan_aggregation::ProjectSQLAggregateProjection>,
    ),
    WindowProjection(
        Arc<pietto_plan::_project::project_sql_plan_windows::ProjectSQLWindowProjection>,
    ),
    Collect(Arc<pietto_plan::_project::project_sql_plan_nested::ProjectSQLCollect>),
    Let(Arc<pietto_plan::_project::project_sql_plan_expressions::ProjectSQLLetValue>),
    Window(Arc<pietto_plan::_project::project_sql_plan_windows::ProjectSQLWindow>),
}
impl StageItem {
    /// `item.expression` (AttributeError for an item without one).
    fn expression(&self) -> Check<&Arc<Ref>> {
        match self {
            Self::Projection(p) => Ok(&p.expression),
            Self::Let(l) => Ok(&l.expression),
            _ => Err("AttributeError"),
        }
    }
    /// `isinstance(getattr(item.site, "evidence", None), ProjectAggregateCompositionResultFact)`.
    fn composition_site(&self) -> bool {
        use pietto_plan::_project::project_sql_plan_aggregation::Evidence as A;
        use pietto_plan::_project::project_sql_plan_expressions::ProjectSQLScalarEvidence as S;
        use pietto_plan::py::ProjectSQLExpressionSiteOrProjectSQLJoinedSite as L;
        use pietto_plan::py::ProjectSQLExpressionSiteOrProjectSQLJoinedSiteEtce96421 as P;
        let scalar = |e: &S| matches!(e, S::Evidence(A::ProjectAggregateCompositionResultFact(_)));
        match self {
            Self::Projection(p) => match &p.site {
                P::ProjectSQLExpressionSite(s) => scalar(&s.evidence),
                P::ProjectSQLAggregateSite(s) => {
                    matches!(s.evidence, A::ProjectAggregateCompositionResultFact(_))
                }
                P::ProjectSQLJoinedSite(_) => false,
            },
            Self::Let(l) => {
                matches!(&l.site, L::ProjectSQLExpressionSite(s) if scalar(&s.evidence))
            }
            _ => false,
        }
    }
}

/// The pre-planned unit at one position (`verify_row_query`'s `expected` index).
enum Expected {
    Join(Arc<ProjectSQLJoin>),
    Values(Arc<ProjectSQLValuesBody>),
    Set(Arc<ProjectSQLSetBody>),
    Stage(
        Arc<pietto_plan::_project::project_sql_plan::ProjectSQLSelectBlock>,
        i64,
    ),
    Result(Vec<Arc<pietto_plan::_project::project_sql_plan_results::ProjectSQLResultBoundary>>),
}

type DefinitionBlocks = (
    Arc<scopes::ScopeDefinition>,
    Vec<Arc<pietto_plan::_project::project_sql_plan::ProjectSQLSelectBlock>>,
);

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

type Produced = IndexMap<Arc<Ref>, Unit>;
type ByJoin = IndexMap<Arc<Ref>, Arc<JoinBody>>;

fn _verify_row_query(
    ast: &Ast,
    request: &Arc<PreparedEmission>,
    query: &crate::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery,
    guarded: Option<&dyn crate::ports::GuardPort>,
) -> Check<()> {
    #[cfg(feature = "forge-hooks")]
    let _caller = pietto_project_core::_project::forge_hooks::frame(
        "project_sql_emission_verification.verify_row_query",
    );
    use crate::_project::project_sql_emission_ast::{
        admitted_row_shape, definition_blocks, projection_chain_shape,
    };
    use crate::_project::project_sql_emission_joins as joining;
    use crate::_project::project_sql_emission_results as resulting;
    use crate::_project::project_sql_emission_sets as setting;
    use crate::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery as Q;
    let plan = request.plan().map_err(|_| "ValueError")?;
    let joined = !plan.joins.is_empty();
    let (query_request, units, bodies, query_nodes) = match query {
        Q::SQLRowQuery(q) => (&q.request, q.bodies.as_slice(), q.bodies.clone(), q.nodes),
        Q::SQLJoinQuery(q) => (&q.request, q.units.as_slice(), q.bodies(), q.nodes),
        Q::SQLSelect(_) | Q::CompiledSQLQuery(_) => return Err("query type"),
    };
    ensure(
        prepared_current(ast, request).map_err(|_| "ValueError")?
            && Arc::ptr_eq(query_request, request)
            && matches!(query, Q::SQLJoinQuery(_))
                == (joined || !plan.set_bodies.is_empty() || !plan.values_bodies.is_empty())
            && (if joined {
                joining::admitted_join_shape(
                    ast,
                    &plan,
                    &request.family,
                    &rows::nullsafe_join_calls(ast, request),
                )
            } else {
                admitted_row_shape(ast, &plan)
            })
            && !(joined && admitted_row_shape(ast, &plan))
            && !projection_chain_shape(ast, &plan)
            && _structural_blockers(ast, request, guarded)?.is_empty(),
        "row query shape",
    )?;
    let children = _operand_children(&plan)?;
    let inline: HashSet<*const Ref> = plan
        .captures
        .iter()
        .map(|c| Arc::as_ptr(&c.inner))
        .collect();
    let join_groups = if joined {
        joining::joined_definitions(&plan)
    } else {
        IndexMap::new()
    };
    let result_groups = resulting::boundaries_by_definition(&plan);
    let set_groups = setting::bodies_by_definition(&plan);
    let values_groups: HashMap<Arc<Ref>, Arc<ProjectSQLValuesBody>> = (plan.values_bodies.iter())
        .map(|b| (b.definition.clone(), b.clone()))
        .collect();
    let mut expected: Vec<(Arc<scopes::ScopeDefinition>, Expected)> = Vec::new();
    // A capturing let is verified inline, at its outer body's single read.
    let mut inline_blocks = HashMap::new();
    for (definition, blocks) in definition_blocks(request) {
        let key = definition.original.r#ref.clone();
        if inline.contains(&Arc::as_ptr(&key)) {
            inline_blocks.insert(key, (definition, blocks));
            continue;
        }
        let joins = listed(join_groups.get(&key));
        if let Some(body) = values_groups.get(&key) {
            ensure(blocks.is_empty() && joins.is_empty(), "values definition")?;
            expected.push((definition, Expected::Values(body.clone())));
            continue;
        }
        if let Some(body) = set_groups.get(&key) {
            ensure(blocks.is_empty() && joins.is_empty(), "set definition")?;
            expected.push((definition, Expected::Set(body.clone())));
            continue;
        }
        for join in joins {
            expected.push((definition.clone(), Expected::Join(join.clone())));
        }
        for (index, block) in blocks.iter().enumerate() {
            expected.push((
                definition.clone(),
                Expected::Stage(block.clone(), index as i64),
            ));
        }
        let boundaries = listed(result_groups.get(&key));
        if !boundaries.is_empty() {
            // The result body follows the visible projection of its own definition and is that
            // definition's terminal producer.
            expected.push((definition, Expected::Result(boundaries.to_vec())));
        }
    }
    ensure(expected.len() == units.len(), "unit count")?;
    let mut sorted_keys = plan.group_keys.clone();
    sorted_keys.sort_by_key(|item| item.position);
    let mut sorted_values = plan.aggregates.clone();
    sorted_values.sort_by_key(|item| item.position);
    let check = RowCheck {
        ast,
        request,
        join: JoinContext {
            inputs: (plan.join_inputs.iter())
                .map(|i| (i.r#ref.clone(), i.clone()))
                .collect(),
            ports: (plan.join_ports.iter())
                .map(|p| (p.r#ref.clone(), p.clone()))
                .collect(),
            equalities: (plan.relationship_matches.iter())
                .map(|m| (m.r#ref.clone(), m.clone()))
                .collect(),
            uses_by_ref: (request.layout.uses.iter())
                .map(|u| (u.original.r#ref.clone(), u.clone()))
                .collect(),
            source_refs: (plan.sources.iter())
                .map(|s| (s.r#ref.clone(), s.clone()))
                .collect(),
            children: &children,
        },
        lets: (plan.let_values.iter())
            .map(|v| (let_block(v).clone(), v.clone()))
            .collect(),
        filters: (plan.filters.iter())
            .map(|f| (filter_block(f).clone(), f.clone()))
            .collect(),
        projections: group_by(plan.projections.iter().cloned(), |p| &p.block),
        stages: grouping::aggregated_definitions(&plan),
        aggregate_keys: group_by(sorted_keys, |k| &k.aggregation),
        aggregate_values: group_by(sorted_values, |v| &v.aggregation),
        aggregate_projections: group_by(plan.aggregate_projections.iter().cloned(), |p| &p.block),
        window_projections: group_by(plan.window_projections.iter().cloned(), |p| &p.block),
        window_blocks: windowing::windowed_blocks(&plan),
        uses_by_consumer: (request.layout.uses.iter())
            .map(|u| (u.consumer.original.r#ref.clone(), u.clone()))
            .collect(),
        join_groups,
        tails: (plan.join_tails.iter())
            .map(|t| (t.definition.clone(), t.clone()))
            .collect(),
        result_groups,
        stage_ports: (plan.stage_ports.iter())
            .map(|p| (p.r#ref.clone(), p.clone()))
            .collect(),
        inline,
        inline_blocks,
        plan: plan.clone(),
    };
    let mut state = State::default();
    let mut produced = Produced::new();
    let mut by_join = ByJoin::new();
    for (position, ((definition, item), unit)) in expected.iter().zip(units).enumerate() {
        let at = position as i64;
        let last = position + 1 == units.len();
        let key = definition.original.r#ref.clone();
        match item {
            Expected::Join(join) => {
                let mut lateral = |original: &Arc<ProjectSQLJoinInput>,
                                   left: &Arc<JoinInput>,
                                   terminal: &Producer,
                                   state: &mut State| {
                    check.verify_lateral(original, left, terminal, &produced, &by_join, state)
                };
                _verify_join_unit(
                    ast,
                    request,
                    unit,
                    join,
                    at,
                    &check.join,
                    &produced,
                    &by_join,
                    &mut lateral,
                    &mut state,
                )?;
                let Unit::Join(body) = unit else {
                    return Err("join unit identity");
                };
                by_join.insert(join.r#ref.clone(), body.clone());
            }
            Expected::Values(body) => {
                _verify_values_unit(ast, request, unit, definition, body, at, last, &mut state)?;
                produced.insert(key, unit.clone());
            }
            Expected::Set(body) => {
                _verify_set_unit(
                    request, unit, definition, body, at, &produced, last, &mut state,
                )?;
                produced.insert(key, unit.clone());
            }
            Expected::Result(boundaries) => {
                // `units[position - 1]` (the last unit at 0, as Python indexes).
                let previous = &units[position.checked_sub(1).unwrap_or(units.len() - 1)];
                _verify_result_body(
                    ast,
                    request,
                    unit,
                    definition,
                    boundaries,
                    at,
                    Some(previous),
                    last,
                    &mut state,
                    false,
                )?;
                produced.insert(key, unit.clone());
            }
            Expected::Stage(block, index) => {
                let predecessor = position.checked_sub(1).map(|p| &units[p]);
                check.verify_stage(
                    definition,
                    block,
                    *index,
                    unit,
                    at,
                    predecessor,
                    last,
                    None,
                    &produced,
                    &by_join,
                    &mut state,
                )?;
                if block.kind.value() == "projection" {
                    produced.insert(key, unit.clone());
                }
            }
        }
    }
    let symbols: HashSet<*const SQLSymbol> = state.symbols.iter().map(Arc::as_ptr).collect();
    // Each operand and column keeps its checked multiplicity above; a shared DAG node can be
    // visited at several authored uses.
    let seen: HashSet<*const Ref> = (state.expressions.iter())
        .map(|e| Arc::as_ptr(e.r#ref()))
        .collect();
    let all: HashSet<*const Ref> = (plan.expressions.iter())
        .map(|e| Arc::as_ptr(e.r#ref()))
        .collect();
    let reads: HashSet<*const ProjectSQLExpressionBlockUse> =
        state.block_reads.iter().map(Arc::as_ptr).collect();
    let uses: HashSet<*const ProjectSQLExpressionBlockUse> =
        plan.expression_block_uses.iter().map(Arc::as_ptr).collect();
    ensure(
        symbols.len() == state.symbols.len()
            && seen.len() == plan.expressions.len()
            && seen == all
            && state.block_reads.len() == plan.expression_block_uses.len()
            && reads == uses
            && (request.verification.envelope.as_ref())
                .is_some_and(|envelope| Arc::ptr_eq(envelope, &plan.fixed_envelope))
            && request.verification.literal_policy == plan.literal_policy,
        "row query inventory",
    )?;
    let mut nodes = state.nodes;
    for body in &bodies {
        let width = unit_len(body) as i64;
        nodes += 3 + 2 * width + if body.r#final() { 0 } else { 2 + width };
    }
    ensure(
        nodes == query_nodes && nodes <= checked_limits(request)?.nodes,
        "node count",
    )
}

/// `item.site.block` of a let value.
fn let_block(
    item: &pietto_plan::_project::project_sql_plan_expressions::ProjectSQLLetValue,
) -> &Arc<Ref> {
    use pietto_plan::py::ProjectSQLExpressionSiteOrProjectSQLJoinedSite as S;
    match &item.site {
        S::ProjectSQLExpressionSite(s) => &s.block,
        S::ProjectSQLJoinedSite(s) => &s.block,
    }
}

/// `item.site.block` of a filter.
fn filter_block(
    item: &pietto_plan::_project::project_sql_plan_expressions::ProjectSQLFilter,
) -> &Arc<Ref> {
    use pietto_plan::py::ProjectSQLExpressionSiteOrProjectSQLJoinedSiteEtceee0e2 as S;
    match &item.site {
        S::ProjectSQLExpressionSite(s) => &s.block,
        S::ProjectSQLJoinedSite(s) => &s.block,
        S::ProjectSQLAggregateSite(s) => &s.block,
        S::ProjectSQLQualifySite(s) => &s.block,
    }
}

impl RowCheck<'_> {
    /// `verify_inline`: the capturing let a body reads, verified at that body's read; None
    /// outside the read's own block.
    fn verify_inline(
        &self,
        block_use: &Arc<ProjectSQLExpressionBlockUse>,
        block: &pietto_plan::_project::project_sql_plan::ProjectSQLSelectBlock,
        scan: &crate::_project::project_sql_emission_ast::Scan,
        columns: &crate::_project::project_sql_emission_ast::Available,
        body: &crate::_project::project_sql_emission_ast::RowBody,
        produced: &Produced,
        by_join: &ByJoin,
        state: &mut State,
    ) -> Check<Option<Arc<_BlockScope>>> {
        use crate::_project::project_sql_emission_ast::RowColumn;
        use pietto_qbir::py::ProjectIRExpressionBlockUseOrProjectIRJoinInputCorrespondence as R;
        let local: Vec<&Arc<ProjectSQLCapture>> = (self.plan.captures.iter())
            .filter(|capture| {
                matches!(&capture.edge.checkpoint.read, R::ProjectIRExpressionBlockUse(read)
                    if Arc::ptr_eq(read, &block_use.edge))
            })
            .collect();
        ensure(
            !local.is_empty() && self.inline_blocks.contains_key(&block_use.producer),
            "inline read",
        )?;
        if !Arc::ptr_eq(&local[0].block, &block.r#ref) {
            return Ok(None);
        }
        let mut images = Readables::new();
        for capture in &local {
            let reads: Option<Vec<Readable>> = (capture.ports.iter())
                .map(|port| columns.get(port).map(readable_of))
                .collect();
            let Some(reads) = reads.filter(|_| Arc::ptr_eq(&capture.block, &block.r#ref)) else {
                return Err("capture read");
            };
            let image = _CaptureImage {
                capture: (*capture).clone(),
                alias: scan.symbol().clone(),
                reads,
            };
            images.insert(
                ReadKey::of(&capture.r#ref),
                Readable::Capture(Arc::new(image)),
            );
        }
        let values = (body.columns.iter())
            .filter_map(|column| match column {
                RowColumn::Value(column) => Some(&column.value),
                _ => None,
            })
            .chain(body.predicate.as_ref().map(|predicate| &predicate.value));
        let mut reads: Vec<&Producer> = Vec::new();
        let mut nodes = Vec::new();
        for value in values {
            nodes.extend(rows::value_nodes(value));
        }
        for node in &nodes {
            if let RowValue::SQLBlockRead(read) = node
                && Arc::ptr_eq(&read.target.r#use, block_use)
            {
                reads.push(&read.target.producer);
            }
        }
        for lateral in &body.laterals {
            if Arc::ptr_eq(&lateral.target.r#use, block_use) {
                reads.push(&lateral.target.producer);
            }
        }
        let [terminal] = reads.as_slice() else {
            return Err("inline read count");
        };
        // D70.05: MySQL reads a capturing let's ORDER BY and LIMIT only LATERAL, never inside an
        // expression read.
        ensure(
            self.request.family == "postgres" || matches!(terminal, Producer::Unit(Unit::Row(_))),
            "inline terminal",
        )?;
        self.verify_inline_chain(
            &block_use.producer,
            terminal,
            &images,
            produced,
            by_join,
            state,
        )?;
        Ok(Some(Arc::new(_BlockScope {
            r#use: block_use.clone(),
            producer: (*terminal).clone(),
            source: None,
        })))
    }

    /// `verify_inline_chain`: a capturing let's inline bodies ending in `terminal`, whatever
    /// reads it: its stage bodies, innermost first, then the result body of its ORDER BY and
    /// LIMIT, if it has them, over its projection.
    fn verify_inline_chain(
        &self,
        r#let: &Arc<Ref>,
        terminal: &Producer,
        images: &Readables,
        produced: &Produced,
        by_join: &ByJoin,
        state: &mut State,
    ) -> Check<()> {
        // A source or Unnest terminal is no inline body: the chain check below fails.
        let Producer::Unit(terminal) = terminal else {
            return Err("inline chain");
        };
        let mut chain = vec![terminal.clone()];
        while let Some(last) = chain.last()
            && _inline_body(last)
            && let Some(inner) = _inline_reads(last)
        {
            chain.push(Unit::Row(inner));
        }
        chain.reverse();
        let (definition, blocks) = self.inline_blocks.get(r#let).ok_or("KeyError")?;
        let boundaries = listed(self.result_groups.get(&definition.original.r#ref));
        ensure(
            chain.len() == blocks.len() + usize::from(!boundaries.is_empty())
                && chain.iter().all(_inline_body),
            "inline chain",
        )?;
        let mut previous = None;
        for (index, (block, body)) in blocks.iter().zip(&chain).enumerate() {
            self.verify_stage(
                definition,
                block,
                index as i64,
                body,
                -1,
                previous,
                false,
                Some(images),
                produced,
                by_join,
                state,
            )?;
            previous = Some(body);
        }
        if !boundaries.is_empty() {
            _verify_result_body(
                self.ast,
                self.request,
                chain.last().ok_or("IndexError")?,
                definition,
                boundaries,
                blocks.len() as i64,
                previous,
                false,
                state,
                true,
            )?;
        }
        Ok(())
    }

    /// `verify_lateral`: the capturing let a JOIN's right input executes LATERAL, verified over
    /// that JOIN's verified left input; None for any other input.
    fn verify_lateral(
        &self,
        original: &Arc<ProjectSQLJoinInput>,
        left: &Arc<JoinInput>,
        terminal: &Producer,
        produced: &Produced,
        by_join: &ByJoin,
        state: &mut State,
    ) -> Check<Option<Unit>> {
        let local: Vec<&Arc<ProjectSQLCapture>> = (self.plan.captures.iter())
            .filter(|c| Arc::ptr_eq(&c.read, &original.r#ref))
            .collect();
        if local.is_empty() {
            return Ok(None);
        }
        ensure(
            original.ordinal == 1
                && self.inline_blocks.contains_key(&local[0].inner)
                && local.iter().all(|c| Arc::ptr_eq(&c.block, &original.join)),
            "lateral capture",
        )?;
        let mut images = Readables::new();
        for capture in &local {
            let mut reads = Vec::new();
            for port in &capture.ports {
                let positions: Vec<usize> = (left.ports.iter().enumerate())
                    .filter(|(_, item)| item.is(port))
                    .map(|(i, _)| i)
                    .collect();
                let [position] = positions.as_slice() else {
                    return Err("lateral capture port");
                };
                reads.push(readable_of(
                    left.columns.get(*position).ok_or("IndexError")?,
                ));
            }
            let image = _CaptureImage {
                capture: (*capture).clone(),
                alias: left.symbol.clone(),
                reads,
            };
            images.insert(
                ReadKey::of(&capture.r#ref),
                Readable::Capture(Arc::new(image)),
            );
        }
        self.verify_inline_chain(&local[0].inner, terminal, &images, produced, by_join, state)?;
        let Producer::Unit(terminal) = terminal else {
            return Err("lateral inline chain");
        };
        Ok(Some(terminal.clone()))
    }

    /// `verify_stage`: one stage body; `captures` makes it an inline let's body. Python stores
    /// a top-level projection body in `produced`; the caller does that here.
    fn verify_stage(
        &self,
        definition: &Arc<scopes::ScopeDefinition>,
        block: &Arc<pietto_plan::_project::project_sql_plan::ProjectSQLSelectBlock>,
        index: i64,
        unit: &Unit,
        position: i64,
        predecessor: Option<&Unit>,
        r#final: bool,
        captures: Option<&Readables>,
        produced: &Produced,
        by_join: &ByJoin,
        state: &mut State,
    ) -> Check<()> {
        let _frame = crate::frames::enter("verify_stage");
        use crate::_project::project_sql_emission_ast::{RETENTION, RowColumn, Scan, ValueItem};
        use crate::_project::project_sql_emission_results::projection_terminals;
        use pietto_plan::_project::project_sql_plan_aggregation::satisfying_effects;
        use pietto_plan::_project::project_sql_plan_nested::{
            collect_limit, collect_of, collect_order,
        };
        use pietto_semantic::semantic::source_connectors::identifier_valid;
        let plan = &self.plan;
        let request = self.request;
        let family = request.family.as_str();
        let key = &definition.original.r#ref;
        let joined_definition = !listed(self.join_groups.get(key)).is_empty();
        let result_boundaries = listed(self.result_groups.get(key));
        let selected = Arc::ptr_eq(
            &definition.original.entry.owner(),
            &plan.scope.selected_owner,
        );
        let kind = block.kind.value();
        // A result body's scan is a RowResultUse; a JOIN, SET or VALUES unit has none.
        let Unit::Row(body) = unit else {
            return Err("stage body");
        };
        let laterals: Vec<_> = (body.columns.iter())
            .filter_map(|column| match column {
                RowColumn::Collect(column) => Some(&column.lateral),
                _ => None,
            })
            .collect();
        ensure(
            !matches!(body.scan, Scan::Result(_))
                && Arc::ptr_eq(&body.definition, definition)
                && body.block.is(block)
                && body.index == index
                && body.r#final == r#final
                && body.r#final == (kind == "projection" && selected && result_boundaries.is_empty())
                // One lateral per Collect column, in column order, and no other.
                && body.laterals.len() == laterals.len()
                && (body.laterals.iter().zip(&laterals)).all(|(a, b)| Arc::ptr_eq(a, b)),
            "stage identity",
        )?;
        let binding = self.uses_by_consumer.get(key);
        let scan = &body.scan;
        if index == 0 && joined_definition {
            let tail = self.tails.get(key);
            let last = (self.join_groups[key].last()).ok_or("IndexError")?;
            let (Some(tail), Scan::Join(scan)) = (tail, scan) else {
                return Err("join tail");
            };
            ensure(
                scan.tail.is(tail)
                    && Arc::ptr_eq(&tail.join, &last.r#ref)
                    && by_join
                        .get(&last.r#ref)
                        .is_some_and(|b| Arc::ptr_eq(b, &scan.body))
                    && scan.symbol.binding.is(&tail.r#ref)
                    && scan.symbol.name == format!("t{}", tail.r#ref.position),
                "join tail",
            )?;
        } else if index == 0 {
            let binding = binding.ok_or("stage binding")?;
            let r#use = binding.original.project();
            ensure(
                scan.symbol().name == format!("s{}", r#use.r#ref.position)
                    && scan.symbol().binding.is(&r#use.r#ref),
                "stage scan symbol",
            )?;
            if let Some(source) = self.join.source_refs.get(&r#use.producer) {
                let Scan::Source(scan) = scan else {
                    return Err("source scan");
                };
                ensure(
                    scan.source.is(source)
                        && Arc::ptr_eq(&scan.binding, binding)
                        && scan.r#use.is(r#use)
                        && request
                            .sources
                            .iter()
                            .any(|s| Arc::ptr_eq(s, &scan.realization))
                        && Arc::ptr_eq(&scan.realization.owner, &scan.source.source.owner()),
                    "source scan",
                )?;
            } else {
                let Scan::Named(scan) = scan else {
                    return Err("named scan");
                };
                ensure(
                    Arc::ptr_eq(&scan.binding, binding)
                        && scan.r#use.is(r#use)
                        && produced
                            .get(&r#use.producer)
                            .is_some_and(|p| *p == scan.body),
                    "named scan",
                )?;
            }
        } else {
            let Scan::Stage(scan) = scan else {
                return Err("stage scan");
            };
            ensure(
                scan.block.is(block)
                    && predecessor
                        .is_some_and(|p| matches!(p, Unit::Row(p) if Arc::ptr_eq(p, &scan.body)))
                    && Arc::ptr_eq(&scan.body.definition, definition)
                    && scan.symbol.binding.is(&block.r#ref)
                    && scan.symbol.name == format!("t{}", block.r#ref.position),
                "stage scan",
            )?;
        }
        state.symbols.push(scan.symbol().clone());
        for (slot, reference) in block.inputs.iter().enumerate() {
            let port = (self.stage_ports.get(reference))
                .filter(|port| Arc::ptr_eq(&port.block, &block.r#ref))
                .ok_or("stage input port")?;
            let source = if index == 0 && joined_definition {
                self.tails.get(key).and_then(|tail| tail.ports.get(slot))
            } else if index == 0 {
                (binding.and_then(|b| b.bindings.get(slot))).map(|link| &link.input_port.r#ref)
            } else if let Scan::Stage(scan) = scan {
                scan.body.block.exports.get(slot)
            } else {
                None
            };
            ensure(
                source.is_some_and(|source| Arc::ptr_eq(&port.source, source)),
                "stage input port",
            )?;
        }
        let reads = _row_reads(request, scan, block)?;
        // `zip(..., strict=True)`.
        ensure(reads.len() == block.inputs.len(), "ValueError")?;
        let mut all: IndexMap<Arc<Ref>, Option<Readable>> = IndexMap::new();
        for (reference, read) in block.inputs.iter().zip(reads) {
            all.insert(reference.clone(), read);
        }
        let missing: HashSet<*const Ref> = (all.iter())
            .filter(|(_, read)| read.is_none())
            .map(|(r, _)| Arc::as_ptr(r))
            .collect();
        if !missing.is_empty() {
            let Scan::Join(scan) = scan else {
                return Err("withheld input");
            };
            ensure(kind == "projection", "withheld input")?;
            let withheld: HashSet<*const Ref> = (block.inputs.iter().enumerate())
                .filter(|(position, _)| {
                    let port = scan.tail.ports.get(*position);
                    scan.body.columns.iter().any(|column| {
                        matches!(column, JoinOutput::Withheld(w)
                            if port.is_some_and(|port| Arc::ptr_eq(w.port.r#ref(), port)))
                    })
                })
                .map(|(_, reference)| Arc::as_ptr(reference))
                .collect();
            ensure(missing == withheld, "withheld input")?;
        }
        let mut columns = crate::_project::project_sql_emission_ast::Available::new();
        for (reference, read) in all {
            match read {
                Some(Readable::Column(c)) => columns.insert(reference, ReadColumn::StageColumn(c)),
                Some(Readable::Nested(c)) => columns.insert(reference, ReadColumn::NestedRead(c)),
                Some(_) => return Err("stage read"),
                None => None,
            };
        }
        let stage_reads = readables_of(&columns);
        let mut scopes = _block_scopes(
            request,
            definition,
            produced,
            &self.join.source_refs,
            &self.inline,
        )?;
        for block_use in &plan.expression_block_uses {
            if Arc::ptr_eq(&block_use.consumer, key)
                && self.inline.contains(&Arc::as_ptr(&block_use.producer))
                && let Some(scope) = self.verify_inline(
                    block_use, block, scan, &columns, body, produced, by_join, state,
                )?
            {
                scopes.insert(block_use.r#ref.clone(), scope);
            }
        }
        let mut readable = stage_reads.clone();
        readable.extend(
            scopes
                .iter()
                .map(|(r, scope)| (ReadKey::of(r), Readable::Block(scope.clone()))),
        );
        if let Some(captures) = captures {
            readable.extend(captures.iter().map(|(k, v)| (*k, v.clone())));
            // An inline body's own structure counts like any other body.
            state.nodes += 3 + 2 * body.columns.len() as i64;
        }
        let inline = captures.is_some();
        let stage = self.stages.get(key);
        ensure(
            (kind == "aggregate")
                == stage.is_some_and(|stage| Arc::ptr_eq(&block.r#ref, &stage.block)),
            "aggregate stage",
        )?;
        let reference_type = if joined_definition {
            rows::ReferenceNode::Joined
        } else {
            rows::ReferenceNode::Reference
        };
        let block_exports: Option<Vec<PortObject>> = (block.exports.iter())
            .map(|r| {
                self.stage_ports
                    .get(r)
                    .map(|p| PortObject::Stage(p.clone()))
            })
            .collect();
        if kind == "aggregate" {
            let stage = stage.ok_or("aggregate stage")?;
            _verify_aggregate_body(
                self.ast,
                request,
                body,
                block,
                stage,
                listed(self.aggregate_keys.get(&stage.r#ref)),
                listed(self.aggregate_values.get(&stage.r#ref)),
                &columns,
                self.join.children,
                state,
                reference_type,
            )?;
            ensure(
                block_exports.is_some_and(|e| ports_are(&body.terminals, &e)),
                "aggregate terminals",
            )?;
            return _verify_body_scope(unit, position, state, inline);
        }
        let projections = listed(self.projections.get(&block.r#ref));
        let aggregate_projections = listed(self.aggregate_projections.get(&block.r#ref));
        let window_projections = listed(self.window_projections.get(&block.r#ref));
        if kind == "projection"
            && let Some(stage) = stage
            && window_projections.is_empty()
            && projections.is_empty()
        {
            let terminals: Vec<scopes::Terminal> = if result_boundaries.is_empty() {
                definition.terminals.clone()
            } else {
                (projection_terminals(plan, &block.r#ref).into_iter())
                    .map(scopes::Terminal::ProjectSQLResultPort)
                    .collect()
            };
            _verify_aggregate_projection(
                request,
                body,
                block,
                stage,
                aggregate_projections,
                &columns,
                state,
                Some(terminals.as_slice()),
            )?;
            ensure(body.predicate.is_none(), "aggregate projection predicate")?;
            // Python also stores an inline let's body in `produced`; nothing reads an inline let
            // there (`_block_scopes` skips it and it has no named read).
            return _verify_body_scope(unit, position, state, inline);
        }
        // Mixed projections retain every aggregate, scalar and window output claim before
        // resolving the visible export order.
        ensure(
            body.aggregation.is_none()
                && (aggregate_projections.is_empty()
                    || !window_projections.is_empty()
                    || !projections.is_empty()),
            "mixed projection",
        )?;
        let windows = listed(self.window_blocks.get(&block.r#ref));
        ensure(kind != "window" || !windows.is_empty(), "window stage")?;
        let carries = if kind == "projection" {
            0
        } else {
            block.inputs.len()
        };
        let mut items: Vec<StageItem> = Vec::new();
        if kind == "projection" {
            let mut claims: HashMap<*const Ref, StageItem> = HashMap::new();
            for entry in projections {
                claims.insert(
                    Arc::as_ptr(&entry.export),
                    StageItem::Projection(entry.clone()),
                );
            }
            let mut claim = |export: &Arc<Ref>, item: StageItem| {
                ensure(
                    claims.insert(Arc::as_ptr(export), item).is_none(),
                    "claimed export",
                )
            };
            for entry in aggregate_projections {
                claim(&entry.export, StageItem::AggregateProjection(entry.clone()))?;
            }
            for entry in window_projections {
                claim(&entry.export, StageItem::WindowProjection(entry.clone()))?;
            }
            for entry in plan
                .collects
                .iter()
                .filter(|e| Arc::ptr_eq(&e.block, &block.r#ref))
            {
                claim(&entry.export, StageItem::Collect(entry.clone()))?;
            }
            items = (definition.original.exports.iter())
                .map(|export| claims.get(&Arc::as_ptr(&export.r#ref)).cloned())
                .collect::<Option<_>>()
                .ok_or("unclaimed export")?;
        } else if kind == "let" {
            items.push(StageItem::Let(
                self.lets.get(&block.r#ref).ok_or("KeyError")?.clone(),
            ));
        }
        if kind == "window" {
            items = windows.iter().cloned().map(StageItem::Window).collect();
            // Each generated WINDOW definition is its own emitted structure.
            state.nodes += body
                .window
                .as_ref()
                .map_or(0, |w| w.definitions.len() as i64);
        }
        let projection_ports = (kind == "projection" && !result_boundaries.is_empty())
            .then(|| projection_terminals(plan, &block.r#ref));
        let visible = definition.original.exports.len();
        let helper_width = projection_ports
            .as_ref()
            .map_or(0, |p| p.len() as i64 - visible as i64);
        ensure(
            body.columns.len() as i64 == (carries + items.len()) as i64 + helper_width,
            "stage width",
        )?;
        let block_exports = if kind == "projection" {
            Vec::new()
        } else {
            block_exports.ok_or("stage export")?
        };
        let terminals: Vec<PortObject> = if kind == "projection" {
            (definition.original.exports.iter())
                .map(|p| PortObject::Port(p.clone()))
                .collect()
        } else {
            block_exports.clone()
        };
        let mut helpers: &[Arc<ProjectSQLResultPort>] = &[];
        if let Some(projection_ports) = &projection_ports {
            let ports: Vec<PortObject> = projection_ports
                .iter()
                .map(|p| PortObject::Result(p.clone()))
                .collect();
            ensure(
                ports_are(&body.terminals, &ports)
                    && projection_ports.len() >= visible
                    && (projection_ports[..visible]
                        .iter()
                        .zip(&definition.original.exports))
                    .all(|(port, export)| {
                        port.canonical
                            .as_ref()
                            .is_some_and(|c| Arc::ptr_eq(c, export))
                    })
                    && body.columns.len() == projection_ports.len(),
                "projection terminals",
            )?;
            helpers = &projection_ports[visible..];
        } else {
            let expected: Vec<PortObject> = if kind == "projection" {
                definition.terminals.iter().map(terminal_port).collect()
            } else {
                block_exports
            };
            ensure(ports_are(&body.terminals, &expected), "stage terminals")?;
        }
        for (ordinal, column) in body.columns.iter().enumerate() {
            let at = ordinal as i64;
            if ordinal >= terminals.len() && !helpers.is_empty() {
                let helper = helpers.get(ordinal - terminals.len()).ok_or("IndexError")?;
                ensure(
                    !body.r#final && _verify_helper_carry(column, at, helper, &stage_reads),
                    "helper carry",
                )?;
                state.symbols.push(column_head(column).3.clone());
                continue;
            }
            let export = terminals.get(ordinal).ok_or("IndexError")?;
            let label = if body.r#final {
                export.name().to_owned()
            } else {
                format!("c{ordinal}")
            };
            let (column_ordinal, column_export, column_label, symbol) = column_head(column);
            ensure(
                column_ordinal == at
                    && same_port(&column_export, export)
                    && column_label == label
                    && symbol.position == at + 1
                    && symbol.binding.is(export.r#ref())
                    && symbol.name == label
                    && identifier_valid(&label, family, body.r#final, false),
                "stage column",
            )?;
            state.symbols.push(symbol.clone());
            if ordinal < carries {
                let input = &block.inputs[ordinal];
                let PortObject::Stage(stage_export) = export else {
                    return Err("AttributeError");
                };
                match columns.get(input).ok_or("KeyError")? {
                    ReadColumn::NestedRead(read) => {
                        ensure(
                            Arc::ptr_eq(&stage_export.source, input)
                                && _same_carried_group(
                                    plan,
                                    column,
                                    Some(&Readable::Nested(read.clone())),
                                    export,
                                    export,
                                    at,
                                    false,
                                    None,
                                ),
                            "carried group",
                        )?;
                        let carriers = match column {
                            RowColumn::Collect(c) => c.carriers.len(),
                            RowColumn::ResultGroup(c) => c.carriers.len(),
                            _ => return Err("AttributeError"),
                        };
                        state.nodes += 2 * (carriers as i64 - 1);
                    }
                    ReadColumn::StageColumn(read) => {
                        let RowColumn::Carry(column) = column else {
                            return Err("carry column");
                        };
                        ensure(
                            column.input_port.is(input)
                                && _same_read(&column.read, read)
                                && Arc::ptr_eq(&stage_export.source, input)
                                && identifier_valid(&column.read.name, family, false, false),
                            "carry column",
                        )?;
                    }
                }
                continue;
            }
            let item = items.get(ordinal - carries).ok_or("IndexError")?;
            if let StageItem::Collect(item) = item {
                // The plan's own ORDER and LIMIT of the collected let, never the nodes'; the
                // read's realized terminal is the one its scope names (a closed let's CTE, a
                // captured let's chain).
                let (RowColumn::Collect(column), Some(Readable::Block(scope))) =
                    (column, readable.get(&ReadKey::of(&item.r#use)))
                else {
                    return Err("collect column");
                };
                ensure(
                    Arc::ptr_eq(&column.collect, item)
                        && scope.source.is_none()
                        && column.lateral.target.producer == scope.producer
                        && column.column.position == at
                        && column.column.name == label
                        && column.column.realization.is_none(),
                    "collect column",
                )?;
                let order = collect_order(plan, item).map_err(|_| "ValueError")?;
                let limit = collect_limit(plan, item).map_err(|_| "ValueError")?;
                ensure(
                    _collect_problems(request, body, column, Some(&order), limit.as_ref())
                        .is_empty(),
                    "collect problems",
                )?;
                let lateral = &column.lateral;
                state.symbols.push(lateral.target.symbol.clone());
                state.symbols.push(lateral.symbol.clone());
                state.symbols.extend(lateral.wrapper.clone());
                state.block_reads.push(scope.r#use.clone());
                // The lateral, its count, each array's aggregate, ORDER BY and carrier, and a
                // wrapper's SELECT, FROM, columns and keys.
                state.nodes += 6 + 3 * lateral.arrays.len() as i64;
                if lateral.wrapper.is_some() {
                    state.nodes += 3 + (lateral.sources.len() + lateral.ordinal.keys.len()) as i64;
                }
                continue;
            }
            if kind == "window" {
                let (StageItem::Window(window), PortObject::Stage(export)) = (item, export) else {
                    return Err("window column");
                };
                let definitions = body
                    .window
                    .as_ref()
                    .map_or(&[][..], |w| w.definitions.as_slice());
                ensure(
                    _verify_window_column(
                        self.ast,
                        request,
                        column,
                        window,
                        export,
                        &columns,
                        definitions,
                        state,
                    )?,
                    "window column",
                )?;
                continue;
            }
            if let StageItem::AggregateProjection(item) = item {
                let RowColumn::AggregateProjection(column) = column else {
                    return Err("aggregate projection column");
                };
                ensure(
                    Arc::ptr_eq(&column.projection, item)
                        && Arc::ptr_eq(&column.input_port, &item.input)
                        && matches!(columns.get(&item.input), Some(ReadColumn::StageColumn(read))
                            if _same_read(&column.read, read))
                        && stage.is_some_and(|stage| Arc::ptr_eq(&item.aggregation, &stage.r#ref))
                        && Arc::ptr_eq(&item.block, &block.r#ref)
                        && Arc::ptr_eq(&item.export, export.r#ref()),
                    "aggregate projection column",
                )?;
                continue;
            }
            if let StageItem::WindowProjection(item) = item {
                let RowColumn::WindowProjection(column) = column else {
                    return Err("window projection column");
                };
                // The window stage already counted this result; carrying it into the visible
                // projection introduces no new node.
                ensure(
                    Arc::ptr_eq(&column.projection, item)
                        && Arc::ptr_eq(&column.input_port, &item.input)
                        && matches!(columns.get(&item.input), Some(ReadColumn::StageColumn(read))
                            if _same_read(&column.read, read))
                        && column.read.window.is_some()
                        && Arc::ptr_eq(&item.block, &block.r#ref)
                        && Arc::ptr_eq(&item.export, export.r#ref()),
                    "window projection column",
                )?;
                continue;
            }
            let terminal = body.terminals.get(ordinal).ok_or("IndexError")?;
            if let RowColumn::ResultGroup(group) = column {
                let reference = item.expression()?;
                let matches: Vec<&ProjectSQLExpression> = (plan.expressions.iter())
                    .filter(|e| Arc::ptr_eq(e.r#ref(), reference))
                    .collect();
                let [expression] = matches.as_slice() else {
                    return Err("result group expression");
                };
                let port = match expression {
                    E::ProjectSQLReference(e) if kind == "projection" => &e.port,
                    E::ProjectSQLJoinedReference(e) if kind == "projection" => &e.port,
                    _ => return Err("result group expression"),
                };
                ensure(
                    _same_carried_group(
                        plan,
                        column,
                        stage_reads.get(&ReadKey::of(port)),
                        export,
                        terminal,
                        at,
                        body.r#final,
                        Some(expression.r#ref()),
                    ) && collect_of(plan, export.r#ref())
                        .is_ok_and(|collect| Arc::ptr_eq(&collect.r#ref, &group.collect().r#ref)),
                    "result group column",
                )?;
                state.expressions.push((*expression).clone());
                state.nodes += 2 * group.carriers.len() as i64;
                continue;
            }
            let RowColumn::Value(column) = column else {
                return Err("value column");
            };
            let expression = item.expression()?;
            // Python compares the column's `site` with the item's; each plan item owns its site.
            let site_is = match (&column.site, item) {
                (Some(ValueItem::Projection(a)), StageItem::Projection(b)) => Arc::ptr_eq(a, b),
                (Some(ValueItem::Let(a)), StageItem::Let(b)) => Arc::ptr_eq(a, b),
                _ => false,
            };
            let projection_is = if kind == "projection" {
                matches!((&column.projection, item), (Some(p), StageItem::Projection(i)) if p.is(i))
            } else {
                column.projection.is_none()
            };
            ensure(
                site_is && column.expression.is(expression) && projection_is,
                "value column",
            )?;
            if kind == "let" {
                ensure(
                    matches!(export, PortObject::Stage(e) if Arc::ptr_eq(&e.source, expression)),
                    "let export",
                )?;
            }
            ensure(
                family == "postgres" || !item.composition_site(),
                "aggregate composition",
            )?;
            let reference_type = if kind == "projection" && stage.is_some() {
                rows::ReferenceNode::Result
            } else {
                reference_type
            };
            let realization = _verify_row_value(
                self.ast,
                request,
                &column.value,
                expression,
                &readable,
                self.join.children,
                state,
                reference_type,
            )?;
            let image = &column.column;
            ensure(
                image.position == at
                    && image.name == label
                    && image.terminal.is(terminal.r#ref())
                    && (image.realization.as_ref())
                        .is_some_and(|r| _same_realization(r, &realization)),
                "value image",
            )?;
            if let RowValue::SQLStageReference(value) = &column.value {
                // The retained expression's input was independently checked above. Derive the
                // image from that input, not the constructor.
                let Some(ReadColumn::StageColumn(input)) = columns.get(value.port.project_ref())
                else {
                    return Err("stage reference input");
                };
                let mut expected = (**input).clone();
                expected.position = at;
                expected.name = label.clone();
                expected.terminal = terminal.r#ref().clone().into();
                ensure(
                    is(&image.scope, &expected.scope) && _same_read(image, &expected),
                    "stage reference image",
                )?;
            } else {
                ensure(
                    image.field.is_none()
                        && image.source_port.is_none()
                        && image.scope.is_none()
                        && image.aggregate.is_none()
                        && image.window.is_none(),
                    "value image origin",
                )?;
                let literal = match &column.value {
                    RowValue::SQLOperation(_)
                    | RowValue::SQLParameterRead(_)
                    | RowValue::SQLBlockRead(_)
                    | RowValue::SQLCapturedReference(_)
                    | RowValue::SQLListOperation(_) => image.literal.is_none(),
                    value => image.literal.as_ref().is_some_and(|literal| {
                        chain_of(value).is_some_and(|chain| same_chain(&literal.value, &chain))
                            && origin_port_is(&literal.export, export)
                            && origin_port_is(&literal.terminal, terminal)
                    }),
                };
                ensure(literal, "value literal")?;
            }
            state.nodes += 1;
        }
        if kind == "window"
            && let Some(window) = &body.window
        {
            // Every generated definition is named by one of this stage's own occurrences, in its
            // exact generated order and spelling.
            let named: HashSet<*const SQLSymbol> = (body.columns.iter())
                .filter_map(|column| match column {
                    RowColumn::Window(column) => {
                        column.specification.symbol.as_ref().map(Arc::as_ptr)
                    }
                    _ => None,
                })
                .collect();
            for (index, generated) in window.definitions.iter().enumerate() {
                ensure(
                    generated.index == index as i64
                        && generated.label == format!("w{index}")
                        && generated.symbol.name == generated.label
                        && generated.symbol.position == index as i64 + 1
                        && named.contains(&Arc::as_ptr(&generated.symbol)),
                    "window definition",
                )?;
            }
        }
        let filtered = matches!(kind, "where" | "satisfying" | "qualify");
        if let Some(predicate) = &body.predicate {
            ensure(filtered, "predicate kind")?;
            let item = self.filters.get(&block.r#ref).ok_or("KeyError")?;
            ensure(
                predicate.original.is(item) && predicate.expression.is(&item.predicate),
                "predicate identity",
            )?;
            let realization = _verify_row_value(
                self.ast,
                request,
                &predicate.value,
                &item.predicate,
                &readable,
                self.join.children,
                state,
                if kind == "satisfying" {
                    rows::ReferenceNode::Result
                } else {
                    reference_type
                },
            )?;
            let effects = if kind == "satisfying" {
                Some(satisfying_effects(
                    &self.stages.get(key).ok_or("KeyError")?.authority,
                ))
            } else {
                None
            };
            let expected: Vec<(&str, bool)> = match &effects {
                Some(effects) => effects
                    .iter()
                    .map(|e| (e.truth.value(), e.retain_row))
                    .collect(),
                None => RETENTION.to_vec(),
            };
            let actual: Vec<(&str, bool)> = (item.retention_effects.iter())
                .map(|e| (e.truth.value(), e.retain_row))
                .collect();
            ensure(
                realization.tag == "Bool" && actual == expected,
                "predicate retention",
            )?;
        } else {
            ensure(!filtered, "missing predicate")?;
        }
        _verify_body_scope(unit, position, state, inline)
    }
}

/// py: `_project/project_sql_emission_verification.py:7321`
pub fn _row_reads(
    request: &PreparedEmission,
    scan: &crate::_project::project_sql_emission_ast::Scan,
    block: &pietto_plan::_project::project_sql_plan::ProjectSQLSelectBlock,
) -> Check<Vec<Option<Readable>>> {
    use crate::_project::project_sql_emission_ast::Scan;
    use crate::_project::project_sql_emission_joins::JoinOutput;
    use crate::_project::project_sql_emission_results::PortObject;
    use crate::_project::project_sql_emission_scopes::Terminal as T;
    let plan = request.plan().map_err(|_| "ValueError")?;
    // The one stage port each input names, as a NestedRead's port.
    let stage_port = |position: usize| -> Option<PortObject> {
        let ports: Vec<_> = plan
            .stage_ports
            .iter()
            .filter(|item| Arc::ptr_eq(&item.r#ref, &block.inputs[position]))
            .collect();
        (ports.len() == 1).then(|| PortObject::Stage(ports[0].clone()))
    };
    let mut reads = Vec::with_capacity(block.inputs.len());
    for position in 0..block.inputs.len() {
        let at = position as i64;
        match scan {
            Scan::Source(scan) => {
                let link = scan.binding.bindings.get(position).ok_or("IndexError")?;
                let matches: Vec<_> = scan
                    .realization
                    .fields
                    .iter()
                    .filter(|field| Arc::ptr_eq(&field.field, &link.canonical.field))
                    .collect();
                if matches.len() != 1
                    || !matches!(&link.terminal, T::ProjectSQLPort(p) if Arc::ptr_eq(p, &link.canonical))
                {
                    return Ok(vec![None]);
                }
                let Some(realization) = rows::field_realization(matches[0]) else {
                    return Ok(vec![None]);
                };
                let mut column = StageColumn::new(
                    at,
                    &matches[0].column,
                    link.canonical.r#ref.clone().into(),
                    realization,
                );
                column.field = Some(matches[0].clone());
                column.source_port = Some(link.canonical.r#ref.clone().into());
                reads.push(Some(Readable::Column(Arc::new(column))));
            }
            Scan::Named(scan) => {
                if let Some(group) = unit_group_at(&scan.body, position)? {
                    let read = stage_port(position)
                        .and_then(|port| _nested_group_read(&group, at, &port, &scan.symbol));
                    let Some(read) = read else {
                        return Ok(vec![None]);
                    };
                    reads.push(Some(Readable::Nested(read)));
                    continue;
                }
                let column = unit_column(&scan.body, position);
                let link = scan.binding.bindings.get(position).ok_or("IndexError")?;
                if !column.terminal.is(terminal_ref(&link.terminal)) {
                    return Ok(vec![None]);
                }
                let mut read = (*column).clone();
                read.position = at;
                read.name = format!("c{position}");
                reads.push(Some(Readable::Column(Arc::new(read))));
            }
            Scan::Join(scan) => {
                let reference = scan
                    .tail
                    .project()
                    .ports
                    .get(position)
                    .ok_or("IndexError")?;
                let matches: Vec<_> = scan
                    .body
                    .columns
                    .iter()
                    .filter(|item| {
                        let port = match item {
                            JoinOutput::Column(c) => &c.port.r#ref,
                            JoinOutput::Withheld(c) => c.port.r#ref(),
                            JoinOutput::Group(c) => c.port().r#ref(),
                        };
                        Arc::ptr_eq(port, reference)
                    })
                    .collect();
                if matches.len() != 1 {
                    return Ok(vec![None]);
                }
                match matches[0] {
                    JoinOutput::Group(group) => {
                        let read = stage_port(position).and_then(|port| {
                            _nested_group_read(
                                &GroupColumn::Result(group.clone()),
                                at,
                                &port,
                                &scan.symbol,
                            )
                        });
                        let Some(read) = read else {
                            return Ok(vec![None]);
                        };
                        reads.push(Some(Readable::Nested(read)));
                    }
                    JoinOutput::Withheld(_) => reads.push(None),
                    JoinOutput::Column(column) => {
                        let mut read = (*column.column).clone();
                        read.position = at;
                        read.name = column.label.clone();
                        reads.push(Some(Readable::Column(Arc::new(read))));
                    }
                }
            }
            Scan::Stage(scan) => {
                let body = Unit::Row(scan.body.clone());
                if let Some(group) = unit_group_at(&body, position)? {
                    let read = stage_port(position)
                        .and_then(|port| _nested_group_read(&group, at, &port, &scan.symbol));
                    let Some(read) = read else {
                        return Ok(vec![None]);
                    };
                    reads.push(Some(Readable::Nested(read)));
                    continue;
                }
                let mut read = (*unit_column(&body, position)).clone();
                read.position = at;
                read.name = format!("c{position}");
                reads.push(Some(Readable::Column(Arc::new(read))));
            }
            // Python asserts a stage use here; its caller admits only the four scans above.
            Scan::Result(_) => panic!("AssertionError: a stage body scans a RowStageUse"),
        }
    }
    Ok(reads)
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

/// `verify_row_bytes`' nested functions over one token reader (Python's closure state).
mod row_bytes {
    #![allow(clippy::mutable_key_type)] // plan objects hash by identity (their address), not by interior state

    use super::*;
    use crate::_project::project_sql_emission_aggregation::{AggregateValueColumn, StageKey};
    use crate::_project::project_sql_emission_ast::{RowBody, RowColumn, Scan};
    use crate::_project::project_sql_emission_joins::{
        NATIVE_KINDS, SENTINEL, null_rejected_ports,
    };
    use crate::_project::project_sql_emission_nested::{CollectLateral, CollectOrdinal};
    use crate::_project::project_sql_emission_rendering::{OPERATORS, operator_token};
    use crate::_project::project_sql_emission_results::RowResultBody;
    use crate::_project::project_sql_emission_rows::{
        PlanRef, SQLBlockRead, SQLListOperation, SQLOperation, SQLParameterRead,
    };
    use crate::_project::project_sql_emission_sets::{SetBody, SetOperandBody};
    use crate::_project::project_sql_emission_unnest as unnesting;
    use crate::_project::project_sql_emission_values::{self as valuing, ValuesBody};
    use crate::_project::project_sql_emission_windows::{
        WindowColumn, WindowSpecification, WindowStage,
    };
    use pietto_ast::ast_nodes::{AuthoredJoinKind, SetOperationKind, SetOperationQuantifier};

    type Carriers = [(String, String, rows::PlanRef)];

    /// The number of a row among those equal to it, the last and unnamed column of a set operand.
    const NUMBERED: &str = ", ROW_NUMBER() OVER (PARTITION BY ";

    /// Whether a test reads only its own relation and those of the tests inside it, and no
    /// capturing let that reads its row.
    fn reads_no_row(read: &SQLBlockRead) -> bool {
        let values = read.operands.iter().chain(&read.predicate);
        !captures(&read.target.producer) && reads_only(&read.target.symbol, values)
    }

    /// Whether these values read no row but that of `own` and those of the tests inside them.
    fn reads_only<'a>(own: &Arc<SQLSymbol>, values: impl Iterator<Item = &'a RowValue>) -> bool {
        let nodes: Vec<RowValue> = values.flat_map(rows::value_nodes).collect();
        let mut tests = Vec::new();
        for node in &nodes {
            if let RowValue::SQLBlockRead(inner) = node {
                tests.push(inner);
            }
        }
        !tests.iter().any(|test| captures(&test.target.producer))
            && nodes.iter().all(|node| match node {
                RowValue::SQLStageReference(reference) => {
                    (reference.scope.as_ref()).is_some_and(|scope| {
                        Arc::ptr_eq(scope, own)
                            || (tests.iter()).any(|test| Arc::ptr_eq(scope, &test.target.symbol))
                    })
                }
                RowValue::SQLCapturedReference(_) => false,
                _ => true,
            })
    }

    /// Whether a producer is a capturing let whose body reads a field of the row it captures.
    fn captures(producer: &Producer) -> bool {
        use crate::_project::project_sql_emission_ast::{inline_values, spliced_value_nodes};
        matches!(producer, Producer::Unit(unit) if _inline_body(unit)
            && (spliced_value_nodes(&inline_values(unit)).iter())
                .any(|node| matches!(node, RowValue::SQLCapturedReference(_))))
    }

    /// Whether every operand gives this column of a set without NULL.
    fn proven_non_null(unit: &SetBody, position: usize) -> bool {
        unit.operands.iter().all(|o| {
            (o.columns.get(position))
                .and_then(|c| c.realization.as_ref())
                .is_some_and(|r| r.nullable == BoolOrStr::Bool(false))
        })
    }

    fn sub<T>(subject: T) -> RenderSubject
    where
        RenderSubject: From<T>,
    {
        RenderSubject::from(subject)
    }

    fn unit_subject(unit: &Unit) -> Check<RenderSubject> {
        let block = unit
            .checked_block_ref()
            .ok_or("IndexError: result boundary")?;
        Ok(sub(&block))
    }

    /// `{"asc": " ASC", "desc": " DESC"}[direction]`.
    fn direction(direction: &str) -> Check<&'static str> {
        match direction {
            "asc" => Ok(" ASC"),
            "desc" => Ok(" DESC"),
            _ => Err("KeyError: direction"),
        }
    }

    /// The verifier's own scalar-call spelling table (`KeyError` for another family).
    fn call_spelling(family: &str, name: &str) -> Check<Option<&'static str>> {
        let table: &[(&str, &'static str)] = match family {
            "postgres" => &[
                ("lower", "lower"),
                ("upper", "upper"),
                ("trim", "trim"),
                ("len", "length"),
                ("replace", "replace"),
                ("abs", "abs"),
                ("nullif", "NULLIF"),
                ("coalesce", "COALESCE"),
                ("concat", ""),
            ],
            "mysql" => &[
                ("lower", "LOWER"),
                ("upper", "UPPER"),
                ("trim", "TRIM"),
                ("len", "CHAR_LENGTH"),
                ("replace", "REPLACE"),
                ("concat", "CONCAT"),
                ("abs", "ABS"),
                ("nullif", "NULLIF"),
                ("coalesce", "COALESCE"),
            ],
            _ => return Err("KeyError: family"),
        };
        Ok(table.iter().find(|(k, _)| *k == name).map(|(_, v)| *v))
    }

    /// `column.export.ref` of one stage column.
    fn export_subject(column: &RowColumn) -> RenderSubject {
        match column {
            // Either path's export (the compiled path's ports), as the renderer reads it.
            RowColumn::Carry(c) => (&c.export.plan_ref()).into(),
            RowColumn::Value(c) => (&c.export.plan_ref()).into(),
            RowColumn::AggregateKey(c) => (&c.export.r#ref()).into(),
            RowColumn::AggregateValue(c) => (&c.export.r#ref()).into(),
            RowColumn::AggregateProjection(c) => (&c.export.r#ref).into(),
            RowColumn::Window(c) => (&c.export.r#ref()).into(),
            RowColumn::WindowProjection(c) => (&c.export.r#ref).into(),
            RowColumn::Collect(c) => (&c.export.plan_ref()).into(),
            RowColumn::ResultGroup(c) => (&c.export.plan_ref()).into(),
        }
    }

    /// `column.label` of one stage column (a nested group writes its carriers' labels).
    fn column_label(column: &RowColumn) -> Check<&str> {
        match column {
            RowColumn::Carry(c) => Ok(&c.label),
            RowColumn::Value(c) => Ok(&c.label),
            RowColumn::AggregateKey(c) => Ok(&c.label),
            RowColumn::AggregateValue(c) => Ok(&c.label),
            RowColumn::AggregateProjection(c) => Ok(&c.label),
            RowColumn::Window(c) => Ok(&c.label),
            RowColumn::WindowProjection(c) => Ok(&c.label),
            RowColumn::Collect(c) => Ok(&c.label),
            RowColumn::ResultGroup(c) => Ok(&c.label),
        }
    }

    /// MySQL's guarded SUM (S02): its tokens, the argument before each but the first.
    const SUM_GUARD: [(&str, &str); 3] = [
        ("aggregate_guard_open", "CASE WHEN SUM("),
        (
            "aggregate_guard_high",
            ") > 9223372036854775807 THEN CAST(9223372036854775807 AS SIGNED) + CAST(1 AS \
             SIGNED) WHEN SUM(",
        ),
        (
            "aggregate_guard_low",
            ") < -9223372036854775808 THEN CAST(-9223372036854775808 AS SIGNED) - CAST(1 AS \
             SIGNED) ELSE CAST(SUM(",
        ),
    ];

    /// MC.05: the guarded MySQL Float product, its operands x, y three times.
    const PRODUCT_GUARD: [(&str, &str); 7] = [
        ("product_guard_open", "CASE WHEN ("),
        ("arithmetic_operator", " * "),
        ("product_guard_zero", ") = 0 AND "),
        ("product_guard_and", " <> 0 AND "),
        (
            "product_guard_then",
            " <> 0 THEN CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED) ELSE (",
        ),
        ("arithmetic_operator", " * "),
        ("product_guard_close", ") END"),
    ];

    pub(super) fn verify(
        ast: &Ast,
        query: &crate::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery,
        rendered: &RenderedSQL,
    ) -> Check<bool> {
        use crate::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery as Q;
        // Only row, JOIN and compiled queries reach this verifier (the caller dispatches on the type); a
        // projection-chain select has no `bodies`.
        // A compiled query (`CompiledSQLQuery`, lane compiled) reads the same units; its
        // request has no source map and one compiled plan scope.
        let (request, units, compiled) = match query {
            Q::SQLRowQuery(q) => (Some(&q.request), &q.bodies, None),
            Q::SQLJoinQuery(q) => (Some(&q.request), &q.units, None),
            Q::CompiledSQLQuery(q) => (None, &q.units, Some(&q.request)),
            _ => return Err("AttributeError: bodies"),
        };
        if rendered.ast != *query {
            return Ok(false);
        }
        std::str::from_utf8(&rendered.sql).map_err(|_| "UnicodeError")?;
        let (family, premises) = match (request, compiled) {
            (Some(r), _) => (r.family.as_str(), &r.premises),
            (None, Some(c)) => (c.family.as_str(), &c.premises),
            (None, None) => unreachable!("matched above"),
        };
        if i64::try_from(rendered.sql.len()).unwrap_or(i64::MAX)
            > ResourceLimits::for_server(family)
                .checked(premises)
                .ok_or("ValueError")?
                .sql_bytes
        {
            return Ok(false);
        }
        let mut r = RowBytes {
            ast,
            family,
            rewrite: request.and_then(|request| request.rewrite.as_deref()),
            t: match request {
                Some(request) => Tokens::new(request, rendered),
                None => Tokens::compiled(family, rendered),
            },
            outer: false,
            compared: Vec::new(),
            markers: HashMap::new(),
            stored: HashSet::new(),
            body: 0,
            names: HashMap::new(),
            reads: Vec::new(),
            extended: HashSet::new(),
            named: HashSet::new(),
            copied: HashSet::new(),
        };
        let (last, ctes) = units.split_last().ok_or("IndexError")?;
        r.names = (ctes.iter().enumerate())
            .filter_map(|(i, unit)| Some((unit.symbol()?.name.clone(), i)))
            .collect();
        r.reads = vec![Vec::new(); units.len()];
        r.extended = extended_units(units);
        if family == "mysql" {
            let (_, mut stored) = extended_values(ast, units, &r.extended, &HashSet::new());
            // The LATERAL bodies that MySQL keeps apart end in the same LIMIT, so MySQL computes
            // none of their values again either.
            stored.extend(unmerged_bodies(units));
            (r.markers, _) = extended_values(ast, units, &r.extended, &stored);
            r.stored = stored;
        }
        if !ctes.is_empty() {
            let scope = match request {
                Some(request) => sub(&request.plan().map_err(|_| "ValueError")?.scope),
                None => RenderSubject::CompiledScope,
            };
            r.syn("with", &scope, "WITH ")?;
            for (index, unit) in ctes.iter().enumerate() {
                let reference = unit_subject(unit)?;
                if index > 0 {
                    r.syn("cte_separator", &reference, ", ")?;
                }
                let symbol = unit.symbol().ok_or("AttributeError: symbol")?;
                r.body = index;
                r.ident("cte_name", &reference, &symbol.name)?;
                r.syn("cte_columns_open", &reference, " (")?;
                r.cte_columns(unit)?;
                r.syn("cte_body_open", &reference, ") AS (")?;
                r.outer = family == "mysql" && r.extended.contains(unit);
                r.unit_select(unit)?;
                r.syn("cte_body_close", &reference, ")")?;
            }
            r.outer = false;
            r.syn("with_body", &unit_subject(last)?, " ")?;
        }
        if let Unit::Join(_) = last {
            // Python's `select(units[-1])` of a JOIN unit: it has no scan.
            return Err("AttributeError: scan");
        }
        r.body = ctes.len();
        r.unit_select(last)?;
        let stored = |i: usize| stored_rows(&ctes[i], r.stored.contains(&ctes[i]));
        if family == "mysql" {
            let (parameters, tied) = body_facts(ctes, rendered);
            let copyable = |i: usize| {
                // What a copy reads is computed again for each copy: none may pick among tied rows.
                let mut pending = vec![i];
                let mut seen = HashSet::from([i]);
                while let Some(body) = pending.pop() {
                    pending.extend(r.reads[body].iter().filter(|&&read| seen.insert(read)));
                }
                seen.is_disjoint(&tied)
                    && match &ctes[i] {
                        Unit::Set(set) => {
                            set.kind == pietto_ast::ast_nodes::SetOperationKind::Union
                        }
                        _ => !parameters.contains(&i),
                    }
            };
            if !r.named.is_disjoint(&r.copied) || !reads_hold(&r.reads, &r.copied, stored, copyable)
            {
                return Ok(false);
            }
        }
        Ok(r.t.finished() && r.t.ranges_match(rendered))
    }

    /// The CTEs whose own SQL in the WITH list holds a parameter token, and those whose SQL picks
    /// among tied rows: an authored LIMIT, a window over the order of tied rows or a ROWS frame.
    fn body_facts(ctes: &[Unit], rendered: &RenderedSQL) -> (HashSet<usize>, HashSet<usize>) {
        use crate::_project::project_sql_emission_rendering::MYSQL_TIED_WINDOWS;
        let names: HashMap<&str, usize> = (ctes.iter().enumerate())
            .filter_map(|(i, unit)| Some((unit.symbol()?.name.as_str(), i)))
            .collect();
        let (mut body, mut parameters, mut tied) = (None, HashSet::new(), HashSet::new());
        for event in &rendered.events {
            let text = rendered.sql.get(event.start as usize..event.end as usize);
            let text = text
                .and_then(|text| std::str::from_utf8(text).ok())
                .unwrap_or("");
            match event.role.as_str() {
                "cte_name" => body = names.get(text.trim_matches('`')).copied(),
                "with_body" => body = None,
                _ if event.kind == "parameter" => parameters.extend(body),
                "limit" => tied.extend(body),
                "window_open" | "window_frame_unit"
                    if MYSQL_TIED_WINDOWS.contains(&text) || text.starts_with("ROWS") =>
                {
                    tied.extend(body)
                }
                _ => {}
            }
        }
        (parameters, tied)
    }

    /// Whether MySQL stores a CTE unit in a temporary table: None when it merges the unit into
    /// its readers, else whether the table can hold more than one row (`every_row`: the unit ends
    /// in that LIMIT).
    fn stored_rows(unit: &Unit, every_row: bool) -> Option<bool> {
        let reads_a_block = |column: &RowColumn| match column {
            RowColumn::Value(c) => {
                (crate::_project::project_sql_emission_rows::value_nodes(&c.value))
                    .iter()
                    .any(|node| matches!(node, RowValue::SQLBlockRead(_)))
            }
            _ => false,
        };
        match unit {
            _ if every_row => Some(true),
            Unit::Row(body) => match &body.aggregation {
                Some(aggregation) => Some(!aggregation.keys.is_empty()),
                // A SUM window is written in a derived table of its own, which MySQL keeps
                // apart for each read of its merged CTE: b-marker-r4check/out/acc-sum.jsonl,
                // right under every accelerant.
                None => (body.window.is_some()
                    && !(body.columns.iter())
                        .any(|c| matches!(c, RowColumn::Window(c) if c.function == "sum"))
                    || body.columns.iter().any(reads_a_block))
                .then_some(true),
            },
            Unit::Result(body) => (body.distinct.is_some() || body.limit.is_some()).then_some(true),
            Unit::Join(body) => (body.kind() == AuthoredJoinKind::Full).then_some(true),
            Unit::Set(_) => Some(true),
            Unit::Values(body) => Some(!body.rows.is_empty()),
        }
    }

    /// Whether no CTE that MySQL stores with more than one row is read more than once once the
    /// merged CTEs stand in their readers, but through copies of its SQL, each a read where it
    /// stands: then the statement reads it twice, by copies only, it is a UNION or a relation
    /// whose SQL holds no parameter, nothing it reads picks among tied rows, and a CTE that copies
    /// stand for is itself read nowhere. `reads` lists the CTEs that each body reads, the final
    /// body last. MySQL 8.4.12 loses rows of a second read of such a table once it leaves memory;
    /// two copies were right where it did, at about twice the time at most (the lane's REPORT.md,
    /// rounds 4 and 5).
    fn reads_hold(
        reads: &[Vec<usize>],
        copied: &HashSet<usize>,
        stored: impl Fn(usize) -> Option<bool>,
        copyable: impl Fn(usize) -> bool,
    ) -> bool {
        let last = reads.len() - 1;
        let mut times = vec![0usize; reads.len()];
        times[last] = 1;
        for reader in (0..reads.len()).rev() {
            let each = if copied.contains(&reader) {
                0
            } else if reader == last || stored(reader).is_some() {
                times[reader].min(1)
            } else {
                times[reader]
            };
            for &read in &reads[reader] {
                times[read] = (times[read] + each).min(3);
            }
        }
        (0..last).all(|i| match stored(i) {
            Some(true) if copied.contains(&i) => times[i] == 2 && copyable(i),
            Some(true) => times[i] <= 1,
            _ => !copied.contains(&i),
        })
    }

    /// The units whose rows an outer JOIN NULL-extends once MySQL has merged each CTE that it can:
    /// one without UNION ALL, grouping, window, DISTINCT and LIMIT. From the last unit back, each
    /// unit is judged before the units that it reads.
    fn extended_units(units: &[Unit]) -> HashSet<Unit> {
        let mut found = HashSet::new();
        for unit in units.iter().rev() {
            let inside = found.contains(unit);
            match unit {
                Unit::Join(join) => {
                    let kind = join.kind();
                    let full = kind == AuthoredJoinKind::Full;
                    let (left, right) = &join.inputs;
                    if inside && !full || full || kind == AuthoredJoinKind::Right {
                        extend(&left.producer, &mut found);
                    }
                    let row = join.membership.is_none();
                    if inside && row || full || kind == AuthoredJoinKind::Left {
                        extend(&right.producer, &mut found);
                    }
                }
                unit if inside => extend_scan(unit, &mut found),
                _ => {}
            }
        }
        found
    }

    fn extend(producer: &Producer, found: &mut HashSet<Unit>) {
        let Producer::Unit(unit) = producer else {
            return;
        };
        let merged = match unit {
            Unit::Row(body) => body.aggregation.is_none() && body.window.is_none(),
            Unit::Result(body) => body.distinct.is_none() && body.limit.is_none(),
            Unit::Join(body) => body.kind() != AuthoredJoinKind::Full,
            Unit::Set(_) | Unit::Values(_) => false,
        };
        // An inline body is none of the ordered units.
        if merged && found.insert(unit.clone()) && _inline_body(unit) {
            extend_scan(unit, found);
        }
    }

    fn extend_scan(unit: &Unit, found: &mut HashSet<Unit>) {
        let input = match unit {
            Unit::Result(body) => Unit::Row(body.scan.body.clone()),
            Unit::Row(body) => match &body.scan {
                Scan::Named(scan) => scan.body.clone(),
                Scan::Stage(scan) => Unit::Row(scan.body.clone()),
                Scan::Join(scan) => Unit::Join(scan.body.clone()),
                Scan::Result(scan) => Unit::Row(scan.body.clone()),
                Scan::Source(_) => return,
            },
            _ => return,
        };
        extend(&Producer::Unit(input), found);
    }

    /// The LATERAL bodies that MySQL keeps as tables of their own although the let has no LIMIT: a
    /// column of them holds a field and the read of another relation. MySQL pushes conditions into
    /// such a table, out of the sight of its JOIN, unless it has a LIMIT.
    fn unmerged_bodies(units: &[Unit]) -> HashSet<Unit> {
        let mut found = HashSet::new();
        for unit in units {
            let Unit::Join(join) = unit else { continue };
            let Producer::Unit(body) = &join.inputs.1.producer else {
                continue;
            };
            let limit = matches!(body, Unit::Result(result) if result.limit.is_some());
            if !_inline_body(body) || limit {
                continue;
            }
            let mut level = Some(body.clone());
            while let Some(unit) = level {
                if let Unit::Row(row) = &unit {
                    for column in &row.columns {
                        let RowColumn::Value(column) = column else {
                            continue;
                        };
                        let (mut field, mut read) = (false, false);
                        for node in rows::rendered_value_nodes(&column.value) {
                            read |= matches!(node, RowValue::SQLBlockRead(_));
                            field |= matches!(
                                node,
                                RowValue::SQLStageReference(_) | RowValue::SQLCapturedReference(_)
                            );
                        }
                        if field && read {
                            found.insert(body.clone());
                        }
                    }
                }
                level = _inline_reads(&unit).map(Unit::Row);
            }
        }
        found
    }

    /// The values that an outer JOIN NULL-extends. MySQL computes one of a unit that it merges for
    /// a missing row as for any other, and a constant one only once. Each stands under the port
    /// that reads it, with the first column of its input that is NULL in no other row, because the
    /// ON compares it or else as declared; an input without such a column is in the set, and a
    /// LIMIT keeps its unit from a merge. The units of `materialized` have such a LIMIT, and MySQL
    /// computes none of their values again.
    fn extended_values(
        ast: &Ast,
        units: &[Unit],
        extended: &HashSet<Unit>,
        materialized: &HashSet<Unit>,
    ) -> (HashMap<PlanRef, Arc<StageColumn>>, HashSet<Unit>) {
        use crate::py::ResultColumnOrResultGroupColumn as R;
        use AuthoredJoinKind as Kind;
        // What each column of an extended unit reads, None for a value.
        let mut reads = HashMap::new();
        let mut reading = |column: &StageColumn, read: Option<&Arc<StageColumn>>| {
            let read = read.map(|read| read.terminal.clone());
            reads.insert(column.terminal.clone(), read);
        };
        for unit in extended.difference(materialized) {
            match unit {
                Unit::Row(body) => {
                    for column in &body.columns {
                        match column {
                            RowColumn::Carry(c) => reading(&c.column, Some(&c.read)),
                            RowColumn::Value(c) => match &c.value {
                                RowValue::SQLStageReference(r) => {
                                    reading(&c.column, Some(&r.column))
                                }
                                _ => reading(&c.column, None),
                            },
                            _ => {}
                        }
                    }
                }
                Unit::Result(body) => {
                    for column in &body.columns {
                        if let R::ResultColumn(c) = column {
                            reading(&c.column, Some(&c.read));
                        }
                    }
                }
                Unit::Join(body) => {
                    let width = body.inputs.0.columns.len();
                    for (position, column) in body.columns.iter().enumerate() {
                        let filled = if position < width {
                            Kind::Right
                        } else {
                            Kind::Left
                        };
                        if let JoinOutput::Column(c) = column
                            && body.kind() != filled
                        {
                            reading(&c.column, Some(&c.read));
                        }
                    }
                }
                Unit::Set(_) | Unit::Values(_) => {}
            }
        }
        let (mut markers, mut stored) = (HashMap::new(), HashSet::new());
        for unit in units {
            let Unit::Join(join) = unit else { continue };
            let (left, right) = &join.inputs;
            let kept = match join.kind() {
                Kind::Left => vec![right],
                Kind::Right => vec![left],
                Kind::Full => vec![left, right],
                _ => continue,
            };
            // Only a FULL JOIN keeps a row of the side that its ON does not match.
            let matched = match join.kind() {
                Kind::Full => HashSet::new(),
                _ => {
                    let predicate = join.predicate.as_ref();
                    null_rejected_ports(ast, Kind::Inner, &join.equalities, predicate)
                }
            };
            for input in kept {
                let (mut values, mut compared, mut declared) = (Vec::new(), None, None);
                for (port, column) in input.ports.iter().zip(&input.columns) {
                    let ReadColumn::StageColumn(column) = column else {
                        continue;
                    };
                    let mut terminal = &column.terminal;
                    while let Some(Some(read)) = reads.get(terminal) {
                        terminal = read;
                    }
                    if reads.contains_key(terminal) {
                        values.push(port.clone());
                    } else if matched.contains(port) {
                        compared.get_or_insert(column.clone());
                    } else if column.realization().nullable == BoolOrStr::Bool(false) {
                        declared.get_or_insert(column.clone());
                    }
                }
                match (compared.or(declared), &input.producer) {
                    (Some(marker), _) => {
                        markers.extend(values.into_iter().map(|port| (port, marker.clone())));
                    }
                    (None, Producer::Unit(unit)) if !values.is_empty() => {
                        stored.insert(unit.clone());
                    }
                    _ => {}
                }
            }
        }
        (markers, stored)
    }

    struct RowBytes<'a> {
        ast: &'a Ast,
        family: &'a str,
        /// Phase88 88A: a rewritten statement's checked records; each site reads as its form.
        rewrite: Option<&'a ProjectSQLRewrite>,
        t: Tokens<'a>,
        /// Whether MySQL reads the conditions at hand inside an outer JOIN, and the existence and
        /// membership tests of such a condition, which must compare with 1.
        outer: bool,
        compared: Vec<Arc<SQLBlockRead>>,
        /// `extended_values` of a MySQL statement.
        markers: HashMap<PlanRef, Arc<StageColumn>>,
        /// The units that end in a LIMIT which keeps every row: those of `extended_values` and
        /// the LATERAL bodies of `unmerged_bodies`.
        stored: HashSet<Unit>,
        /// The CTE whose body is read (the final body: the CTE count), each CTE's position by its
        /// name, and the CTEs that each body reads by name or by a copy of their SQL.
        body: usize,
        names: HashMap<String, usize>,
        reads: Vec<Vec<usize>>,
        /// `extended_units`; the CTEs read by name, and those read by copies.
        extended: HashSet<Unit>,
        named: HashSet<usize>,
        copied: HashSet<usize>,
    }

    impl RowBytes<'_> {
        fn syn(&mut self, role: &str, subject: &RenderSubject, text: &str) -> Check<()> {
            self.t.take("syntax", role, subject, Some(text), false)?;
            Ok(())
        }

        fn ident(&mut self, role: &str, subject: &RenderSubject, name: &str) -> Check<()> {
            self.t.take("identifier", role, subject, Some(name), true)?;
            if role.ends_with("_reference")
                && let Some(&read) = self.names.get(name)
            {
                self.reads[self.body].push(read);
                self.named.insert(read);
            }
            Ok(())
        }

        /// A read of a CTE unit by its name, or on MySQL by a copy of its SQL, which tells
        /// whether it was a copy.
        fn unit_read(&mut self, unit: &Unit, role: &str, subject: &RenderSubject) -> Check<bool> {
            let symbol = unit.symbol().ok_or("AttributeError: symbol")?;
            if self.family != "mysql" || self.t.peek() != Some("copy_open") {
                self.ident(role, subject, &symbol.name)?;
                return Ok(false);
            }
            let read = *self
                .names
                .get(&symbol.name)
                .ok_or("ValueError: copied CTE")?;
            self.reads[self.body].push(read);
            self.copied.insert(read);
            let block = unit_subject(unit)?;
            self.syn("copy_open", &block, "(")?;
            let outer = std::mem::replace(&mut self.outer, self.extended.contains(unit));
            let compared = std::mem::take(&mut self.compared);
            self.unit_select(unit)?;
            (self.outer, self.compared) = (outer, compared);
            // A copy ends in a LIMIT, so that MySQL pushes no reader's condition into it.
            if !(self.stored.contains(unit) || matches!(unit, Unit::Result(u) if u.limit.is_some()))
            {
                self.syn("copy_limit", &block, " LIMIT 18446744073709551615")?;
            }
            self.syn("copy_close", &block, ")")?;
            Ok(true)
        }

        /// A copy's column list, after its alias.
        fn copy_columns(&mut self, unit: &Unit, copied: bool) -> Check<()> {
            if copied {
                let block = unit_subject(unit)?;
                self.syn("copy_columns_open", &block, " (")?;
                self.cte_columns(unit)?;
                self.syn("copy_columns_close", &block, ")")?;
            }
            Ok(())
        }

        fn span(&mut self, role: &'static str, subject: &RenderSubject, start: i64) {
            let end = self.t.offset;
            self.t
                .semantic_ranges
                .push((role, subject.clone(), start, end));
        }

        fn pg(&self) -> bool {
            self.family == "postgres"
        }

        /// One CTE header: each terminal, a nested group's arrays after its count, and a
        /// result body's private ordinal after the terminals.
        fn cte_columns(&mut self, unit: &Unit) -> Check<()> {
            use crate::py::ResultColumnOrResultGroupColumn as R;
            // `published` (a withheld nested port excluded), each a nested group's carriers.
            let published: Vec<Option<&Carriers>> = match unit {
                Unit::Row(u) => u
                    .columns
                    .iter()
                    .map(|c| match c {
                        RowColumn::Collect(c) => Some(c.carriers.as_slice()),
                        RowColumn::ResultGroup(c) => Some(c.carriers.as_slice()),
                        _ => None,
                    })
                    .collect(),
                Unit::Result(u) => u
                    .columns
                    .iter()
                    .map(|c| match c {
                        R::ResultGroupColumn(c) => Some(c.carriers.as_slice()),
                        R::ResultColumn(_) => None,
                    })
                    .collect(),
                Unit::Join(u) => u
                    .columns
                    .iter()
                    .filter_map(|c| match c {
                        JoinOutput::Withheld(_) => None,
                        JoinOutput::Group(c) => Some(Some(c.carriers.as_slice())),
                        JoinOutput::Column(_) => Some(None),
                    })
                    .collect(),
                Unit::Set(u) => vec![None; u.columns.len()],
                Unit::Values(u) => vec![None; u.columns.len()],
            };
            let cte_columns = unit.cte_columns();
            if published.iter().any(Option::is_some) && published.len() != cte_columns.len() {
                return Err("ValueError: nested group header");
            }
            for (position, symbol) in cte_columns.iter().enumerate() {
                let binding = sub(&symbol.binding);
                if position > 0 {
                    self.syn("terminal_separator", &binding, ", ")?;
                }
                self.ident("terminal_column", &binding, &symbol.name)?;
                if let Some(Some(carriers)) = published.get(position) {
                    for (index, (_, label, subject)) in carriers.iter().skip(1).enumerate() {
                        if *label != format!("{}_{index}", symbol.name) {
                            return Err("ValueError: nested group header");
                        }
                        let subject = sub(subject);
                        self.syn("terminal_separator", &subject, ", ")?;
                        self.ident("collect_carrier_column", &subject, label)?;
                    }
                }
            }
            if let Unit::Result(u) = unit
                && let Some(value) = &u.ordinal
            {
                if value.symbol.name != format!("c{}", cte_columns.len()) {
                    return Err("ValueError: ordinal header");
                }
                let reference = sub(&value.order.order.r#ref());
                self.syn("terminal_separator", &reference, ", ")?;
                self.ident("ordinal_column", &reference, &value.symbol.name)?;
            }
            Ok(())
        }

        fn unit_select(&mut self, unit: &Unit) -> Check<()> {
            match unit {
                Unit::Join(u) => self.join_select(u),
                Unit::Result(u) => self.result_select(u),
                Unit::Set(u) => self.set_select(u),
                Unit::Values(u) => self.values_select(u),
                Unit::Row(u) => self.select(u),
            }?;
            if self.stored.contains(unit) {
                let limit = " LIMIT 18446744073709551615";
                self.syn("every_row", &unit_subject(unit)?, limit)?;
            }
            Ok(())
        }

        /// An inline producer: `result_select` of a result body, else `select`.
        fn inline_select(&mut self, unit: &Unit) -> Check<()> {
            match unit {
                Unit::Result(_) | Unit::Row(_) => self.unit_select(unit),
                _ => Err("AttributeError: scan"),
            }
        }

        /// py: `operation_operand`: a narrow PostgreSQL Int operation computed in bigint
        /// CASTs its first operand; a typed NULL Int arithmetic operand CASTs to the Int
        /// carrier; both independently read from the checked realizations.
        fn operand(
            &mut self,
            value: &Arc<SQLOperation>,
            position: usize,
            alias: &str,
        ) -> Check<()> {
            let _frame = crate::frames::enter("operation_operand");
            let start = self.t.offset;
            let whole = RowValue::SQLOperation(value.clone());
            let operand = value.operands.get(position).ok_or("IndexError")?;
            if _null_cast(&whole, position) {
                let reference = sub(value.original.original_ref());
                self.syn("null_cast_open", &reference, "CAST(")?;
                self.scalar(operand, alias)?;
                let physical = parameters::physical(self.family, "Int").ok_or("KeyError")?;
                let close = parameters::anchor_suffix(physical, None).map_err(|_| "ValueError")?;
                self.syn("null_cast_close", &reference, &close)?;
                self.span("null_cast", &reference, start);
                return Ok(());
            }
            if position != 0 || !_int8_widened(self.ast, self.family, &whole) {
                return self.scalar(operand, alias);
            }
            let reference = sub(value.original.original_ref());
            if self.family == "mysql" {
                self.syn("cast_open", &reference, "CAST(")?;
                self.scalar(operand, alias)?;
                self.syn("cast_close", &reference, " AS SIGNED)")?;
                self.span("cast", &reference, start);
                return Ok(());
            }
            self.syn("int8_widen_open", &reference, "CAST(")?;
            self.scalar(operand, alias)?;
            self.syn("int8_widen_close", &reference, " AS pg_catalog.int8)")?;
            self.span("int8_widen", &reference, start);
            Ok(())
        }

        /// The condition of an ON or a WHERE. Inside an outer JOIN a MySQL semijoin or antijoin
        /// gives wrong rows, and MySQL makes one of each existence or membership test that is a
        /// conjunct of the condition once each NOT is pushed in. Beside the semijoin of a test
        /// that reads no outer row, the other semijoins lose their conditions.
        fn condition(&mut self, value: &RowValue, alias: &str) -> Check<()> {
            let mysql = self.family == "mysql";
            let mut pending: Vec<_> = mysql.then_some((value, true)).into_iter().collect();
            while let Some((value, holds)) = pending.pop() {
                match value {
                    RowValue::SQLBlockRead(read) => {
                        let semijoin = if holds {
                            &["exists", "in"][..]
                        } else {
                            &["not_in"]
                        };
                        let kind = read.kind.as_str();
                        if self.outer && ["exists", "in", "not_in"].contains(&kind)
                            || semijoin.contains(&kind) && reads_no_row(read)
                        {
                            self.compared.push(read.clone());
                        }
                    }
                    RowValue::SQLOperation(v) if v.kind == "not" => {
                        pending.extend(v.operands.iter().map(|operand| (operand, !holds)));
                    }
                    RowValue::SQLOperation(v)
                        if v.kind == "logical"
                            && v.original.operator(self.ast)
                                == Some(if holds { "and" } else { "or" }) =>
                    {
                        pending.extend(v.operands.iter().map(|operand| (operand, holds)));
                    }
                    _ => {}
                }
            }
            self.scalar(value, alias)
        }

        fn scalar(&mut self, value: &RowValue, alias: &str) -> Check<()> {
            let _frame = crate::frames::enter("scalar");
            let start = self.t.offset;
            match value {
                RowValue::SQLListOperation(v) => self.list_operation(v, alias, start),
                RowValue::SQLBlockRead(v) if matches!(v.kind.as_str(), "in" | "not_in") => {
                    self.block_membership(v, alias, start)
                }
                RowValue::SQLBlockRead(v) => self.block_read(v, alias, start),
                RowValue::SQLCapturedReference(v) => {
                    let reference = sub(v.original.original_ref());
                    self.ident("capture_scope", &sub(&v.capture.r#ref()), &v.scope.name)?;
                    self.syn("capture_qualifier", &reference, ".")?;
                    self.ident("capture_column", &sub(&v.column.terminal), &v.column.name)?;
                    self.span("capture", &reference, start);
                    Ok(())
                }
                RowValue::SQLStageReference(v) => {
                    let reference = sub(v.original.original_ref());
                    let scope = v.scope.as_ref().map_or(alias, |s| s.name.as_str());
                    self.ident("value_scope", &sub(&v.port), scope)?;
                    self.syn("value_qualifier", &reference, ".")?;
                    self.ident("value_column", &sub(&v.column.terminal), &v.column.name)?;
                    self.span("reference", &reference, start);
                    Ok(())
                }
                RowValue::SQLParameterRead(v) => self.parameter_read(v),
                RowValue::SQLOperation(v) => self.operation(v, alias, start),
                RowValue::SQLNull(v) => self.constant(&Chain::SQLNull(v.clone())),
                RowValue::SQLAnchor(v) => self.constant(&Chain::SQLAnchor(v.clone())),
                RowValue::SQLUnary(v) => self.constant(&Chain::SQLUnary(v.clone())),
            }
        }

        fn list_operation(
            &mut self,
            value: &SQLListOperation,
            alias: &str,
            start: i64,
        ) -> Check<()> {
            let reference = sub(value.original.original_ref());
            let read = &value.read;
            let port = sub(&value.port);
            let scope = read.scope.as_ref().map_or(alias, |s| s.name.as_str());
            let count = |r: &mut Self| -> Check<()> {
                r.ident("list_scope", &port, scope)?;
                r.syn("qualifier", &reference, ".")?;
                r.ident("list_count", &port, &read.count)
            };
            let operation = value.operation.as_str();
            if operation == "len" {
                count(self)?;
                self.span("list_operation", &reference, start);
                return Ok(());
            }
            self.syn("list_open", &reference, "CASE WHEN ")?;
            count(self)?;
            self.syn("list_present", &reference, " IS NULL THEN NULL ELSE ")?;
            if operation == "sum" {
                self.syn(
                    "list_sum_open",
                    &reference,
                    "COALESCE((SELECT CAST(SUM(CAST(",
                )?;
                self.scalar(value.operands.first().ok_or("IndexError")?, alias)?;
                self.syn(
                    "list_sum_cast",
                    &reference,
                    " AS pg_catalog.int8)) AS pg_catalog.int8)",
                )?;
            } else {
                self.syn("list_any_open", &reference, "EXISTS (SELECT 1")?;
            }
            self.syn("list_rows_open", &reference, " FROM ROWS FROM (")?;
            for (index, array) in read.arrays.iter().enumerate() {
                if index > 0 {
                    self.syn("separator", &reference, ", ")?;
                }
                self.syn("list_function", &reference, "pg_catalog.unnest(")?;
                self.ident("list_scope", &port, scope)?;
                self.syn("qualifier", &reference, ".")?;
                self.ident("list_array", &port, array)?;
                self.syn("list_function_close", &reference, ")")?;
            }
            self.syn("list_alias", &reference, ") AS ")?;
            let symbol = value.symbol.as_ref().ok_or("AttributeError: symbol")?;
            self.ident("list_rows_scope", &reference, &symbol.name)?;
            self.syn("list_columns_open", &reference, " (")?;
            let group = _original_collect(&read.group).ok_or("ValueError: list operation group")?;
            // `child_refs` reads the Collect on either path (the compiled lowering's lists).
            let children = group.collect.child_refs();
            for index in 0..read.arrays.len() {
                if index > 0 {
                    self.syn("separator", &reference, ", ")?;
                }
                let child = children.get(index).ok_or("IndexError")?;
                self.ident("list_column", &sub(child), &format!("c{index}"))?;
            }
            self.syn("list_columns_close", &reference, ")")?;
            let test = if operation == "any" {
                Some(value.operands.first().ok_or("IndexError")?)
            } else if value.operands.len() == 2 {
                Some(&value.operands[1])
            } else {
                None
            };
            if let Some(test) = test {
                self.syn("list_where", &reference, " WHERE ")?;
                self.scalar(test, alias)?;
            }
            let close = if operation == "sum" {
                "), 0) END"
            } else {
                ") END"
            };
            self.syn("list_close", &reference, close)?;
            self.span("list_operation", &reference, start);
            Ok(())
        }

        fn block_membership(&mut self, value: &SQLBlockRead, alias: &str, start: i64) -> Check<()> {
            use pietto_plan::_project::project_sql_emission_parameters::OriginalRef;
            if let (Some(rewrite), "not_in", OriginalRef::Project(site)) = (
                self.rewrite,
                value.kind.as_str(),
                value.original.original_ref(),
            ) && rewrite.rewrites(ProjectSQLRewriteRule::R1, &site)
            {
                return self.guarded_not_in(value, alias, start);
            }
            let reference = sub(value.original.original_ref());
            let target = &value.target;
            let (Some((name, _)), [operand]) =
                (rows::block_read_column(target), value.operands.as_slice())
            else {
                return Err("ValueError: membership read shape");
            };
            let use_ref = sub(&target.r#use.r#ref());
            let (open, close) = if self.compares(value) {
                ("((", ")) = 1)")
            } else {
                ("(", "))")
            };
            self.syn("in_open", &reference, open)?;
            self.scalar(operand, alias)?;
            let operator = if value.kind == "not_in" {
                " NOT IN ("
            } else {
                " IN ("
            };
            self.syn("in_operator", &reference, operator)?;
            self.syn("in_select", &reference, "SELECT ")?;
            self.ident("in_column_scope", &use_ref, &target.symbol.name)?;
            self.syn("in_column_qualifier", &use_ref, ".")?;
            let mut copied = false;
            match (&target.source, &target.producer) {
                (Some(source), Producer::Source(bound)) => {
                    let relation = sub(&source.r#ref());
                    self.ident("in_source_column", &relation, &name)?;
                    self.syn("in_from", &reference, " FROM ")?;
                    self.ident("in_namespace", &relation, &bound.namespace)?;
                    self.syn("in_qualifier", &relation, ".")?;
                    self.ident("in_relation", &relation, &bound.name)?;
                }
                (None, Producer::Unit(unit)) if _inline_body(unit) => {
                    if unit_len(unit) == 0 {
                        return Err("IndexError");
                    }
                    let terminal = sub(&unit_column(unit, 0).terminal);
                    let producer = unit_subject(unit)?;
                    self.ident("in_column", &terminal, &name)?;
                    self.syn("in_from", &reference, " FROM ")?;
                    self.syn("inline_open", &producer, "(")?;
                    let outer = std::mem::take(&mut self.outer);
                    self.inline_select(unit)?;
                    self.outer = outer;
                    self.syn("inline_close", &producer, ")")?;
                }
                (None, Producer::Unit(unit)) => {
                    let binding = &unit.cte_columns().first().ok_or("IndexError")?.binding;
                    self.ident("in_column", &sub(binding), &name)?;
                    self.syn("in_from", &reference, " FROM ")?;
                    copied = self.unit_read(unit, "in_reference", &unit_subject(unit)?)?;
                }
                _ => return Err("AttributeError: producer"),
            }
            self.syn("in_alias", &use_ref, " AS ")?;
            self.ident("in_scope", &use_ref, &target.symbol.name)?;
            if let Producer::Unit(unit) = &target.producer {
                self.copy_columns(unit, copied)?;
            }
            self.syn("in_close", &reference, close)?;
            self.span("relation_membership", &reference, start);
            Ok(())
        }

        /// Phase88 88A R1's form of a rewritten `v NOT IN r`: three reads of the producer's own
        /// CTE or source, the first testing `<e>.<c> = v`, the second `<e>.<c> IS NULL`, the
        /// third none, beside `v IS NOT NULL` (`docs/language.md`, Rewrite rules).
        fn guarded_not_in(&mut self, value: &SQLBlockRead, alias: &str, start: i64) -> Check<()> {
            let reference = sub(value.original.original_ref());
            let [operand] = value.operands.as_slice() else {
                return Err("ValueError: membership read shape");
            };
            self.syn("not_in_match_open", &reference, "(NOT EXISTS (SELECT ")?;
            self.guarded_read(value, &reference, true)?;
            self.syn("not_in_match_equal", &reference, " = ")?;
            self.scalar(operand, alias)?;
            self.syn("not_in_null_open", &reference, ") AND NOT EXISTS (SELECT ")?;
            self.guarded_read(value, &reference, true)?;
            self.syn("not_in_null_close", &reference, " IS NULL) AND (")?;
            self.scalar(operand, alias)?;
            self.syn(
                "not_in_empty_open",
                &reference,
                " IS NOT NULL OR NOT EXISTS (SELECT ",
            )?;
            self.guarded_read(value, &reference, false)?;
            self.syn("not_in_close", &reference, ")))")?;
            self.span("relation_membership", &reference, start);
            Ok(())
        }

        /// One read of R1's form: `1 FROM <producer> AS <e>`, then ` WHERE <e>.<c>` when it
        /// tests the column; a correlated (inline) producer has no such form.
        fn guarded_read(
            &mut self,
            value: &SQLBlockRead,
            reference: &RenderSubject,
            column: bool,
        ) -> Check<()> {
            let target = &value.target;
            let use_ref = sub(&target.r#use.r#ref());
            let (name, _) =
                rows::block_read_column(target).ok_or("ValueError: membership read shape")?;
            self.t.take(
                "literal",
                "not_in_sentinel",
                reference,
                Some(SENTINEL),
                false,
            )?;
            self.syn("not_in_from", reference, " FROM ")?;
            let (role, subject) = match (&target.source, &target.producer) {
                (Some(source), Producer::Source(bound)) => {
                    let relation = sub(&source.r#ref());
                    self.ident("in_namespace", &relation, &bound.namespace)?;
                    self.syn("in_qualifier", &relation, ".")?;
                    self.ident("in_relation", &relation, &bound.name)?;
                    ("in_source_column", relation)
                }
                (None, Producer::Unit(unit)) if !_inline_body(unit) => {
                    let binding = &unit.cte_columns().first().ok_or("IndexError")?.binding;
                    let symbol = unit.symbol().ok_or("AttributeError: symbol")?;
                    self.ident("in_reference", &unit_subject(unit)?, &symbol.name)?;
                    ("in_column", sub(binding))
                }
                _ => return Err("AttributeError: producer"),
            };
            self.syn("in_alias", &use_ref, " AS ")?;
            self.ident("in_scope", &use_ref, &target.symbol.name)?;
            if column {
                self.syn("not_in_where", reference, " WHERE ")?;
                self.ident("in_column_scope", &use_ref, &target.symbol.name)?;
                self.syn("in_column_qualifier", &use_ref, ".")?;
                self.ident(role, &subject, &name)?;
            }
            Ok(())
        }

        fn compares(&self, value: &SQLBlockRead) -> bool {
            (self.compared.iter()).any(|read| std::ptr::eq(&**read, value))
        }

        fn block_read(&mut self, value: &SQLBlockRead, alias: &str, start: i64) -> Check<()> {
            let reference = sub(value.original.original_ref());
            let target = &value.target;
            let use_ref = sub(&target.r#use.r#ref());
            let mut close = ")";
            let kind: &'static str = match value.kind.as_str() {
                "scalar" => {
                    let (name, _) = value
                        .column
                        .and_then(|column| rows::block_column(target, column))
                        .ok_or("ValueError: scalar read column")?;
                    self.syn("scalar_open", &reference, "(")?;
                    self.syn("scalar_select", &reference, "SELECT ")?;
                    self.ident("scalar_scope", &use_ref, &target.symbol.name)?;
                    self.syn("scalar_column_qualifier", &reference, ".")?;
                    self.ident("scalar_column", &reference, &name)?;
                    "scalar"
                }
                "exists" => {
                    let mut open = "EXISTS (";
                    if self.compares(value) {
                        (open, close) = ("(EXISTS (", ") = 1)");
                    }
                    self.syn("exists_open", &reference, open)?;
                    self.syn("exists_select", &reference, "SELECT ")?;
                    self.t.take(
                        "literal",
                        "exists_sentinel",
                        &reference,
                        Some(SENTINEL),
                        false,
                    )?;
                    "exists"
                }
                _ => return Err("ValueError: block read kind"),
            };
            self.syn(&format!("{kind}_from"), &reference, " FROM ")?;
            let mut copied = false;
            match (&target.source, &target.producer) {
                (Some(source), Producer::Source(bound)) => {
                    let relation = sub(&source.r#ref());
                    self.ident(&format!("{kind}_namespace"), &relation, &bound.namespace)?;
                    self.syn(&format!("{kind}_qualifier"), &relation, ".")?;
                    self.ident(&format!("{kind}_relation"), &relation, &bound.name)?;
                }
                (None, Producer::Unit(unit)) if _inline_body(unit) => {
                    let producer = unit_subject(unit)?;
                    self.syn("inline_open", &producer, "(")?;
                    let outer = std::mem::take(&mut self.outer);
                    self.inline_select(unit)?;
                    self.outer = outer;
                    self.syn("inline_close", &producer, ")")?;
                }
                (None, Producer::Unit(unit)) => {
                    let producer = unit_subject(unit)?;
                    copied = self.unit_read(unit, &format!("{kind}_reference"), &producer)?;
                }
                _ => return Err("AttributeError: producer"),
            }
            self.syn(&format!("{kind}_alias"), &use_ref, " AS ")?;
            self.ident(&format!("{kind}_scope"), &use_ref, &target.symbol.name)?;
            if let Producer::Unit(unit) = &target.producer {
                self.copy_columns(unit, copied)?;
            }
            if let Some(predicate) = &value.predicate {
                self.syn("exists_where", &reference, " WHERE ")?;
                self.scalar(predicate, alias)?;
            }
            self.syn(&format!("{kind}_close"), &reference, close)?;
            self.span(kind, &reference, start);
            Ok(())
        }

        fn parameter_read(&mut self, value: &SQLParameterRead) -> Check<()> {
            let start = self.t.offset;
            let reference = sub(value.original.r#ref());
            // `value.original.parameter.tag`: a plan parameter read or a window argument.
            let tag = match &value.original {
                Original::Expression(E::ProjectSQLParameterRead(read)) => {
                    read.parameter.tag.clone()
                }
                Original::Compiled(
                    pietto_plan::_project::project_sql_plan_expressions::CompiledPlanValue::CompiledParameterRead(read),
                ) => read.parameter.tag.clone(),
                Original::WindowArgument(argument) => argument
                    .parameter
                    .as_ref()
                    .ok_or("AttributeError: parameter")?
                    .tag
                    .clone(),
                _ => return Err("AttributeError: parameter"),
            };
            let opening = if self.family == "mysql" && tag == "UUID" {
                "UUID_TO_BIN("
            } else {
                "CAST("
            };
            self.syn("anchor_open", &reference, opening)?;
            let placeholder = if self.pg() {
                format!("${}", value.r#use.server_index)
            } else {
                "?".to_owned()
            };
            self.t
                .take("parameter", &tag, &reference, Some(&placeholder), false)?;
            let storage = &value.realization.storage;
            let decimal = storage
                .get("precision")
                .and_then(rows::int_of)
                .zip(storage.get("scale").and_then(rows::int_of));
            let suffix = parameters::anchor_suffix(&value.physical_type, decimal)
                .map_err(|_| "ValueError")?;
            self.syn("anchor_close", &reference, &suffix)?;
            self.span("anchor", &reference, start);
            Ok(())
        }

        fn constant(&mut self, value: &Chain) -> Check<()> {
            let ast = self.ast;
            let nodes = parameters::value_nodes(value);
            let (leaf, wrappers) = nodes.split_last().ok_or("IndexError")?;
            let mut opened = Vec::new();
            for node in wrappers {
                opened.push((node, self.t.offset));
                let reference = sub(node.original().r#ref());
                if let ValueNode::SQLUnary(_) = node {
                    let operator = node
                        .original()
                        .operator(ast)
                        .ok_or("AttributeError: operator")?;
                    self.syn("unary_open", &reference, &format!("({operator}"))?;
                } else {
                    self.syn("anchor_open", &reference, "CAST(")?;
                }
            }
            // The renderer's role: the tag, "" for an untagged leaf (Python's None; a compiled NULL).
            let tag = parameters::tag_of(ast, leaf.original()).unwrap_or_default();
            match leaf {
                ValueNode::SQLParameter(parameter) => {
                    let placeholder = if self.pg() {
                        format!("${}", parameter.r#use.server_index)
                    } else {
                        "?".to_owned()
                    };
                    self.t.take(
                        "parameter",
                        tag,
                        &sub(&parameter.site),
                        Some(&placeholder),
                        false,
                    )?;
                }
                ValueNode::SQLNull(null) => {
                    let token = parameters::literal_token(ast, leaf, self.family);
                    self.t
                        .take("literal", tag, &sub(&null.site), Some(&token), false)?;
                }
                ValueNode::SQLLiteral(literal) => {
                    let token = parameters::literal_token(ast, leaf, self.family);
                    self.t
                        .take("literal", tag, &sub(&literal.site), Some(&token), false)?;
                }
                _ => return Err("AttributeError: site"),
            }
            for (node, start) in opened.into_iter().rev() {
                let reference = sub(node.original().r#ref());
                match node {
                    ValueNode::SQLUnary(_) => {
                        self.syn("unary_close", &reference, ")")?;
                        self.span("unary", &reference, start);
                    }
                    ValueNode::SQLAnchor(anchor) => {
                        let suffix = parameters::anchor_suffix(&anchor.physical_type, None)
                            .map_err(|_| "ValueError")?;
                        self.syn("anchor_close", &reference, &suffix)?;
                        self.span("anchor", &reference, start);
                    }
                    _ => return Err("AttributeError: physical_type"),
                }
            }
            Ok(())
        }

        fn operation(&mut self, value: &Arc<SQLOperation>, alias: &str, start: i64) -> Check<()> {
            let ast = self.ast;
            let pg = self.pg();
            let reference = sub(value.original.original_ref());
            let operands = &value.operands;
            let at = |i: usize| operands.get(i).ok_or("IndexError");
            let tag = value.realization.tag.as_str();
            match value.kind.as_str() {
                "sign" => {
                    let operator = value.original.operator(ast).ok_or("AttributeError")?;
                    if !matches!(operator, "+" | "-") {
                        return Err("ValueError: unary operator");
                    }
                    self.syn("unary_open", &reference, &format!("({operator}"))?;
                    self.operand(value, 0, alias)?;
                    self.syn("unary_close", &reference, ")")?;
                    self.span("unary", &reference, start);
                    return Ok(());
                }
                "not" => {
                    self.syn("not_open", &reference, "(NOT ")?;
                    self.scalar(at(0)?, alias)?;
                    self.syn("not_close", &reference, ")")?;
                    self.span("not", &reference, start);
                    return Ok(());
                }
                "null_test" => {
                    self.syn("is_null_open", &reference, "(")?;
                    self.scalar(at(0)?, alias)?;
                    let test = if value.original.negated(ast) {
                        " IS NOT NULL"
                    } else {
                        " IS NULL"
                    };
                    self.syn("is_null_test", &reference, test)?;
                    self.syn("is_null_close", &reference, ")")?;
                    self.span("is_null", &reference, start);
                    return Ok(());
                }
                "between" => {
                    // A PostgreSQL Text constant or parameter ends in a COLLATE, which a lower
                    // bound, a `b_expr`, holds only inside parentheses.
                    let collated = match at(1)? {
                        RowValue::SQLAnchor(low) => low.physical_type == "pg_text",
                        RowValue::SQLParameterRead(low) => low.physical_type == "pg_text",
                        _ => false,
                    };
                    let (operator, separator) = if collated {
                        (" BETWEEN (", ") AND ")
                    } else {
                        (" BETWEEN ", " AND ")
                    };
                    self.syn("between_open", &reference, "(")?;
                    self.scalar(at(0)?, alias)?;
                    self.syn("between_operator", &reference, operator)?;
                    self.scalar(at(1)?, alias)?;
                    self.syn("between_separator", &reference, separator)?;
                    self.scalar(at(2)?, alias)?;
                    self.syn("between_close", &reference, ")")?;
                    self.span("between", &reference, start);
                    return Ok(());
                }
                "scalar_call" => return self.scalar_call(value, alias, start),
                "conditional" => {
                    self.syn("conditional_open", &reference, "(CASE WHEN ")?;
                    self.scalar(at(1)?, alias)?;
                    self.syn("conditional_then", &reference, " THEN ")?;
                    self.scalar(at(0)?, alias)?;
                    self.syn("conditional_else", &reference, " ELSE ")?;
                    self.scalar(at(2)?, alias)?;
                    self.syn("conditional_close", &reference, " END)")?;
                    self.span("conditional", &reference, start);
                    return Ok(());
                }
                "membership" => {
                    let negated = value.original.negated(ast);
                    if operands.len() == 1 {
                        let constant = if negated { "TRUE" } else { "FALSE" };
                        self.syn("membership_constant", &reference, constant)?;
                    } else {
                        self.syn("membership_open", &reference, "(")?;
                        self.scalar(at(0)?, alias)?;
                        let operator = if negated { " NOT IN (" } else { " IN (" };
                        self.syn("membership_operator", &reference, operator)?;
                        for (position, operand) in operands.iter().skip(1).enumerate() {
                            if position > 0 {
                                self.syn("membership_separator", &reference, ", ")?;
                            }
                            self.scalar(operand, alias)?;
                        }
                        self.syn("membership_close", &reference, "))")?;
                    }
                    self.span("membership", &reference, start);
                    return Ok(());
                }
                "cast" => {
                    let open = if tag == "Text" { "(CAST(" } else { "CAST(" };
                    self.syn("cast_open", &reference, open)?;
                    self.scalar(at(0)?, alias)?;
                    let close = match tag {
                        "Float" if pg => " AS pg_catalog.float8)",
                        "Float" => " AS DOUBLE)",
                        _ => " AS pg_catalog.text) COLLATE \"C\")",
                    };
                    self.syn("cast_close", &reference, close)?;
                    self.span("cast", &reference, start);
                    return Ok(());
                }
                _ => {}
            }
            let operator = value
                .original
                .operator(ast)
                .ok_or("AttributeError: operator")?;
            if value.kind == "comparison" && matches!(operator, "like" | "not like") {
                self.syn("comparison_open", &reference, "(")?;
                self.scalar(at(0)?, alias)?;
                self.syn(
                    "comparison_operator",
                    &reference,
                    &operator_token(value, operator).ok_or("KeyError: operator")?,
                )?;
                self.scalar(at(1)?, alias)?;
                self.syn("comparison_escape", &reference, " ESCAPE '!'")?;
                self.syn("comparison_close", &reference, ")")?;
                self.span("comparison", &reference, start);
                return Ok(());
            }
            // S15: a MySQL cell is the plain `(l % r)`.
            if value.kind == "arithmetic" && operator == "%" && tag == "Float" && pg {
                use pietto_observe::_project::project_sql_emission_portable_schema::FLOAT_REMAINDER_TOKENS as T;
                self.syn("float_remainder_open", &reference, T[0])?;
                self.operand(value, 0, alias)?;
                self.syn("float_remainder_between", &reference, T[1])?;
                self.operand(value, 1, alias)?;
                self.syn("float_remainder_close", &reference, T[2])?;
                self.span("binary", &reference, start);
                return Ok(());
            }
            if pg && value.kind == "arithmetic" && tag == "Decimal" && {
                let realizations: Vec<_> = operands
                    .iter()
                    .map(|o| rows::realization_of(ast, o, "postgres"))
                    .collect();
                let mut scales: Vec<Option<&Value>> = Vec::new();
                for realization in &realizations {
                    let scale = realization.storage.get("scale");
                    if !scales.contains(&scale) {
                        scales.push(scale);
                    }
                }
                let mut tags: Vec<&str> = realizations.iter().map(|r| r.tag.as_str()).collect();
                tags.sort_unstable();
                tags.dedup();
                matches!(operator, "+" | "-") && scales.len() > 1 || tags == ["Decimal", "Int"]
            } {
                let storage = &value.realization.storage;
                let precision = storage.get("precision").and_then(rows::int_of);
                let scale = storage.get("scale").and_then(rows::int_of);
                let (Some(precision), Some(scale), true) =
                    (precision, scale, matches!(operator, "+" | "-" | "*"))
                else {
                    return Err("ValueError: unrenderable Decimal arithmetic");
                };
                self.syn("decimal_arithmetic_open", &reference, "CAST((")?;
                self.operand(value, 0, alias)?;
                self.syn(
                    "arithmetic_operator",
                    &reference,
                    &operator_token(value, operator).ok_or("KeyError: operator")?,
                )?;
                self.operand(value, 1, alias)?;
                self.syn(
                    "decimal_arithmetic_close",
                    &reference,
                    &format!(") AS pg_catalog.numeric({precision}, {scale}))"),
                )?;
                self.span("binary", &reference, start);
                return Ok(());
            }
            if self.family == "mysql"
                && value.kind == "arithmetic"
                && operator == "*"
                && tag == "Float"
                && !operands
                    .iter()
                    .all(|operand| _float_literal_value(ast, operand).is_some())
            {
                for (position, (role, text)) in PRODUCT_GUARD.iter().enumerate() {
                    if position > 0 {
                        self.operand(value, (position - 1) % 2, alias)?;
                    }
                    self.syn(role, &reference, text)?;
                }
                self.span("binary", &reference, start);
                return Ok(());
            }
            let roles = OPERATORS
                .iter()
                .find(|(kind, _)| *kind == value.kind)
                .map(|(_, roles)| *roles)
                .ok_or("KeyError: operation kind")?;
            self.syn(roles[0], &reference, "(")?;
            self.operand(value, 0, alias)?;
            self.syn(
                roles[1],
                &reference,
                &operator_token(value, operator).ok_or("KeyError: operator")?,
            )?;
            self.operand(value, 1, alias)?;
            self.syn(roles[2], &reference, ")")?;
            self.span(roles[3], &reference, start);
            Ok(())
        }

        fn scalar_call(&mut self, value: &Arc<SQLOperation>, alias: &str, start: i64) -> Check<()> {
            let reference = sub(value.original.original_ref());
            let operands = &value.operands;
            let at = |i: usize| operands.get(i).ok_or("IndexError");
            let tag = value.realization.tag.as_str();
            let name = value
                .original
                .callee_name()
                .ok_or("AttributeError: callee")?;
            let spelling = call_spelling(self.family, name)?;
            let pg = self.pg();
            let family_error = "ValueError: scalar call family";
            match name {
                "now" => {
                    let opening = match self.family {
                        "postgres" => "(statement_timestamp() AT TIME ZONE 'UTC'",
                        "mysql" => "UTC_TIMESTAMP(6",
                        _ => return Err(family_error),
                    };
                    if !operands.is_empty() {
                        return Err(family_error);
                    }
                    self.syn("scalar_call_open", &reference, opening)?;
                    self.syn("scalar_call_close", &reference, ")")?;
                }
                "round" if self.family == "mysql" && tag == "Decimal" => {
                    let (p, s) = rows::_decimal_parameters(self.family, &value.realization)
                        .ok_or("ValueError: Decimal round")?;
                    self.syn("scalar_call_open", &reference, "CAST(ROUND(")?;
                    self.scalar(at(0)?, alias)?;
                    match operands.len() {
                        1 => {}
                        2 => {
                            self.syn("scalar_call_separator", &reference, ", ")?;
                            self.scalar(at(1)?, alias)?;
                        }
                        _ => return Err("ValueError: scalar call arity"),
                    }
                    self.syn(
                        "scalar_call_close",
                        &reference,
                        &format!(") AS DECIMAL({p},{s}))"),
                    )?;
                }
                "round" if self.family == "mysql" && tag == "Float" && operands.len() == 1 => {
                    self.syn("scalar_call_open", &reference, "(CASE WHEN ABS(")?;
                    self.scalar(at(0)?, alias)?;
                    for separator in [
                        " - TRUNCATE(",
                        ", 0)) >= 0.5 THEN TRUNCATE(",
                        ", 0) + CASE WHEN ",
                        " < 0 THEN -1.0 ELSE 1.0 END ELSE TRUNCATE(",
                    ] {
                        self.syn("scalar_call_separator", &reference, separator)?;
                        self.scalar(at(0)?, alias)?;
                    }
                    self.syn("scalar_call_close", &reference, ", 0) END)")?;
                }
                "round" => {
                    if !pg {
                        return Err(family_error);
                    }
                    match (operands.len(), tag) {
                        (2, _) => {
                            self.syn("scalar_call_open", &reference, "round(")?;
                            self.scalar(at(0)?, alias)?;
                            self.syn("scalar_call_separator", &reference, ", CAST(")?;
                            self.scalar(at(1)?, alias)?;
                            self.syn("scalar_call_close", &reference, " AS pg_catalog.int4))")?;
                        }
                        (1, "Decimal") => {
                            self.syn("scalar_call_open", &reference, "round(")?;
                            self.scalar(at(0)?, alias)?;
                            self.syn("scalar_call_close", &reference, ")")?;
                        }
                        (1, "Float") => {
                            for (role, text) in [
                                ("scalar_call_open", "(CASE WHEN abs(("),
                                ("scalar_call_separator", ") - trunc("),
                                ("scalar_call_separator", ") ) >= 0.5 THEN trunc("),
                                ("scalar_call_separator", " ) + (CASE WHEN "),
                                (
                                    "scalar_call_separator",
                                    " < 0 THEN -1.0 ELSE 1.0 END) ELSE trunc(",
                                ),
                            ] {
                                self.syn(role, &reference, text)?;
                                self.scalar(at(0)?, alias)?;
                            }
                            self.syn("scalar_call_close", &reference, " ) END)")?;
                        }
                        _ => return Err("ValueError: scalar call arity"),
                    }
                }
                "lpad" | "add_months" => {
                    let (mut texts, positions): (&[&str], &[usize]) = if name == "lpad" {
                        (
                            &[
                                "(CASE WHEN length(",
                                ") >= ",
                                " THEN ",
                                " ELSE lpad(",
                                ", CAST(",
                                " AS pg_catalog.int4), ",
                                ") END)",
                            ],
                            &[0, 1, 0, 0, 1, 2],
                        )
                    } else {
                        (
                            &[
                                "CAST((",
                                " + make_interval(months => CAST(",
                                " AS pg_catalog.int4))) AS date)",
                            ],
                            &[0, 1],
                        )
                    };
                    if self.family == "mysql" && name == "lpad" {
                        texts = &[
                            "CASE WHEN CHAR_LENGTH(",
                            ") >= ",
                            " THEN ",
                            " ELSE LPAD(",
                            ", ",
                            ", ",
                            ") END",
                        ];
                    } else if self.family == "mysql" && name == "add_months" {
                        texts = &["DATE_ADD(", ", INTERVAL ", " MONTH)"];
                    } else if !pg {
                        return Err(family_error);
                    }
                    if Some(operands.len()) != positions.iter().max().map(|max| max + 1) {
                        return Err(family_error);
                    }
                    for (index, text) in texts.iter().enumerate() {
                        let role = if index == 0 {
                            "scalar_call_open"
                        } else if index == positions.len() {
                            "scalar_call_close"
                        } else {
                            "scalar_call_separator"
                        };
                        self.syn(role, &reference, text)?;
                        if index < positions.len() {
                            self.scalar(at(positions[index])?, alias)?;
                        }
                    }
                }
                "date_trunc" if self.family == "mysql" && operands.len() == 2 => {
                    let literal = rows::_static_literal_value(self.ast, at(0)?);
                    let (unit, format) =
                        rows::mysql_truncation_format(&literal).ok_or(family_error)?;
                    let target = if tag == "Date" { "DATE" } else { "DATETIME(6)" };
                    self.syn("scalar_call_open", &reference, "CASE ")?;
                    self.scalar(at(0)?, alias)?;
                    self.syn(
                        "scalar_call_separator",
                        &reference,
                        &format!(" WHEN '{unit}' THEN CAST(DATE_FORMAT("),
                    )?;
                    self.scalar(at(1)?, alias)?;
                    self.syn(
                        "scalar_call_close",
                        &reference,
                        &format!(", '{format}') AS {target}) END"),
                    )?;
                }
                "date_trunc" => {
                    if !pg || operands.len() != 2 {
                        return Err(family_error);
                    }
                    let date = tag == "Date";
                    let opening = if date {
                        "CAST(date_trunc("
                    } else {
                        "date_trunc("
                    };
                    self.syn("scalar_call_open", &reference, opening)?;
                    self.scalar(at(0)?, alias)?;
                    let between = if date { ", CAST(" } else { ", " };
                    self.syn("scalar_call_separator", &reference, between)?;
                    self.scalar(at(1)?, alias)?;
                    let close = if date { " AS timestamp))" } else { ")" };
                    self.syn("scalar_call_close", &reference, close)?;
                    if date {
                        self.syn("scalar_call_close", &reference, " AS date)")?;
                    }
                }
                "substr" => {
                    let opening = if pg { "substring(" } else { "SUBSTRING(" };
                    self.syn("scalar_call_open", &reference, opening)?;
                    self.scalar(at(0)?, alias)?;
                    for (position, separator) in [(1, " FROM "), (2, " FOR ")] {
                        let separator = if pg { separator } else { ", " };
                        self.syn("scalar_call_separator", &reference, separator)?;
                        if pg {
                            self.syn("scalar_call_index_cast_open", &reference, "CAST(")?;
                        }
                        self.scalar(at(position)?, alias)?;
                        if pg {
                            self.syn(
                                "scalar_call_index_cast_close",
                                &reference,
                                " AS pg_catalog.int4)",
                            )?;
                        }
                    }
                    self.syn("scalar_call_close", &reference, ")")?;
                }
                "len" => {
                    let spelling = spelling.expect("assert spelling is not None");
                    self.syn("scalar_call_open", &reference, &format!("CAST({spelling}("))?;
                    self.scalar(at(0)?, alias)?;
                    let cast = if pg { "pg_catalog.int8" } else { "SIGNED" };
                    self.syn("scalar_call_close", &reference, &format!(") AS {cast})"))?;
                }
                "date_of" => {
                    let (open, close) = if pg {
                        ("CAST(", " AS date)")
                    } else {
                        ("DATE(", ")")
                    };
                    self.syn("scalar_call_open", &reference, open)?;
                    self.scalar(at(0)?, alias)?;
                    self.syn("scalar_call_close", &reference, close)?;
                }
                "same_value" => {
                    if operands.len() != 2 {
                        return Err("ValueError: scalar call arity");
                    }
                    self.syn("scalar_call_open", &reference, "(")?;
                    self.scalar(at(0)?, alias)?;
                    let operator = if pg {
                        " IS NOT DISTINCT FROM "
                    } else {
                        " <=> "
                    };
                    self.syn("scalar_call_separator", &reference, operator)?;
                    self.scalar(at(1)?, alias)?;
                    self.syn("scalar_call_close", &reference, ")")?;
                }
                "matches" => {
                    if operands.len() != 2 {
                        return Err("ValueError: scalar call arity");
                    }
                    self.syn(
                        "scalar_call_open",
                        &reference,
                        if pg { "(" } else { "REGEXP_LIKE(" },
                    )?;
                    self.scalar(at(0)?, alias)?;
                    self.syn(
                        "scalar_call_separator",
                        &reference,
                        if pg { " ~ " } else { ", " },
                    )?;
                    self.scalar(at(1)?, alias)?;
                    self.syn(
                        "scalar_call_close",
                        &reference,
                        if pg { ")" } else { ", 'c')" },
                    )?;
                }
                "contains" | "starts_with" | "ends_with" => {
                    if operands.len() != 2 {
                        return Err("ValueError: scalar call arity");
                    }
                    if name == "contains" {
                        let opening = if pg { "(strpos(" } else { "(INSTR(" };
                        self.syn("scalar_call_open", &reference, opening)?;
                        self.scalar(at(0)?, alias)?;
                        self.syn("scalar_call_separator", &reference, ", ")?;
                        self.scalar(at(1)?, alias)?;
                        self.syn("scalar_call_close", &reference, ") > 0)")?;
                    } else {
                        let function = match (name, pg) {
                            ("starts_with", true) => "left",
                            ("starts_with", false) => "LEFT",
                            (_, true) => "right",
                            (_, false) => "RIGHT",
                        };
                        self.syn("scalar_call_open", &reference, &format!("({function}("))?;
                        self.scalar(at(0)?, alias)?;
                        self.syn("scalar_call_separator", &reference, ", ")?;
                        let length = if pg { "length(" } else { "CHAR_LENGTH(" };
                        self.syn("scalar_call_nested_open", &reference, length)?;
                        self.scalar(at(1)?, alias)?;
                        self.syn("scalar_call_nested_close", &reference, ")")?;
                        self.syn("scalar_call_operator", &reference, " ) = ")?;
                        self.scalar(at(1)?, alias)?;
                        self.syn("scalar_call_close", &reference, ")")?;
                    }
                }
                "sign" | "year" | "month" | "day" | "hour" | "minute" => {
                    if pg && name != "sign" {
                        let open = format!("CAST(EXTRACT({} FROM ", name.to_uppercase());
                        self.syn("scalar_call_open", &reference, &open)?;
                        self.scalar(at(0)?, alias)?;
                        self.syn("scalar_call_close", &reference, ") AS pg_catalog.int8)")?;
                    } else {
                        let function = if pg {
                            name.to_owned()
                        } else {
                            name.to_uppercase()
                        };
                        let cast = if pg { "pg_catalog.int8" } else { "SIGNED" };
                        self.syn("scalar_call_open", &reference, &format!("CAST({function}("))?;
                        self.scalar(at(0)?, alias)?;
                        self.syn("scalar_call_close", &reference, &format!(") AS {cast})"))?;
                    }
                }
                _ => {
                    let Some(spelling) = spelling.filter(|_| !operands.is_empty()) else {
                        return Err("ValueError: scalar call spelling");
                    };
                    let (opening, closing) = if name == "concat" && self.family == "mysql" {
                        // CONCAT metadata depends on storage widths and literal bytes.
                        let Some(width) = value
                            .realization
                            .domain
                            .get("max_characters")
                            .and_then(rows::int_wide)
                            .filter(|w| (0..=16383).contains(w))
                        else {
                            return Err("ValueError: concat width");
                        };
                        (
                            "CAST(CONCAT(".to_owned(),
                            format!(
                                ") AS CHAR({width}) CHARACTER SET utf8mb4) COLLATE utf8mb4_0900_bin"
                            ),
                        )
                    } else if name == "nullif" && self.family == "mysql" && tag == "Timestamp" {
                        // MySQL types this NULLIF as VARCHAR; the cast of its
                        // text is the DATETIME(6) the realization claims.
                        (
                            "CAST(CAST(NULLIF(".to_owned(),
                            ") AS CHAR) AS DATETIME(6))".to_owned(),
                        )
                    } else {
                        (format!("{spelling}("), ")".to_owned())
                    };
                    self.syn("scalar_call_open", &reference, &opening)?;
                    let separator = if spelling.is_empty() { " || " } else { ", " };
                    for position in 0..operands.len() {
                        if position > 0 {
                            self.syn("scalar_call_separator", &reference, separator)?;
                        }
                        self.operand(value, position, alias)?;
                    }
                    self.syn("scalar_call_close", &reference, &closing)?;
                }
            }
            self.span("scalar_call", &reference, start);
            Ok(())
        }

        /// A nested group: its count, then each array, all under one scope.
        fn carriers(
            &mut self,
            carriers: &Carriers,
            scope: &str,
            role: &str,
            subject: &RenderSubject,
            expression: Option<&RenderSubject>,
        ) -> Check<()> {
            if carriers.len() < 2 {
                return Err("ValueError: nested group without arrays");
            }
            for (index, (read, label, carrier)) in carriers.iter().enumerate() {
                let carrier = sub(carrier);
                if index > 0 {
                    self.syn("separator", &carrier, ", ")?;
                }
                let start = self.t.offset;
                self.ident(role, subject, scope)?;
                self.syn("qualifier", &carrier, ".")?;
                self.ident("collect_carrier_column", &carrier, read)?;
                if index == 0
                    && let Some(expression) = expression
                {
                    self.span("reference", expression, start);
                }
                self.syn("alias", &carrier, " AS ")?;
                self.ident("label", &carrier, label)?;
            }
            Ok(())
        }

        /// ROW_NUMBER over exactly the keys, one per ORDER item, no NULLS.
        fn ordinal(&mut self, value: &CollectOrdinal) -> Check<()> {
            let reference = sub(&value.order.order.r#ref());
            if value.keys.is_empty() {
                return Err("ValueError: ordinal without keys");
            }
            self.syn("ordinal_window", &reference, "ROW_NUMBER() OVER (ORDER BY ")?;
            for (position, (item, name, item_direction)) in value.keys.iter().enumerate() {
                let item_ref = sub(&item.item.r#ref());
                if position > 0 {
                    self.syn("order_separator", &item_ref, ", ")?;
                }
                self.ident(
                    "order_scope",
                    &sub(&item.port.plan_ref()),
                    &value.scope.name,
                )?;
                self.syn("order_qualifier", &item_ref, ".")?;
                self.ident("order_column", &sub(&item.read.terminal), name)?;
                self.syn("order_direction", &item_ref, direction(item_direction)?)?;
            }
            self.syn("ordinal_window", &reference, ")")?;
            self.syn("alias", &reference, " AS ")?;
            self.ident("ordinal_column", &reference, &value.symbol.name)
        }

        /// LEFT ... ON TRUE: one single-row aggregate per parent row that reads only its own
        /// collected terminal under its own alias.
        fn collect_lateral(&mut self, lateral: &CollectLateral) -> Check<()> {
            let reference = sub(&lateral.collect.r#ref());
            let target = &lateral.target;
            let use_ref = sub(&target.r#use.r#ref());
            let scope = target.symbol.name.as_str();
            let unit = match &target.producer {
                Producer::Unit(unit @ Unit::Result(_)) if !lateral.arrays.is_empty() => unit,
                _ => return Err("ValueError: collect lateral shape"),
            };
            self.syn("collect_lateral_open", &reference, " LEFT JOIN LATERAL (")?;
            self.syn("select", &reference, "SELECT ")?;
            self.syn("collect_count", &reference, "COUNT(*)")?;
            self.syn("alias", &reference, " AS ")?;
            self.ident("label", &reference, "n")?;
            for (child, read, order, alias) in &lateral.arrays {
                let child = sub(child);
                self.syn("separator", &child, ", ")?;
                self.syn("collect_array", &child, "ARRAY_AGG(")?;
                self.ident("collect_reference", &use_ref, scope)?;
                self.syn("qualifier", &child, ".")?;
                self.ident("collect_array", &child, read)?;
                self.syn("collect_array_order", &child, " ORDER BY ")?;
                self.ident("collect_reference", &use_ref, scope)?;
                self.syn("qualifier", &child, ".")?;
                self.ident("ordinal_column", &child, order)?;
                self.syn("collect_array", &child, ")")?;
                self.syn("alias", &child, " AS ")?;
                self.ident("label", &child, alias)?;
            }
            self.syn("from", &reference, " FROM ")?;
            if let Some(wrapper) = &lateral.wrapper {
                self.syn("distinct_wrapper_open", &reference, "(")?;
                self.syn("select", &reference, "SELECT ")?;
                if lateral.arrays.len() != lateral.sources.len() {
                    return Err("ValueError: zip() arguments differ in length");
                }
                for (position, ((child, read, _, _), source)) in
                    lateral.arrays.iter().zip(&lateral.sources).enumerate()
                {
                    let child = sub(child);
                    if position > 0 {
                        self.syn("separator", &child, ", ")?;
                    }
                    self.ident("result_carry_scope", &child, &wrapper.name)?;
                    self.syn("result_carry_qualifier", &child, ".")?;
                    self.ident("result_carry_column", &child, source)?;
                    self.syn("alias", &child, " AS ")?;
                    self.ident("label", &child, read)?;
                }
                let order = sub(&lateral.ordinal.order.order.r#ref());
                self.syn("separator", &order, ", ")?;
                self.ordinal(&lateral.ordinal)?;
                self.syn("from", &reference, " FROM ")?;
            }
            let block = unit_subject(unit)?;
            if _inline_body(unit) {
                self.syn("inline_open", &block, "(")?;
                self.inline_select(unit)?;
                self.syn("inline_close", &block, ")")?;
            } else {
                let symbol = unit.symbol().ok_or("AttributeError: symbol")?;
                self.ident("collect_reference", &block, &symbol.name)?;
            }
            if let Some(wrapper) = &lateral.wrapper {
                self.syn("alias", &reference, " AS ")?;
                self.ident("result_scope", &reference, &wrapper.name)?;
                self.syn("distinct_wrapper_close", &reference, ")")?;
            }
            self.syn("alias", &use_ref, " AS ")?;
            self.ident("collect_reference", &use_ref, scope)?;
            self.syn("collect_lateral_close", &reference, ") AS ")?;
            self.ident("collect_scope", &reference, &lateral.symbol.name)?;
            self.syn("collect_on_true", &reference, " ON TRUE")
        }

        /// One stage body: its columns, its scan (or MySQL's ranked rows), then its tail.
        fn window_guard_projection(&mut self, body: &RowBody, alias: &str) -> Check<()> {
            let block = sub(&body.block.r#ref());
            self.syn("checked_select", &block, "SELECT ")?;
            for (position, column) in body.columns.iter().enumerate() {
                let export = export_subject(column);
                if position > 0 {
                    self.syn("separator", &export, ", ")?;
                }
                let label = column_label(column)?;
                let read = |s: &mut Self| {
                    s.ident("checked_scope", &export, alias)?;
                    s.syn("checked_qualifier", &export, ".")?;
                    s.ident("checked_column", &export, label)
                };
                if let RowColumn::Window(c) = column
                    && c.function == "sum"
                {
                    let subject = sub(&c.window.r#ref());
                    self.syn("frame_guard_open", &subject, "CASE WHEN ")?;
                    read(self)?;
                    self.syn("frame_guard_high", &subject, " > 9223372036854775807 THEN CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED) WHEN ")?;
                    read(self)?;
                    self.syn("frame_guard_low", &subject, " < -9223372036854775808 THEN CAST(-9223372036854775808 AS SIGNED) - CAST(1 AS SIGNED) ELSE CAST(")?;
                    read(self)?;
                    self.syn("frame_guard_close", &subject, " AS SIGNED) END")?;
                } else {
                    read(self)?;
                }
                self.syn("alias", &export, " AS ")?;
                self.ident("label", &export, label)?;
            }
            self.syn("checked_from", &block, " FROM (")
        }

        fn select(&mut self, body: &RowBody) -> Check<()> {
            let _frame = crate::frames::enter("select");
            let scan = &body.scan;
            let alias = scan.symbol().name.as_str();
            let guarded = self.family == "mysql"
                && body
                    .columns
                    .iter()
                    .any(|column| matches!(column, RowColumn::Window(c) if c.function == "sum"));
            if guarded {
                self.window_guard_projection(body, alias)?;
            }
            // Recompute from this verifier's stage, independently of rendering.
            let ranked = match body.aggregation.as_deref() {
                Some(stage) if grouping::ranked_body(self.family, Some(stage)) => {
                    let layout =
                        grouping::ranked_layout(stage).ok_or("ValueError: ranked layout")?;
                    if layout.ranks.len() != stage.values.len() {
                        return Err("ValueError: ranked aggregation beside another aggregate");
                    }
                    Some((stage, layout))
                }
                _ => None,
            };
            self.syn("select", &sub(&body.block.r#ref()), "SELECT ")?;
            for (position, column) in body.columns.iter().enumerate() {
                let export = export_subject(column);
                if position > 0 {
                    self.syn("separator", &export, ", ")?;
                }
                let carried = match column {
                    RowColumn::Collect(c) => {
                        let subject = sub(&c.collect.r#ref());
                        let scope = c.lateral.symbol.name.as_str();
                        self.carriers(&c.carriers, scope, "collect_scope", &subject, None)?;
                        continue;
                    }
                    RowColumn::ResultGroup(c) => {
                        let subject = sub(&c.projection_port.plan_ref());
                        let expression = c.expression.as_ref().map(sub);
                        let role = "result_carry_scope";
                        self.carriers(&c.carriers, alias, role, &subject, expression.as_ref())?;
                        continue;
                    }
                    RowColumn::Carry(c) => Some((
                        ["carry_scope", "carry_qualifier", "carry_column"],
                        sub(&c.input_port),
                        &c.read,
                    )),
                    RowColumn::AggregateKey(c) => Some((
                        ["group_key_scope", "group_key_qualifier", "group_key_column"],
                        sub(&c.input_port),
                        &c.read,
                    )),
                    RowColumn::AggregateProjection(c) => Some((
                        ["result_scope", "result_qualifier", "result_column"],
                        sub(&c.input_port),
                        &c.read,
                    )),
                    RowColumn::WindowProjection(c) => Some((
                        [
                            "window_result_scope",
                            "window_result_qualifier",
                            "window_result_column",
                        ],
                        sub(&c.input_port),
                        &c.read,
                    )),
                    _ => None,
                };
                match (carried, column) {
                    (Some((roles, input_port, read)), _) => {
                        self.ident(roles[0], &input_port, alias)?;
                        self.syn(roles[1], &export, ".")?;
                        self.ident(roles[2], &sub(&read.terminal), &read.name)?;
                    }
                    (None, RowColumn::AggregateValue(c)) => {
                        if let Some((_, layout)) = &ranked {
                            let rank = layout
                                .ranks
                                .iter()
                                .find(|(ranked, _)| Arc::ptr_eq(ranked, c))
                                .map(|(_, rank)| rank.as_str())
                                .ok_or("KeyError: rank")?;
                            self.ranked_value(c, alias, rank)?;
                        } else {
                            self.aggregate_value(c, alias)?;
                        }
                    }
                    (None, RowColumn::Window(c)) => self.window_value(c, alias)?,
                    (None, RowColumn::Value(c)) => self.scalar(&c.value, alias)?,
                    (None, _) => return Err("AttributeError: value"),
                }
                self.syn("alias", &export, " AS ")?;
                self.ident("label", &export, column_label(column)?)?;
            }
            if let Some((stage, layout)) = ranked {
                self.syn("from", &sub(&stage.aggregation.r#ref()), " FROM ")?;
                self.ranked_rows(body, alias, stage, &layout)?;
            } else {
                self.scan_from(scan, alias)?;
            }
            self.select_tail(body, alias)?;
            if guarded {
                let block = sub(&body.block.r#ref());
                self.syn("checked_alias", &block, ") AS ")?;
                self.ident("checked_input", &block, alias)?;
            }
            Ok(())
        }

        fn scan_from(&mut self, scan: &Scan, alias: &str) -> Check<()> {
            match scan {
                Scan::Source(scan) => {
                    let source = sub(&scan.source.r#ref());
                    let use_ref = sub(&scan.r#use.r#ref());
                    self.syn("from", &source, " FROM ")?;
                    self.ident("namespace", &source, &scan.realization.namespace)?;
                    self.syn("qualifier", &source, ".")?;
                    self.ident("relation", &source, &scan.realization.name)?;
                    self.syn("alias", &use_ref, " AS ")?;
                    self.ident("relation_scope", &use_ref, alias)
                }
                Scan::Named(scan) => {
                    let reference = unit_subject(&scan.body)?;
                    let use_ref = sub(&scan.r#use.r#ref());
                    self.syn("from", &reference, " FROM ")?;
                    let copied = self.unit_read(&scan.body, "cte_reference", &reference)?;
                    self.syn("alias", &use_ref, " AS ")?;
                    self.ident("relation_scope", &use_ref, alias)?;
                    self.copy_columns(&scan.body, copied)
                }
                Scan::Join(scan) => {
                    let reference = sub(&scan.body.join.r#ref());
                    let tail = sub(&scan.tail.r#ref());
                    let unit = Unit::Join(scan.body.clone());
                    self.syn("from", &reference, " FROM ")?;
                    let copied = self.unit_read(&unit, "join_reference", &reference)?;
                    self.syn("alias", &tail, " AS ")?;
                    self.ident("join_scope", &tail, alias)?;
                    self.copy_columns(&unit, copied)
                }
                Scan::Stage(scan) => {
                    let reference = sub(&scan.body.block.r#ref());
                    let block = sub(&scan.block.r#ref());
                    let unit = Unit::Row(scan.body.clone());
                    self.syn("from", &reference, " FROM ")?;
                    let mut copied = false;
                    if _inline_body(&unit) {
                        self.syn("inline_open", &reference, "(")?;
                        self.select(&scan.body)?;
                        self.syn("inline_close", &reference, ")")?;
                    } else {
                        copied = self.unit_read(&unit, "stage_reference", &reference)?;
                    }
                    self.syn("alias", &block, " AS ")?;
                    self.ident("stage_scope", &block, alias)?;
                    self.copy_columns(&unit, copied)
                }
                Scan::Result(_) => Err("ValueError: unknown SQL relation"),
            }
        }

        /// One lateral per nested column, in column order, right after FROM; then GROUP BY,
        /// the WINDOW clause and the filter.
        fn select_tail(&mut self, body: &RowBody, alias: &str) -> Check<()> {
            let laterals: Vec<&Arc<CollectLateral>> = body
                .columns
                .iter()
                .filter_map(|c| match c {
                    RowColumn::Collect(c) => Some(&c.lateral),
                    _ => None,
                })
                .collect();
            if laterals.len() != body.laterals.len()
                || laterals
                    .iter()
                    .zip(&body.laterals)
                    .any(|(a, b)| !Arc::ptr_eq(a, b))
            {
                return Err("ValueError: collect laterals");
            }
            for lateral in &body.laterals {
                self.collect_lateral(lateral)?;
            }
            match body.aggregation.as_deref() {
                Some(stage) if !stage.keys.is_empty() => {
                    self.syn("group_by", &sub(&stage.aggregation.r#ref()), " GROUP BY ")?;
                    for (position, column) in stage.keys.iter().enumerate() {
                        match column {
                            StageKey::Group(column) => {
                                // A nested key (D73.05): each carrier, in order.
                                if column.carriers.len() < 2 {
                                    return Err("ValueError: nested group key without arrays");
                                }
                                let scope = sub(&column.projection_port.plan_ref());
                                for (index, (name, _label, subject)) in
                                    column.carriers.iter().enumerate()
                                {
                                    let subject = sub(subject);
                                    if position > 0 || index > 0 {
                                        let separator = if index > 0 {
                                            subject.clone()
                                        } else {
                                            sub(&column.export.plan_ref())
                                        };
                                        self.syn("group_separator", &separator, ", ")?;
                                    }
                                    self.ident("result_carry_scope", &scope, alias)?;
                                    self.syn("qualifier", &subject, ".")?;
                                    self.ident("collect_carrier_column", &subject, name)?;
                                }
                            }
                            StageKey::Key(column) => {
                                let key = sub(&column.key.r#ref());
                                if position > 0 {
                                    self.syn("group_separator", &key, ", ")?;
                                }
                                let start = self.t.offset;
                                self.ident("grouping_scope", &sub(&column.input_port), alias)?;
                                self.syn("grouping_qualifier", &key, ".")?;
                                let read = &column.read;
                                self.ident("grouping_column", &sub(&read.terminal), &read.name)?;
                                self.span("grouping", &key, start);
                            }
                        }
                    }
                }
                Some(_) if body.block.kind().value() != "aggregate" => {
                    return Err("ValueError: grouping outside its aggregation stage");
                }
                _ => {}
            }
            self.window_clause(body.window.as_deref(), alias)?;
            if let Some(predicate) = &body.predicate {
                let satisfying = body.block.kind().value() == "satisfying";
                let role = if satisfying { "satisfying" } else { "where" };
                self.syn(role, &sub(&predicate.original.r#ref()), " WHERE ")?;
                self.condition(&predicate.value, alias)?;
            }
            Ok(())
        }

        /// A MySQL `first` or `last` (Phase77 S13): MAX(CASE WHEN the row's own ROW_NUMBER is
        /// 1 THEN its value END).
        fn ranked_value(
            &mut self,
            column: &AggregateValueColumn,
            alias: &str,
            rank: &str,
        ) -> Check<()> {
            let reference = sub(&column.aggregate.r#ref());
            let start = self.t.offset;
            if !grouping::ORDERED_VALUE_FUNCTIONS.contains(&column.function.as_str())
                || column.spelling != "MAX"
                || column.distinct
                || column.argument_cast.is_some()
                || column.result_cast.is_some()
                || column.delimiter.is_some()
                || !column.extra_arguments.is_empty()
                || column.order_by.is_empty()
            {
                return Err("ValueError: ranked aggregate rendering");
            }
            self.syn("aggregate_open", &reference, "MAX(")?;
            self.syn("aggregate_rank_open", &reference, "CASE WHEN ")?;
            self.ident("rank_scope", &reference, alias)?;
            self.syn("aggregate_rank_qualifier", &reference, ".")?;
            self.ident("rank_column", &reference, rank)?;
            self.syn("aggregate_rank_then", &reference, " = 1 THEN ")?;
            let argument = column.argument.as_ref().ok_or("AttributeError: argument")?;
            self.scalar(argument, alias)?;
            self.syn("aggregate_rank_close", &reference, " END")?;
            self.syn("aggregate_close", &reference, ")")?;
            self.span("aggregate", &reference, start);
            Ok(())
        }

        /// Its derived table: each read column once, keys first, then one ROW_NUMBER per
        /// `first` or `last` in its own order, `last` in the reversed one, over the body's own
        /// scan.
        fn ranked_rows(
            &mut self,
            body: &RowBody,
            alias: &str,
            stage: &grouping::AggregateStage,
            layout: &grouping::RankedLayout,
        ) -> Check<()> {
            let reference = sub(&stage.aggregation.r#ref());
            self.syn("rank_open", &reference, "(SELECT ")?;
            for (position, read) in layout.listed.iter().enumerate() {
                if position > 0 {
                    self.syn("rank_separator", &reference, ", ")?;
                }
                self.ident("rank_carry_scope", &reference, alias)?;
                self.syn("rank_carry_qualifier", &reference, ".")?;
                self.ident("rank_carry_column", &sub(&read.terminal), &read.name)?;
            }
            for (column, name) in &layout.ranks {
                let subject = sub(&column.aggregate.r#ref());
                self.syn("rank_separator", &subject, ", ")?;
                self.syn("aggregate_rank_window", &subject, "ROW_NUMBER() OVER (")?;
                if !stage.keys.is_empty() {
                    self.syn("aggregate_rank_partition", &subject, "PARTITION BY ")?;
                    for (position, key) in stage.keys.iter().enumerate() {
                        if position > 0 {
                            self.syn("aggregate_rank_separator", &subject, ", ")?;
                        }
                        let StageKey::Key(key) = key else {
                            return Err("AttributeError: read");
                        };
                        self.ident("rank_partition_scope", &subject, alias)?;
                        self.syn("aggregate_rank_partition_qualifier", &subject, ".")?;
                        let read = &key.read;
                        self.ident("rank_partition_column", &sub(&read.terminal), &read.name)?;
                    }
                    self.syn("aggregate_rank_spec_separator", &subject, " ")?;
                }
                self.syn("aggregate_rank_order", &subject, "ORDER BY ")?;
                for (position, item) in column.order_by.iter().enumerate() {
                    if position > 0 {
                        self.syn("aggregate_rank_separator", &subject, ", ")?;
                    }
                    self.scalar(&item.value, alias)?;
                    let (text, role) = rendered_direction(&column.function, &item.direction)?;
                    self.syn(&role, &subject, &text)?;
                }
                self.syn("aggregate_rank_alias", &subject, ") AS ")?;
                self.ident("rank_label", &subject, name)?;
            }
            self.scan_from(&body.scan, alias)?;
            self.syn("rank_close", &reference, ") AS ")?;
            self.ident("rank_scope", &reference, alias)
        }

        fn aggregate_value(&mut self, column: &AggregateValueColumn, alias: &str) -> Check<()> {
            let reference = sub(&column.aggregate.r#ref());
            let start = self.t.offset;
            let function = column.function.as_str();
            let mysql = self.family == "mysql";
            // Python tests these casts for truth (`or column.argument_cast`).
            let set = |cast: &Option<String>| cast.as_deref().is_some_and(|c| !c.is_empty());
            let argument = || column.argument.as_ref().ok_or("AttributeError: argument");
            if mysql
                && function == "sum"
                && column.argument.as_ref().is_some_and(|argument| {
                    rows::realization_of(self.ast, argument, "mysql").tag == "Int"
                })
            {
                // S02: the guarded SUM, the argument read three times.
                if column.distinct || set(&column.argument_cast) || set(&column.result_cast) {
                    return Err("ValueError: MySQL sum shape");
                }
                for (role, text) in SUM_GUARD {
                    self.syn(role, &reference, text)?;
                    self.scalar(argument()?, alias)?;
                }
                self.syn("aggregate_guard_close", &reference, ") AS SIGNED) END")?;
                self.span("aggregate", &reference, start);
                return Ok(());
            }
            if mysql && function == "filtered_sum" {
                // S03: COALESCE(the guarded SUM of CASE WHEN test THEN x END, 0).
                let test = match &column.delimiter {
                    Some(test)
                        if !column.distinct
                            && column.order_by.is_empty()
                            && !set(&column.argument_cast)
                            && !set(&column.result_cast) =>
                    {
                        test
                    }
                    _ => return Err("ValueError: MySQL conditional sum shape"),
                };
                self.syn("aggregate_zero_open", &reference, "COALESCE(")?;
                for (role, text) in SUM_GUARD {
                    self.syn(role, &reference, text)?;
                    self.syn("aggregate_filter_open", &reference, "CASE WHEN ")?;
                    self.scalar(test, alias)?;
                    self.syn("aggregate_filter_then", &reference, " THEN ")?;
                    self.scalar(argument()?, alias)?;
                    self.syn("aggregate_filter_close", &reference, " END")?;
                }
                self.syn("aggregate_guard_close", &reference, ") AS SIGNED) END")?;
                self.syn("aggregate_zero_close", &reference, ", 0)")?;
                self.span("aggregate", &reference, start);
                return Ok(());
            }
            let tested = grouping::GROUP_TEST_FUNCTIONS.contains(&function);
            let element = grouping::ORDERED_VALUE_FUNCTIONS.contains(&function);
            if tested {
                self.syn("aggregate_test_open", &reference, "(")?;
            }
            let root = grouping::rooted(self.family, function);
            if root {
                self.syn("aggregate_root_open", &reference, "SQRT(")?;
            }
            if function == "filtered_sum" {
                self.syn("aggregate_zero_open", &reference, "COALESCE(")?;
            }
            if element {
                self.syn("aggregate_element_open", &reference, "(")?;
            }
            if column.result_cast.is_some() {
                self.syn("aggregate_result_cast_open", &reference, "CAST(")?;
            }
            self.syn(
                "aggregate_open",
                &reference,
                &format!("{}(", column.spelling),
            )?;
            if grouping::FILTERED_FUNCTIONS.contains(&function) {
                let counted = function != "filtered_sum";
                let test = if counted {
                    column.argument.as_ref()
                } else {
                    column.delimiter.as_ref()
                };
                let test = match test {
                    Some(test)
                        if !column.distinct
                            && column.order_by.is_empty()
                            && column.argument_cast.is_none() == counted =>
                    {
                        test
                    }
                    _ => return Err("ValueError: conditional aggregate rendering"),
                };
                self.syn("aggregate_filter_open", &reference, "CASE WHEN ")?;
                self.scalar(test, alias)?;
                self.syn("aggregate_filter_then", &reference, " THEN ")?;
                if function == "group_all" {
                    self.syn("aggregate_filter_else", &reference, "NULL ELSE 1")?;
                } else if counted {
                    self.syn("aggregate_filter_one", &reference, "1")?;
                } else {
                    let cast = column.argument_cast.as_deref().ok_or("TypeError")?;
                    self.syn("aggregate_argument_cast_open", &reference, "CAST(")?;
                    self.scalar(argument()?, alias)?;
                    let close = format!(" AS {cast})");
                    self.syn("aggregate_argument_cast_close", &reference, &close)?;
                }
                self.syn("aggregate_filter_close", &reference, " END")?;
            } else if column.argument.is_none() {
                self.syn("aggregate_row_count", &reference, "*")?;
            } else if grouping::ORDERED_FUNCTIONS.contains(&function) {
                if column.distinct
                    || column.argument_cast.is_some()
                    || column.delimiter.is_none() == (function == "string_agg")
                    || column.order_by.is_empty()
                {
                    return Err("ValueError: ordered aggregate rendering");
                }
                self.scalar(argument()?, alias)?;
                if let Some(delimiter) = &column.delimiter {
                    self.syn("aggregate_separator", &reference, ", ")?;
                    self.scalar(delimiter, alias)?;
                }
                self.syn("aggregate_order", &reference, " ORDER BY ")?;
                for (position, item) in column.order_by.iter().enumerate() {
                    if position > 0 {
                        self.syn("aggregate_order_separator", &reference, ", ")?;
                    }
                    self.scalar(&item.value, alias)?;
                    let (text, role) = rendered_direction(function, &item.direction)?;
                    self.syn(&role, &reference, &text)?;
                }
            } else if function == "count_distinct_tuple" {
                let members: Vec<&RowValue> = std::iter::once(argument()?)
                    .chain(&column.extra_arguments)
                    .collect();
                if !column.distinct
                    || column.argument_cast.is_some()
                    || column.delimiter.is_some()
                    || !column.order_by.is_empty()
                    || members.len() < 2
                {
                    return Err("ValueError: count_distinct_tuple rendering");
                }
                self.syn("aggregate_distinct", &reference, "DISTINCT ")?;
                if !mysql {
                    self.syn("aggregate_tuple_open", &reference, "CASE WHEN ")?;
                    for (position, member) in members.iter().enumerate() {
                        self.scalar(member, alias)?;
                        if position == members.len() - 1 {
                            let text = " IS NOT NULL THEN ROW(";
                            self.syn("aggregate_tuple_then", &reference, text)?;
                        } else {
                            self.syn("aggregate_tuple_and", &reference, " IS NOT NULL AND ")?;
                        }
                    }
                }
                for (position, member) in members.iter().enumerate() {
                    if position > 0 {
                        self.syn("aggregate_separator", &reference, ", ")?;
                    }
                    self.scalar(member, alias)?;
                }
                if !mysql {
                    self.syn("aggregate_tuple_close", &reference, ") END")?;
                }
            } else if grouping::QUANTILE_FUNCTIONS.contains(&function) {
                let cast = match &column.argument_cast {
                    Some(cast)
                        if !column.distinct
                            && column.order_by.is_empty()
                            && column.delimiter.is_none() == (function == "median") =>
                    {
                        cast
                    }
                    _ => return Err("ValueError: quantile rendering"),
                };
                match &column.delimiter {
                    None => self.syn("aggregate_fraction", &reference, "0.5")?,
                    Some(fraction) => self.scalar(fraction, alias)?,
                }
                self.syn("aggregate_within", &reference, ") WITHIN GROUP (ORDER BY ")?;
                self.syn("aggregate_argument_cast_open", &reference, "CAST(")?;
                self.scalar(argument()?, alias)?;
                let close = format!(" AS {cast})");
                self.syn("aggregate_argument_cast_close", &reference, &close)?;
            } else if mysql
                && function == "count"
                && !column.distinct
                && column.argument_cast.is_none()
                && matches!(&column.argument, Some(RowValue::SQLOperation(operation))
                    if matches!(operation.kind.as_str(), "arithmetic" | "sign")
                        && operation.realization.tag == "Float")
            {
                // PL.82: MySQL computes a counted Float operation whatever a column's
                // nullability only under a CASE it types nullable.
                self.syn(
                    "aggregate_evaluate_open",
                    &reference,
                    "CASE WHEN TRUE THEN ",
                )?;
                self.scalar(argument()?, alias)?;
                self.syn("aggregate_evaluate_close", &reference, " END")?;
            } else {
                if column.distinct {
                    self.syn("aggregate_distinct", &reference, "DISTINCT ")?;
                }
                if column.argument_cast.is_some() {
                    self.syn("aggregate_argument_cast_open", &reference, "CAST(")?;
                }
                self.scalar(argument()?, alias)?;
                if let Some(cast) = &column.argument_cast {
                    let close = format!(" AS {cast})");
                    self.syn("aggregate_argument_cast_close", &reference, &close)?;
                }
            }
            self.syn("aggregate_close", &reference, ")")?;
            if let Some(cast) = &column.result_cast {
                let close = format!(" AS {cast})");
                self.syn("aggregate_result_cast_close", &reference, &close)?;
            }
            if root {
                self.syn("aggregate_root_close", &reference, ")")?;
            }
            if function == "filtered_sum" {
                self.syn("aggregate_zero_close", &reference, ", 0)")?;
            }
            if tested {
                let close = if function == "group_any" {
                    " > 0)"
                } else {
                    " = 0)"
                };
                self.syn("aggregate_test_close", &reference, close)?;
            }
            if element {
                self.syn("aggregate_element_close", &reference, ")[1]")?;
            }
            self.span("aggregate", &reference, start);
            Ok(())
        }

        /// The exact OVER body, shared by an inline use and a definition.
        fn window_specification(
            &mut self,
            specification: &WindowSpecification,
            reference: &RenderSubject,
            alias: &str,
        ) -> Check<()> {
            if !specification.partitions.is_empty() {
                self.syn("window_partition", reference, "PARTITION BY ")?;
                for (position, (_binding, read)) in specification.partitions.iter().enumerate() {
                    if position > 0 {
                        self.syn("window_partition_separator", reference, ", ")?;
                    }
                    let terminal = sub(&read.terminal);
                    self.ident("window_partition_scope", &terminal, alias)?;
                    self.syn("window_partition_qualifier", reference, ".")?;
                    self.ident("window_partition_column", &terminal, &read.name)?;
                }
            }
            if !specification.orders.is_empty() {
                if !specification.partitions.is_empty() {
                    self.syn("window_spec_separator", reference, " ")?;
                }
                self.syn("window_order", reference, "ORDER BY ")?;
                for item in &specification.orders {
                    if item.position != 0 {
                        self.syn("window_order_separator", reference, ", ")?;
                    }
                    let terminal = sub(&item.read.terminal);
                    self.ident("window_order_scope", &terminal, alias)?;
                    self.syn("window_order_qualifier", reference, ".")?;
                    self.ident("window_order_column", &terminal, &item.read.name)?;
                    let direction = if item.direction == "asc" {
                        " ASC"
                    } else {
                        " DESC"
                    };
                    self.syn("window_order_direction", reference, direction)?;
                }
            }
            if let Some(frame) = &specification.frame {
                if !specification.partitions.is_empty() || !specification.orders.is_empty() {
                    self.syn("window_frame_separator", reference, " ")?;
                }
                let unit = windowing::UNIT_SPELLING
                    .iter()
                    .find(|(unit, _)| *unit == frame.unit)
                    .map(|(_, spelling)| *spelling)
                    .ok_or("KeyError: frame unit")?;
                self.syn("window_frame_unit", reference, &format!("{unit} BETWEEN "))?;
                self.syn("window_frame_start", reference, &frame.start.1)?;
                self.syn("window_frame_and", reference, " AND ")?;
                self.syn("window_frame_end", reference, &frame.end.1)?;
                if let Some(spelling) = frame.exclusion.and_then(windowing::EXCLUSION_SPELLING) {
                    self.syn("window_frame_exclusion", reference, &format!(" {spelling}"))?;
                }
            }
            Ok(())
        }

        /// Re-derive the generated WINDOW clause, definition by definition.
        fn window_clause(&mut self, stage: Option<&WindowStage>, alias: &str) -> Check<()> {
            let Some(stage) = stage.filter(|stage| !stage.definitions.is_empty()) else {
                return Ok(());
            };
            let stage_ref = sub(&stage.r#ref);
            self.syn("window_clause", &stage_ref, " WINDOW ")?;
            for definition in &stage.definitions {
                if definition.index != 0 {
                    self.syn("window_clause_separator", &stage_ref, ", ")?;
                }
                let reference = sub(&definition.symbol.binding);
                self.ident("window_definition", &reference, &definition.symbol.name)?;
                self.syn("window_definition_as", &reference, " AS ")?;
                let start = self.t.offset;
                self.syn("window_spec_open", &reference, "(")?;
                self.window_specification(&definition.specification, &reference, alias)?;
                self.syn("window_spec_close", &reference, ")")?;
                self.span("window_specification", &reference, start);
            }
            Ok(())
        }

        /// Re-derive one window occurrence's exact bytes from its own plan.
        fn window_value(&mut self, column: &WindowColumn, alias: &str) -> Check<()> {
            let reference = sub(&column.window.r#ref());
            let start = self.t.offset;
            if column.result_cast.is_some() {
                self.syn("window_result_cast_open", &reference, "CAST(")?;
            }
            let spelling = windowing::SPELLING
                .iter()
                .find(|(function, _)| *function == column.function)
                .map(|(_, spelling)| *spelling)
                .ok_or("KeyError: window function")?;
            self.syn("window_open", &reference, &format!("{spelling}("))?;
            if column.function == "count" && column.arguments.is_empty() {
                self.syn("window_row_count", &reference, "*")?;
            }
            // MySQL's MIN or MAX over a ROWS frame reads its argument through COALESCE: its
            // shortcut for the ORDER BY key gives NULL where a NULL stands at the frame's edge.
            let coalesced = self.family == "mysql"
                && ["min", "max"].contains(&column.function.as_str())
                && !column.specification.orders.is_empty()
                && (column.specification.frame.iter()).any(|frame| frame.unit == "rows");
            for argument in &column.arguments {
                if argument.position != 0 {
                    self.syn("window_argument_separator", &reference, ", ")?;
                }
                if let Some(read) = &argument.read {
                    if column.argument_cast.is_some() {
                        self.syn("window_argument_cast_open", &reference, "CAST(")?;
                    }
                    if coalesced {
                        self.syn("window_argument_coalesce_open", &reference, "COALESCE(")?;
                    }
                    let terminal = sub(&read.terminal);
                    self.ident("window_argument_scope", &terminal, alias)?;
                    self.syn("window_argument_qualifier", &reference, ".")?;
                    self.ident("window_argument_column", &terminal, &read.name)?;
                    if coalesced {
                        self.syn("window_argument_coalesce_close", &reference, ")")?;
                    }
                    if let Some(cast) = &column.argument_cast {
                        let close = format!(" AS {cast})");
                        self.syn("window_argument_cast_close", &reference, &close)?;
                    }
                } else if let Some(parameter) = &argument.parameter {
                    if !_COUNT_LOWER.iter().any(|(role, _)| *role == argument.role) {
                        self.parameter_read(parameter)?;
                    } else if self.pg() {
                        self.syn("window_count_open", &reference, "CAST(")?;
                        self.parameter_read(parameter)?;
                        self.syn("window_count_close", &reference, " AS pg_catalog.int4)")?;
                    } else {
                        let subject = sub(parameter.original.r#ref());
                        self.t
                            .take("parameter", "Int", &subject, Some("?"), false)?;
                    }
                } else {
                    let literal = argument.literal.as_deref().ok_or("ValueError: SQL token")?;
                    self.t.take(
                        "literal",
                        "window_argument_literal",
                        &reference,
                        Some(literal),
                        false,
                    )?;
                }
            }
            self.syn("window_close", &reference, ")")?;
            self.syn("window_over", &reference, " OVER ")?;
            let specification = &column.specification;
            if let Some(symbol) = &specification.symbol {
                self.ident("window_reference", &reference, &symbol.name)?;
            } else {
                let inner = self.t.offset;
                self.syn("window_spec_open", &reference, "(")?;
                self.window_specification(specification, &reference, alias)?;
                self.syn("window_spec_close", &reference, ")")?;
                self.span("window_specification", &reference, inner);
            }
            if let Some(cast) = &column.result_cast {
                let close = format!(" AS {cast})");
                self.syn("window_result_cast_close", &reference, &close)?;
            }
            self.span("window", &reference, start);
            Ok(())
        }

        fn result_select(&mut self, body: &RowResultBody) -> Check<()> {
            use crate::py::ResultColumnOrResultGroupColumn as R;
            let scan = &body.scan;
            let alias = scan.symbol.name.as_str();
            let first = body
                .boundaries
                .first()
                .ok_or("IndexError: result boundary")?;
            self.syn("select", &sub(&first.r#ref()), "SELECT ")?;
            // Phase88 88A R3's form: an R3 site's DISTINCT over input already distinct is a
            // plain SELECT.
            if let Some(distinct) = &body.distinct
                && !(distinct.distinct.as_project()).is_some_and(|d| {
                    self.rewrite.is_some_and(|rewrite| {
                        rewrite.rewrites(ProjectSQLRewriteRule::R3, &d.r#ref)
                    })
                })
            {
                self.syn("distinct", &sub(&distinct.distinct.r#ref()), "DISTINCT ")?;
            }
            for (position, column) in body.columns.iter().enumerate() {
                match column {
                    R::ResultGroupColumn(c) => {
                        if position > 0 {
                            self.syn("separator", &sub(&c.export.plan_ref()), ", ")?;
                        }
                        if body.distinct.is_some() && !self.pg() {
                            return Err("ValueError: DISTINCT over a nested group");
                        }
                        let subject = sub(&c.projection_port.plan_ref());
                        self.carriers(&c.carriers, alias, "result_carry_scope", &subject, None)?;
                    }
                    R::ResultColumn(c) => {
                        let export = sub(&c.export.plan_ref());
                        if position > 0 {
                            self.syn("separator", &export, ", ")?;
                        }
                        let projection_port = sub(&c.projection_port.plan_ref());
                        self.ident("result_carry_scope", &projection_port, alias)?;
                        self.syn("result_carry_qualifier", &export, ".")?;
                        self.ident("result_carry_column", &sub(&c.read.terminal), &c.read.name)?;
                        self.syn("alias", &export, " AS ")?;
                        self.ident("label", &export, &c.label)?;
                    }
                }
            }
            if let Some(ordinal) = &body.ordinal {
                // The private ordinal of a collected terminal: never in a DISTINCT SELECT,
                // where it would make every row distinct.
                if body.distinct.is_some()
                    || !body
                        .order
                        .as_ref()
                        .is_some_and(|order| Arc::ptr_eq(order, &ordinal.order))
                {
                    return Err("ValueError: ordinal placement");
                }
                self.syn("separator", &sub(&ordinal.order.order.r#ref()), ", ")?;
                self.ordinal(ordinal)?;
            }
            let stage = sub(&scan.body.block.r#ref());
            let unit = Unit::Row(scan.body.clone());
            self.syn("from", &stage, " FROM ")?;
            let mut copied = false;
            if _inline_body(&unit) {
                self.syn("inline_open", &stage, "(")?;
                self.select(&scan.body)?;
                self.syn("inline_close", &stage, ")")?;
            } else {
                copied = self.unit_read(&unit, "stage_reference", &stage)?;
            }
            let boundary = sub(&scan.boundary.r#ref());
            self.syn("alias", &boundary, " AS ")?;
            self.ident("result_scope", &boundary, alias)?;
            self.copy_columns(&unit, copied)?;
            if let Some(order) = &body.order {
                self.syn("order_by", &sub(&order.order.r#ref()), " ORDER BY ")?;
                for item in &order.items {
                    let reference = sub(&item.item.r#ref());
                    if item.position != 0 {
                        self.syn("order_separator", &reference, ", ")?;
                    }
                    let start = self.t.offset;
                    // Every key is a quoted carried column of the stage alias: a bare ordinal
                    // or an output label cannot pass here.
                    let operation = item.integer_key.map(|op| {
                        crate::_project::project_sql_emission_results::key_tokens(op, self.family)
                    });
                    if let Some((before, _, _)) = &operation {
                        self.syn("order_math_open", &reference, before)?;
                    }
                    self.ident("order_scope", &sub(&item.port.plan_ref()), alias)?;
                    self.syn("order_qualifier", &reference, ".")?;
                    self.ident("order_column", &sub(&item.read.terminal), &item.read.name)?;
                    if let Some((_, literal, after)) = operation {
                        if let Some((operator, amount)) = literal {
                            self.syn("order_math_operator", &reference, &operator)?;
                            self.t.take(
                                "literal",
                                "order_math_value",
                                &reference,
                                Some(&amount.to_string()),
                                false,
                            )?;
                        }
                        self.syn("order_math_close", &reference, &after)?;
                    }
                    if item.nulls.is_some() {
                        return Err("ValueError: NULL posture spelling");
                    }
                    self.syn("order_direction", &reference, direction(&item.direction)?)?;
                    self.span("order_item", &reference, start);
                }
            }
            if let Some(limit) = &body.limit {
                let reference = sub(&limit.limit.r#ref());
                self.syn("limit", &reference, " LIMIT ")?;
                // `limit.limit.value`: a compiled boundary holds its static value too.
                let value = match &limit.limit {
                    OrCompiled::Project(l) => l.value,
                    OrCompiled::Compiled(l) => l.value.ok_or("TypeError: static limit value")?,
                };
                if value < 0 {
                    return Err("ValueError: static limit value");
                }
                let expected = value.to_string();
                let (token, ..) =
                    self.t
                        .take("literal", "limit_value", &reference, Some(&expected), false)?;
                // `re.fullmatch(r"0|[1-9][0-9]*", token)`.
                let canonical = token == "0"
                    || (token.bytes().all(|b| b.is_ascii_digit()) && !token.starts_with('0'));
                if !canonical || token.parse::<i64>().ok() != Some(value) || limit.value != value {
                    return Err("ValueError: static limit spelling");
                }
            }
            Ok(())
        }

        fn set_operand_select(
            &mut self,
            unit: &SetBody,
            operand: &SetOperandBody,
            numbered: bool,
        ) -> Check<()> {
            let reference = sub(&operand.operand.r#ref());
            let alias = operand.symbol.name.as_str();
            self.syn("set_operand_open", &reference, "(")?;
            self.syn("select", &reference, "SELECT ")?;
            for (position, column) in operand.columns.iter().enumerate() {
                let subject = sub(&operand.inputs.get(position).ok_or("IndexError")?.r#ref());
                if position > 0 {
                    self.syn("separator", &subject, ", ")?;
                }
                // A column that some operand may give as NULL is nullable in every operand.
                let nullable = self.keeps_removed_rows(unit) && !proven_non_null(unit, position);
                if nullable {
                    self.syn("set_nullable_open", &subject, "IF(TRUE, ")?;
                }
                self.ident("set_input_scope", &subject, alias)?;
                self.syn("set_input_qualifier", &subject, ".")?;
                self.ident("set_input_column", &sub(&column.terminal), &column.name)?;
                if nullable {
                    self.syn("set_nullable_close", &subject, ", NULL)")?;
                }
                self.syn("alias", &subject, " AS ")?;
                let output = unit.columns.get(position).ok_or("IndexError")?;
                // A final numbered set names its columns by position inside its derived table.
                let label = if self.numbered(unit) && unit.r#final {
                    format!("c{position}")
                } else {
                    output.label.clone()
                };
                self.ident("label", &sub(&output.export.r#ref()), &label)?;
            }
            if numbered {
                self.syn("set_number_open", &reference, NUMBERED)?;
                for (position, column) in operand.columns.iter().enumerate() {
                    let subject = sub(&operand.inputs.get(position).ok_or("IndexError")?.r#ref());
                    if position > 0 {
                        self.syn("separator", &subject, ", ")?;
                    }
                    self.ident("set_number_scope", &subject, alias)?;
                    self.syn("set_number_qualifier", &subject, ".")?;
                    self.ident("set_number_column", &sub(&column.terminal), &column.name)?;
                }
                self.syn("set_number_close", &reference, ")")?;
            }
            self.syn("from", &reference, " FROM ")?;
            let mut copied = false;
            match &operand.producer {
                Producer::Source(bound) => {
                    let source = operand.source.as_ref().ok_or("AttributeError: source")?;
                    let relation = sub(&source.r#ref());
                    self.ident("set_namespace", &relation, &bound.namespace)?;
                    self.syn("set_qualifier", &relation, ".")?;
                    self.ident("set_relation", &relation, &bound.name)?;
                }
                Producer::Unit(producer) => {
                    let block = unit_subject(producer)?;
                    copied = self.unit_read(producer, "set_reference", &block)?;
                }
                Producer::Unnest(_) => return Err("AttributeError: block"),
            }
            self.syn("set_alias", &reference, " AS ")?;
            self.ident("set_scope", &reference, alias)?;
            if let Producer::Unit(producer) = &operand.producer {
                self.copy_columns(producer, copied)?;
            }
            self.syn("set_operand_close", &reference, ")")
        }

        /// MySQL's table of an INTERSECT or EXCEPT, which keeps the rows that the set removes.
        fn keeps_removed_rows(&self, unit: &SetBody) -> bool {
            use SetOperationKind::{Except, Intersect};
            self.family == "mysql" && matches!(unit.kind, Intersect | Except)
        }

        /// Whether the copies of the set's rows are numbered.
        fn numbered(&self, unit: &SetBody) -> bool {
            self.keeps_removed_rows(unit) && unit.quantifier == SetOperationQuantifier::All
        }

        /// The set's columns, read from its own derived table, with its labels (`outer`) or the
        /// names inside it, which are positions in a final set.
        fn set_derived_columns(
            &mut self,
            unit: &SetBody,
            alias: &str,
            distinct: bool,
            outer: bool,
        ) -> Check<()> {
            self.syn("select", &sub(&unit.body.r#ref()), "SELECT ")?;
            if distinct {
                self.syn("distinct", &sub(&unit.body.r#ref()), "DISTINCT ")?;
            }
            for (position, column) in unit.columns.iter().enumerate() {
                let subject = sub(&column.source.r#ref());
                if position > 0 {
                    self.syn("separator", &subject, ", ")?;
                }
                let inner = if unit.r#final {
                    format!("c{position}")
                } else {
                    column.label.clone()
                };
                self.ident("set_derived_scope", &subject, alias)?;
                self.syn("set_derived_qualifier", &subject, ".")?;
                self.ident("set_derived_column", &subject, &inner)?;
                self.syn("alias", &subject, " AS ")?;
                let label = if outer { &column.label } else { &inner };
                self.ident("label", &sub(&column.export.r#ref()), label)?;
            }
            Ok(())
        }

        fn set_select(&mut self, unit: &SetBody) -> Check<()> {
            let reference = sub(&unit.body.r#ref());
            let all = unit.quantifier == SetOperationQuantifier::All;
            // MySQL loses duplicates of an ALL that outgrows its buffer, but no numbered row.
            let numbered = self.numbered(unit);
            // The client scans the final body; any other reader needs a table without them, and
            // the numbers leave neither.
            let alias = format!("u{}", unit.index);
            // A key lookup in MySQL's table of a UNION DISTINCT finds no NULL: a CTE that may
            // hold one is a SELECT DISTINCT of a UNION ALL.
            let distinct = self.family == "mysql"
                && unit.kind == SetOperationKind::Union
                && !all
                && !unit.r#final
                && (0..unit.columns.len()).any(|position| !proven_non_null(unit, position));
            let derived = numbered || self.keeps_removed_rows(unit) && !unit.r#final || distinct;
            if derived {
                self.set_derived_columns(unit, &alias, distinct, true)?;
                self.syn("set_derived_open", &reference, " FROM (")?;
            }
            let operator = if numbered {
                match unit.kind {
                    SetOperationKind::Intersect => " INTERSECT DISTINCT ".to_owned(),
                    _ => " EXCEPT DISTINCT ".to_owned(),
                }
            } else if distinct {
                " UNION ALL ".to_owned()
            } else {
                let spelling = crate::_project::project_sql_emission_sets::operator_spelling;
                format!(" {} ", spelling(unit.kind, unit.quantifier))
            };
            let count = unit.operands.len();
            if count < 2 {
                return Err("ValueError: set arity");
            }
            if numbered && unit.kind == SetOperationKind::Except && count > 2 {
                // EXCEPT ALL takes away as many copies as its other operands hold together, so
                // one number runs through all of them.
                self.set_operand_select(unit, &unit.operands[0], true)?;
                self.syn("set_operator", &reference, &operator)?;
                self.syn("set_union_open", &reference, "(")?;
                self.set_derived_columns(unit, &alias, false, false)?;
                self.syn("set_number_open", &reference, NUMBERED)?;
                for (position, column) in unit.columns.iter().enumerate() {
                    let subject = sub(&column.source.r#ref());
                    if position > 0 {
                        self.syn("separator", &subject, ", ")?;
                    }
                    let name = if unit.r#final {
                        format!("c{position}")
                    } else {
                        column.label.clone()
                    };
                    self.ident("set_number_scope", &subject, &alias)?;
                    self.syn("set_number_qualifier", &subject, ".")?;
                    self.ident("set_number_column", &subject, &name)?;
                }
                self.syn("set_number_close", &reference, ")")?;
                self.syn("set_derived_open", &reference, " FROM (")?;
                for (position, operand) in unit.operands.iter().enumerate().skip(1) {
                    if position > 1 {
                        self.syn("set_union_operator", &reference, " UNION ALL ")?;
                    }
                    self.set_operand_select(unit, operand, false)?;
                }
                self.syn("set_derived_close", &reference, ") AS ")?;
                self.ident("set_derived_alias", &reference, &alias)?;
                self.syn("set_union_close", &reference, ")")?;
            } else {
                for _ in 0..count - 2 {
                    self.syn("set_fold_open", &reference, "(")?;
                }
                self.set_operand_select(unit, &unit.operands[0], numbered)?;
                for (position, operand) in unit.operands.iter().enumerate().skip(1) {
                    self.syn("set_operator", &reference, &operator)?;
                    self.set_operand_select(unit, operand, numbered)?;
                    if position < count - 1 {
                        self.syn("set_fold_close", &reference, ")")?;
                    }
                }
            }
            if derived {
                self.syn("set_derived_close", &reference, ") AS ")?;
                self.ident("set_derived_alias", &reference, &alias)?;
            }
            if derived && self.keeps_removed_rows(unit) {
                let every_row = " LIMIT 18446744073709551615";
                self.syn("set_derived_limit", &reference, every_row)?;
            }
            Ok(())
        }

        fn function_select(&mut self, unit: &ValuesBody) -> Check<()> {
            let reference = sub(&unit.body.r#ref());
            let [column] = unit.columns.as_slice() else {
                return Err("ValueError: not enough values to unpack");
            };
            let subject = sub(&column.source.r#ref());
            let binding = unit.scope.name.as_str();
            self.syn("select", &reference, "SELECT ")?;
            self.ident("function_scope", &subject, binding)?;
            self.syn("function_qualifier", &subject, ".")?;
            self.ident("function_column", &subject, binding)?;
            self.syn("from", &reference, " FROM ")?;
            self.syn("function", &reference, "pg_catalog.generate_series")?;
            self.syn("function_open", &reference, "(")?;
            if unit.arguments.len() != 3 {
                return Err("ValueError: table function arity");
            }
            for (position, value) in unit.arguments.iter().enumerate() {
                if position > 0 {
                    self.syn("separator", &reference, ", ")?;
                }
                self.syn("anchor_open", &reference, "CAST(")?;
                let token = value.to_string();
                self.t
                    .take("literal", "Int", &reference, Some(&token), false)?;
                self.syn("anchor_close", &reference, " AS pg_catalog.int8)")?;
            }
            self.syn("function_close", &reference, ") AS ")?;
            self.ident("function_alias", &reference, binding)?;
            self.syn("function_columns_open", &reference, "(")?;
            self.ident("function_column_alias", &subject, binding)?;
            self.syn("function_columns_close", &reference, ")")
        }

        fn values_select(&mut self, unit: &ValuesBody) -> Check<()> {
            let reference = sub(&unit.body.r#ref());
            if unit.function.is_some() {
                return self.function_select(unit);
            }
            if unit.rows.is_empty() || unit.r#final {
                self.syn("select", &reference, "SELECT ")?;
                for (position, column) in unit.columns.iter().enumerate() {
                    let subject = sub(&column.source.r#ref());
                    if position > 0 {
                        self.syn("separator", &subject, ", ")?;
                    }
                    if unit.rows.is_empty() {
                        self.syn("anchor_open", &subject, "CAST(")?;
                        let tag = column.realization.tag.as_str();
                        self.t.take("literal", tag, &subject, Some("NULL"), false)?;
                        let suffix = parameters::anchor_suffix(&column.physical, None)
                            .map_err(|_| "ValueError")?;
                        self.syn("anchor_close", &subject, &suffix)?;
                    } else {
                        self.ident("values_scope", &subject, &unit.scope.name)?;
                        self.syn("values_qualifier", &subject, ".")?;
                        self.ident("values_column", &subject, &format!("c{position}"))?;
                    }
                    self.syn("alias", &subject, " AS ")?;
                    self.ident("label", &sub(&column.export.r#ref()), &column.label)?;
                }
                if unit.rows.is_empty() {
                    return self.syn("values_empty", &reference, " WHERE FALSE");
                }
                self.syn("values_open", &reference, " FROM (")?;
            }
            self.syn("values", &reference, "VALUES ")?;
            for (index, row) in unit.rows.iter().enumerate() {
                if index > 0 {
                    self.syn("values_row_separator", &reference, ", ")?;
                }
                let open = if self.pg() { "(" } else { "ROW(" };
                self.syn("values_row_open", &reference, open)?;
                if row.len() != unit.columns.len() {
                    return Err("ValueError: values row width");
                }
                for (position, (column, value)) in unit.columns.iter().zip(row).enumerate() {
                    let subject = sub(&column.source.r#ref());
                    let tag = column.realization.tag.as_str();
                    if position > 0 {
                        self.syn("separator", &subject, ", ")?;
                    }
                    self.syn("anchor_open", &subject, "CAST(")?;
                    let token = valuing::cell_token(tag, &valuing::literal(value), self.family);
                    self.t.take("literal", tag, &subject, Some(&token), false)?;
                    let suffix = parameters::anchor_suffix(&column.physical, None)
                        .map_err(|_| "ValueError")?;
                    self.syn("anchor_close", &subject, &suffix)?;
                }
                self.syn("values_row_close", &reference, ")")?;
            }
            if unit.r#final {
                self.syn("values_close", &reference, ") AS ")?;
                self.ident("values_alias", &reference, &unit.scope.name)?;
                self.syn("values_columns_open", &reference, " (")?;
                for (position, column) in unit.columns.iter().enumerate() {
                    let subject = sub(&column.source.r#ref());
                    if position > 0 {
                        self.syn("separator", &subject, ", ")?;
                    }
                    self.ident("values_column_alias", &subject, &format!("c{position}"))?;
                }
                self.syn("values_columns_close", &reference, ")")?;
            }
            Ok(())
        }

        /// One single-argument schema-qualified call per array, in one LATERAL ROWS FROM,
        /// then one column alias per element column.
        fn unnest_rows(&mut self, item: &JoinInput) -> Check<()> {
            let reference = sub(&item.original.r#ref());
            let Producer::Unnest(producer) = &item.producer else {
                return Err("AttributeError: unnest");
            };
            let unnest = sub(&producer.unnest.r#ref());
            let source = sub(&producer.unnest.source_ref());
            if !self.pg()
                || producer.arrays.is_empty()
                || producer.arrays.len() != producer.columns.len()
            {
                return Err("ValueError: Unnest rows shape");
            }
            self.syn("unnest_rows_open", &reference, "LATERAL ROWS FROM (")?;
            for (index, array) in producer.arrays.iter().enumerate() {
                if index > 0 {
                    self.syn("separator", &unnest, ", ")?;
                }
                self.syn("unnest_function", &unnest, "pg_catalog.unnest(")?;
                self.ident("unnest_scope", &source, &producer.scope.name)?;
                self.syn("qualifier", &source, ".")?;
                self.ident("unnest_array", &source, array)?;
                self.syn("unnest_function_close", &unnest, ")")?;
            }
            self.syn("unnest_rows_close", &reference, ")")?;
            self.syn("join_alias", &reference, " AS ")?;
            self.ident("join_scope", &reference, &item.symbol.name)?;
            self.syn("unnest_columns_open", &reference, " (")?;
            for (index, column) in producer.columns.iter().enumerate() {
                if usize::try_from(column.position) != Ok(index)
                    || column.column.name != format!("c{index}")
                {
                    return Err("ValueError: Unnest column alias");
                }
                if index > 0 {
                    self.syn("separator", &reference, ", ")?;
                }
                let terminal = sub(&column.column.terminal);
                self.ident("unnest_column", &terminal, &column.column.name)?;
            }
            self.syn("unnest_columns_close", &reference, ")")
        }

        fn join_relation(&mut self, item: &JoinInput) -> Check<()> {
            let reference = sub(&item.original.r#ref());
            let mut copied = false;
            match &item.producer {
                Producer::Unnest(_) => return self.unnest_rows(item),
                Producer::Source(bound) => {
                    let relation = sub(item.source.as_ref().ok_or("ValueError: relation")?);
                    self.ident("join_namespace", &relation, &bound.namespace)?;
                    self.syn("join_qualifier", &relation, ".")?;
                    self.ident("join_relation", &relation, &bound.name)?;
                }
                Producer::Unit(unit) if _inline_body(unit) => {
                    self.syn("lateral_open", &reference, "LATERAL (")?;
                    self.inline_select(unit)?;
                    self.syn("lateral_close", &reference, ")")?;
                }
                Producer::Unit(unit) => {
                    copied = self.unit_read(unit, "join_reference", &reference)?
                }
            }
            self.syn("join_alias", &reference, " AS ")?;
            self.ident("join_scope", &reference, &item.symbol.name)?;
            match &item.producer {
                Producer::Unit(unit) => self.copy_columns(unit, copied),
                _ => Ok(()),
            }
        }

        fn join_condition(&mut self, unit: &JoinBody) -> Check<()> {
            let mut written = 0;
            for item in &unit.equalities {
                let reference = sub(&item.original.r#ref());
                if written > 0 {
                    self.syn("equality_separator", &reference, " AND ")?;
                }
                let start = self.t.offset;
                self.syn("equality_open", &reference, "(")?;
                for (index, (scope, port, read)) in [
                    (&item.left_scope, &item.left_port, &item.left),
                    (&item.right_scope, &item.right_port, &item.right),
                ]
                .into_iter()
                .enumerate()
                {
                    if index > 0 {
                        self.syn("equality_operator", &reference, " = ")?;
                    }
                    let scope = scope.as_ref().ok_or("AttributeError: scope")?;
                    self.ident("equality_scope", &sub(port), &scope.name)?;
                    self.syn("equality_qualifier", &reference, ".")?;
                    self.ident("equality_column", &sub(&read.terminal), &read.name)?;
                }
                self.syn("equality_close", &reference, ")")?;
                self.span("relationship_equality", &reference, start);
                written += 1;
            }
            if let Some(predicate) = &unit.predicate {
                if written > 0 {
                    let on = unit.join.on.as_ref().ok_or("ValueError: ON")?;
                    self.syn("condition_separator", &sub(on), " AND ")?;
                }
                self.condition(predicate, "")?;
                written += 1;
            }
            if written == 0 {
                return Err("ValueError: empty rendered JOIN condition");
            }
            Ok(())
        }

        fn join_select(&mut self, unit: &JoinBody) -> Check<()> {
            if self.family != "mysql" || unit.kind() != AuthoredJoinKind::Full {
                return self.join_arm(unit, unit.kind());
            }
            let reference = sub(&unit.join.r#ref());
            let (port, key) = unit.mysql_full_left_key().ok_or("missing FULL key")?;
            let marker = self.markers.get(port).cloned();
            let key = marker.as_deref().unwrap_or(key);
            self.join_arm(unit, AuthoredJoinKind::Left)?;
            self.syn("full_union", &reference, " UNION ALL ")?;
            self.join_arm(unit, AuthoredJoinKind::Right)?;
            self.syn("full_orphan", &reference, " WHERE ")?;
            self.ident("full_key_scope", &reference, &unit.inputs.0.symbol.name)?;
            self.syn("full_key_qualifier", &reference, ".")?;
            self.ident("full_key_column", &sub(&key.terminal), &key.name)?;
            self.syn("full_key_null", &reference, " IS NULL")
        }

        /// A CROSS or INNER JOIN reads a column of a LATERAL body that MySQL keeps: else a LIMIT
        /// above the JOIN, which MySQL pushes below it, counts left rows without a pair.
        /// `NULLIF(x, x)` is NULL for every x.
        fn lateral_row(&mut self, unit: &JoinBody) -> Check<()> {
            let right = &unit.inputs.1;
            let kept = match &right.producer {
                Producer::Unit(body) if _inline_body(body) => {
                    self.stored.contains(body)
                        || matches!(body, Unit::Result(result) if result.limit.is_some())
                }
                _ => false,
            };
            let pairs = matches!(
                unit.kind(),
                AuthoredJoinKind::Cross | AuthoredJoinKind::Inner
            );
            if self.family != "mysql" || !kept || !pairs {
                return Ok(());
            }
            let Some(ReadColumn::StageColumn(column)) = right.columns.first() else {
                return Err("AttributeError: LATERAL column");
            };
            let reference = sub(&unit.join.r#ref());
            let terminal = sub(&column.terminal);
            self.syn("lateral_row_open", &reference, " WHERE NULLIF(")?;
            self.ident("lateral_row_scope", &reference, &right.symbol.name)?;
            self.syn("lateral_row_qualifier", &reference, ".")?;
            self.ident("lateral_row_column", &terminal, &column.name)?;
            self.syn("lateral_row_separator", &reference, ", ")?;
            self.ident("lateral_row_scope", &reference, &right.symbol.name)?;
            self.syn("lateral_row_qualifier", &reference, ".")?;
            self.ident("lateral_row_column", &terminal, &column.name)?;
            self.syn("lateral_row_close", &reference, ") IS NULL")
        }

        fn join_arm(&mut self, unit: &JoinBody, kind: AuthoredJoinKind) -> Check<()> {
            let reference = sub(&unit.join.r#ref());
            let (left, right) = &unit.inputs;
            // An Unnest is only the right input of a CROSS, INNER or LEFT JOIN.
            let unnest = |item: &JoinInput| matches!(item.producer, Producer::Unnest(_));
            if unnest(left)
                || (unnest(right)
                    && (!unnesting::KINDS.contains(&unit.kind()) || unit.membership.is_some()))
            {
                return Err("ValueError: Unnest JOIN shape");
            }
            self.syn("select", &reference, "SELECT ")?;
            let mut written = 0;
            for column in &unit.columns {
                match column {
                    // A withheld nested port has no SELECT item.
                    JoinOutput::Withheld(_) => {}
                    JoinOutput::Group(c) => {
                        if written > 0 {
                            self.syn("separator", &sub(&c.port().plan_ref()), ", ")?;
                        }
                        written += 1;
                        let scope = c.scope().ok_or("AttributeError: scope")?;
                        let subject = sub(&c.projection_port.plan_ref());
                        let role = "join_column_scope";
                        self.carriers(&c.carriers, &scope.name, role, &subject, None)?;
                    }
                    JoinOutput::Column(c) => {
                        let port = sub(&c.port.r#ref());
                        if written > 0 {
                            self.syn("separator", &port, ", ")?;
                        }
                        written += 1;
                        let scope = c.scope.as_ref().ok_or("AttributeError: scope")?;
                        let marker = self.markers.get(&c.r#match.r#ref()).cloned();
                        if let Some(marker) = &marker {
                            let read = sub(&marker.terminal);
                            self.syn("null_extension_open", &port, "IF(")?;
                            self.ident("null_extension_scope", &port, &scope.name)?;
                            self.syn("null_extension_qualifier", &port, ".")?;
                            self.ident("null_extension_column", &read, &marker.name)?;
                            self.syn("null_extension_then", &port, " IS NULL, NULL, ")?;
                        }
                        self.ident("join_column_scope", &sub(&c.r#match.r#ref()), &scope.name)?;
                        self.syn("join_column_qualifier", &port, ".")?;
                        self.ident("join_column", &sub(&c.read.terminal), &c.read.name)?;
                        if marker.is_some() {
                            self.syn("null_extension_close", &port, ")")?;
                        }
                        self.syn("alias", &port, " AS ")?;
                        self.ident("label", &port, &c.label)?;
                    }
                }
            }
            self.syn("from", &reference, " FROM ")?;
            self.join_relation(left)?;
            let Some(membership) = unit.membership else {
                let kind = NATIVE_KINDS(kind).ok_or("KeyError: join kind")?;
                self.syn("join_kind", &reference, &format!(" {kind} "))?;
                // The WHERE of a LATERAL input becomes part of its LEFT JOIN's ON.
                let inside = self.outer;
                self.outer = inside
                    || self.family == "mysql"
                        && matches!(
                            unit.kind(),
                            AuthoredJoinKind::Left | AuthoredJoinKind::Right
                        );
                self.join_relation(right)?;
                if unit.kind() != AuthoredJoinKind::Cross {
                    self.syn("join_on", &reference, " ON ")?;
                    self.join_condition(unit)?;
                }
                self.outer = inside;
                return self.lateral_row(unit);
            };
            // A semi JOIN that reads no column of the left input compares with 1 as in
            // `condition`.
            let outer = std::mem::take(&mut self.outer);
            let rowless = self.family == "mysql"
                && unit.equalities.is_empty()
                && !captures(&right.producer)
                && reads_only(&right.symbol, unit.predicate.iter());
            let (open, close) = match (membership, outer || membership == "exists" && rowless) {
                ("exists", true) => (" WHERE (EXISTS (", ") = 1)"),
                ("exists", false) => (" WHERE EXISTS (", ")"),
                (_, true) => (" WHERE NOT (EXISTS (", ") = 1)"),
                (_, false) => (" WHERE NOT EXISTS (", ")"),
            };
            self.syn("membership_open", &reference, open)?;
            self.syn("membership_select", &reference, "SELECT ")?;
            self.t.take(
                "literal",
                "membership_sentinel",
                &reference,
                Some(SENTINEL),
                false,
            )?;
            self.syn("membership_from", &reference, " FROM ")?;
            self.join_relation(right)?;
            self.syn("correlation", &reference, " WHERE ")?;
            self.join_condition(unit)?;
            self.syn("membership_close", &reference, close)
        }
    }

    /// `grouping.rendered_direction` (its internal-direction assert reads as a raise here).
    fn rendered_direction(function: &str, direction: &str) -> Check<(String, String)> {
        if !matches!(direction, "asc" | "desc") {
            return Err("AssertionError: internal order direction");
        }
        Ok(grouping::rendered_direction(function, direction))
    }
}

/// py: `_project/project_sql_emission_verification.py:10047`: rebuild both denominators from
/// the actual bodies, nodes and premise domains.
pub fn verify_row_requirements(
    ast: &Ast,
    request: &PreparedEmission,
    query: &crate::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery,
    original: &[OriginalRequirement],
    generated: &[GeneratedRequirement],
) -> Check<bool> {
    use crate::_project::project_sql_emission_ast::{original_rule, query_units};
    let plan = request.plan().map_err(|_| "ValueError")?;
    let entries = &request.report.report.entries;
    let generated_scopes = query_units(query).len() > 1;
    if original.len() != plan.demands.len() || entries.len() != plan.demands.len() {
        return Ok(false);
    }
    for ((item, entry), demand) in original.iter().zip(entries).zip(&plan.demands) {
        let rule = original_rule(ast, &plan, entry, generated_scopes);
        if !Arc::ptr_eq(&item.entry, entry) || entry.demand != *demand || item.rule != rule {
            return Ok(false);
        }
    }
    verify_row_generated_requirements(ast, request, query, generated)
}

/// py: `_project/project_sql_emission_verification.py:10104`
/// Independent actual-unit denominator; does not call the builder.
pub fn verify_row_generated_requirements(
    ast: &Ast,
    request: &PreparedEmission,
    query: &crate::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery,
    generated: &[GeneratedRequirement],
) -> Check<bool> {
    use crate::_project::project_sql_emission_ast::query_units;
    let units = query_units(query);
    let mut expect = Expectations::new(ast, request);
    for unit in &units[..units.len().saturating_sub(1)] {
        let Some(block) = unit.checked_block_ref() else {
            return Ok(false);
        };
        expect.named("cte_definition", (&block).into(), "R03");
        for symbol in unit.cte_columns() {
            expect.named("terminal_column", (&symbol.binding).into(), "R03");
        }
    }
    for unit in units {
        match unit {
            Unit::Join(body) => expect.join(body)?,
            Unit::Set(body) => expect.set(unit, body)?,
            Unit::Values(body) => expect.values(unit, body),
            Unit::Result(body) => expect.result(unit, body)?,
            Unit::Row(body) => expect.body(body)?,
        }
    }
    if units.len() > 1 {
        expect.plain(
            "nonrecursive_with_bytes",
            Subject::Query(query.clone()),
            "R23",
        );
    }
    let expected = expect.out;
    Ok(expected.len() == generated.len()
        && (generated.iter().zip(&expected)).all(|(actual, expected)| {
            actual.subject == expected.subject
                && actual.kind == expected.kind
                && actual.rule == expected.rule
                && _same(&actual.premises, &expected.premises)
                && actual.evidence == expected.evidence
        }))
}

/// `verify_row_generated_requirements`' `expected` list and its nested expectation walkers.
struct Expectations<'a> {
    ast: &'a Ast,
    request: &'a PreparedEmission,
    family: &'a str,
    naming: Vec<Arc<crate::_project::project_sql_emission_contract::Premise>>,
    operators: Vec<Arc<crate::_project::project_sql_emission_contract::Premise>>,
    encoding: Vec<Arc<crate::_project::project_sql_emission_contract::Premise>>,
    out: Vec<GeneratedRequirement>,
}

type Subject = crate::_project::project_sql_emission_ast::Subject;

impl<'a> Expectations<'a> {
    fn new(ast: &'a Ast, request: &'a PreparedEmission) -> Self {
        use crate::_project::project_sql_emission_contract::PremiseScope;
        let statement = |key: &str| {
            (request.premises.iter())
                .filter(|p| matches!(p.scope, PremiseScope::Statement) && p.key == key)
                .cloned()
                .collect()
        };
        Self {
            ast,
            request,
            family: request.family.as_str(),
            naming: statement("identifier_case"),
            operators: statement("operator_environment"),
            encoding: statement("client_encoding"),
            out: Vec::new(),
        }
    }

    fn push(
        &mut self,
        kind: &str,
        subject: Subject,
        rule: &str,
        premises: Vec<Arc<crate::_project::project_sql_emission_contract::Premise>>,
        evidence: &[&str],
    ) {
        let mut requirement = GeneratedRequirement::new(kind, subject, rule, premises);
        requirement.evidence = evidence.iter().map(|token| (*token).to_owned()).collect();
        self.out.push(requirement);
    }

    fn named(&mut self, kind: &str, subject: Subject, rule: &str) {
        self.push(kind, subject, rule, self.naming.clone(), &[]);
    }

    fn plain(&mut self, kind: &str, subject: Subject, rule: &str) {
        self.push(kind, subject, rule, Vec::new(), &[]);
    }

    fn operated(&mut self, kind: &str, subject: Subject, rule: &str, evidence: &[&str]) {
        self.push(kind, subject, rule, self.operators.clone(), evidence);
    }

    /// `encoding if text else ()`.
    fn encoded(
        &self,
        text: bool,
    ) -> Vec<Arc<crate::_project::project_sql_emission_contract::Premise>> {
        if text {
            self.encoding.clone()
        } else {
            Vec::new()
        }
    }

    /// A scanned source: its qualified scan and each field's representation.
    fn scan(&mut self, subject: Subject, producer: &BoundSource) {
        use crate::_project::project_sql_emission_ast::applicable_premises;
        let premises = applicable_premises(self.request, &producer.owner, None);
        self.push("qualified_scan", subject, "R01", premises, &[]);
        for field in &producer.fields {
            let premises = applicable_premises(self.request, &producer.owner, Some(field));
            self.push(
                "source_representation",
                Subject::Field(field.clone()),
                "R02",
                premises,
                &[],
            );
        }
    }

    /// `node_expectations`: one expectation per rendered node, in rendering order.
    fn node(&mut self, value: &RowValue) -> Check<()> {
        use crate::_project::project_sql_emission_ast::node_premises;
        use crate::_project::project_sql_emission_contract::PremiseScope;
        let (ast, request, family) = (self.ast, self.request, self.family);
        for node in rows::rendered_value_nodes(value) {
            match &node {
                RowValue::SQLParameterRead(read) => {
                    let premises = node_premises(request, &read.realization, &[], "parameter");
                    self.push(
                        "query_parameter",
                        read.original.r#ref().into(),
                        "R04",
                        premises,
                        &[],
                    );
                }
                RowValue::SQLBlockRead(read) => {
                    ensure(
                        matches!(read.kind.as_str(), "exists" | "scalar" | "in" | "not_in"),
                        "block read kind",
                    )?;
                    let kind = rows::requirement_kind(&node);
                    // Python's ValueError, caught as `artifact_structure`.
                    let operands = rows::checked_block_read_operands(ast, read, family)?;
                    let premises = node_premises(request, &read.realization, &operands, kind);
                    self.push(kind, read.original.r#ref().into(), "R11", premises, &[]);
                    let target = &read.target;
                    if target.source.is_some() {
                        let Producer::Source(producer) = &target.producer else {
                            return Err("AttributeError");
                        };
                        self.scan(Subject::Target(target.clone()), producer);
                    } else if let Producer::Unit(unit) = &target.producer
                        && _inline_body(unit)
                    {
                        self.inline(unit)?;
                    }
                }
                RowValue::SQLCapturedReference(reference) => {
                    let premises = node_premises(request, &reference.realization, &[], "capture");
                    self.push(
                        "capture",
                        reference.original.r#ref().into(),
                        "R11",
                        premises,
                        &[],
                    );
                }
                RowValue::SQLListOperation(list) => {
                    let operands: Vec<_> = (list.operands.iter())
                        .map(|o| rows::realization_of(ast, o, family))
                        .collect();
                    let premises =
                        node_premises(request, &list.realization, &operands, "list_operation");
                    let evidence: &[&str] = if list.operation == "sum" {
                        &[TARGET_CHECKED]
                    } else {
                        &[]
                    };
                    self.push(
                        "list_operation",
                        list.original.r#ref().into(),
                        "R05",
                        premises,
                        evidence,
                    );
                }
                RowValue::SQLStageReference(_) | RowValue::SQLOperation(_) => {
                    let kind = rows::requirement_kind(&node);
                    let (original, realization, operands) = match &node {
                        RowValue::SQLOperation(operation) => (
                            &operation.original,
                            &operation.realization,
                            (operation.operands.iter())
                                .map(|o| rows::realization_of(ast, o, family))
                                .collect(),
                        ),
                        RowValue::SQLStageReference(reference) => {
                            (&reference.original, &reference.realization, Vec::new())
                        }
                        _ => unreachable!("matched above"),
                    };
                    let rule = (rows::REQUIREMENT_RULES.iter())
                        .find(|(k, _)| *k == kind)
                        .map(|(_, rule)| *rule)
                        .ok_or("KeyError")?;
                    let evidence: &[&str] = if _target_checked(ast, family, &node) {
                        &[TARGET_CHECKED]
                    } else if _float_checked(ast, family, &node) {
                        &[grouping::TARGET_CHECKED_BINARY64]
                    } else {
                        &[]
                    };
                    let premises = node_premises(request, realization, &operands, kind);
                    self.push(kind, original.r#ref().into(), rule, premises, evidence);
                }
                RowValue::SQLNull(_) | RowValue::SQLAnchor(_) | RowValue::SQLUnary(_) => {
                    let constant = rows::constant_of(&node).ok_or("constant chain")?;
                    for leaf in parameters::value_nodes(&constant) {
                        let kind = match leaf {
                            ValueNode::SQLUnary(_) => "unary",
                            ValueNode::SQLAnchor(_) => "type_anchor",
                            ValueNode::SQLParameter(_) => "parameter",
                            _ => "literal",
                        };
                        let tag = parameters::tag_of(ast, leaf.original()).unwrap_or_default();
                        let premises =
                            parameters::anchor_premises(&request.premises, kind, tag, |p| {
                                matches!(p.scope, PremiseScope::Statement).then_some(p.key.as_str())
                            });
                        let premises = premises.into_iter().cloned().collect();
                        self.push(kind, leaf.original().r#ref().into(), "R04", premises, &[]);
                    }
                }
            }
        }
        Ok(())
    }

    /// `join_expectations`: what this JOIN occurrence's structure introduces.
    fn join(&mut self, unit: &JoinBody) -> Check<()> {
        use crate::_project::project_sql_emission_ast::node_premises;
        use crate::_project::project_sql_emission_joins::join_rule;
        use pietto_ast::ast_nodes::AuthoredJoinKind;
        let join = &unit.join;
        self.named("join", (&join.r#ref).into(), join_rule(join.kind));
        for item in [&unit.inputs.0, &unit.inputs.1] {
            self.named("join_input", (&item.original.r#ref).into(), "R07");
            match &item.producer {
                Producer::Source(producer) => self.scan(Subject::Input(item.clone()), producer),
                Producer::Unit(producer) if _inline_body(producer) => {
                    self.named("lateral_input", (&item.original.r#ref).into(), "R11");
                    self.inline(producer)?;
                }
                _ => {}
            }
        }
        for item in &unit.equalities {
            self.named(
                "relationship_equality",
                (&item.original.r#ref).into(),
                "R07",
            );
        }
        if let Some(predicate) = &unit.predicate {
            let realization = rows::realization_of(self.ast, predicate, self.family);
            let premises = node_premises(self.request, &realization, &[], "match_condition");
            self.push(
                "match_condition",
                join.on.as_ref().into(),
                "R07",
                premises,
                &[],
            );
            self.node(predicate)?;
        }
        if join.kind == AuthoredJoinKind::Full {
            self.named("full_condition", (&join.r#ref).into(), "R09");
        }
        if unit.membership.is_some() {
            self.named("membership", (&join.r#ref).into(), "R11");
            self.named("correlation", (&join.r#ref).into(), "R11");
            let sentinel = unit.sentinel.as_ref().map_or(Subject::None, Subject::from);
            self.named("sentinel", sentinel, "R11");
            if let Producer::Unit(Unit::Result(_) | Unit::Set(_) | Unit::Values(_)) =
                &unit.inputs.1.producer
            {
                self.named(
                    "complete_right_terminal",
                    (&unit.inputs.1.original.r#ref).into(),
                    "R11",
                );
            }
        }
        for column in &unit.columns {
            self.named("join_output", column.port_ref().into(), "R07");
            let port = match column {
                JoinOutput::Column(column) => Some(column.port.project()),
                JoinOutput::Withheld(column) => match &column.port {
                    PortObject::Join(port) => Some(port),
                    _ => None,
                },
                JoinOutput::Group(column) => match column.port() {
                    PortObject::Join(port) => Some(port),
                    _ => None,
                },
            };
            if !port.ok_or("AttributeError")?.nulling.is_empty() {
                self.named("null_extension", column.port_ref().into(), "R08");
            }
        }
        Ok(())
    }

    /// `body_expectations`: one stage body's own structures and values.
    fn body(
        &mut self,
        body: &Arc<crate::_project::project_sql_emission_ast::RowBody>,
    ) -> Check<()> {
        use crate::_project::project_sql_emission_ast::{RowColumn, Scan};
        let family = self.family;
        match &body.scan {
            Scan::Source(scan) => self.scan(Subject::Scan(scan.clone()), &scan.realization),
            Scan::Named(scan) => {
                self.named("named_use", (&scan.r#use.r#ref()).into(), "R03");
                for link in &scan.binding.bindings {
                    self.named(
                        "immediate_terminal",
                        terminal_ref(&link.terminal).into(),
                        "R03",
                    );
                }
            }
            Scan::Join(scan) => {
                self.named("join_use", (&scan.tail.r#ref()).into(), "R07");
                for symbol in &scan.body.cte_columns {
                    self.named("join_terminal", (&symbol.binding).into(), "R07");
                }
            }
            Scan::Stage(scan) if _inline_body(&Unit::Row(scan.body.clone())) => {
                self.named("inline_stage_use", (&scan.block.r#ref()).into(), "R11");
            }
            Scan::Stage(scan) => {
                self.named("stage_use", (&scan.block.r#ref()).into(), "R03");
                for symbol in &scan.body.cte_columns {
                    self.named("stage_terminal", (&symbol.binding).into(), "R03");
                }
            }
            // A stage body scans no result use (`verify_row_query` refuses one).
            Scan::Result(_) => return Err("AttributeError"),
        }
        if let Some(aggregation) = &body.aggregation {
            self.operated(
                "aggregation",
                (&aggregation.aggregation.r#ref).into(),
                "R12",
                &[],
            );
        }
        for column in &body.columns {
            match column {
                RowColumn::Carry(column) => {
                    self.plain("carry_projection", column.export.r#ref().into(), "R05");
                }
                RowColumn::ResultGroup(column) => {
                    self.plain("carry_projection", column.export.r#ref().into(), "R05");
                }
                RowColumn::Collect(column) => {
                    // The lateral, its count and each child's array; a DISTINCT let's ordinal
                    // wrapper; a captured let's own bodies.
                    let (collect, lateral) = (&column.collect, &column.lateral);
                    self.named("collect_lateral", (&collect.r#ref).into(), "R27");
                    self.plain("collect_count", (&collect.export).into(), "R27");
                    for child in &collect.children {
                        self.plain("collect_array", child.into(), "R27");
                    }
                    if let Some(wrapper) = &lateral.wrapper {
                        // The terminal's own ORDER, as for a terminal's ordinal.
                        let Producer::Unit(Unit::Result(terminal)) = &lateral.target.producer
                        else {
                            return Err("AttributeError");
                        };
                        let order = terminal.order.as_ref().ok_or("AttributeError")?;
                        self.plain("collect_ordinal", (&order.order.r#ref()).into(), "R27");
                        self.plain(
                            "read_only_select_bytes",
                            Subject::Symbol(wrapper.clone()),
                            "R23",
                        );
                    }
                    if let Producer::Unit(unit) = &lateral.target.producer
                        && _inline_body(unit)
                    {
                        self.inline(unit)?;
                    }
                    self.plain(
                        "read_only_select_bytes",
                        Subject::Lateral(lateral.clone()),
                        "R23",
                    );
                }
                RowColumn::AggregateKey(column) => {
                    self.operated("group_key", (&column.key.r#ref).into(), "R12", &[]);
                }
                RowColumn::AggregateValue(column) => {
                    // Q1: only a PostgreSQL SUM(Int), or a MySQL one in its cell (S02), rests on
                    // the target's checked bigint narrowing rather than a static range, and only
                    // a PostgreSQL sum, avg, variance or deviation of a Float, or a MySQL
                    // variance or deviation of one (S05), on its checked binary64 overflow.
                    let tag = (column.argument.as_ref()).map(|argument| {
                        rows::realization_of(self.ast, argument, family).tag.clone()
                    });
                    let (function, tag) = (column.function.as_str(), tag.as_deref());
                    let spread = grouping::SPREAD_FUNCTIONS.contains(&function);
                    let summed = matches!(function, "sum" | "filtered_sum");
                    let evidence: &[&str] = if family == "mysql" && spread && tag == Some("Float") {
                        &[grouping::TARGET_CHECKED_BINARY64]
                    } else if family == "mysql" && summed && tag == Some("Int") {
                        &[TARGET_CHECKED]
                    } else if family != "postgres" {
                        &[]
                    } else if (matches!(function, "sum" | "avg") || spread) && tag == Some("Float")
                    {
                        &[grouping::TARGET_CHECKED_BINARY64]
                    } else if function == "sum" && tag == Some("Decimal") {
                        &[rows::TARGET_CHECKED_DECIMAL]
                    } else if summed {
                        &[TARGET_CHECKED]
                    } else {
                        &[]
                    };
                    self.operated(
                        "aggregate",
                        (&column.aggregate.r#ref).into(),
                        "R13",
                        evidence,
                    );
                    for value in (column.argument.iter())
                        .chain(&column.delimiter)
                        .chain(&column.extra_arguments)
                        .chain(column.order_by.iter().map(|order| &order.value))
                    {
                        self.node(value)?;
                    }
                }
                RowColumn::AggregateProjection(column) => {
                    self.plain(
                        "result_projection",
                        (&column.projection.r#ref).into(),
                        "R12",
                    );
                }
                RowColumn::Window(column) => {
                    let operand = column
                        .arguments
                        .first()
                        .and_then(|arg| arg.read.as_ref())
                        .and_then(|read| read.realization.as_ref())
                        .map(|r| r.tag.as_str());
                    let evidence: &[&str] = match (family, column.function.as_str(), operand) {
                        ("postgres" | "mysql", "sum", Some("Int")) => &[TARGET_CHECKED],
                        ("postgres", "sum", Some("Decimal")) => &[rows::TARGET_CHECKED_DECIMAL],
                        ("postgres", "sum" | "avg", Some("Float")) => {
                            &[grouping::TARGET_CHECKED_BINARY64]
                        }
                        _ => &[],
                    };
                    let policy = || Subject::from(&column.window.policy);
                    self.operated(
                        "window_computation",
                        (&column.window.r#ref).into(),
                        "R14",
                        evidence,
                    );
                    self.plain("window_specification", policy(), "R15");
                    for parameter in column.arguments.iter().filter_map(|a| a.parameter.as_ref()) {
                        let premises = crate::_project::project_sql_emission_ast::node_premises(
                            self.request,
                            &parameter.realization,
                            &[],
                            "parameter",
                        );
                        self.push(
                            "query_parameter",
                            parameter.original.r#ref().into(),
                            "R04",
                            premises,
                            &[],
                        );
                    }
                    // R15-INT-OFFSET-V1, enumerated from the retained policy's own frame rather
                    // than from the candidate's rendered bounds. shortcut: the project path only;
                    // lane compiled adds the CompiledPreparedEmission branch (its records).
                    let plan = self.request.plan().map_err(|_| "ValueError")?;
                    let (frame, offsets) = (windowing::window_policies(&plan)
                        .get(&column.window.r#ref))
                    .map_or(Ok((None, Vec::new())), |policy| {
                        _window_frame_expectation(self.ast, policy)
                    })
                    .unwrap_or((None, Vec::new()));
                    if !offsets.is_empty() {
                        self.plain("window_frame_offset_domain", policy(), "R15");
                        if frame.is_some_and(|frame| frame.0 == "range") {
                            self.operated("window_range_arithmetic", policy(), "R15", &[]);
                        }
                    }
                    for (_, read) in &column.specification.partitions {
                        self.plain(
                            "window_partition_comparison",
                            (&read.terminal).into(),
                            "R14",
                        );
                    }
                    for item in &column.specification.orders {
                        self.plain(
                            "window_order_comparison",
                            (&item.read.terminal).into(),
                            "R14",
                        );
                    }
                }
                RowColumn::WindowProjection(column) => {
                    self.plain(
                        "window_result_projection",
                        (&column.projection.r#ref).into(),
                        "R17",
                    );
                }
                RowColumn::Value(column) => {
                    self.plain("computed_projection", column.export.r#ref().into(), "R05");
                    self.node(&column.value)?;
                }
            }
        }
        if let Some(predicate) = &body.predicate {
            let satisfying = body.block.kind().value() == "satisfying";
            self.operated(
                if satisfying {
                    "satisfying_root"
                } else {
                    "predicate_root"
                },
                (&predicate.original.r#ref()).into(),
                if satisfying { "R12" } else { "R06" },
                &[],
            );
            self.node(&predicate.value)?;
        }
        self.plain(
            "read_only_select_bytes",
            Subject::Unit(Unit::Row(body.clone())),
            "R23",
        );
        Ok(())
    }

    /// `inline_expectations`: an inline let's bodies, innermost first.
    fn inline(&mut self, body: &Unit) -> Check<()> {
        if let Some(inner) = _inline_reads(body) {
            self.inline(&Unit::Row(inner))?;
        }
        match body {
            Unit::Result(result) => self.result(body, result),
            Unit::Row(row) => self.body(row),
            _ => Err("AttributeError"),
        }
    }

    /// `result_expectations`: what one result body's own structures introduce.
    fn result(
        &mut self,
        unit: &Unit,
        body: &crate::_project::project_sql_emission_results::RowResultBody,
    ) -> Check<()> {
        use crate::_project::project_sql_emission_results::text_compared;
        use crate::py::ResultColumnOrResultGroupColumn as R;
        let scanned = &body.scan.body;
        if _inline_body(&Unit::Row(scanned.clone())) {
            // A capturing let's ORDER BY and LIMIT over its inline projection.
            self.named("inline_stage_use", (&scanned.block.r#ref()).into(), "R11");
        } else {
            self.named("stage_use", (&scanned.block.r#ref()).into(), "R03");
        }
        for symbol in &scanned.cte_columns {
            self.named("stage_terminal", (&symbol.binding).into(), "R03");
        }
        if let Some(distinct) = &body.distinct {
            self.plain(
                "distinct_quotient",
                (&distinct.distinct.r#ref()).into(),
                "R18",
            );
            ensure(distinct.fields.len() == body.columns.len(), "ValueError")?;
            for (field, column) in distinct.fields.iter().zip(&body.columns) {
                let premises = self.encoded(text_compared(column));
                self.push(
                    "quotient_field_comparison",
                    (&field.r#ref()).into(),
                    "R18",
                    premises,
                    &[],
                );
            }
        }
        if let Some(order) = &body.order {
            self.plain("relation_ordering", (&order.order.r#ref()).into(), "R19");
            for item in &order.items {
                let realization = item.read.realization();
                let premises = self.encoded(realization.tag == "Text");
                self.push(
                    "order_item",
                    (&item.item.r#ref()).into(),
                    "R19",
                    premises,
                    &[],
                );
                if realization.nullable != BoolOrStr::Bool(false) {
                    self.plain("order_null_posture", (&item.item.r#ref()).into(), "R19");
                }
            }
        }
        if let Some(limit) = &body.limit {
            self.plain("static_limit", (&limit.limit.r#ref()).into(), "R21");
        }
        if !body.r#final && (body.order.is_some() || body.limit.is_some()) {
            let first = body
                .boundaries
                .first()
                .ok_or("IndexError: result boundary")?;
            self.named("inner_result_boundary", (&first.r#ref()).into(), "R21");
        }
        for column in &body.columns {
            let output = match column {
                R::ResultColumn(c) => &c.output,
                R::ResultGroupColumn(c) => &c.output,
            };
            self.named("result_terminal_column", (&output.plan_ref()).into(), "R03");
        }
        if let Some(ordinal) = &body.ordinal {
            self.plain(
                "collect_ordinal",
                (&ordinal.order.order.r#ref()).into(),
                "R27",
            );
        }
        self.plain("read_only_select_bytes", Subject::Unit(unit.clone()), "R23");
        Ok(())
    }

    /// `set_expectations`: what one SET unit's own structures introduce.
    fn set(
        &mut self,
        unit: &Unit,
        body: &crate::_project::project_sql_emission_sets::SetBody,
    ) -> Check<()> {
        self.named("set_operation", (&body.body.r#ref).into(), "R22");
        for operand in &body.operands {
            self.named("set_operand", (&operand.operand.r#ref).into(), "R22");
            if operand.source.is_some() {
                let Producer::Source(producer) = &operand.producer else {
                    return Err("AttributeError");
                };
                self.scan(Subject::Source(producer.clone()), producer);
            }
        }
        for column in &body.columns {
            let premises = self.encoded(column.realization.tag == "Text");
            self.push(
                "set_column",
                (&column.source.r#ref).into(),
                "R22",
                premises,
                &[],
            );
        }
        if body.body.requires_equivalence {
            self.plain("set_row_equivalence", (&body.body.r#ref).into(), "R22");
        }
        self.plain("read_only_select_bytes", Subject::Unit(unit.clone()), "R23");
        Ok(())
    }

    /// `values_expectations`: what one VALUES unit's own structures introduce.
    fn values(
        &mut self,
        unit: &Unit,
        body: &crate::_project::project_sql_emission_values::ValuesBody,
    ) {
        if body.function.is_some() {
            self.named("table_function", (&body.body.r#ref).into(), "R04");
            for column in &body.columns {
                self.plain("values_column", (&column.source.r#ref).into(), "R02");
            }
        } else {
            self.named("values_rows", (&body.body.r#ref).into(), "R04");
            for column in &body.columns {
                let premises = self.encoded(column.realization.tag == "Text");
                self.push(
                    "values_column",
                    (&column.source.r#ref).into(),
                    "R02",
                    premises,
                    &[],
                );
            }
        }
        self.plain("read_only_select_bytes", Subject::Unit(unit.clone()), "R23");
    }
}

/// py: `_project/project_sql_emission_verification.py:10696`
pub fn verify_row_parameters(artifact: &EmissionArtifactBase) -> Check<bool> {
    use crate::_project::project_sql_emission_ast::{
        ParameterLeaf, query_units, row_parameter_leaves,
    };
    let plan = artifact.request.plan().map_err(|_| "ValueError")?;
    if !_same(&artifact.fixed_values, &plan.fixed_envelope.values) {
        return Ok(false);
    }
    let leaves = row_parameter_leaves(query_units(&artifact.ast));
    let described = leaves
        .iter()
        .map(|leaf| {
            Ok(match leaf {
                ParameterLeaf::Read(read) => (
                    LeafOwner::of(&read.original, true)?,
                    true,
                    &read.r#use,
                    &read.original,
                    PlanRefOrRef::Original(read.original.r#ref()),
                ),
                ParameterLeaf::Leaf(leaf) => (
                    LeafOwner::of(&leaf.original, false)?,
                    false,
                    &leaf.r#use,
                    &leaf.original,
                    site_ref(&leaf.site),
                ),
            })
        })
        .collect::<Check<Vec<_>>>()?;
    let Some(seen) = parameter_leaves_correspond(artifact, &described)? else {
        return Ok(false);
    };
    // Every slot is used; a declared parameter may be unread.
    let slot = |slot: &Arc<_>| LeafOwner::Slot(parameters::Slot::Project(Arc::clone(slot)));
    Ok(plan
        .literal_slots
        .iter()
        .all(|item| seen.iter().any(|owner| owner.is(&slot(item))))
        && seen.iter().all(|owner| {
            plan.literal_slots.iter().any(|item| owner.is(&slot(item)))
                || plan.parameters.iter().any(|parameter| {
                    owner.is(&LeafOwner::Parameter(Parameter::Project(parameter.clone())))
                })
        }))
}
