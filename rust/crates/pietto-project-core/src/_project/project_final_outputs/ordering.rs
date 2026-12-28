//! Output ordering and limit evidence, including fallback names and hidden keys.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use super::{
    _DerivedRelation, _derived_definition, _limit_clause, Arc, Ast, Diagnostic, Expr, Id, IndexMap,
    LimitClause, LiteralExprOrParameterRefExpr, MAX_RELATION_LIMIT, ProjectCompletedOutputField,
    ProjectCompletedOutputSource, ProjectDeclarationOccurrence, ProjectNoJoinScalarExpression,
    ProjectRelationOrderItem, ProjectRetainedTarget, Severity, ValueType, ValueTypeKind,
    project_row_field_to_semantic_value_type, resolved_limit,
};

/// py: `_project/project_final_outputs.py:1278`
#[derive(Clone, PartialEq, Eq)]
pub enum ProjectRelationOrderSource {
    ProjectModuleSelectFact(
        Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleSelectFact>,
    ),
    ProjectConcreteJoinedNamespaceExpression(
        Arc<crate::_project::project_scalar_namespaces::ProjectConcreteJoinedNamespaceExpression>,
    ),
    ProjectJoinedWindowInputBinding(
        Arc<crate::_project::project_joined_windows::ProjectJoinedWindowInputBinding>,
    ),
    ProjectSelectedWindowResultBinding(
        Arc<crate::_project::project_joined_windows::ProjectSelectedWindowResultBinding>,
    ),
    ProjectNoJoinScalarExpression(Arc<ProjectNoJoinScalarExpression>),
    ProjectModuleClauseDependencyFact(
        Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleClauseDependencyFact>,
    ),
    ProjectModuleWindowOutputFact(
        Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleWindowOutputFact>,
    ),
}

/// py: `_project/project_final_outputs.py:1342`
pub struct ProjectRelationOrderInput {
    pub item: Arc<ProjectRelationOrderItem>,
    pub expression: Expr,
    pub position: i64,
    pub resolution:
        crate::py::ProjectModuleExpressionReferenceFactOrProjectScalarReferenceResolutionEtc47d45b,
    pub target: ProjectRetainedTarget,
    pub determination_target: ProjectRetainedTarget,
    pub value_type: Arc<ValueType>,
}
pyvalue::identity_eq!(ProjectRelationOrderInput);

/// py: `_project/project_final_outputs.py:1363`
pub struct ProjectRelationOrdering {
    pub owner: Arc<ProjectDeclarationOccurrence>,
    pub clause: Id<pietto_ast::ast_nodes::OrderByClause>,
    pub items: Vec<Arc<ProjectRelationOrderItem>>,
    pub inputs: Option<Vec<Vec<Arc<ProjectRelationOrderInput>>>>,
}
pyvalue::identity_eq!(ProjectRelationOrdering);
impl ProjectRelationOrdering {
    /// py: line 1363 (with the `__post_init__` of line 1380); `prepared_inputs`
    /// is the `InitVar`.
    pub fn new(
        ast: &Ast,
        owner: Arc<ProjectDeclarationOccurrence>,
        clause: Id<pietto_ast::ast_nodes::OrderByClause>,
        items: Vec<Arc<ProjectRelationOrderItem>>,
        prepared_inputs: Option<Vec<Vec<Arc<ProjectRelationOrderInput>>>>,
    ) -> Arc<Self> {
        let authored = &ast.get(clause).items;
        assert!(
            *derived!(ast, &_derived_definition(&owner), order_by_clause) == Some(clause)
                && items.len() == authored.len()
                && items
                    .iter()
                    .zip(authored)
                    .enumerate()
                    .all(|(ordinal, (result, item))| {
                        Arc::ptr_eq(&result.owner, &owner)
                            && result.clause == clause
                            && usize::try_from(result.source_ordinal) == Ok(ordinal)
                            && result.item == *item
                    }),
            "ValueError: Relation ordering must retain complete source order."
        );
        if let Some(inputs) = &prepared_inputs {
            assert!(
                inputs.len() == items.len()
                    && items.iter().zip(inputs).all(|(item, uses)| {
                        uses.iter().enumerate().all(|(position, input)| {
                            Arc::ptr_eq(&input.item, item)
                                && usize::try_from(input.position) == Ok(position)
                        })
                    }),
                "ValueError: ORDER inputs require complete exact item correspondence."
            );
        }
        Arc::new(Self {
            owner,
            clause,
            items,
            inputs: prepared_inputs,
        })
    }
}

crate::project_str_enum! {
    /// py: `_project/project_final_outputs.py:1419`
    ProjectRelationOrderingNonConcreteReason {
        /// `EXPRESSION_NON_CONCRETE`
        ExpressionNonConcrete = "expression_non_concrete",
        /// `GROUPED_ORDER_UNSUPPORTED`
        GroupedOrderUnsupported = "grouped_order_unsupported",
        /// `GLOBAL_ORDER_UNSUPPORTED`
        GlobalOrderUnsupported = "global_order_unsupported",
        /// `DISTINCT_ORDER_NOT_DETERMINED`
        DistinctOrderNotDetermined = "distinct_order_not_determined",
        /// `KEY_UNRESOLVED`
        KeyUnresolved = "key_unresolved",
    }
}

/// py: `_project/project_final_outputs.py:1437`
#[derive(Debug)]
pub struct ProjectNonConcreteRelationOrdering {
    pub owner: Arc<ProjectDeclarationOccurrence>,
    pub clause: Id<pietto_ast::ast_nodes::OrderByClause>,
    pub reason: super::ProjectRelationOrderingNonConcreteReason,
    pub blocker: ProjectRelationOrderingBlocker,
    pub diagnostics: Vec<Arc<Diagnostic>>,
}
pyvalue::identity_eq!(ProjectNonConcreteRelationOrdering);
impl ProjectNonConcreteRelationOrdering {
    /// py: line 1437 (with the `__post_init__` of line 1450)
    pub fn new(
        ast: &Ast,
        owner: Arc<ProjectDeclarationOccurrence>,
        clause: Id<pietto_ast::ast_nodes::OrderByClause>,
        reason: ProjectRelationOrderingNonConcreteReason,
        blocker: ProjectRelationOrderingBlocker,
        diagnostics: Vec<Arc<Diagnostic>>,
    ) -> Arc<Self> {
        assert!(
            *derived!(ast, &_derived_definition(&owner), order_by_clause) == Some(clause),
            "ValueError: Relation ORDER terminal requires exact authored roots."
        );
        Arc::new(Self {
            owner,
            clause,
            reason,
            blocker,
            diagnostics,
        })
    }
}

/// The blocker of a non-concrete relation ORDER (Python `object`, read only by
/// `collect_read_ordering`).
#[derive(Clone)]
pub enum ProjectRelationOrderingBlocker {
    Ordering(Arc<ProjectRelationOrdering>),
    Item(Arc<ProjectRelationOrderItem>),
    Expression(Expr),
    NoJoinScalar(Arc<ProjectNoJoinScalarExpression>),
    Clause(Id<pietto_ast::ast_nodes::OrderByClause>),
    /// The authored key a refusal stops on.
    OrderItem(Id<pietto_ast::ast_nodes::OrderItem>),
    /// A global joined aggregation, which orders nothing.
    JoinedAggregation(Arc<crate::_project::project_joined_aggregation::ProjectConcreteJoinedAggregation>),
    /// A grouped joined key's input and selected candidates (a tuple of the two tuples).
    JoinedCandidates(
        Vec<Arc<crate::_project::project_joined_windows::ProjectJoinedWindowInputBinding>>,
        Vec<Arc<crate::_project::project_joined_windows::ProjectSelectedWindowResultBinding>>,
    ),
    JoinedNamespace(
        Arc<crate::_project::project_scalar_namespaces::ProjectNonConcreteJoinedNamespaceExpression>,
    ),
    /// A grouped key's dependency facts (a tuple, not exactly one concrete fact).
    ClauseDependencies(
        Vec<Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleClauseDependencyFact>>,
    ),
}
impl std::fmt::Debug for ProjectRelationOrderingBlocker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ProjectRelationOrderingBlocker")
    }
}

/// py: `_project/project_final_outputs.py:1462`
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectRelationOrderingResult {
    ProjectRelationOrdering(Arc<ProjectRelationOrdering>),
    ProjectNonConcreteRelationOrdering(Arc<ProjectNonConcreteRelationOrdering>),
    None,
}

/// py: `_project/project_final_outputs.py:1478`
#[derive(Debug)]
pub struct ProjectRelationLimit {
    pub owner: Arc<ProjectDeclarationOccurrence>,
    pub clause: Id<LimitClause>,
    pub operand: pietto_semantic::py::LiteralExprOrParameterRefExpr,
    /// None for a header parameter, whose bound is the largest LIMIT.
    pub value: Option<i64>,
    pub row_count_upper_bound: i64,
}
pyvalue::identity_eq!(ProjectRelationLimit);
impl ProjectRelationLimit {
    /// py: line 1478 (with the `__post_init__` check of line 1491)
    pub fn new(
        ast: &Ast,
        owner: &Arc<ProjectDeclarationOccurrence>,
        clause: Id<LimitClause>,
        operand: LiteralExprOrParameterRefExpr,
        value: Option<i64>,
    ) -> Arc<Self> {
        let valid = _limit_clause(ast, &_derived_definition(owner)) == Some(clause)
            && resolved_limit(ast, ast.get(clause).expression) == Some((operand.clone(), value));
        assert!(
            valid,
            "ValueError: Relation limit must retain one valid exact literal."
        );
        Arc::new(Self {
            owner: Arc::clone(owner),
            clause,
            operand,
            value,
            row_count_upper_bound: value.unwrap_or(MAX_RELATION_LIMIT),
        })
    }
}

/// py: `_project/project_final_outputs.py:1506`
#[derive(Debug)]
pub struct ProjectNonConcreteRelationLimit {
    pub owner: Arc<ProjectDeclarationOccurrence>,
    pub clause: Id<LimitClause>,
    pub diagnostics: Vec<Arc<Diagnostic>>,
}
pyvalue::identity_eq!(ProjectNonConcreteRelationLimit);
impl ProjectNonConcreteRelationLimit {
    /// py: line 1506 (with the `__post_init__` check of line 1517)
    pub fn new(
        ast: &Ast,
        owner: &Arc<ProjectDeclarationOccurrence>,
        clause: Id<LimitClause>,
        diagnostics: Vec<Arc<Diagnostic>>,
    ) -> Arc<Self> {
        assert!(
            _limit_clause(ast, &_derived_definition(owner)) == Some(clause)
                && diagnostics.len() == 1
                && diagnostics[0].code == "PIE-S2307"
                && diagnostics[0].severity == Severity::Error,
            "ValueError: Invalid relation limit requires exact PIE-S2307 only."
        );
        Arc::new(Self {
            owner: Arc::clone(owner),
            clause,
            diagnostics,
        })
    }
}

/// py: `_project/project_final_outputs.py:1526`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ProjectRelationLimitResult {
    ProjectRelationLimit(Arc<ProjectRelationLimit>),
    ProjectNonConcreteRelationLimit(Arc<ProjectNonConcreteRelationLimit>),
    None,
}

/// py: `_project/project_final_outputs.py:4901`
///
/// The ORDER BY output-name ambiguity of a no-JOIN relation, as a single file reports it.
pub fn _no_join_order_output_ambiguity(
    ast: &Ast,
    definition: &_DerivedRelation,
    input_schema: &Arc<crate::_project::model::ProjectRowSchema>,
    let_scope: &Arc<crate::_project::let_scope_facts::ProjectRelationLetScopeFacts>,
    key: Expr,
) -> Option<Arc<Diagnostic>> {
    let Expr::NameExpr(key) = key else {
        return None;
    };
    let let_names: std::collections::BTreeSet<String> = let_scope
        .bindings
        .iter()
        .map(|&binding| ast.get(binding).name.clone())
        .collect();
    pietto_semantic::semantic::expressions::order_output_ambiguity(
        ast,
        key,
        match *definition {
            _DerivedRelation::TableDef(id) => pietto_semantic::py::TableDefOrQueryDef::TableDef(id),
            _DerivedRelation::QueryDef(id) => pietto_semantic::py::TableDefOrQueryDef::QueryDef(id),
        },
        &crate::_project::row_expression_type_facts::project_row_schema_to_semantic_row_schema(
            input_schema,
            false,
        ),
        Some(&let_scope.binding_expressions),
        &let_names,
    )
}

/// py: `_project/project_final_outputs.py:4951`
pub fn _joined_fallback_is_absent(
    analysis: &Arc<
        crate::_project::project_scalar_namespaces::ProjectNonConcreteJoinedNamespaceExpression,
    >,
) -> bool {
    !analysis.resolutions.is_empty()
        && analysis.resolutions.iter().all(|resolution| {
            matches!(
                resolution,
                crate::_project::project_scalar_namespaces::ProjectJoinedNamespaceReferenceResolution::ProjectScalarReferenceResolution(resolution)
                    if resolution.status
                        == crate::_project::module_semantic_fact_preservation::ProjectModuleCandidateBucketStatus::Absent
            )
        })
}

/// A SELECT output that is a scalar value of its row, with its field.
pub type ScalarOutput = (
    Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleSelectFact>,
    Arc<crate::_project::model::ProjectRowField>,
);

/// The scalar outputs of a completed relation; a window result and a grouped output have
/// their own ORDER BY sources.
pub(super) fn _completed_outputs(fields: &[Arc<ProjectCompletedOutputField>]) -> Vec<ScalarOutput> {
    (fields.iter())
        .filter(|output| {
            matches!(
                output.source,
                ProjectCompletedOutputSource::ProjectNoJoinScalarExpression(_)
                    | ProjectCompletedOutputSource::ProjectConcreteJoinedNamespaceExpression(_)
            )
        })
        .map(|output| (Arc::clone(&output.select_fact), Arc::clone(&output.field)))
        .collect()
}

/// The scalar outputs of a relation that its module's own facts complete.
pub fn existing_outputs(
    facts: &crate::_project::module_semantic_fact_preservation::ProjectModuleRelationSemanticFacts,
) -> Vec<ScalarOutput> {
    (facts.select_facts.iter())
        .filter(|fact| fact.aggregate_result_fact.is_none())
        .filter_map(|fact| Some((Arc::clone(fact), Arc::clone(fact.field.as_ref()?))))
        .collect()
}

pub(super) fn _output_type(field: &Arc<crate::_project::model::ProjectRowField>) -> Arc<ValueType> {
    project_row_field_to_semantic_value_type(field, field.nullability, false)
}

/// The one scalar output that an ORDER BY key names alone, with its type. No other place in a
/// key reads an output name.
pub(super) fn _named_output(
    outputs: &[ScalarOutput],
    name: &str,
) -> Option<(ProjectRelationOrderSource, Arc<ValueType>)> {
    let mut named = outputs
        .iter()
        .filter(|(fact, _)| fact.output_name.as_deref() == Some(name));
    let (fact, field) = named.next()?;
    let value_type = _output_type(field);
    (named.next().is_none() && value_type.kind == ValueTypeKind::Known).then(|| {
        (
            ProjectRelationOrderSource::ProjectModuleSelectFact(Arc::clone(fact)),
            value_type,
        )
    })
}

/// The refusal of an ORDER BY key that names an output that is only None.
pub(super) fn none_output_key(
    ast: &Ast,
    outputs: &[ScalarOutput],
    name: Option<&str>,
    key: Expr,
) -> Option<Vec<Arc<Diagnostic>>> {
    let name = name?;
    (outputs.iter())
        .any(|(fact, field)| fact.output_name.as_deref() == Some(name) && field.is_untyped_none())
        .then(|| vec![constant_key(ast, key)])
}

fn constant_key(ast: &Ast, key: Expr) -> Arc<Diagnostic> {
    pietto_semantic::semantic::expressions::_order_key_diagnostic(
        ast,
        key,
        "Constant ORDER BY key: a target reads a bare constant key as a column position or \
         rejects it",
    )
}

/// py: `_project/project_final_outputs.py:5956`
pub fn _no_join_fallback_is_absent(
    ast: &Ast,
    analysis: &Arc<ProjectNoJoinScalarExpression>,
) -> bool {
    let Expr::NameExpr(name) = analysis.expression else {
        return false;
    };
    let name = &ast.get(name).name;
    !analysis.input_schema.fields.contains_key(name)
        && !analysis.let_scope.value_types.contains_key(name)
}

/// py: `_project/project_final_outputs.py:5967`
///
/// What a single file reports of one ungrouped ORDER BY key: an aggregate in it, then each error
/// of its typing, else a key written as a bare constant (PIE-S2380).
pub fn _no_join_order_key_diagnostics(
    ast: &Ast,
    definition: &_DerivedRelation,
    input_schema: &Arc<crate::_project::model::ProjectRowSchema>,
    let_scope: &Arc<crate::_project::let_scope_facts::ProjectRelationLetScopeFacts>,
    key: Expr,
) -> Vec<Arc<Diagnostic>> {
    use pietto_semantic::semantic::aggregates::child_expressions;
    let mut pending = vec![key];
    while let Some(node) = pending.pop() {
        if matches!(
            node,
            Expr::CapturedFieldExpr(_)
                | Expr::CollectRelationExpr(_)
                | Expr::RelationExistsExpr(_)
                | Expr::RelationMembershipExpr(_)
                | Expr::RelationScalarExpr(_)
        ) {
            return Vec::new();
        }
        pending.extend(child_expressions(ast, node));
    }
    let let_names: std::collections::BTreeSet<&str> = let_scope
        .bindings
        .iter()
        .map(|&binding| ast.get(binding).name.as_str())
        .collect();
    if let Expr::NameExpr(name) = key {
        let name = ast.get(name).name.as_str();
        if input_schema.fields.contains_key(name)
            || let_names.contains(name)
            || derived!(ast, definition, select_items).iter().any(|&item| {
                crate::_project::model::_projection_output_name(ast, item).as_deref() == Some(name)
            })
        {
            return Vec::new();
        }
    }
    let mut found = Vec::new();
    pietto_semantic::semantic::expressions::_append_invalid_count_context_diagnostic(
        ast, key, &mut found, "order by",
    );
    let from_clause = ast.get(*derived!(ast, definition, from_clause));
    let let_values = crate::_project::let_scope_facts::checked_let_values(
        ast,
        let_scope,
        &let_scope.binding_expressions,
    );
    pietto_semantic::semantic::expressions::infer_row_expression(
        ast,
        key,
        &crate::_project::row_expression_type_facts::project_row_schema_to_semantic_row_schema(
            input_schema,
            true,
        ),
        &mut IndexMap::new(),
        &mut found,
        true,
        Some(
            from_clause
                .binding_name
                .as_deref()
                .unwrap_or(&from_clause.source_name),
        ),
        Some(&let_scope.binding_value_types),
        Some(&let_values),
        None,
        None,
        None,
        None,
        &[],
    );
    let refused: Vec<_> = found
        .into_iter()
        .filter(|diagnostic| {
            diagnostic.severity == Severity::Error
                && (diagnostic.code != "PIE-S2102"
                    // Over an input row of unknown type every name may be one of its
                    // fields; a `let:` name with an error of its own reports it there.
                    || (!input_schema.is_unknown
                        && !pietto_semantic::semantic::expressions::without_near_name_hint(diagnostic)
                            .unwrap_or_else(|| diagnostic.message.clone())
                            .as_str()
                            .is_some_and(|message| {
                                let_names.contains(
                                    message.strip_prefix("Unknown field: ").unwrap_or(message),
                                )
                            })))
        })
        .collect();
    if !refused.is_empty() {
        return refused;
    }
    // Project SQL orders by a constant that a `let` name binds as a value
    // column; a constant written as the key itself has no such port.
    if !pietto_semantic::semantic::expressions::_is_bare_constant(
        ast,
        key,
        &crate::_project::row_expression_type_facts::project_row_schema_to_semantic_row_schema(
            input_schema,
            false,
        ),
        Some(&IndexMap::new()),
    ) {
        return Vec::new();
    }
    vec![constant_key(ast, key)]
}
