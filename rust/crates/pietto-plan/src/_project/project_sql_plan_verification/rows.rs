//! Row expressions, symbol uses and their source evidence.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use super::{
    _KNOWN_EXPRESSIONS, _OriginSpec, _block_read_type, _capture_ports, _join_origins_and_demands,
    _origin_matches, _ref, _same, Arc, Ast, Expr, Ident, LiteralValue, NodeId,
    ProjectDeclarationOccurrence, ProjectIRCaptureStage, ProjectSQLCapture,
    ProjectSQLOriginProvenance, ProjectSQLOriginRole, ProjectSQLPlan, ProjectSQLPlanRef,
    ProjectSQLPlanRefKind, ProjectSQLPlanVerificationIssue, ProjectSQLSymbolNamespace, Raised,
    ValueTypeKind, at, child_node, demand_id, entry_id, entry_owner, filter_site, id,
    joined_resolution_ident, occ_def_raw, query_parameter_value_type, reference_ident,
    result_key_ident, same_option, scalar_evidence_id, select_items_of, site_occurrence,
    stage_key_ident, type_evidence_id, window_of,
};

/// py: `_project/project_sql_plan_verification.py:2912`
pub fn _row_expressions(
    ast: &Ast,
    plan: &ProjectSQLPlan,
    site_specs: &[(
        crate::_project::project_sql_plan_expressions::ProjectSQLSite,
        _SiteInputs,
    )],
    root_by_site: &std::collections::HashMap<
        Arc<ProjectSQLPlanRef>,
        Option<Arc<ProjectSQLPlanRef>>,
    >,
    symbols: &std::collections::HashMap<
        Arc<ProjectSQLPlanRef>,
        Arc<crate::_project::project_sql_plan::ProjectSQLSymbol>,
    >,
) -> Result<bool, Raised> {
    use crate::_project::project_sql_plan::{
        _callable_symbol, _normalized_scalar_expression, existence_values, expression_types,
        listed_reads,
    };
    use crate::_project::project_sql_plan_aggregation as aggregation;
    use crate::_project::project_sql_plan_aggregation::{Evidence as A, Reference as R};
    use crate::_project::project_sql_plan_expressions as row;
    use crate::_project::project_sql_plan_expressions::{
        ProjectSQLExpression as X, ProjectSQLExpressionRole as Role,
        ProjectSQLOrdinaryEvidence as O, ProjectSQLScalarEvidence as E, ProjectSQLSite as S,
    };
    use crate::_project::project_sql_plan_windows as windows;
    use crate::_project::project_sql_plan_windows::Reference as W;
    use pietto_project_core::_project::module_semantic_fact_preservation::{
        ProjectModuleCandidateBucketStatus as Status, ProjectModuleFactOccurrenceRole as FactRole,
        ProjectModuleOrderReferenceRole as OrderRole, ProjectModuleWhereReferenceRole as WhereRole,
    };
    use pietto_project_core::_project::project_join_conditions::ProjectJoinReferenceState;
    use pietto_project_core::_project::project_scalar_namespaces::ProjectJoinedNamespaceReferenceResolution as N;
    use pietto_project_core::_project::project_scalar_references::_name_expr;
    use pietto_project_core::py::Role as ReferenceRole;
    use pietto_semantic::semantic::model::EffectiveNullability;
    use std::collections::{HashMap, HashSet};
    let key_error = || Raised::new("KeyError", "");
    // `roles[site.role]`.
    let roles = |role: Role| -> Result<ReferenceRole, Raised> {
        Ok(match role {
            Role::Let => ReferenceRole::ProjectModuleFactOccurrenceRole(FactRole::LetValue),
            Role::Select => ReferenceRole::ProjectModuleFactOccurrenceRole(FactRole::SelectValue),
            Role::Where => ReferenceRole::ProjectModuleWhereReferenceRole(WhereRole::WhereValue),
            Role::Order => ReferenceRole::ProjectModuleOrderReferenceRole(OrderRole::OrderValue),
            _ => return Err(key_error()),
        })
    };
    let consumer_of = |owner: &Arc<ProjectDeclarationOccurrence>| {
        plan.bindings
            .definitions
            .iter()
            .filter(|d| Arc::ptr_eq(&entry_owner(&d.entry), owner))
            .map(|d| d.r#ref.clone())
            .collect::<Vec<_>>()
    };

    let mut position = 0usize;
    let mut operand_position = 0usize;
    let mut read_uses: Vec<Arc<crate::_project::project_sql_plan::ProjectSQLExpressionBlockUse>> =
        Vec::new();
    let mut read_captures: Vec<Arc<ProjectSQLCapture>> = Vec::new();
    // All aggregates of one selection use the same reference ordinals, even when
    // only one argument expands a relationship. Require its exact parent record.
    let mut selections = HashMap::new();
    for (site, _) in site_specs {
        if let S::ProjectSQLAggregateSite(site) = site
            && let A::ProjectAggregateExpressionAnalysis(analysis) = &site.evidence
            && let Some(predicate) = &analysis.predicate_expression
            && ast.get(analysis.item).expression != Expr::CallExpr(analysis.call(ast))
        {
            let Some(parent) = &predicate.parent else {
                return Ok(false);
            };
            if !Arc::ptr_eq(&parent.owner, &site.owner)
                || parent.context != analysis.item.raw()
                || parent.authored != ast.get(analysis.item).expression
                || selections
                    .insert((id(&site.owner), analysis.item), parent)
                    .is_some_and(|prior| !Arc::ptr_eq(prior, parent))
            {
                return Ok(false);
            }
        }
    }
    for (site, incoming) in site_specs {
        let aggregate_site = match site {
            S::ProjectSQLAggregateSite(s) => Some(s),
            _ => None,
        };
        let qualify_site = match site {
            S::ProjectSQLQualifySite(s) => Some(s),
            _ => None,
        };
        let result_site =
            aggregate_site.is_some_and(|s| matches!(s.role, Role::Satisfying | Role::Select));
        let evidence = site.evidence();
        let site_references: Vec<SiteRef> = match site {
            S::ProjectSQLExpressionSite(s) => s
                .references
                .iter()
                .map(|r| SiteRef::Row(R::ProjectModuleExpressionReferenceFact(r.clone())))
                .collect(),
            S::ProjectSQLJoinedSite(s) => s
                .references
                .iter()
                .map(|r| SiteRef::Row(row::joined_reference(r)))
                .collect(),
            S::ProjectSQLMatchSite(s) => s.references.iter().cloned().map(SiteRef::Match).collect(),
            S::ProjectSQLAggregateSite(s) => aggregation::site_references(ast, s)?
                .into_iter()
                .map(SiteRef::Row)
                .collect(),
            S::ProjectSQLQualifySite(s) => {
                s.references.iter().cloned().map(SiteRef::Window).collect()
            }
        };
        let expansions = match aggregate_site {
            Some(s) => aggregation::site_expansions(ast, s)?,
            None => indexmap::IndexMap::new(),
        };
        let atomic: HashSet<NodeId> = if result_site || qualify_site.is_some() {
            site_references
                .iter()
                .map(|r| r.expression(ast).map(|e| e.raw()))
                .collect::<Result<_, _>>()?
        } else {
            HashSet::new()
        };
        let reference_type = if qualify_site.is_some() {
            "ProjectSQLWindowReference"
        } else if result_site {
            "ProjectSQLResultReference"
        } else if matches!(site, S::ProjectSQLMatchSite(_)) {
            "ProjectSQLMatchReference"
        } else if matches!(site, S::ProjectSQLJoinedSite(_))
            || (aggregate_site.is_some()
                && matches!(
                    &evidence,
                    E::Evidence(A::ProjectConcreteJoinedNamespaceExpression(_))
                ))
        {
            "ProjectSQLJoinedReference"
        } else {
            "ProjectSQLReference"
        };
        let call_type = if aggregate_site.is_some_and(|s| s.role == Role::AggregateArgument) {
            "ProjectSQLAggregateArgumentCall"
        } else {
            "ProjectSQLScalarCall"
        };
        // Traverse actual source independently of the expression allocator.
        let source_expression = match site {
            S::ProjectSQLAggregateSite(s) => Some(s.expression),
            S::ProjectSQLMatchSite(s) => s.evidence.expression,
            _ => Some(match &evidence {
                E::ProjectSQLOrdinaryEvidence(O::ProjectNoJoinScalarExpression(v)) => {
                    v.normalized_expression(ast)
                }
                E::ProjectConcreteJoinedNamespaceExpression(v) => v.normalized_expression(),
                E::ProjectJoinedLetValue(v) => v.normalized_expression(),
                E::ProjectSQLOrdinaryEvidence(O::ProjectModuleLetBindingFact(f)) => *f
                    .scope_facts
                    .binding_expressions
                    .get(&ast.get(f.binding).name)
                    .ok_or_else(key_error)?,
                _ => occurrence_expression(ast, site)?,
            }),
        };
        // A list operation (S06) reads a collected field of its own row; its
        // body and test are its children, over its element.
        let module_facts = match site {
            S::ProjectSQLExpressionSite(s) => s.references.clone(),
            S::ProjectSQLAggregateSite(s) => s
                .references
                .iter()
                .filter_map(|r| match r {
                    R::ProjectModuleExpressionReferenceFact(f) => Some(f.clone()),
                    _ => None,
                })
                .collect(),
            _ => Vec::new(),
        };
        let listed = listed_reads(&module_facts);
        let nested = |read: Expr| listed.contains(&read.raw());
        let Some(source_expression) = source_expression else {
            return Ok(false);
        };
        let mut pending = vec![source_expression];
        let mut nodes: Vec<Expr> = Vec::new();
        let mut seen_expanded = HashSet::new();
        let mut lists: HashMap<NodeId, (String, Expr, Option<Expr>, Option<Expr>)> = HashMap::new();
        while let Some(mut node) = pending.pop() {
            if !expansions.is_empty() {
                node = *expansions.get(&node).unwrap_or(&node);
                if !seen_expanded.insert(node.raw()) {
                    continue;
                }
            }
            if !_KNOWN_EXPRESSIONS.contains(&node.kind())
                && !matches!(node, Expr::ParameterRefExpr(_))
            {
                return Ok(false);
            }
            nodes.push(node);
            let is_atomic = atomic.contains(&node.raw());
            let parts = if is_atomic {
                None
            } else {
                row::list_parts(ast, node, &nested)
            };
            let children: Vec<Expr> = if let Some(parts) = parts {
                let children = [parts.2, parts.3].into_iter().flatten().collect();
                lists.insert(node.raw(), parts);
                children
            } else if is_atomic {
                Vec::new()
            } else {
                match node {
                    Expr::AnyExpr(id) => vec![ast.get(id).predicate],
                    Expr::BinaryExpr(id) => vec![ast.get(id).left, ast.get(id).right],
                    Expr::ComparisonExpr(id) => vec![ast.get(id).left, ast.get(id).right],
                    Expr::CallExpr(id) => ast.get(id).arguments.clone(),
                    Expr::UnaryExpr(id) => vec![ast.get(id).operand],
                    Expr::IsNullExpr(id) => vec![ast.get(id).value],
                    Expr::BetweenExpr(id) => {
                        let n = ast.get(id);
                        vec![n.value, n.lower, n.upper]
                    }
                    Expr::ConditionalExpr(id) => {
                        let n = ast.get(id);
                        vec![n.when_true, n.condition, n.when_false]
                    }
                    Expr::MembershipExpr(id) => {
                        let n = ast.get(id);
                        std::iter::once(n.value)
                            .chain(n.options.iter().copied())
                            .collect()
                    }
                    Expr::CastExpr(id) => vec![ast.get(id).value],
                    Expr::RelationMembershipExpr(id) => vec![ast.get(id).value],
                    Expr::LiteralExpr(_)
                    | Expr::NameExpr(_)
                    | Expr::DottedNameExpr(_)
                    | Expr::RelationExistsExpr(_)
                    | Expr::RelationScalarExpr(_)
                    | Expr::CapturedFieldExpr(_)
                    | Expr::ParameterRefExpr(_) => Vec::new(),
                    _ => return Ok(false),
                }
            };
            pending.extend(children.into_iter().rev());
        }
        let values = window_of(&plan.expressions, position, nodes.len());
        position += nodes.len();
        if values.len() != nodes.len()
            || !root_by_site
                .get(site.r#ref())
                .ok_or_else(key_error)?
                .as_ref()
                .is_some_and(|root| Arc::ptr_eq(root, values[0].r#ref()))
        {
            return Ok(false);
        }
        let let_type = match &evidence {
            E::ProjectSQLOrdinaryEvidence(O::ProjectModuleLetBindingFact(f)) => {
                Some(f.value_type.as_ref())
            }
            E::ProjectJoinedLetValue(v) => Some(Some(&v.value_type)),
            _ => None,
        };
        if let Some(expected) = let_type
            && !expected.is_some_and(|t| Arc::ptr_eq(t, values[0].value_type()))
        {
            return Ok(false);
        }
        let mut local: HashMap<NodeId, &X> = HashMap::new();
        for (node, value) in nodes.iter().zip(values) {
            local.insert(node.raw(), value);
        }
        if local.len() != nodes.len() {
            return Ok(false);
        }
        for (alias, expanded) in &expansions {
            let value = *local.get(&expanded.raw()).ok_or_else(key_error)?;
            local.insert(alias.raw(), value);
        }
        let local_ref = |node: Expr| {
            local
                .get(&node.raw())
                .map(|v| v.r#ref().clone())
                .ok_or_else(key_error)
        };
        let typed = match aggregate_site {
            Some(s) => aggregation::site_types(ast, s),
            None => expression_types(ast, &evidence)?,
        };
        let checked_values: indexmap::IndexMap<NodeId, _> = existence_values(&evidence)
            .into_iter()
            .map(|item| (item.expression.raw(), item))
            .collect();
        let checked_references: HashMap<NodeId, _> = checked_values
            .values()
            .flat_map(|item| item.references.iter())
            .map(|r| (_name_expr(&r.expression).raw(), r.clone()))
            .collect();
        let checked_bindings: HashMap<usize, _> = checked_values
            .values()
            .map(|item| (id(&item.input.binding), item.clone()))
            .collect();
        let mut references = site_references.iter();
        // `environment = {id(port.key): port for port in incoming}`: a later port of the same
        // key replaces an earlier one.
        let environment: Vec<(Ident, &Arc<ProjectSQLPlanRef>)> = match incoming {
            _SiteInputs::Stage(ports) => ports
                .iter()
                .map(|p| (stage_key_ident(&p.key), &p.r#ref))
                .collect(),
            _SiteInputs::Join(ports) => ports
                .iter()
                .map(|p| {
                    (
                        Ident::Shared(union_id!(&p.key; crate::py::ProjectJoinConditionFieldOrProjectIROutputFieldOccurrenceEtcaab6cf {
                            ProjectJoinConditionField, ProjectIROutputFieldOccurrence,
                            ProjectIRJoinedRowField,
                        })),
                        &p.r#ref,
                    )
                })
                .collect(),
        };
        let port_of = |key: Option<Ident>| {
            key.and_then(|key| {
                environment
                    .iter()
                    .rev()
                    .find(|(k, _)| *k == key)
                    .map(|(_, r)| (*r).clone())
            })
        };
        let mut reference_position: i64 = 0;
        let mut elements: HashMap<NodeId, (Expr, String)> = HashMap::new();
        for owner in &nodes {
            let Some(parts) = lists.get(&owner.raw()) else {
                continue;
            };
            if parts.0 == "len" {
                continue;
            }
            // `owner.arguments[0].binding_name`: a sum or any operation's generator.
            let generator = pietto_semantic::semantic::aggregates::list_generator_of(ast, *owner)
                .ok_or_else(|| Raised::new("AttributeError", "binding_name"))?;
            let binding = &ast.get(generator).binding_name;
            for child in [parts.2, parts.3].into_iter().flatten() {
                for leaf in row::scalar_nodes(ast, child, &[], &|_| false)? {
                    if let Expr::DottedNameExpr(dotted) = leaf
                        && let [first, second] = ast.get(dotted).parts.as_slice()
                        && first == binding
                    {
                        elements.insert(leaf.raw(), (*owner, second.clone()));
                    }
                }
            }
        }
        for (&node, value) in nodes.iter().zip(values) {
            let raw = node.raw();
            let null_predicate = checked_values.values().any(|checked| {
                let predicate = checked.predicate(ast);
                predicate == node
                    && matches!(predicate, Expr::LiteralExpr(l) if matches!(ast.get(l).value, LiteralValue::None))
            });
            let expected = if lists.contains_key(&raw) {
                Some("ProjectSQLListOperation")
            } else if elements.contains_key(&raw) {
                Some("ProjectSQLElementReference")
            } else if checked_references.contains_key(&raw) {
                Some("ProjectSQLAnyReference")
            } else if atomic.contains(&raw) {
                Some(reference_type)
            } else {
                match node {
                    Expr::LiteralExpr(_) if matches!(value, X::ProjectSQLBoundLiteral(_)) => {
                        Some("ProjectSQLBoundLiteral")
                    }
                    Expr::LiteralExpr(_) => Some("ProjectSQLLiteral"),
                    Expr::ParameterRefExpr(_) => Some("ProjectSQLParameterRead"),
                    Expr::NameExpr(_) | Expr::DottedNameExpr(_) => Some(reference_type),
                    Expr::UnaryExpr(_) => Some("ProjectSQLUnary"),
                    Expr::BinaryExpr(_) => Some("ProjectSQLBinary"),
                    Expr::ComparisonExpr(_) => Some("ProjectSQLComparison"),
                    Expr::IsNullExpr(_) => Some("ProjectSQLIsNull"),
                    Expr::BetweenExpr(_) => Some("ProjectSQLBetween"),
                    Expr::ConditionalExpr(_) => Some("ProjectSQLConditional"),
                    Expr::MembershipExpr(_) => Some("ProjectSQLMembership"),
                    Expr::AnyExpr(_) => Some("ProjectSQLAny"),
                    Expr::RelationExistsExpr(_) => Some("ProjectSQLRelationExists"),
                    Expr::RelationScalarExpr(_) => Some("ProjectSQLRelationScalar"),
                    Expr::RelationMembershipExpr(_) => Some("ProjectSQLRelationMembership"),
                    Expr::CapturedFieldExpr(_) => Some("ProjectSQLCapturedField"),
                    Expr::CastExpr(_) => Some("ProjectSQLCast"),
                    Expr::CallExpr(_) => Some(call_type),
                    _ => None,
                }
            };
            let nested_carry = matches!(
                &evidence,
                E::ProjectModuleNestedCarryFact(f) if f.expression(ast) == node
            );
            if expected != Some(class_name(value))
                || value.site() != *site
                || value.expression() != node
                || !typed
                    .get(&node)
                    .is_some_and(|t| Arc::ptr_eq(value.value_type(), t))
                || (value.value_type().kind != ValueTypeKind::Known
                    && !null_predicate
                    && !nested_carry)
            {
                return Ok(false);
            }
            let children: Vec<Arc<ProjectSQLPlanRef>> = match value {
                X::ProjectSQLReference(_)
                | X::ProjectSQLJoinedReference(_)
                | X::ProjectSQLMatchReference(_)
                | X::ProjectSQLResultReference(_)
                | X::ProjectSQLWindowReference(_) => {
                    let Some(reference) = references.next() else {
                        return Ok(false);
                    };
                    if value_reference_ident(value) != Some(reference.ident())
                        || reference.expression(ast)? != node
                    {
                        return Ok(false);
                    }
                    if let Some(q) = qualify_site {
                        let expected = windows::qualifier_references(ast, &q.evidence)?;
                        if q.references.len() != expected.len()
                            || q.references.iter().zip(&expected).any(|(a, b)| {
                                window_reference_ident(a) != window_reference_ident(b)
                            })
                        {
                            return Ok(false);
                        }
                        let SiteRef::Window(window) = reference else {
                            return Ok(false);
                        };
                        let pool: Vec<usize> = match (window, &q.evidence) {
                            (
                                W::ProjectNoJoinHiddenWindowComputation(_)
                                | W::ProjectConcreteWindowComputation(_),
                                windows::Qualify::ProjectNoJoinQualify(v),
                            ) => v.hidden_attempts.iter().map(id).collect(),
                            (
                                W::ProjectNoJoinHiddenWindowComputation(_)
                                | W::ProjectConcreteWindowComputation(_),
                                windows::Qualify::ProjectConcreteJoinedQualify(v),
                            ) => v.hidden_computations.iter().map(id).collect(),
                            (_, windows::Qualify::ProjectNoJoinQualify(v)) => {
                                v.references.iter().map(id).collect()
                            }
                            (_, windows::Qualify::ProjectConcreteJoinedQualify(v)) => {
                                v.references.iter().map(id).collect()
                            }
                        };
                        if !pool
                            .iter()
                            .any(|&p| Ident::Shared(p) == window_reference_ident(window))
                        {
                            return Ok(false);
                        }
                    } else if let (true, Some(s)) = (result_site, aggregate_site) {
                        use crate::py::ProjectAggregateGroupedClauseReadinessOrProjectConcreteJoinedAggregationEtc15dfb4 as Original;
                        let SiteRef::Row(reference) = reference else {
                            return Ok(false);
                        };
                        let original = &s.authority.source;
                        match reference {
                            R::Expression(expression) => {
                                if !aggregation::site_compositions(s).iter().any(|fact| {
                                    aggregation::composition_references(ast, fact)
                                        .contains(expression)
                                }) {
                                    return Ok(false);
                                }
                            }
                            R::ProjectJoinedSatisfyingOutputReference(r) => {
                                let Original::ProjectConcreteJoinedAggregation(o) = original else {
                                    return Ok(false);
                                };
                                if !o.stage_outputs.iter().any(|x| Arc::ptr_eq(&r.output, x)) {
                                    return Ok(false);
                                }
                            }
                            R::ProjectJoinedSatisfyingAggregateReference(r) => {
                                let Original::ProjectConcreteJoinedAggregation(o) = original else {
                                    return Ok(false);
                                };
                                if !o.aggregates.iter().any(|x| Arc::ptr_eq(&r.aggregate, x)) {
                                    return Ok(false);
                                }
                            }
                            R::ProjectRelationClauseDependencyFact(r) => {
                                if !_dependency_target_matches(original, r) {
                                    return Ok(false);
                                }
                            }
                            _ => return Ok(false),
                        }
                    } else if let (
                        Some(s),
                        E::Evidence(A::ProjectAggregateExpressionAnalysis(analysis)),
                    ) = (aggregate_site, &evidence)
                    {
                        let SiteRef::Row(R::ProjectModuleExpressionReferenceFact(reference)) =
                            reference
                        else {
                            return Ok(false);
                        };
                        let call = analysis.call(ast);
                        let authored: Vec<Expr> = aggregation::call_arguments(ast, call)
                            .into_iter()
                            .chain(
                                ast.get(call)
                                    .aggregate_order_by
                                    .iter()
                                    .map(|item| ast.get(*item).expression),
                            )
                            .collect();
                        let mut positions = Vec::new();
                        for (i, expression) in authored.iter().enumerate() {
                            if _normalized_scalar_expression(ast, *expression, &evidence)?
                                == s.expression
                            {
                                positions.push(i);
                            }
                        }
                        let [first] = positions.as_slice() else {
                            return Ok(false);
                        };
                        let mut dependency_base: i64 = 0;
                        for expression in &authored[..*first] {
                            let normalized =
                                _normalized_scalar_expression(ast, *expression, &evidence)?;
                            dependency_base += row::scalar_nodes(ast, normalized, &[], &|_| false)?
                                .iter()
                                .filter(|c| {
                                    matches!(c, Expr::NameExpr(_) | Expr::DottedNameExpr(_))
                                })
                                .count() as i64;
                        }
                        let item_expression = ast.get(analysis.item).expression;
                        if Expr::CallExpr(call) != item_expression {
                            let item_expression = selections
                                .get(&(id(&s.owner), analysis.item))
                                .map_or(item_expression, |record| record.expression);
                            let leaves = pietto_project_core::_project::row_expression_type_facts::scalar_field_reference_leaves(
                                ast,
                                item_expression,
                            );
                            let positions: Vec<usize> = leaves
                                .iter()
                                .enumerate()
                                .filter(|(_, leaf)| **leaf == reference.expression)
                                .map(|(i, _)| i)
                                .collect();
                            let [first] = positions.as_slice() else {
                                return Ok(false);
                            };
                            dependency_base = *first as i64 - reference_position;
                        }
                        let definition = union_raw!(&analysis.definition; pietto_project_core::py::TableDefOrQueryDef {
                            TableDef, QueryDef,
                        });
                        let occurrence = site_occurrence(site);
                        if !Arc::ptr_eq(&reference.owner, &s.owner)
                            || reference.role
                                != ReferenceRole::ProjectModuleFactOccurrenceRole(
                                    FactRole::SelectValue,
                                )
                            || !usize::try_from(reference.container_ordinal)
                                .ok()
                                .map(|i| {
                                    select_items_of(ast, definition)
                                        .map(|items| items.get(i).map(|item| item.raw()))
                                })
                                .transpose()?
                                .flatten()
                                .is_some_and(|item| item == occurrence)
                            || reference.dependency_ordinal != dependency_base + reference_position
                            || reference.status != Status::Concrete
                            || !reference.selected_output_candidates.is_empty()
                            || reference
                                .let_candidates
                                .iter()
                                .any(|b| !analysis.let_scope.bindings.contains(b))
                        {
                            return Ok(false);
                        }
                    } else if let S::ProjectSQLExpressionSite(s) = site {
                        let SiteRef::Row(R::ProjectModuleExpressionReferenceFact(reference)) =
                            reference
                        else {
                            return Ok(false);
                        };
                        if !Arc::ptr_eq(&reference.owner, &s.owner)
                            || reference.role != roles(s.role)?
                            || reference.container_ordinal != s.ordinal
                            || reference.dependency_ordinal != reference_position
                            || reference.status != Status::Concrete
                            || !reference.selected_output_candidates.is_empty()
                            || reference
                                .let_candidates
                                .iter()
                                .any(|b| !s.let_prefix.contains(b))
                        {
                            return Ok(false);
                        }
                    } else if let S::ProjectSQLMatchSite(s) = site {
                        let SiteRef::Match(reference) = reference else {
                            return Ok(false);
                        };
                        let Some(target) = &reference.target else {
                            return Ok(false);
                        };
                        if !Arc::ptr_eq(&reference.environment, &s.evidence.environment)
                            || reference.position != reference_position
                            || reference.state != ProjectJoinReferenceState::Resolved
                            || !(reference.candidates.len() == 1
                                && Arc::ptr_eq(&reference.candidates[0], target))
                            || !s
                                .evidence
                                .environment
                                .fields
                                .iter()
                                .any(|f| Arc::ptr_eq(f, target))
                            || !Arc::ptr_eq(value.value_type(), &target.value_type)
                        {
                            return Ok(false);
                        }
                    } else {
                        let SiteRef::Row(R::ProjectJoinedNamespaceReferenceResolution(resolution)) =
                            reference
                        else {
                            return Ok(false);
                        };
                        let namespace = match (site, &evidence) {
                            (
                                S::ProjectSQLAggregateSite(_),
                                E::Evidence(A::ProjectConcreteJoinedNamespaceExpression(e)),
                            ) => &e.namespace,
                            (S::ProjectSQLJoinedSite(s), _) => &s.namespace,
                            _ => return Ok(false),
                        };
                        let occurrence = match resolution {
                            N::ProjectJoinedLetReferenceResolution(r) => &r.reference,
                            N::ProjectScalarReferenceResolution(r) => &r.reference,
                        };
                        if !Arc::ptr_eq(
                            &occurrence.environment,
                            &namespace.binding_environment.scalar_environment,
                        ) {
                            return Ok(false);
                        }
                        let target_type = match resolution {
                            N::ProjectJoinedLetReferenceResolution(r) => {
                                if !Arc::ptr_eq(&r.namespace, namespace)
                                    || !namespace
                                        .let_values
                                        .iter()
                                        .any(|v| Arc::ptr_eq(v, &r.target))
                                {
                                    return Ok(false);
                                }
                                &r.target.value_type
                            }
                            N::ProjectScalarReferenceResolution(r) => {
                                let Some(target) = &r.target else {
                                    return Ok(false);
                                };
                                if r.status != Status::Concrete
                                    || !(r.candidates.len() == 1
                                        && Arc::ptr_eq(&r.candidates[0], target))
                                    || !namespace
                                        .visible_fields()
                                        .iter()
                                        .any(|f| Arc::ptr_eq(f, target))
                                {
                                    return Ok(false);
                                }
                                &target.value_type
                            }
                        };
                        if !Arc::ptr_eq(value.value_type(), target_type) {
                            return Ok(false);
                        }
                    }
                    let key = if let Some(q) = qualify_site {
                        let SiteRef::Window(window) = reference else {
                            return Err(Raised::new("AssertionError", ""));
                        };
                        Some(stage_key_ident(&windows::qualify_target(
                            ast,
                            &q.evidence,
                            window,
                            q.aggregate.as_deref(),
                        )?))
                    } else if let (true, Some(s)) = (result_site, aggregate_site) {
                        let SiteRef::Row(r) = reference else {
                            return Ok(false);
                        };
                        Some(result_key_ident(&aggregation::result_key(ast, s, r)?))
                    } else {
                        reference.key()?
                    };
                    let Some(port) = port_of(key) else {
                        return Ok(false);
                    };
                    let (Some(value_port), Some(symbol)) = (value.port(), value_symbol(value))
                    else {
                        return Ok(false);
                    };
                    if !Arc::ptr_eq(value_port, &port)
                        || !symbols.get(&port).is_some_and(|s| Arc::ptr_eq(s, symbol))
                        || !Arc::ptr_eq(&symbol.scope, site_block(site))
                    {
                        return Ok(false);
                    }
                    reference_position += 1;
                    Vec::new()
                }
                X::ProjectSQLListOperation(v) => {
                    // Its one row read is the collected field at its own input port.
                    let (operation, read, body, condition) =
                        lists.get(&raw).ok_or_else(key_error)?.clone();
                    let reference = references.next();
                    let key = match reference {
                        Some(r) => r.key()?,
                        None => None,
                    };
                    let port = port_of(key);
                    let (
                        S::ProjectSQLExpressionSite(s),
                        Some(SiteRef::Row(R::ProjectModuleExpressionReferenceFact(reference))),
                        Some(port),
                    ) = (site, reference, port)
                    else {
                        return Ok(false);
                    };
                    if _name_expr(&reference.expression) != read
                        || !Arc::ptr_eq(&v.reference, reference)
                        || !Arc::ptr_eq(&reference.owner, &s.owner)
                        || reference.role != roles(s.role)?
                        || reference.container_ordinal != s.ordinal
                        || reference.dependency_ordinal != reference_position
                        || reference.status != Status::Concrete
                        || !Arc::ptr_eq(&v.port, &port)
                        || !symbols
                            .get(&port)
                            .is_some_and(|x| Arc::ptr_eq(x, &v.symbol))
                        || !Arc::ptr_eq(&v.symbol.scope, &s.block)
                        || v.operation != operation
                        || !same_option(&v.body, &body.map(local_ref).transpose()?)
                        || !same_option(&v.condition, &condition.map(local_ref).transpose()?)
                    {
                        return Ok(false);
                    }
                    reference_position += 1;
                    [body, condition]
                        .into_iter()
                        .flatten()
                        .map(local_ref)
                        .collect::<Result<_, _>>()?
                }
                X::ProjectSQLElementReference(v) => {
                    let (owner, name) = elements.get(&raw).ok_or_else(key_error)?;
                    let parts = lists.get(&owner.raw()).ok_or_else(key_error)?;
                    let names: Vec<&String> = module_facts
                        .iter()
                        .find(|r| _name_expr(&r.expression) == parts.1 && r.input_field.is_some())
                        .and_then(|r| r.input_field.as_ref())
                        .and_then(|field| field.resolved_type.nested.as_ref())
                        .map(|n| {
                            n.element_fields
                                .iter()
                                .map(|item| &item.field.name)
                                .collect()
                        })
                        .unwrap_or_default();
                    if !Arc::ptr_eq(&v.operation, &local_ref(*owner)?)
                        || names.iter().filter(|n| **n == name).count() != 1
                        || Some(v.position)
                            != names.iter().position(|n| *n == name).map(|i| i as i64)
                    {
                        return Ok(false);
                    }
                    Vec::new()
                }
                X::ProjectSQLAny(v) => {
                    let uses: Vec<_> = plan
                        .bindings
                        .expression_block_uses
                        .iter()
                        .filter(|u| Arc::ptr_eq(&u.r#ref, &v.r#use))
                        .collect();
                    let Some(checked) = checked_values.get(&raw) else {
                        return Ok(false);
                    };
                    if !Arc::ptr_eq(&v.evidence, checked)
                        || !checked.diagnostics.is_empty()
                        || uses.len() != 1
                    {
                        return Ok(false);
                    }
                    let r#use = uses[0];
                    let consumers = consumer_of(site.owner());
                    let binding = &checked.input.binding;
                    if consumers.len() != 1
                        || !Arc::ptr_eq(&r#use.consumer, &consumers[0])
                        || r#use.expression(ast) != Expr::AnyExpr(binding.expression(ast))
                        || !binding
                            .target()
                            .is_some_and(|t| Arc::ptr_eq(&r#use.r#use().target, &t))
                    {
                        return Ok(false);
                    }
                    if !Arc::ptr_eq(&v.value_type, &checked.value_type)
                        || v.value_type.resolved_type.name != "Bool"
                        || v.value_type.nullability != EffectiveNullability::NonNull
                    {
                        return Ok(false);
                    }
                    let predicate = local_ref(checked.predicate(ast))?;
                    if !Arc::ptr_eq(&v.predicate, &predicate) {
                        return Ok(false);
                    }
                    read_uses.push(r#use.clone());
                    vec![predicate]
                }
                X::ProjectSQLAnyReference(v) => {
                    use pietto_project_core::py::ProjectAnyFieldOrProjectAnyLetValue as T;
                    use pietto_project_core::py::ProjectAnyRowBindingOrProjectRelationBindingOccurrenceEtc091b0c as B;
                    use pietto_project_core::py::ProjectJoinedLetValueOrProjectRelationLetScopeFacts as L;
                    let Some(checked) = checked_references.get(&raw) else {
                        return Ok(false);
                    };
                    let Some(target) = checked
                        .target()
                        .filter(|_| Arc::ptr_eq(&v.reference, checked))
                    else {
                        return Ok(false);
                    };
                    if let T::ProjectAnyField(field) = &target
                        && let B::ProjectAnyRowBinding(binding) = &field.binding
                    {
                        let uses: Vec<_> = plan
                            .bindings
                            .expression_block_uses
                            .iter()
                            .filter(|u| v.r#use.as_ref().is_some_and(|x| Arc::ptr_eq(&u.r#ref, x)))
                            .collect();
                        let Some(schema) = checked_bindings
                            .get(&id(binding))
                            .and_then(|scope| scope.input.schema.as_ref())
                        else {
                            return Ok(false);
                        };
                        if uses.len() != 1
                            || uses[0].expression(ast) != Expr::AnyExpr(binding.expression(ast))
                            || v.port.is_some()
                        {
                            return Ok(false);
                        }
                        let evidence = field.evidence();
                        let positions: Vec<usize> = schema
                            .fields
                            .values()
                            .enumerate()
                            .filter(|(_, f)| Arc::ptr_eq(f, &evidence))
                            .map(|(i, _)| i)
                            .collect();
                        if positions.len() != 1 || v.position != Some(positions[0] as i64) {
                            return Ok(false);
                        }
                    } else {
                        let key = match &target {
                            T::ProjectAnyField(field) => Ident::Shared(
                                union_id!(&field.source_field; pietto_project_core::py::ProjectRowFieldOrProjectJoinConditionFieldEtc1f7dc7 {
                                    ProjectRowField, ProjectJoinConditionField, ProjectScalarEnvironmentField,
                                }),
                            ),
                            T::ProjectAnyLetValue(value) => match &value.authority {
                                L::ProjectJoinedLetValue(joined) => {
                                    Ident::Shared(id(&joined.occurrence))
                                }
                                L::ProjectRelationLetScopeFacts(_) => {
                                    Ident::Node(value.binding.raw())
                                }
                            },
                        };
                        let Some(port) = port_of(Some(key)) else {
                            return Ok(false);
                        };
                        if !v.port.as_ref().is_some_and(|p| Arc::ptr_eq(p, &port))
                            || v.r#use.is_some()
                            || v.position.is_some()
                        {
                            return Ok(false);
                        }
                    }
                    Vec::new()
                }
                X::ProjectSQLAggregateArgumentCall(v) => {
                    let children: Vec<_> = ast
                        .get(v.expression)
                        .arguments
                        .iter()
                        .map(|a| local_ref(*a))
                        .collect::<Result<_, _>>()?;
                    if !_same(&v.arguments, &children)
                        || Some(&v.callee_symbol) != _callable_symbol(ast, v.expression).as_ref()
                    {
                        return Ok(false);
                    }
                    children
                }
                X::ProjectSQLScalarCall(v) => {
                    let children: Vec<_> = ast
                        .get(v.expression)
                        .arguments
                        .iter()
                        .map(|a| local_ref(*a))
                        .collect::<Result<_, _>>()?;
                    if v.arguments != children
                        || Some(&v.callee_symbol) != _callable_symbol(ast, v.expression).as_ref()
                    {
                        return Ok(false);
                    }
                    children
                }
                X::ProjectSQLLiteral(_) | X::ProjectSQLBoundLiteral(_) => Vec::new(),
                X::ProjectSQLParameterRead(v) => {
                    let read = ast.get(v.expression);
                    if !pietto_project_core::_project::query_parameters::reads_header(
                        site.owner(),
                        &plan.scope.selected_owner,
                    ) || !plan
                        .parameters
                        .get(read.ordinal as usize)
                        .is_some_and(|p| Arc::ptr_eq(&v.parameter, p))
                        || ast.get(v.parameter.declaration).name != read.name
                        || *v.value_type
                            != *query_parameter_value_type(
                                &read.type_name,
                                read.nullability,
                                read.decimal,
                            )
                        || *v.value_type != *v.parameter.value_type
                    {
                        return Ok(false);
                    }
                    Vec::new()
                }
                X::ProjectSQLUnary(v) => {
                    let children = vec![local_ref(ast.get(v.expression).operand)?];
                    if !Arc::ptr_eq(&v.operand, &children[0]) {
                        return Ok(false);
                    }
                    children
                }
                X::ProjectSQLBinary(v) => {
                    let n = ast.get(v.expression);
                    let children = vec![local_ref(n.left)?, local_ref(n.right)?];
                    if !Arc::ptr_eq(&v.left, &children[0]) || !Arc::ptr_eq(&v.right, &children[1]) {
                        return Ok(false);
                    }
                    children
                }
                X::ProjectSQLComparison(v) => {
                    let n = ast.get(v.expression);
                    let children = vec![local_ref(n.left)?, local_ref(n.right)?];
                    if !Arc::ptr_eq(&v.left, &children[0]) || !Arc::ptr_eq(&v.right, &children[1]) {
                        return Ok(false);
                    }
                    children
                }
                X::ProjectSQLIsNull(v) => {
                    let children = vec![local_ref(ast.get(v.expression).value)?];
                    if !Arc::ptr_eq(&v.value, &children[0]) {
                        return Ok(false);
                    }
                    children
                }
                X::ProjectSQLConditional(v) => {
                    let n = ast.get(v.expression);
                    let children = vec![
                        local_ref(n.when_true)?,
                        local_ref(n.condition)?,
                        local_ref(n.when_false)?,
                    ];
                    if !Arc::ptr_eq(&v.when_true, &children[0])
                        || !Arc::ptr_eq(&v.condition, &children[1])
                        || !Arc::ptr_eq(&v.when_false, &children[2])
                    {
                        return Ok(false);
                    }
                    children
                }
                X::ProjectSQLMembership(v) => {
                    let n = ast.get(v.expression);
                    let children: Vec<_> = std::iter::once(n.value)
                        .chain(n.options.iter().copied())
                        .map(local_ref)
                        .collect::<Result<_, _>>()?;
                    if !Arc::ptr_eq(&v.value, &children[0]) || v.options[..] != children[1..] {
                        return Ok(false);
                    }
                    children
                }
                X::ProjectSQLCast(v) => {
                    let children = vec![local_ref(ast.get(v.expression).value)?];
                    if !Arc::ptr_eq(&v.value, &children[0]) {
                        return Ok(false);
                    }
                    children
                }
                X::ProjectSQLRelationExists(_)
                | X::ProjectSQLRelationScalar(_)
                | X::ProjectSQLRelationMembership(_) => {
                    // The read names exactly the block use retained for this node,
                    // consumed by this site's own definition, in WHERE or SELECT.
                    let use_ref = match value {
                        X::ProjectSQLRelationExists(v) => &v.r#use,
                        X::ProjectSQLRelationScalar(v) => &v.r#use,
                        X::ProjectSQLRelationMembership(v) => &v.r#use,
                        _ => unreachable!("matched above"),
                    };
                    let block_use = plan
                        .bindings
                        .expression_block_uses
                        .iter()
                        .find(|u| Arc::ptr_eq(&u.r#ref, use_ref));
                    let consumer = consumer_of(site.owner()).into_iter().next();
                    let Some(block_use) = block_use else {
                        return Ok(false);
                    };
                    if block_use.expression(ast) != node
                        || !consumer
                            .as_ref()
                            .is_some_and(|c| Arc::ptr_eq(&block_use.consumer, c))
                        || !matches!(
                            site,
                            S::ProjectSQLExpressionSite(_) | S::ProjectSQLJoinedSite(_)
                        )
                        || !matches!(site.role(), Role::Where | Role::Select)
                        || _block_read_type(ast, value, &block_use.edge)?.as_deref()
                            != Some(&**value.value_type())
                    {
                        return Ok(false);
                    }
                    read_uses.push(block_use.clone());
                    // A read of a capturing let completes each of its capture
                    // records with this block's own outer row ports.
                    for capture in &plan.captures {
                        if read_edge_id(&capture.edge.checkpoint.read) != id(&block_use.edge) {
                            continue;
                        }
                        if !Arc::ptr_eq(&capture.read, value.r#ref())
                            || !Arc::ptr_eq(&capture.block, site_block(site))
                            || !consumer
                                .as_ref()
                                .is_some_and(|c| Arc::ptr_eq(&capture.outer, c))
                        {
                            return Ok(false);
                        }
                        // A JOIN's MATCH ports reach no read here: the site is a row site.
                        let ports = match incoming {
                            _SiteInputs::Stage(ports) => _capture_ports(ast, &capture.edge, ports)?,
                            _SiteInputs::Join(_) => None,
                        };
                        if ports.as_deref() != Some(capture.ports.as_slice()) {
                            return Ok(false);
                        }
                        read_captures.push(capture.clone());
                    }
                    if let X::ProjectSQLRelationMembership(v) = value {
                        let children = vec![local_ref(ast.get(v.expression).value)?];
                        if !Arc::ptr_eq(&v.value, &children[0]) {
                            return Ok(false);
                        }
                        children
                    } else {
                        Vec::new()
                    }
                }
                X::ProjectSQLCapturedField(v) => {
                    // The read names the imaged capture of its own let's line and
                    // the one outer row field of that line with its name.
                    let captured = plan
                        .scope
                        .analysis_bundle
                        .root()
                        .captured_fields
                        .iter()
                        .find(|item| item.expression == v.expression)
                        .cloned();
                    let capture = plan
                        .captures
                        .iter()
                        .find(|c| Arc::ptr_eq(&c.r#ref, &v.capture));
                    let (Some(captured), Some(capture)) = (captured, capture) else {
                        return Ok(false);
                    };
                    if !Arc::ptr_eq(&capture.edge, &captured.capture)
                        || !Arc::ptr_eq(&capture.r#use().inner, site.owner())
                        || capture.r#use().ordinal != i64::from(ast.get(v.expression).ordinal)
                        || v.position != captured.position
                        || !capture.edge.fields.contains(&v.position)
                        || !matches!(site, S::ProjectSQLExpressionSite(_))
                        || !matches!(site.role(), Role::Where | Role::Select)
                    {
                        return Ok(false);
                    }
                    Vec::new()
                }
                X::ProjectSQLBetween(v) => {
                    let n = ast.get(v.expression);
                    let children = vec![
                        local_ref(n.value)?,
                        local_ref(n.lower)?,
                        local_ref(n.upper)?,
                    ];
                    if !Arc::ptr_eq(&v.value, &children[0])
                        || !Arc::ptr_eq(&v.lower, &children[1])
                        || !Arc::ptr_eq(&v.upper, &children[2])
                    {
                        return Ok(false);
                    }
                    children
                }
            };
            for (i, child) in children.iter().enumerate() {
                let operand = at(&plan.operands, operand_position)?;
                operand_position += 1;
                if operand.site != *site
                    || !Arc::ptr_eq(&operand.parent, value.r#ref())
                    || operand.position != i as i64
                    || !Arc::ptr_eq(&operand.child, child)
                {
                    return Ok(false);
                }
            }
        }
        if references.next().is_some() {
            return Ok(false);
        }
    }
    // Every retained expression block use but a Collect read is read by
    // exactly one expression, and every capture record of such a read is
    // completed by its let's single read; a Collect read is its COLLECT's.
    let uses = &plan.bindings.expression_block_uses;
    let is_collect = |u: &&Arc<crate::_project::project_sql_plan::ProjectSQLExpressionBlockUse>| {
        matches!(u.expression(ast), Expr::CollectRelationExpr(_))
    };
    let scalar_uses: Vec<usize> = uses.iter().filter(|u| !is_collect(u)).map(id).collect();
    if read_uses.len() != scalar_uses.len()
        || read_uses.iter().map(id).collect::<HashSet<_>>()
            != scalar_uses.into_iter().collect::<HashSet<_>>()
    {
        return Ok(false);
    }
    let collect_edges: HashSet<usize> = uses
        .iter()
        .filter(is_collect)
        .map(|u| id(&u.edge))
        .collect();
    let captures: Vec<usize> = plan
        .captures
        .iter()
        .filter(|c| {
            c.edge.checkpoint.stage != ProjectIRCaptureStage::Lateral
                && !collect_edges.contains(&read_edge_id(&c.edge.checkpoint.read))
        })
        .map(id)
        .collect();
    if read_captures.len() != captures.len()
        || read_captures.iter().map(id).collect::<HashSet<_>>()
            != captures.into_iter().collect::<HashSet<_>>()
    {
        return Ok(false);
    }
    Ok(position == plan.expressions.len() && operand_position == plan.operands.len())
}

/// One `site_references` entry of `_row_expressions`, in the type its site kind carries.
enum SiteRef {
    Row(crate::_project::project_sql_plan_aggregation::Reference),
    Match(
        Arc<pietto_project_core::_project::project_join_conditions::ProjectJoinConditionReference>,
    ),
    Window(crate::_project::project_sql_plan_windows::Reference),
}

impl SiteRef {
    /// `id(reference)`.
    fn ident(&self) -> Ident {
        match self {
            SiteRef::Row(r) => reference_ident(r),
            SiteRef::Match(r) => Ident::Shared(id(r)),
            SiteRef::Window(r) => window_reference_ident(r),
        }
    }

    /// `row.reference_expression(reference)`.
    fn expression(&self, ast: &Ast) -> Result<Expr, Raised> {
        Ok(match self {
            SiteRef::Row(r) => {
                crate::_project::project_sql_plan_expressions::reference_expression(ast, r)?
            }
            SiteRef::Match(r) => {
                pietto_project_core::_project::project_scalar_references::_name_expr(&r.expression)
            }
            SiteRef::Window(r) => {
                crate::_project::project_sql_plan_windows::reference_expression(r)
            }
        })
    }

    /// `id(row.reference_key(reference))` (`None`: no port has it).
    fn key(&self) -> Result<Option<Ident>, Raised> {
        Ok(match self {
            SiteRef::Row(r) => crate::_project::project_sql_plan_expressions::reference_key(r)?
                .as_ref()
                .map(stage_key_ident),
            SiteRef::Match(r) => r.target.as_ref().map(|t| Ident::Shared(id(t))),
            // shortcut: a QUALIFY site keys its reads by `qualify_target`; only a malformed plan
            // asks a window reference for `reference_key` (Python may raise there).
            SiteRef::Window(_) => None,
        })
    }
}

/// `id()` of a QUALIFY reference.
fn window_reference_ident(
    reference: &crate::_project::project_sql_plan_windows::Reference,
) -> Ident {
    Ident::Shared(
        union_id!(reference; crate::_project::project_sql_plan_windows::Reference {
            ProjectNoJoinQualifyReferenceResolution, ProjectQualifyReferenceResolution,
            ProjectNoJoinHiddenWindowComputation, ProjectConcreteWindowComputation,
        }),
    )
}

/// `id(value.reference)` of a reading plan expression.
fn value_reference_ident(
    value: &crate::_project::project_sql_plan_expressions::ProjectSQLExpression,
) -> Option<Ident> {
    use crate::_project::project_sql_plan_expressions::ProjectSQLExpression as X;
    Some(match value {
        X::ProjectSQLReference(v) => Ident::Shared(id(&v.reference)),
        X::ProjectSQLJoinedReference(v) => joined_resolution_ident(&v.reference),
        X::ProjectSQLMatchReference(v) => Ident::Shared(id(&v.reference)),
        X::ProjectSQLResultReference(v) => reference_ident(&v.reference),
        X::ProjectSQLWindowReference(v) => window_reference_ident(&v.reference),
        _ => return None,
    })
}

/// `value.symbol` of a reading plan expression.
fn value_symbol(
    value: &crate::_project::project_sql_plan_expressions::ProjectSQLExpression,
) -> Option<&Arc<crate::_project::project_sql_plan::ProjectSQLSymbol>> {
    use crate::_project::project_sql_plan_expressions::ProjectSQLExpression as X;
    match value {
        X::ProjectSQLReference(v) => Some(&v.symbol),
        X::ProjectSQLJoinedReference(v) => Some(&v.symbol),
        X::ProjectSQLMatchReference(v) => Some(&v.symbol),
        X::ProjectSQLResultReference(v) => Some(&v.symbol),
        X::ProjectSQLWindowReference(v) => Some(&v.symbol),
        X::ProjectSQLListOperation(v) => Some(&v.symbol),
        _ => None,
    }
}

/// `type(value).__name__` of a plan expression.
fn class_name(
    value: &crate::_project::project_sql_plan_expressions::ProjectSQLExpression,
) -> &'static str {
    use crate::_project::project_sql_plan_expressions::ProjectSQLExpression as X;
    match value {
        X::ProjectSQLLiteral(_) => "ProjectSQLLiteral",
        X::ProjectSQLBoundLiteral(_) => "ProjectSQLBoundLiteral",
        X::ProjectSQLParameterRead(_) => "ProjectSQLParameterRead",
        X::ProjectSQLReference(_) => "ProjectSQLReference",
        X::ProjectSQLJoinedReference(_) => "ProjectSQLJoinedReference",
        X::ProjectSQLMatchReference(_) => "ProjectSQLMatchReference",
        X::ProjectSQLUnary(_) => "ProjectSQLUnary",
        X::ProjectSQLBinary(_) => "ProjectSQLBinary",
        X::ProjectSQLComparison(_) => "ProjectSQLComparison",
        X::ProjectSQLIsNull(_) => "ProjectSQLIsNull",
        X::ProjectSQLBetween(_) => "ProjectSQLBetween",
        X::ProjectSQLConditional(_) => "ProjectSQLConditional",
        X::ProjectSQLMembership(_) => "ProjectSQLMembership",
        X::ProjectSQLAny(_) => "ProjectSQLAny",
        X::ProjectSQLAnyReference(_) => "ProjectSQLAnyReference",
        X::ProjectSQLRelationExists(_) => "ProjectSQLRelationExists",
        X::ProjectSQLRelationScalar(_) => "ProjectSQLRelationScalar",
        X::ProjectSQLRelationMembership(_) => "ProjectSQLRelationMembership",
        X::ProjectSQLCapturedField(_) => "ProjectSQLCapturedField",
        X::ProjectSQLCast(_) => "ProjectSQLCast",
        X::ProjectSQLScalarCall(_) => "ProjectSQLScalarCall",
        X::ProjectSQLListOperation(_) => "ProjectSQLListOperation",
        X::ProjectSQLElementReference(_) => "ProjectSQLElementReference",
        X::ProjectSQLResultReference(_) => "ProjectSQLResultReference",
        X::ProjectSQLWindowReference(_) => "ProjectSQLWindowReference",
        X::ProjectSQLAggregateArgumentCall(_) => "ProjectSQLAggregateArgumentCall",
    }
}

/// `site.block` of any site.
fn site_block(
    site: &crate::_project::project_sql_plan_expressions::ProjectSQLSite,
) -> &Arc<ProjectSQLPlanRef> {
    use crate::_project::project_sql_plan_expressions::ProjectSQLSite as S;
    match site {
        S::ProjectSQLExpressionSite(s) => &s.block,
        S::ProjectSQLJoinedSite(s) => &s.block,
        S::ProjectSQLMatchSite(s) => &s.block,
        S::ProjectSQLAggregateSite(s) => &s.block,
        S::ProjectSQLQualifySite(s) => &s.block,
    }
}

/// `site.occurrence.expression` of a row or QUALIFY site.
fn occurrence_expression(
    ast: &Ast,
    site: &crate::_project::project_sql_plan_expressions::ProjectSQLSite,
) -> Result<Expr, Raised> {
    use crate::_project::project_sql_plan_expressions::ProjectSQLSite as S;
    use crate::py::LetBindingOrWhereClauseOrSelectItemOrOrderItem as Occ;
    let occurrence = match site {
        S::ProjectSQLExpressionSite(s) => &s.occurrence,
        S::ProjectSQLJoinedSite(s) => &s.occurrence,
        S::ProjectSQLQualifySite(s) => return Ok(ast.get(s.occurrence).expression),
        // A MATCH or aggregate site's source expression is read by its own branch.
        _ => return Err(Raised::new("AttributeError", "expression")),
    };
    Ok(match occurrence {
        Occ::LetBinding(id) => ast.get(*id).expression,
        Occ::WhereClause(id) => ast.get(*id).expression,
        Occ::SelectItem(id) => ast.get(*id).expression,
        Occ::OrderItem(id) => ast.get(*id).expression,
    })
}

/// `id(capture.edge.checkpoint.read)`.
fn read_edge_id(
    read: &pietto_qbir::py::ProjectIRExpressionBlockUseOrProjectIRJoinInputCorrespondence,
) -> usize {
    union_id!(read; pietto_qbir::py::ProjectIRExpressionBlockUseOrProjectIRJoinInputCorrespondence {
        ProjectIRExpressionBlockUse, ProjectIRJoinInputCorrespondence,
    })
}

/// A satisfying clause dependency names the one selected result of its target item, with
/// that result's field and aggregate fact (py: `_row_expressions`, lines 3240-3270).
fn _dependency_target_matches(
    original: &crate::py::ProjectAggregateGroupedClauseReadinessOrProjectConcreteJoinedAggregationEtc15dfb4,
    reference: &pietto_project_core::_project::aggregate_grouped_clause_facts::ProjectRelationClauseDependencyFact,
) -> bool {
    use crate::py::ProjectAggregateGroupedClauseReadinessOrProjectConcreteJoinedAggregationEtc15dfb4 as Original;
    use pietto_project_core::_project::model::ProjectAnyAggregateResultFact as F;
    use pietto_project_core::py::ProjectAggregateSchemaFactsOrProjectGroupedSchemaFacts as C;
    use pietto_project_core::py::ProjectAnyGroupKeyFactOrSelectItem as T;
    let Original::ProjectAggregateGroupedClauseReadiness(original) = original else {
        return false;
    };
    let Some(candidate) = &original.finalization.candidate else {
        return false;
    };
    // `item is reference.target_occurrence`: the result keys are selected items.
    let target = match &reference.target_occurrence {
        T::SelectItem(item) => Some(*item),
        T::ProjectAnyGroupKeyFact(_) => None,
    };
    let targets: Vec<(
        &Arc<pietto_project_core::_project::model::ProjectRowField>,
        Option<&F>,
    )> = match candidate {
        C::ProjectAggregateSchemaFacts(c) => c
            .selected_results
            .iter()
            .filter(|(item, _)| Some(**item) == target)
            .map(|(_, o)| (&o.field, Some(&o.fact)))
            .collect(),
        C::ProjectGroupedSchemaFacts(c) => c
            .selected_results
            .iter()
            .filter(|(item, _)| Some(**item) == target)
            .map(|(_, o)| (&o.field, o.aggregate_fact.as_ref()))
            .collect(),
    };
    let fact_id = |fact: &F| match fact {
        F::ProjectAggregateResultFact(x) => id(x),
        F::ProjectAggregateCompositionResultFact(x) => id(x),
    };
    let [(field, fact)] = targets.as_slice() else {
        return false;
    };
    Arc::ptr_eq(&reference.target_field, field)
        && reference.aggregate_result_fact.as_ref().map(fact_id) == fact.map(fact_id)
}

/// The ports a row site reads (`_whole_plan`'s `incoming`): a SELECT block's stage inputs, or
/// a JOIN's MATCH ports for its ON site.
pub enum _SiteInputs {
    Stage(Vec<Arc<crate::_project::project_sql_plan_expressions::ProjectSQLStagePort>>),
    Join(Vec<Arc<crate::_project::project_sql_plan_joins::ProjectSQLJoinPort>>),
}

/// py: `_project/project_sql_plan_verification.py:3827`
pub fn _row_symbols(ast: &Ast, plan: &ProjectSQLPlan) -> Result<bool, Raised> {
    use crate::_project::project_sql_plan_expressions::{ProjectSQLStagePort, stage_key_label};
    use crate::_project::project_sql_plan_joins::ProjectSQLJoinPort;
    use crate::py::ProjectIROutputFieldOccurrenceOrProjectIRJoinedRowField as F;
    /// A JOIN port or a stage port, in the order the symbols name them.
    enum Port<'a> {
        Join(&'a Arc<ProjectSQLJoinPort>),
        Stage(&'a Arc<ProjectSQLStagePort>),
    }
    let prefix = plan.bindings.symbols.len();
    if !_same(
        &plan.symbols[..prefix.min(plan.symbols.len())],
        &plan.bindings.symbols,
    ) {
        return Ok(false);
    }
    let mut expected_ports = Vec::new();
    for definition in &plan.bindings.definitions {
        for join in plan
            .joins
            .iter()
            .filter(|j| Arc::ptr_eq(&j.definition, &definition.r#ref))
        {
            expected_ports.extend(
                plan.join_ports
                    .iter()
                    .filter(|p| Arc::ptr_eq(&p.block, &join.r#ref))
                    .map(Port::Join),
            );
        }
        for block in plan
            .blocks
            .iter()
            .filter(|b| Arc::ptr_eq(&b.definition, &definition.r#ref))
        {
            expected_ports.extend(
                plan.stage_ports
                    .iter()
                    .filter(|p| Arc::ptr_eq(&p.block, &block.r#ref))
                    .map(Port::Stage),
            );
        }
    }
    if expected_ports.len() != plan.stage_ports.len() + plan.join_ports.len()
        || plan.symbols.len() != prefix + expected_ports.len()
    {
        return Ok(false);
    }
    let mut positions: std::collections::HashMap<usize, i64> = plan
        .blocks
        .iter()
        .map(|b| id(&b.r#ref))
        .chain(plan.joins.iter().map(|j| id(&j.r#ref)))
        .map(|r| (r, 0))
        .collect();
    for (i, (symbol, port)) in plan.symbols[prefix..]
        .iter()
        .zip(&expected_ports)
        .enumerate()
    {
        let (r#ref, block, label) = match port {
            Port::Join(p) => {
                let name = match &p.field {
                    F::ProjectIROutputFieldOccurrence(f) => f.evidence.name.clone(),
                    F::ProjectIRJoinedRowField(f) => f.evidence.name.clone(),
                };
                (&p.r#ref, &p.block, name)
            }
            Port::Stage(p) => (&p.r#ref, &p.block, stage_key_label(ast, &p.key)?),
        };
        let position = positions
            .get_mut(&id(block))
            .ok_or_else(|| Raised::new("KeyError", ""))?;
        if !_ref(
            &symbol.r#ref,
            &plan.scope,
            ProjectSQLPlanRefKind::Symbol,
            prefix + i,
        ) || !Arc::ptr_eq(&symbol.scope, block)
            || !Arc::ptr_eq(&symbol.subject, r#ref)
            || symbol.namespace != ProjectSQLSymbolNamespace::FieldPort
            || symbol.position != *position
            || symbol.label != label
        {
            return Ok(false);
        }
        *position += 1;
    }
    Ok(true)
}

/// py: `_project/project_sql_plan_verification.py:3874`
pub fn _row_origins_and_demands(
    ast: &Ast,
    plan: &ProjectSQLPlan,
) -> Result<Vec<ProjectSQLPlanVerificationIssue>, Raised> {
    use crate::_project::project_sql_plan::ProjectSQLDemand as D;
    use crate::_project::project_sql_plan_expressions::{
        ProjectSQLExpression as X, ProjectSQLSite as S,
    };
    use ProjectSQLOriginProvenance as P;
    use ProjectSQLOriginRole as R;
    use std::collections::HashMap;
    let missing = || Raised::new("KeyError", "");
    let bindings = &plan.bindings;
    let join_by_ref: HashMap<usize, _> = plan.joins.iter().map(|j| (id(&j.r#ref), j)).collect();
    let blocks: HashMap<usize, _> = plan.blocks.iter().map(|b| (id(&b.r#ref), b)).collect();
    let expressions: HashMap<usize, &X> = plan
        .expressions
        .iter()
        .map(|e| (id(e.r#ref()), e))
        .collect();
    let ports: HashMap<usize, _> = plan.stage_ports.iter().map(|p| (id(&p.r#ref), p)).collect();
    let exports: HashMap<usize, _> = plan.all_exports.iter().map(|p| (id(&p.r#ref), p)).collect();
    let block_of = |r: &Arc<ProjectSQLPlanRef>| blocks.get(&id(r)).copied().ok_or_else(missing);
    let expression_of =
        |r: &Arc<ProjectSQLPlanRef>| expressions.get(&id(r)).copied().ok_or_else(missing);
    let definition_of = |owner: &Arc<ProjectDeclarationOccurrence>| occ_def_raw(&owner.definition);
    let spec = |subject: &Arc<ProjectSQLPlanRef>,
                role: R,
                provenance: P,
                owner: &Arc<ProjectDeclarationOccurrence>,
                cause: NodeId,
                evidence: usize,
                antecedents: Vec<usize>| _OriginSpec {
        subject: id(subject),
        role,
        provenance,
        owner: id(owner),
        cause,
        evidence,
        antecedents,
    };
    let mut specs: Vec<_OriginSpec> = Vec::new();
    for block in &plan.blocks {
        let owner = entry_owner(&block.selected);
        let mut antecedents = vec![id(&block.predecessor)];
        if let crate::py::ProjectSQLBoundaryOrProjectSQLJoinTail::ProjectSQLJoinTail(tail) =
            &block.boundary
        {
            antecedents.push(id(&tail.r#ref));
        }
        specs.push(spec(
            &block.r#ref,
            R::SelectBlock,
            P::GeneratedStructure,
            &owner,
            definition_of(&owner),
            entry_id(&block.selected),
            antecedents,
        ));
    }
    for port in &plan.stage_ports {
        use crate::py::ProjectRowFieldOrLetBindingEtc4210bf as Key;
        let owner = entry_owner(&block_of(&port.block)?.selected);
        let cause = match &port.key {
            Key::ProjectJoinedLetOccurrence(occurrence) => occurrence.binding.raw(),
            Key::LetBinding(binding) => binding.raw(),
            _ => child_node(ast, definition_of(&owner), "from_clause")?,
        };
        specs.push(spec(
            &port.r#ref,
            R::StagePort,
            P::Value,
            &owner,
            cause,
            type_evidence_id(&port.type_evidence),
            vec![id(&port.source)],
        ));
    }
    for site in &plan.expression_sites {
        let antecedents = match site {
            S::ProjectSQLMatchSite(s) => {
                let inputs = &join_by_ref.get(&id(&s.block)).ok_or_else(missing)?.inputs;
                vec![id(&inputs.0), id(&inputs.1)]
            }
            _ => vec![id(site_block(site))],
        };
        specs.push(spec(
            site.r#ref(),
            R::ExpressionSite,
            P::TypeProof,
            site.owner(),
            site_occurrence(site),
            scalar_evidence_id(&site.evidence()),
            antecedents,
        ));
    }
    for value in &plan.expressions {
        let dependency = match value {
            X::ProjectSQLAnyReference(v) => v.r#use.as_ref().or(v.port.as_ref()),
            X::ProjectSQLReference(_)
            | X::ProjectSQLJoinedReference(_)
            | X::ProjectSQLMatchReference(_)
            | X::ProjectSQLResultReference(_)
            | X::ProjectSQLWindowReference(_) => value.port(),
            X::ProjectSQLAny(v) => Some(&v.r#use),
            X::ProjectSQLRelationExists(v) => Some(&v.r#use),
            X::ProjectSQLRelationScalar(v) => Some(&v.r#use),
            X::ProjectSQLRelationMembership(v) => Some(&v.r#use),
            X::ProjectSQLCapturedField(v) => Some(&v.capture),
            _ => None,
        };
        let site = value.site();
        specs.push(spec(
            value.r#ref(),
            R::Expression,
            P::Value,
            site.owner(),
            value.node(),
            id(value.value_type()),
            std::iter::once(id(site.r#ref()))
                .chain(dependency.map(id))
                .collect(),
        ));
    }
    for capture in &plan.captures {
        let r#use = capture.r#use();
        specs.push(spec(
            &capture.r#ref,
            R::Capture,
            P::GeneratedStructure,
            &r#use.inner,
            r#use.clause(ast).raw(),
            id(&r#use),
            std::iter::once(id(&capture.read))
                .chain(capture.ports.iter().map(id))
                .collect(),
        ));
    }
    for operand in &plan.operands {
        specs.push(spec(
            &operand.r#ref,
            R::Operand,
            P::Value,
            operand.site.owner(),
            expression_of(&operand.parent)?.node(),
            id(expression_of(&operand.child)?.value_type()),
            vec![id(&operand.parent), id(&operand.child)],
        ));
    }
    for value in &plan.let_values {
        let site = as_site!(&value.site; crate::py::ProjectSQLExpressionSiteOrProjectSQLJoinedSite {
            ProjectSQLExpressionSite, ProjectSQLJoinedSite,
        });
        specs.push(spec(
            &value.r#ref,
            R::LetValue,
            P::Value,
            site.owner(),
            site_occurrence(&site),
            scalar_evidence_id(&site.evidence()),
            vec![id(&value.expression), id(&value.port)],
        ));
    }
    for item in &plan.filters {
        let site = filter_site(&item.site);
        specs.push(spec(
            &item.r#ref,
            R::Filter,
            P::Membership,
            site.owner(),
            site_occurrence(&site),
            scalar_evidence_id(&site.evidence()),
            vec![id(site_block(&site)), id(&item.predicate)],
        ));
    }
    for projection in &plan.projections {
        let site = as_site!(&projection.site; crate::py::ProjectSQLExpressionSiteOrProjectSQLJoinedSiteEtce96421 {
            ProjectSQLExpressionSite, ProjectSQLJoinedSite, ProjectSQLAggregateSite,
        });
        let item = projection.semantic.item.raw();
        specs.push(spec(
            &projection.r#ref,
            R::Projection,
            P::Value,
            site.owner(),
            item,
            id(&projection.semantic),
            vec![id(&projection.expression)],
        ));
        specs.push(spec(
            &projection.export,
            R::Export,
            P::Value,
            site.owner(),
            item,
            id(&exports
                .get(&id(&projection.export))
                .ok_or_else(missing)?
                .field),
            vec![id(&projection.r#ref)],
        ));
    }
    for symbol in plan.symbols.iter().skip(bindings.symbols.len()) {
        let Some(port) = ports.get(&id(&symbol.subject)) else {
            continue;
        };
        let owner = entry_owner(&block_of(&port.block)?.selected);
        specs.push(spec(
            &symbol.r#ref,
            R::Symbol,
            P::GeneratedStructure,
            &owner,
            definition_of(&owner),
            type_evidence_id(&port.type_evidence),
            vec![id(&port.r#ref)],
        ));
    }
    let prefix = bindings.origins.len();
    if !_same(window_of(&plan.origins, 0, prefix), &bindings.origins) {
        return Ok(vec![ProjectSQLPlanVerificationIssue::Origins]);
    }
    let mut source_origins: HashMap<usize, &Arc<ProjectSQLPlanRef>> = HashMap::new();
    for (i, spec) in specs.iter().enumerate() {
        let origin = at(&plan.origins, prefix + i)?;
        if !_origin_matches(origin, spec, &plan.scope, prefix + i) {
            return Ok(vec![ProjectSQLPlanVerificationIssue::Origins]);
        }
        source_origins.insert(spec.subject, &origin.r#ref);
    }
    let demand_prefix = bindings.demands.len();
    let leading = window_of(&plan.demands, 0, demand_prefix);
    if leading.len() != demand_prefix
        || leading
            .iter()
            .zip(&bindings.demands)
            .any(|(a, b)| demand_id(a) != demand_id(b))
    {
        return Ok(vec![ProjectSQLPlanVerificationIssue::Demands]);
    }
    let subject_count =
        plan.expressions.len() + plan.stage_ports.len() + plan.filters.len() + plan.blocks.len();
    let join_count = plan.joins.len()
        + plan.join_inputs.len()
        + plan.join_ports.len()
        + plan.relationship_matches.len()
        + plan.join_tails.len()
        + plan.single_matches.len()
        + plan.single_match_proofs.len();
    let aggregate_count = plan.aggregations.len()
        + plan.group_keys.len()
        + plan.aggregates.len()
        + plan.aggregate_projections.len()
        + plan.aggregate_risks.len();
    let window_count = plan.windows.len()
        + plan.window_uses.len()
        + plan.window_arguments.len()
        + plan.window_policies.len()
        + plan.window_projections.len();
    let result_count = plan.result_boundaries.len()
        + plan.result_ports.len()
        + plan.distincts.len()
        + plan.quotient_fields.len()
        + plan.orders.len()
        + plan.order_items.len()
        + plan.order_expressions.len()
        + plan.order_uses.len()
        + plan.hidden_order_requirements.len()
        + plan.result_limits.len()
        + plan.result_exports.len();
    let mut set_count = plan.set_bodies.len()
        + plan.set_operands.len()
        + plan.set_inputs.len()
        + plan.set_columns.len();
    let set_demands = set_count
        + plan.set_bodies.len()
        + plan
            .set_bodies
            .iter()
            .filter(|b| b.requires_equivalence)
            .count()
        + plan.values_bodies.len()
        + plan.values_columns.len();
    set_count += plan.values_bodies.len() + plan.values_columns.len();
    let carried = crate::_project::project_sql_plan_nested::carried_projections(plan).len();
    if plan.demands.len()
        != demand_prefix
            + subject_count
            + join_count
            + aggregate_count
            + window_count
            + result_count
            + set_demands
            + 3 * plan.collects.len()
            + carried
            + 2 * plan.unnests.len()
            + plan.bind_uses.len()
        || plan.origins.len()
            != prefix
                + specs.len()
                + subject_count
                + 2 * join_count
                + plan.join_ports.len()
                + 2 * aggregate_count
                + plan.aggregate_projections.len()
                + 2 * window_count
                + plan.window_projections.len()
                + 2 * result_count
                + set_count
                + set_demands
                + 5 * plan.collects.len()
                + carried
                + 3 * plan.unnests.len()
                + plan.literal_sites.len()
                + plan.literal_slots.len()
                + plan.fixed_envelope.values.len()
                + 2 * plan.bind_uses.len()
    {
        return Ok(vec![ProjectSQLPlanVerificationIssue::Demands]);
    }
    let mut operand_types: HashMap<usize, Vec<Arc<pietto_semantic::semantic::model::ValueType>>> =
        plan.expressions
            .iter()
            .map(|e| (id(e.r#ref()), Vec::new()))
            .collect();
    for operand in &plan.operands {
        let child = expression_of(&operand.child)?.value_type().clone();
        operand_types
            .get_mut(&id(&operand.parent))
            .ok_or_else(missing)?
            .push(child);
    }
    let source_origin = |r: &Arc<ProjectSQLPlanRef>| {
        source_origins
            .get(&id(r))
            .map(|o| id(o))
            .ok_or_else(missing)
    };
    // `subjects = (*plan.expressions, *plan.stage_ports, *plan.filters, *plan.blocks)`.
    for i in 0..subject_count {
        let demand = at(&plan.demands, demand_prefix + i)?;
        let origin_position = prefix + specs.len() + i;
        let origin = at(&plan.origins, origin_position)?;
        let demand_ref = crate::_project::project_sql_plan_requirements::demand_ref(demand);
        let subject_ref = if i < plan.expressions.len() {
            plan.expressions[i].r#ref()
        } else if i < plan.expressions.len() + plan.stage_ports.len() {
            &plan.stage_ports[i - plan.expressions.len()].r#ref
        } else if i < plan.expressions.len() + plan.stage_ports.len() + plan.filters.len() {
            &plan.filters[i - plan.expressions.len() - plan.stage_ports.len()].r#ref
        } else {
            &plan.blocks[i - plan.expressions.len() - plan.stage_ports.len() - plan.filters.len()]
                .r#ref
        };
        if !_ref(
            demand_ref,
            &plan.scope,
            ProjectSQLPlanRefKind::Demand,
            demand_prefix + i,
        ) || !Arc::ptr_eq(
            crate::_project::project_sql_plan_requirements::demand_subject(demand),
            subject_ref,
        ) || !Arc::ptr_eq(
            crate::_project::project_sql_plan_requirements::demand_origin(demand),
            &origin.r#ref,
        ) {
            return Ok(vec![ProjectSQLPlanVerificationIssue::Demands]);
        }
        let (valid, expected) = if i < plan.expressions.len() {
            let value = &plan.expressions[i];
            let site = value.site();
            let valid = match demand {
                D::ProjectSQLExpressionDemand(d) => {
                    d.site == site
                        && d.expression == value.expression()
                        && Arc::ptr_eq(&d.value_type, value.value_type())
                        && _same(
                            &d.operand_types,
                            operand_types.get(&id(value.r#ref())).ok_or_else(missing)?,
                        )
                }
                _ => false,
            };
            let expected = spec(
                demand_ref,
                R::Demand,
                P::TypeProof,
                site.owner(),
                value.node(),
                id(value.value_type()),
                vec![source_origin(value.r#ref())?],
            );
            (valid, expected)
        } else if i < plan.expressions.len() + plan.stage_ports.len() {
            let port = &plan.stage_ports[i - plan.expressions.len()];
            let owner = entry_owner(&block_of(&port.block)?.selected);
            let valid = match demand {
                D::ProjectSQLStageValueDemand(d) => {
                    Arc::ptr_eq(&d.block, &port.block)
                        && type_evidence_id(&d.type_evidence)
                            == type_evidence_id(&port.type_evidence)
                }
                _ => false,
            };
            let expected = spec(
                demand_ref,
                R::Demand,
                P::TypeProof,
                &owner,
                definition_of(&owner),
                type_evidence_id(&port.type_evidence),
                vec![source_origin(&port.r#ref)?],
            );
            (valid, expected)
        } else if i < subject_count - plan.blocks.len() {
            let item = &plan.filters[i - plan.expressions.len() - plan.stage_ports.len()];
            let site = filter_site(&item.site);
            let valid = match demand {
                // shortcut: Python compares the effects tuple by identity; Rust copies the list,
                // so its members are compared by identity instead.
                D::ProjectSQLFilterDemand(d) => {
                    filter_site(&d.site) == site
                        && Arc::ptr_eq(&d.value_type, expression_of(&item.predicate)?.value_type())
                        && _same(&d.retention_effects, &item.retention_effects)
                }
                _ => false,
            };
            let expected = spec(
                demand_ref,
                R::Demand,
                P::Membership,
                site.owner(),
                site_occurrence(&site),
                scalar_evidence_id(&site.evidence()),
                vec![source_origin(&item.r#ref)?],
            );
            (valid, expected)
        } else {
            let block = &plan.blocks[i - (subject_count - plan.blocks.len())];
            let owner = entry_owner(&block.selected);
            let valid = match demand {
                D::ProjectSQLScopeDemand(d) => {
                    Arc::ptr_eq(&d.predecessor, &block.predecessor)
                        && _same(&d.inputs, &block.inputs)
                        && _same(&d.exports, &block.exports)
                }
                _ => false,
            };
            let expected = spec(
                demand_ref,
                R::Demand,
                P::GeneratedStructure,
                &owner,
                definition_of(&owner),
                entry_id(&block.selected),
                vec![source_origin(&block.r#ref)?],
            );
            (valid, expected)
        };
        if !valid {
            return Ok(vec![ProjectSQLPlanVerificationIssue::Demands]);
        }
        if !_origin_matches(origin, &expected, &plan.scope, origin_position) {
            return Ok(vec![ProjectSQLPlanVerificationIssue::Origins]);
        }
    }
    _join_origins_and_demands(
        ast,
        plan,
        prefix + specs.len() + subject_count,
        demand_prefix + subject_count,
    )
}
