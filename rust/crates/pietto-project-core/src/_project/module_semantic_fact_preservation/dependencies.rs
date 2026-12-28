//! Map reference candidates to clause dependencies and satisfying targets.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use super::{
    _DerivedRelation, _direct_field_identity, _projection_output_name, Arc, Ast, BTreeSet, Expr,
    Id, IndexMap, NameExprOrDottedNameExpr, Occ, ProjectAggregateGroupedClauseReadiness,
    ProjectModuleCandidateBucketStatus, ProjectModuleClauseDependencyFact,
    ProjectModuleFactOccurrenceRole, ProjectRelationRowSchemaState, ProjectRelationRowSchemaStatus,
    ProjectRowField, ProjectRowSchema, aggregate_output_name, clauses, group_key_expression,
    is_nested_relation_field, leaf_expression, relation_qualifier,
};

/// py: `_project/module_semantic_fact_preservation.py:6050` (every `Expr` is one of
/// `_KNOWN_EXPRESSIONS`, so its `ValueError` cannot happen).
pub fn _direct_name_leaves(ast: &Ast, expression: Expr) -> Vec<NameExprOrDottedNameExpr> {
    let children: Vec<Expr> = match expression {
        Expr::NameExpr(id) => return vec![NameExprOrDottedNameExpr::NameExpr(id)],
        Expr::DottedNameExpr(id) => return vec![NameExprOrDottedNameExpr::DottedNameExpr(id)],
        Expr::CallExpr(id) => {
            let call = ast.get(id);
            call.arguments
                .iter()
                .copied()
                .chain(
                    call.aggregate_order_by
                        .iter()
                        .map(|&item| ast.get(item).expression),
                )
                .collect()
        }
        Expr::UnaryExpr(id) => vec![ast.get(id).operand],
        Expr::ConditionalExpr(id) => {
            let node = ast.get(id);
            vec![node.when_true, node.condition, node.when_false]
        }
        Expr::MembershipExpr(id) => {
            let node = ast.get(id);
            std::iter::once(node.value)
                .chain(node.options.iter().copied())
                .collect()
        }
        Expr::RelationMembershipExpr(id) => vec![ast.get(id).value],
        Expr::CastExpr(id) => vec![ast.get(id).value],
        Expr::BinaryExpr(id) => vec![ast.get(id).left, ast.get(id).right],
        Expr::ComparisonExpr(id) => vec![ast.get(id).left, ast.get(id).right],
        Expr::BetweenExpr(id) => {
            let node = ast.get(id);
            vec![node.value, node.lower, node.upper]
        }
        Expr::IsNullExpr(id) => vec![ast.get(id).value],
        Expr::WindowExpr(id) => {
            let node = ast.get(id);
            let spec = ast.get(node.spec);
            ast.get(node.call)
                .arguments
                .iter()
                .copied()
                .chain(spec.partition_by.iter().copied())
                .chain(spec.order_by.iter().map(|&item| ast.get(item).expression))
                .collect()
        }
        // A list generator's one row read is its collected field.
        Expr::GeneratorExpr(_) => {
            pietto_semantic::semantic::aggregates::child_expressions(ast, expression)
        }
        _ => Vec::new(),
    };
    children
        .into_iter()
        .flat_map(|child| _direct_name_leaves(ast, child))
        .collect()
}

/// py: `_project/module_semantic_fact_preservation.py:6096`
pub fn _local_reference_name(
    ast: &Ast,
    expression: &NameExprOrDottedNameExpr,
    relation_qualifier: &str,
) -> (String, bool) {
    match *expression {
        NameExprOrDottedNameExpr::NameExpr(id) => (ast.get(id).name.clone(), true),
        NameExprOrDottedNameExpr::DottedNameExpr(id) => {
            let parts = &ast.get(id).parts;
            if parts.len() == 2 && parts[0] == relation_qualifier {
                (parts[1].clone(), true)
            } else {
                (parts.join("."), false)
            }
        }
    }
}

/// py: `_project/module_semantic_fact_preservation.py:6109`
pub fn _candidate_target_facts(
    ast: &Ast,
    candidates: &[Id<pietto_ast::ast_nodes::SelectItem>],
    schema: Option<&Arc<ProjectRowSchema>>,
    aggregate_by_name: &IndexMap<String, crate::_project::model::ProjectAnyAggregateResultFact>,
    include_window_candidates: bool,
) -> (
    Vec<Arc<ProjectRowField>>,
    Vec<crate::_project::model::ProjectAnyAggregateResultFact>,
) {
    let mut target_fields = Vec::new();
    let mut aggregate_facts = Vec::new();
    for &candidate in candidates {
        let is_window = matches!(ast.get(candidate).expression, Expr::WindowExpr(_));
        if is_window && !include_window_candidates {
            continue;
        }
        let Some(name) = _projection_output_name(ast, candidate) else {
            continue;
        };
        if let Some(field) = schema.and_then(|schema| schema.fields.get(&name)) {
            target_fields.push(Arc::clone(field));
        }
        if !is_window && let Some(fact) = aggregate_by_name.get(&name) {
            aggregate_facts.push(fact.clone());
        }
    }
    (target_fields, aggregate_facts)
}

/// py: `_project/module_semantic_fact_preservation.py:6132`
pub fn _candidate_status_from_row_state(
    state: &Arc<ProjectRelationRowSchemaState>,
) -> ProjectModuleCandidateBucketStatus {
    match state.status {
        ProjectRelationRowSchemaStatus::Concrete => ProjectModuleCandidateBucketStatus::Concrete,
        ProjectRelationRowSchemaStatus::Unknown => ProjectModuleCandidateBucketStatus::Unknown,
        ProjectRelationRowSchemaStatus::Deferred => ProjectModuleCandidateBucketStatus::Deferred,
        ProjectRelationRowSchemaStatus::Blocked => ProjectModuleCandidateBucketStatus::Blocked,
    }
}

/// py: `_project/module_semantic_fact_preservation.py:6147`
pub fn _candidate_status_from_let_scope(
    let_scope: &Arc<crate::_project::let_scope_facts::ProjectRelationLetScopeFacts>,
) -> ProjectModuleCandidateBucketStatus {
    use crate::_project::let_scope_facts::ProjectLetScopeFactsStatus as Status;
    match let_scope.status {
        Status::Concrete => ProjectModuleCandidateBucketStatus::Concrete,
        Status::Unknown => ProjectModuleCandidateBucketStatus::Unknown,
        Status::Deferred => ProjectModuleCandidateBucketStatus::Deferred,
        Status::Blocked => ProjectModuleCandidateBucketStatus::Blocked,
        Status::Absent => ProjectModuleCandidateBucketStatus::Absent,
    }
}

/// py: `_project/module_semantic_fact_preservation.py:6163`
pub fn _clause_bucket_status(
    candidates: &[Id<pietto_ast::ast_nodes::SelectItem>],
    target_fields: &[Arc<ProjectRowField>],
    state: &Arc<ProjectRelationRowSchemaState>,
    unavailable_let_status: Option<ProjectModuleCandidateBucketStatus>,
) -> ProjectModuleCandidateBucketStatus {
    use ProjectModuleCandidateBucketStatus as Bucket;
    let inherited = _candidate_status_from_row_state(state);
    if inherited != Bucket::Concrete {
        return inherited;
    }
    if let Some(status) = unavailable_let_status {
        return status;
    }
    if candidates.is_empty() {
        Bucket::Absent
    } else if candidates.len() != target_fields.len() {
        Bucket::Unknown
    } else if candidates.len() > 1 {
        Bucket::Ambiguous
    } else if target_fields.len() == 1 {
        Bucket::Concrete
    } else {
        Bucket::Unknown
    }
}

/// Python's `==` of two expressions: frozen dataclasses compare by value, span included.
fn same_expression(ast: &Ast, left: Expr, right: Expr) -> bool {
    left == right
        || pietto_ast::codec::encode_document(ast, Some(left.raw())).ok()
            == pietto_ast::codec::encode_document(ast, Some(right.raw())).ok()
}

/// py: `_project/module_semantic_fact_preservation.py:6186`
///
/// `ast` is mutable: a SATISFYING candidate compares effective aggregate arguments, which the
/// semantic helper may build.
pub fn _clause_dependency_facts(
    ast: &mut Ast,
    owner: &Arc<Occ>,
    definition: &_DerivedRelation,
    input_schema: Option<&Arc<ProjectRowSchema>>,
    group_input_status: ProjectModuleCandidateBucketStatus,
    state: &Arc<ProjectRelationRowSchemaState>,
    grouped_order_state: Option<&Arc<ProjectRelationRowSchemaState>>,
    let_scope: &Arc<crate::_project::let_scope_facts::ProjectRelationLetScopeFacts>,
    aggregate_result_facts: &[crate::_project::model::ProjectAnyAggregateResultFact],
    computed_group_keys: &[Arc<
        crate::_project::aggregate_grouped_schema::ProjectComputedGroupKeyFact,
    >],
) -> Vec<Arc<ProjectModuleClauseDependencyFact>> {
    use crate::_project::let_scope_facts::ProjectLetScopeFactsStatus as LetStatus;
    use crate::py::{
        GroupByItemOrOrderItemOrNameExprOrCallExpr as Source, SelectItemOrGroupByItem as Target,
    };
    use ProjectModuleCandidateBucketStatus as Bucket;
    let concrete_schema = |state: &Arc<ProjectRelationRowSchemaState>| {
        if state.status == ProjectRelationRowSchemaStatus::Concrete {
            state.schema.clone()
        } else {
            None
        }
    };
    let schema = concrete_schema(state);
    let aggregate_by_name: IndexMap<String, crate::_project::model::ProjectAnyAggregateResultFact> =
        aggregate_result_facts
            .iter()
            .map(|fact| (aggregate_output_name(fact).to_owned(), fact.clone()))
            .collect();
    let final_order_state = grouped_order_state.unwrap_or(state);
    let final_order_schema = concrete_schema(final_order_state);
    let qualifier = relation_qualifier(ast, definition);
    let body = clauses(ast, definition);
    let group_items: Vec<Id<pietto_ast::ast_nodes::GroupByItem>> = body
        .group_by_clause
        .map(|clause| ast.get(clause).items.clone())
        .unwrap_or_default();
    let satisfying = body
        .satisfying_clause
        .map(|clause| ast.get(clause).expression);
    let order_items: Option<Vec<Id<pietto_ast::ast_nodes::OrderItem>>> = body
        .group_by_clause
        .and(body.order_by_clause)
        .map(|clause| ast.get(clause).items.clone());
    let select_items: Vec<Id<pietto_ast::ast_nodes::SelectItem>> = body.select_items.to_vec();
    let let_named = |ast: &Ast, name: &str| {
        let_scope
            .bindings
            .iter()
            .any(|&binding| ast.get(binding).name == name)
    };
    let fact = |role,
                source_ordinal: usize,
                source_occurrence,
                target_occurrences,
                target_fields,
                aggregate_result_facts,
                status| {
        Arc::new(ProjectModuleClauseDependencyFact {
            owner: Arc::clone(owner),
            role,
            source_ordinal: source_ordinal as i64,
            source_occurrence,
            target_occurrences,
            target_fields,
            aggregate_result_facts,
            status,
        })
    };
    let mut facts = Vec::new();
    for (ordinal, &item) in group_items.iter().enumerate() {
        let key = ast.get(item).key;
        let key_expression = group_key_expression(key);
        let key_leaf = match key {
            pietto_ast::ast_nodes::NameOrDotted::NameExpr(id) => {
                NameExprOrDottedNameExpr::NameExpr(id)
            }
            pietto_ast::ast_nodes::NameOrDotted::DottedNameExpr(id) => {
                NameExprOrDottedNameExpr::DottedNameExpr(id)
            }
        };
        let (mut local_name, mut valid) = _local_reference_name(ast, &key_leaf, &qualifier);
        let mut input_field: Option<Arc<ProjectRowField>> = None;
        let mut unavailable_let_status = None;
        let mut non_direct_let = false;
        if group_input_status == Bucket::Concrete
            && let Expr::NameExpr(name) = key_expression
            && let_named(ast, &ast.get(name).name)
        {
            if let_scope.status == LetStatus::Concrete {
                if _group_key_let_expands_to_direct_name(
                    ast,
                    &key_leaf,
                    &let_scope.binding_expressions,
                    &BTreeSet::new(),
                ) {
                    let effective =
                        crate::_project::aggregate_grouped_schema::_effective_group_key_expression(
                            ast,
                            key_expression,
                            &let_scope.binding_expressions,
                            &BTreeSet::new(),
                        );
                    let effective = match effective {
                        Expr::NameExpr(id) => NameExprOrDottedNameExpr::NameExpr(id),
                        Expr::DottedNameExpr(id) => NameExprOrDottedNameExpr::DottedNameExpr(id),
                        _ => unreachable!("a let chain that ends at a direct name"),
                    };
                    (local_name, valid) = _local_reference_name(ast, &effective, &qualifier);
                } else {
                    non_direct_let = true;
                }
            } else {
                unavailable_let_status = Some(_candidate_status_from_let_scope(let_scope));
            }
        }
        let computed: Vec<
            &Arc<crate::_project::aggregate_grouped_schema::ProjectComputedGroupKeyFact>,
        > = computed_group_keys
            .iter()
            .filter(|key| key.item == item)
            .collect();
        let group_status = if group_input_status != Bucket::Concrete {
            group_input_status
        } else if let Some(status) = unavailable_let_status {
            status
        } else if non_direct_let && computed.len() == 1 {
            input_field = Some(Arc::clone(&computed[0].key_field));
            Bucket::Concrete
        } else if non_direct_let || !valid {
            Bucket::Unknown
        } else {
            match input_schema.and_then(|schema| schema.fields.get(&local_name)) {
                None => Bucket::Absent,
                Some(candidate)
                    if candidate.name != local_name
                        || (!crate::_project::model::SCALAR_RESOLVED_TYPE_KINDS
                            .contains(&candidate.resolved_type.kind)
                            && !(is_nested_relation_field(Some(candidate))
                                && crate::_project::row_expression_type_facts::admits_nested_key(
                                    ast,
                                    key_expression,
                                    definition,
                                    owner.let_position.is_some(),
                                ))) =>
                {
                    Bucket::Unknown
                }
                Some(candidate) => {
                    input_field = Some(Arc::clone(candidate));
                    Bucket::Concrete
                }
            }
        };
        facts.push(fact(
            ProjectModuleFactOccurrenceRole::GroupKey,
            ordinal,
            Source::GroupByItem(item),
            if input_field.is_some() {
                vec![Target::GroupByItem(item)]
            } else {
                Vec::new()
            },
            input_field.into_iter().collect(),
            Vec::new(),
            group_status,
        ));
    }

    if let Some(expression) = satisfying {
        for (ordinal, occurrence) in _satisfying_occurrences(ast, expression)
            .into_iter()
            .enumerate()
        {
            let (candidates, unavailable_let_status) =
                _satisfying_candidates(ast, occurrence, definition, let_scope);
            let (target_fields, aggregate_facts) = _candidate_target_facts(
                ast,
                &candidates,
                schema.as_ref(),
                &aggregate_by_name,
                false,
            );
            let status =
                _clause_bucket_status(&candidates, &target_fields, state, unavailable_let_status);
            facts.push(fact(
                ProjectModuleFactOccurrenceRole::Satisfying,
                ordinal,
                match occurrence {
                    Expr::NameExpr(id) => Source::NameExpr(id),
                    Expr::CallExpr(id) => Source::CallExpr(id),
                    _ => unreachable!("a satisfying occurrence is a name or a call"),
                },
                candidates
                    .iter()
                    .map(|&item| Target::SelectItem(item))
                    .collect(),
                target_fields,
                aggregate_facts,
                status,
            ));
        }
    }

    for (ordinal, item) in order_items.unwrap_or_default().into_iter().enumerate() {
        let mut candidates: Vec<Id<pietto_ast::ast_nodes::SelectItem>> = Vec::new();
        let mut unavailable_let_status = None;
        if let Expr::NameExpr(name_id) = ast.get(item).expression {
            let name = ast.get(name_id).name.clone();
            candidates = select_items
                .iter()
                .copied()
                .filter(|&selected| {
                    _projection_output_name(ast, selected).as_deref() == Some(name.as_str())
                })
                .collect();
            if candidates.is_empty() && let_named(ast, &name) {
                if let_scope.status == LetStatus::Concrete {
                    let effective_of = |ast: &Ast, id| {
                        crate::_project::aggregate_grouped_clause_facts::_effective_field_let_expression(
                            ast,
                            id,
                            &let_scope.binding_expressions,
                            &BTreeSet::new(),
                        )
                        .map(|effective| leaf_expression(&effective))
                    };
                    let local_name = effective_of(ast, name_id)
                        .and_then(|effective| _direct_field_identity(ast, effective, &qualifier));
                    if let Some(local_name) = local_name {
                        // A selected `let` name that renames the field selects it too.
                        candidates = select_items
                            .iter()
                            .copied()
                            .filter(|&selected| {
                                let expression = ast.get(selected).expression;
                                let effective = match expression {
                                    Expr::NameExpr(id) => effective_of(ast, id),
                                    _ => None,
                                };
                                _direct_field_identity(
                                    ast,
                                    effective.unwrap_or(expression),
                                    &qualifier,
                                )
                                .as_deref()
                                    == Some(local_name.as_str())
                            })
                            .collect();
                    }
                } else {
                    unavailable_let_status = Some(_candidate_status_from_let_scope(let_scope));
                }
            }
        }
        let (target_fields, aggregate_facts) = _candidate_target_facts(
            ast,
            &candidates,
            final_order_schema.as_ref(),
            &aggregate_by_name,
            true,
        );
        let status = _clause_bucket_status(
            &candidates,
            &target_fields,
            final_order_state,
            unavailable_let_status,
        );
        facts.push(fact(
            ProjectModuleFactOccurrenceRole::GroupedOrder,
            ordinal,
            Source::OrderItem(item),
            candidates
                .iter()
                .map(|&selected| Target::SelectItem(selected))
                .collect(),
            target_fields,
            aggregate_facts,
            status,
        ));
    }
    facts
}

/// py: `_project/module_semantic_fact_preservation.py:6420`
pub fn _computed_group_keys(
    readiness: Option<&Arc<ProjectAggregateGroupedClauseReadiness>>,
) -> Vec<Arc<crate::_project::aggregate_grouped_schema::ProjectComputedGroupKeyFact>> {
    use crate::_project::aggregate_grouped_schema::ProjectAnyGroupKeyFact;
    use crate::py::ProjectAggregateSchemaFactsOrProjectGroupedSchemaFacts as Candidate;
    match readiness.and_then(|readiness| readiness.finalization.candidate.as_ref()) {
        Some(Candidate::ProjectGroupedSchemaFacts(facts)) => facts
            .group_keys
            .iter()
            .filter_map(|key| match key {
                ProjectAnyGroupKeyFact::ProjectComputedGroupKeyFact(key) => Some(Arc::clone(key)),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// py: `_project/module_semantic_fact_preservation.py:6433`
pub fn _group_key_let_expands_to_direct_name(
    ast: &Ast,
    expression: &NameExprOrDottedNameExpr,
    let_expressions: &IndexMap<String, Expr>,
    seen: &BTreeSet<String>,
) -> bool {
    let NameExprOrDottedNameExpr::NameExpr(id) = *expression else {
        return true;
    };
    let name = &ast.get(id).name;
    if seen.contains(name) {
        return false;
    }
    let next = match let_expressions.get(name) {
        None => return true,
        Some(Expr::NameExpr(id)) => NameExprOrDottedNameExpr::NameExpr(*id),
        Some(Expr::DottedNameExpr(id)) => NameExprOrDottedNameExpr::DottedNameExpr(*id),
        Some(_) => return false,
    };
    let mut seen = seen.clone();
    seen.insert(name.clone());
    _group_key_let_expands_to_direct_name(ast, &next, let_expressions, &seen)
}

/// py: `_project/module_semantic_fact_preservation.py:6458` (each a `NameExpr` or a
/// `CallExpr`; every `Expr` is one of `_KNOWN_EXPRESSIONS`).
pub fn _satisfying_occurrences(ast: &Ast, expression: Expr) -> Vec<Expr> {
    match expression {
        Expr::NameExpr(_) | Expr::CallExpr(_) => vec![expression],
        Expr::ComparisonExpr(id) => {
            let node = ast.get(id);
            let mut found = _satisfying_occurrences(ast, node.left);
            found.extend(_satisfying_occurrences(ast, node.right));
            found
        }
        Expr::BinaryExpr(id) if matches!(ast.get(id).operator.as_str(), "and" | "or") => {
            let node = ast.get(id);
            let mut found = _satisfying_occurrences(ast, node.left);
            found.extend(_satisfying_occurrences(ast, node.right));
            found
        }
        _ => Vec::new(),
    }
}

/// py: `_project/module_semantic_fact_preservation.py:6484` (`occurrence` is a `NameExpr` or a
/// `CallExpr`).
pub fn _satisfying_candidates(
    ast: &mut Ast,
    occurrence: Expr,
    definition: &_DerivedRelation,
    let_scope: &Arc<crate::_project::let_scope_facts::ProjectRelationLetScopeFacts>,
) -> (
    Vec<Id<pietto_ast::ast_nodes::SelectItem>>,
    Option<ProjectModuleCandidateBucketStatus>,
) {
    use crate::_project::let_scope_facts::ProjectLetScopeFactsStatus as LetStatus;
    use pietto_semantic::semantic::aggregates::{
        aggregate_argument_can_use_let_scope, effective_semantic_aggregate_argument_expression,
        semantic_aggregate_call_name,
    };
    let select_items: Vec<Id<pietto_ast::ast_nodes::SelectItem>> =
        clauses(ast, definition).select_items.to_vec();
    let call = match occurrence {
        Expr::NameExpr(id) => {
            let name = &ast.get(id).name;
            return (
                select_items
                    .into_iter()
                    .filter(|&item| {
                        _projection_output_name(ast, item).as_deref() == Some(name.as_str())
                    })
                    .collect(),
                None,
            );
        }
        Expr::CallExpr(id) => id,
        _ => unreachable!("a satisfying occurrence is a name or a call"),
    };
    let Some(function_name) = semantic_aggregate_call_name(ast, occurrence) else {
        return (Vec::new(), None);
    };
    let arguments = &ast.get(call).arguments;
    if arguments.len() != 1 {
        return (Vec::new(), None);
    }
    let argument = arguments[0];
    let let_expressions: IndexMap<String, Expr> = match let_scope.status {
        LetStatus::Concrete => let_scope.binding_expressions.clone(),
        LetStatus::Absent => IndexMap::new(),
        _ => {
            let binding_names: Vec<&str> = let_scope
                .bindings
                .iter()
                .map(|&binding| ast.get(binding).name.as_str())
                .collect();
            if _direct_name_leaves(ast, argument).iter().any(|leaf| {
                matches!(leaf, NameExprOrDottedNameExpr::NameExpr(id)
                    if binding_names.contains(&ast.get(*id).name.as_str()))
            }) {
                return (
                    Vec::new(),
                    Some(_candidate_status_from_let_scope(let_scope)),
                );
            }
            IndexMap::new()
        }
    };
    if !aggregate_argument_can_use_let_scope(ast, &function_name, argument, Some(&let_expressions))
    {
        return (Vec::new(), None);
    }
    let effective = effective_semantic_aggregate_argument_expression(
        ast,
        &function_name,
        argument,
        Some(&let_expressions),
    );
    let mut candidates = Vec::new();
    for item in select_items {
        let selected = ast.get(item).expression;
        let Expr::CallExpr(selected_call) = selected else {
            continue;
        };
        if semantic_aggregate_call_name(ast, selected).as_deref() != Some(function_name.as_str()) {
            continue;
        }
        let arguments = &ast.get(selected_call).arguments;
        if arguments.len() != 1 {
            continue;
        }
        let argument = arguments[0];
        let selected_effective = effective_semantic_aggregate_argument_expression(
            ast,
            &function_name,
            argument,
            Some(&let_expressions),
        );
        if same_expression(ast, selected_effective, effective) {
            candidates.push(item);
        }
    }
    (candidates, None)
}
