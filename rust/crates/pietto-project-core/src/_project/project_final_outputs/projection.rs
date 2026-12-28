//! Build completed fields from scalar, grouped and window inputs.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use super::{
    _DerivedRelation, _analyze_no_join_scalar_record, _completed_field_identity,
    _derived_definition, _no_join_qualify_candidates, _semantic_facts, _source_location,
    _validate_completed_field_source, Arc, Ast, Diagnostic, Expr, Id, IndexMap,
    ProjectDeclarationOccurrence, ProjectNoJoinScalarStatus, Severity, ValueType, ValueTypeKind,
    WindowInputOriginKind, WindowInputScope,
};

/// py: `_project/project_final_outputs.py:624`
pub struct ProjectNoJoinScalarExpression {
    pub owner: Arc<ProjectDeclarationOccurrence>,
    pub input_schema: Arc<crate::_project::model::ProjectRowSchema>,
    pub let_scope: Arc<crate::_project::let_scope_facts::ProjectRelationLetScopeFacts>,
    pub expression: Expr,
    pub status: ProjectNoJoinScalarStatus,
    pub value_type: Option<Arc<ValueType>>,
    pub value_types: IndexMap<Expr, Arc<ValueType>>,
    pub diagnostics: Vec<Arc<Diagnostic>>,
    pub existence_values: Vec<Arc<crate::_project::existence_values::ProjectAnyValue>>,
    pub predicate_expression: Option<Arc<crate::_project::project_relationship_predicates::ProjectRelationshipPredicateExpression>>,
}
pyvalue::identity_eq!(ProjectNoJoinScalarExpression);
impl ProjectNoJoinScalarExpression {
    /// The analysis of a SELECT item that is only None, with the types of `type_unread_none`.
    pub(super) fn unread_none(&self, ast: &Ast) -> Arc<Self> {
        let mut value_types = self.value_types.clone();
        crate::_project::row_expression_type_facts::type_unread_none(&mut value_types);
        Self::new(
            ast,
            Arc::clone(&self.owner),
            Arc::clone(&self.input_schema),
            Arc::clone(&self.let_scope),
            self.expression,
            ProjectNoJoinScalarStatus::Concrete,
            value_types.get(&self.expression).cloned(),
            value_types,
            self.diagnostics.clone(),
            self.existence_values.clone(),
            self.predicate_expression.clone(),
        )
    }

    /// py: line 658
    pub fn normalized_expression(&self, _ast: &Ast) -> Expr {
        let Some(record) = &self.predicate_expression else {
            return self.expression;
        };
        assert!(
            Arc::ptr_eq(&record.owner, &self.owner) && record.authored == self.expression,
            "ValueError: No-JOIN predicate normalization requires exact authored ownership."
        );
        record.expression
    }
    /// py: line 624 (with the `__post_init__` of line 668)
    pub fn new(
        ast: &Ast,
        owner: Arc<ProjectDeclarationOccurrence>,
        input_schema: Arc<crate::_project::model::ProjectRowSchema>,
        let_scope: Arc<crate::_project::let_scope_facts::ProjectRelationLetScopeFacts>,
        expression: Expr,
        status: ProjectNoJoinScalarStatus,
        value_type: Option<Arc<ValueType>>,
        value_types: IndexMap<Expr, Arc<ValueType>>,
        diagnostics: Vec<Arc<Diagnostic>>,
        existence_values: Vec<Arc<crate::_project::existence_values::ProjectAnyValue>>,
        predicate_expression: Option<
            Arc<crate::_project::project_relationship_predicates::ProjectRelationshipPredicateExpression>,
        >,
    ) -> Arc<Self> {
        let result = Self {
            owner,
            input_schema,
            let_scope,
            expression,
            status,
            value_type,
            value_types,
            diagnostics,
            existence_values,
            predicate_expression,
        };
        let normalized = result.normalized_expression(ast);
        crate::_project::existence_values::validate_any_values(
            ast,
            &result.owner,
            normalized,
            &result.existence_values,
        );
        let errors = _has_error(&result.diagnostics);
        let valid = match (&result.value_type, result.status) {
            (Some(value_type), ProjectNoJoinScalarStatus::Concrete) => {
                let exact = |expression| {
                    result
                        .value_types
                        .get(&expression)
                        .is_some_and(|item| Arc::ptr_eq(item, value_type))
                };
                value_type.kind == ValueTypeKind::Known
                    && exact(result.expression)
                    && exact(normalized)
                    && !errors
            }
            (Some(value_type), ProjectNoJoinScalarStatus::TypeNonConcrete) => {
                value_type.kind == ValueTypeKind::Unknown || errors
            }
            (None, _) => false,
        };
        assert!(
            valid,
            "ValueError: No-JOIN scalar status lost its causal evidence."
        );
        Arc::new(result)
    }
}

/// `any(diagnostic.severity is Severity.ERROR for diagnostic in diagnostics)`.
fn _has_error(diagnostics: &[Arc<Diagnostic>]) -> bool {
    diagnostics
        .iter()
        .any(|diagnostic| diagnostic.severity == Severity::Error)
}

crate::project_str_enum! {
    /// py: `_project/project_final_outputs.py:713`
    ProjectNoJoinWhereKind {
        /// `ABSENT`
        Absent = "absent",
        /// `AUTHORED_WHERE`
        AuthoredWhere = "authored_where",
    }
}

/// py: `_project/project_final_outputs.py:719`
pub struct ProjectConcreteNoJoinWhere {
    pub owner: Arc<ProjectDeclarationOccurrence>,
    pub kind: super::ProjectNoJoinWhereKind,
    pub expression_analysis: Option<Arc<ProjectNoJoinScalarExpression>>,
    pub diagnostics: Vec<Arc<Diagnostic>>,
    pub retention_effects:
        Vec<Arc<crate::_project::project_joined_row_filter::ProjectJoinedRowRetentionEffect>>,
}
pyvalue::identity_eq!(ProjectConcreteNoJoinWhere);
impl ProjectConcreteNoJoinWhere {
    /// py: line 719 (with the `__post_init__` of line 737)
    pub fn new(
        ast: &Ast,
        owner: Arc<ProjectDeclarationOccurrence>,
        kind: ProjectNoJoinWhereKind,
        expression_analysis: Option<Arc<ProjectNoJoinScalarExpression>>,
        diagnostics: Vec<Arc<Diagnostic>>,
        retention_effects: Vec<
            Arc<crate::_project::project_joined_row_filter::ProjectJoinedRowRetentionEffect>,
        >,
    ) -> Arc<Self> {
        let where_clause = *derived!(ast, &_derived_definition(&owner), where_clause);
        if kind == ProjectNoJoinWhereKind::Absent {
            assert!(
                where_clause.is_none()
                    && expression_analysis.is_none()
                    && diagnostics.is_empty()
                    && retention_effects.is_empty(),
                "ValueError: Absent no-JOIN WHERE cannot manufacture evidence."
            );
        } else {
            let valid =
                where_clause
                    .zip(expression_analysis.as_ref())
                    .is_some_and(|(clause, analysis)| {
                        analysis.expression == ast.get(clause).expression
                            && analysis.status == ProjectNoJoinScalarStatus::Concrete
                            && analysis
                                .value_type
                                .as_ref()
                                .is_some_and(|value_type| value_type.resolved_type.name == "Bool")
                            && diagnostics == analysis.diagnostics
                            && !_has_error(&diagnostics)
                            && crate::_project::project_joined_qualify::is_sql_row_retention(
                                &retention_effects,
                            )
                    });
            assert!(
                valid,
                "ValueError: Authored no-JOIN WHERE requires exact Bool authority."
            );
        }
        Arc::new(Self {
            owner,
            kind,
            expression_analysis,
            diagnostics,
            retention_effects,
        })
    }
}

/// py: `_project/project_final_outputs.py:769`
pub struct ProjectNoJoinGroupedOutput {
    pub readiness: Arc<
        crate::_project::aggregate_grouped_clause_facts::ProjectAggregateGroupedClauseReadiness,
    >,
    pub select_fact:
        Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleSelectFact>,
    pub field: Arc<crate::_project::model::ProjectRowField>,
}
pyvalue::identity_eq!(ProjectNoJoinGroupedOutput);
impl ProjectNoJoinGroupedOutput {
    /// py: line 769 (with the `__post_init__` of line 784)
    pub fn new(
        readiness: Arc<
            crate::_project::aggregate_grouped_clause_facts::ProjectAggregateGroupedClauseReadiness,
        >,
        select_fact: Arc<
            crate::_project::module_semantic_fact_preservation::ProjectModuleSelectFact,
        >,
        field: Arc<crate::_project::model::ProjectRowField>,
    ) -> Arc<Self> {
        use crate::_project::model::ProjectRowResultRole as Role;
        let schema = readiness.finalization.state.schema.as_ref();
        let valid = schema
            .zip(select_fact.output_name.as_ref())
            .and_then(|(schema, name)| schema.fields.get(name))
            .is_some_and(|member| Arc::ptr_eq(member, &field))
            && matches!(field.result_role, Role::GroupKey | Role::AggregateResult);
        assert!(
            valid,
            "ValueError: No-JOIN grouped output requires exact helper authority."
        );
        Arc::new(Self {
            readiness,
            select_fact,
            field,
        })
    }
}

/// py: `_project/project_final_outputs.py:803`
pub struct ProjectNoJoinWindowInput {
    pub owner: Arc<ProjectDeclarationOccurrence>,
    pub scope: Arc<pietto_semantic::semantic::window_input_analysis::WindowInputScope>,
    pub input_schema: Arc<crate::_project::model::ProjectRowSchema>,
    pub let_scope: Arc<crate::_project::let_scope_facts::ProjectRelationLetScopeFacts>,
    pub base_schema: Arc<crate::_project::model::ProjectRowSchema>,
    pub targets: Vec<crate::py::ProjectRowFieldOrLetBindingOrSelectItem>,
}
pyvalue::identity_eq!(ProjectNoJoinWindowInput);
impl ProjectNoJoinWindowInput {
    /// py: line 803 (with the `__post_init__` of line 813)
    pub fn new(
        ast: &Ast,
        owner: Arc<ProjectDeclarationOccurrence>,
        scope: Arc<WindowInputScope>,
        input_schema: Arc<crate::_project::model::ProjectRowSchema>,
        let_scope: Arc<crate::_project::let_scope_facts::ProjectRelationLetScopeFacts>,
        base_schema: Arc<crate::_project::model::ProjectRowSchema>,
        targets: Vec<crate::py::ProjectRowFieldOrLetBindingOrSelectItem>,
    ) -> Arc<Self> {
        use crate::py::ProjectRowFieldOrLetBindingOrSelectItem as Target;
        let definition = _derived_definition(&owner);
        let let_definition = let_scope.definition.as_ref().map(|item| match *item {
            crate::_project::let_scope_facts::_DerivedRelation::TableDef(id) => {
                _DerivedRelation::TableDef(id)
            }
            crate::_project::let_scope_facts::_DerivedRelation::QueryDef(id) => {
                _DerivedRelation::QueryDef(id)
            }
        });
        assert!(
            let_definition == Some(definition.clone())
                && let_scope
                    .input_schema
                    .as_ref()
                    .is_some_and(|schema| Arc::ptr_eq(schema, &input_schema))
                && targets.len() == scope.bindings.len(),
            "ValueError: No-JOIN window input requires its exact construction roots."
        );
        for (binding, target) in scope.bindings.iter().zip(&targets) {
            let member = match (binding.origin, target) {
                (WindowInputOriginKind::UpstreamField, Target::ProjectRowField(field)) => {
                    input_schema
                        .fields
                        .values()
                        .any(|member| Arc::ptr_eq(member, field))
                }
                (WindowInputOriginKind::LetBinding, Target::LetBinding(binding)) => {
                    let_scope.bindings.contains(binding)
                }
                (WindowInputOriginKind::UpstreamField | WindowInputOriginKind::LetBinding, _) => {
                    false
                }
                (_, Target::SelectItem(item)) => {
                    derived!(ast, &definition, select_items).contains(item)
                }
                _ => false,
            };
            assert!(
                member,
                "ValueError: No-JOIN window target is outside its Project input."
            );
        }
        Arc::new(Self {
            owner,
            scope,
            input_schema,
            let_scope,
            base_schema,
            targets,
        })
    }
}

/// py: `_project/project_final_outputs.py:993`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ProjectNoJoinQualifyCandidate {
    WindowInputBinding(Arc<pietto_semantic::semantic::window_input_analysis::WindowInputBinding>),
    ProjectModuleWindowOutputFact(
        Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleWindowOutputFact>,
    ),
    /// A computed SELECT output, which has no value before the projection.
    SelectItem(Id<pietto_ast::ast_nodes::SelectItem>),
}

/// py: `_project/project_final_outputs.py:997`
#[derive(Debug)]
pub struct ProjectNoJoinQualifyReferenceResolution {
    pub owner: Arc<ProjectDeclarationOccurrence>,
    pub scope: Arc<pietto_semantic::semantic::window_input_analysis::WindowInputScope>,
    pub selected_windows:
        Vec<Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleWindowOutputFact>>,
    pub expression: crate::py::NameExprOrDottedNameExpr,
    pub candidates: Vec<ProjectNoJoinQualifyCandidate>,
    pub status:
        crate::_project::module_semantic_fact_preservation::ProjectModuleCandidateBucketStatus,
    pub target: Option<ProjectNoJoinQualifyCandidate>,
}
pyvalue::identity_eq!(ProjectNoJoinQualifyReferenceResolution);
impl ProjectNoJoinQualifyReferenceResolution {
    /// py: line 997 (with the `__post_init__` of line 1020)
    pub fn new(
        ast: &Ast,
        owner: Arc<ProjectDeclarationOccurrence>,
        scope: Arc<WindowInputScope>,
        selected_windows: Vec<
            Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleWindowOutputFact>,
        >,
        expression: crate::py::NameExprOrDottedNameExpr,
        candidates: Vec<ProjectNoJoinQualifyCandidate>,
    ) -> Arc<Self> {
        use crate::_project::module_semantic_fact_preservation::ProjectModuleCandidateBucketStatus as Status;
        assert!(
            candidates
                == _no_join_qualify_candidates(ast, &owner, &scope, &selected_windows, &expression),
            "ValueError: No-JOIN QUALIFY candidates must be complete and ordered."
        );
        let (status, target) = match &candidates[..] {
            [] => (Status::Absent, None),
            [ProjectNoJoinQualifyCandidate::SelectItem(_)] => (Status::Blocked, None),
            [only] => (Status::Concrete, Some(only.clone())),
            _ => (Status::Ambiguous, None),
        };
        Arc::new(Self {
            owner,
            scope,
            selected_windows,
            expression,
            candidates,
            status,
            target,
        })
    }
}

/// py: `_project/project_final_outputs.py:1180`
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectCompletedOutputSource {
    ProjectConcreteJoinedNamespaceExpression(
        Arc<crate::_project::project_scalar_namespaces::ProjectConcreteJoinedNamespaceExpression>,
    ),
    ProjectJoinedStageOutputOccurrence(
        Arc<crate::_project::project_joined_aggregation::ProjectJoinedStageOutputOccurrence>,
    ),
    ProjectSelectedWindowResultBinding(
        Arc<crate::_project::project_joined_windows::ProjectSelectedWindowResultBinding>,
    ),
    ProjectNoJoinScalarExpression(Arc<ProjectNoJoinScalarExpression>),
    ProjectNoJoinGroupedOutput(Arc<ProjectNoJoinGroupedOutput>),
    ProjectModuleWindowOutputFact(
        Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleWindowOutputFact>,
    ),
    ProjectModuleCollectReadFact(
        Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleCollectReadFact>,
    ),
    ProjectModuleNestedCarryFact(
        Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleNestedCarryFact>,
    ),
}

/// py: `_project/project_final_outputs.py:1193`
pub struct ProjectCompletedOutputField {
    pub owner: Arc<ProjectDeclarationOccurrence>,
    pub select_fact:
        Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleSelectFact>,
    pub selected_output_ordinal: i64,
    pub item: Id<pietto_ast::ast_nodes::SelectItem>,
    pub output_name: String,
    pub identity: Arc<crate::_project::model::ProjectModuleRowFieldIdentity>,
    pub source: ProjectCompletedOutputSource,
    pub type_sources:
        Vec<Arc<crate::_project::project_row_equivalence::ProjectRowEquivalenceField>>,
    pub field: Arc<crate::_project::model::ProjectRowField>,
    pub result_role: crate::_project::model::ProjectRowResultRole,
}
pyvalue::identity_eq!(ProjectCompletedOutputField);
impl ProjectCompletedOutputField {
    /// py: line 1193 (with the `__post_init__` of line 1219)
    pub fn new(
        ast: &Ast,
        owner: Arc<ProjectDeclarationOccurrence>,
        select_fact: Arc<
            crate::_project::module_semantic_fact_preservation::ProjectModuleSelectFact,
        >,
        selected_output_ordinal: i64,
        item: Id<pietto_ast::ast_nodes::SelectItem>,
        output_name: String,
        identity: Arc<crate::_project::model::ProjectModuleRowFieldIdentity>,
        source: ProjectCompletedOutputSource,
        type_sources: Vec<
            Arc<crate::_project::project_row_equivalence::ProjectRowEquivalenceField>,
        >,
        field: Arc<crate::_project::model::ProjectRowField>,
        result_role: crate::_project::model::ProjectRowResultRole,
    ) -> Arc<Self> {
        let select_items = derived!(ast, &_derived_definition(&owner), select_items);
        assert!(
            Arc::ptr_eq(&select_fact.owner, &owner)
                && usize::try_from(selected_output_ordinal)
                    .is_ok_and(|ordinal| select_items.get(ordinal) == Some(&item))
                && select_fact.selected_output_ordinal == selected_output_ordinal
                && select_fact.item == item
                && select_fact.output_name.as_deref() == Some(output_name.as_str())
                && !output_name.is_empty(),
            "ValueError: Completed field requires exact selected occurrence authority."
        );
        assert!(
            *identity.owner == *crate::_project::module_attribution::_declaration_identity(&owner)
                && identity.kind
                    == crate::_project::model::ProjectModuleRowFieldKind::RelationOutput
                && identity.field_position == selected_output_ordinal
                && identity.name == output_name
                && field.name == output_name
                && field.result_role == result_role,
            "ValueError: Completed field requires canonical identity and row facts."
        );
        let result = Arc::new(Self {
            owner,
            select_fact,
            selected_output_ordinal,
            item,
            output_name,
            identity,
            source,
            type_sources,
            field,
            result_role,
        });
        _validate_completed_field_source(ast, &result);
        result
    }
}

/// py: `_project/project_final_outputs.py:3644`
pub fn _project_type_symbols(
    fields: &[Arc<crate::_project::model::ProjectRowField>],
) -> IndexMap<String, Arc<crate::_project::model::ProjectSymbol>> {
    let mut symbols: IndexMap<String, Arc<crate::_project::model::ProjectSymbol>> = IndexMap::new();
    let mut conflicts = std::collections::BTreeSet::new();
    for row_field in fields {
        let resolved = &row_field.resolved_type;
        let Some(symbol) = &resolved.symbol else {
            continue;
        };
        // Each field resolves its type to an equal symbol of its own: only
        // two declarations of one name conflict.
        if symbols
            .get(&resolved.name)
            .is_some_and(|retained| retained != symbol)
        {
            conflicts.insert(resolved.name.clone());
            continue;
        }
        symbols.insert(resolved.name.clone(), Arc::clone(symbol));
    }
    // `dict.pop` keeps the order of the names that stay.
    symbols.retain(|name, _| !conflicts.contains(name));
    symbols
}

/// py: `_project/project_final_outputs.py:3666`
pub fn _field_from_value_type(
    name: &str,
    value_type: &Arc<ValueType>,
    role: crate::_project::model::ProjectRowResultRole,
    type_symbols: &IndexMap<String, Arc<crate::_project::model::ProjectSymbol>>,
    provenance_kind: crate::_project::model::ProjectRowFieldProvenanceKind,
    location: &Arc<pietto_diag::errors::SourceLocation>,
    field_def: Option<Id<pietto_ast::ast_nodes::FieldDef>>,
) -> Option<Arc<crate::_project::model::ProjectRowField>> {
    let resolved_type = crate::_project::row_expression_schema::_project_resolved_type(
        value_type,
        Some(type_symbols),
    )?;
    Some(Arc::new(crate::_project::model::ProjectRowField {
        name: name.to_owned(),
        resolved_type,
        nullability: crate::_project::row_expression_schema::_project_nullability(
            value_type.nullability,
        ),
        field_def,
        provenance: Some(Arc::new(
            crate::_project::model::ProjectRowFieldProvenance {
                kind: provenance_kind,
                symbol: None,
                location: Some(Arc::clone(location)),
                untyped_null: false,
            },
        )),
        result_role: role,
    }))
}

/// py: `_project/project_final_outputs.py:3708`
pub fn _completed_field(
    ast: &Ast,
    owner: &Arc<ProjectDeclarationOccurrence>,
    select_fact: &Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleSelectFact>,
    name: &str,
    row_field: &Arc<crate::_project::model::ProjectRowField>,
    source: &ProjectCompletedOutputSource,
) -> Arc<ProjectCompletedOutputField> {
    let ordinal = select_fact.selected_output_ordinal;
    ProjectCompletedOutputField::new(
        ast,
        Arc::clone(owner),
        Arc::clone(select_fact),
        ordinal,
        select_fact.item,
        name.to_owned(),
        _completed_field_identity(owner, ordinal, name),
        source.clone(),
        Vec::new(),
        Arc::clone(row_field),
        row_field.result_role,
    )
}

/// py: `_project/project_final_outputs.py:3730`
///
/// `ast` is mutable: the predicate normalization of a subtree builds new nodes.
pub fn _analyze_no_join_scalar(
    ast: &mut Ast,
    owner: &Arc<ProjectDeclarationOccurrence>,
    completion: Option<&Arc<crate::_project::project_completion::ProjectCompletion>>,
    available: &[super::ProjectEffectiveOutputCompletionEntry],
    input_schema: &Arc<crate::_project::model::ProjectRowSchema>,
    let_scope: &Arc<crate::_project::let_scope_facts::ProjectRelationLetScopeFacts>,
    let_values: &IndexMap<String, Expr>,
    expression: Expr,
    read_types: Option<&IndexMap<Expr, Arc<ValueType>>>,
    captures: Option<
        &IndexMap<Id<pietto_ast::ast_nodes::CapturedFieldExpr>, crate::py::ValueTypeOrDiagnostic>,
    >,
    predicate_expressions: &[Arc<
        crate::_project::project_relationship_predicates::ProjectRelationshipPredicateExpression,
    >],
) -> Arc<ProjectNoJoinScalarExpression> {
    #[cfg(feature = "forge-counters")]
    pietto_semantic::forge_counters::hit("project_final_outputs._analyze_no_join_scalar");
    let record =
        crate::_project::project_relationship_predicates::select_project_predicate_expression(
            ast,
            predicate_expressions,
            owner,
            expression,
        );
    _analyze_no_join_scalar_record(
        ast,
        owner,
        completion,
        available,
        input_schema,
        let_scope,
        let_values,
        expression,
        read_types,
        captures,
        record,
    )
}

/// py: `_project/project_final_outputs.py:3839`
pub fn _no_join_where(
    ast: &mut Ast,
    owner: &Arc<ProjectDeclarationOccurrence>,
    completion: Option<&Arc<crate::_project::project_completion::ProjectCompletion>>,
    available: &[super::ProjectEffectiveOutputCompletionEntry],
    input_schema: &Arc<crate::_project::model::ProjectRowSchema>,
    let_scope: &Arc<crate::_project::let_scope_facts::ProjectRelationLetScopeFacts>,
    read_types: Option<&IndexMap<Expr, Arc<ValueType>>>,
    captures: Option<
        &IndexMap<Id<pietto_ast::ast_nodes::CapturedFieldExpr>, crate::py::ValueTypeOrDiagnostic>,
    >,
    predicate_expressions: &[Arc<
        crate::_project::project_relationship_predicates::ProjectRelationshipPredicateExpression,
    >],
) -> crate::py::ProjectConcreteNoJoinWhereOrProjectNoJoinScalarExpression {
    let _frames = pietto_semantic::semantic::expressions::PythonFrames::enter(1); // py: itself
    use crate::py::ProjectConcreteNoJoinWhereOrProjectNoJoinScalarExpression as Where;
    let definition = _derived_definition(owner);
    let Some(clause) = *derived!(ast, &definition, where_clause) else {
        return Where::ProjectConcreteNoJoinWhere(ProjectConcreteNoJoinWhere::new(
            ast,
            Arc::clone(owner),
            ProjectNoJoinWhereKind::Absent,
            None,
            Vec::new(),
            Vec::new(),
        ));
    };
    let clause_expression = ast.get(clause).expression;
    let let_values = crate::_project::let_scope_facts::checked_let_values(
        ast,
        let_scope,
        &let_scope.binding_expressions,
    );
    let analysis = _analyze_no_join_scalar(
        ast,
        owner,
        completion,
        available,
        input_schema,
        let_scope,
        &let_values,
        clause_expression,
        read_types,
        captures,
        predicate_expressions,
    );
    let ast: &Ast = ast;
    let refused = |diagnostics: Vec<Arc<Diagnostic>>| {
        Where::ProjectNoJoinScalarExpression(ProjectNoJoinScalarExpression::new(
            ast,
            Arc::clone(owner),
            Arc::clone(input_schema),
            Arc::clone(let_scope),
            analysis.expression,
            ProjectNoJoinScalarStatus::TypeNonConcrete,
            analysis.value_type.clone(),
            analysis.value_types.clone(),
            diagnostics,
            analysis.existence_values.clone(),
            analysis.predicate_expression.clone(),
        ))
    };
    if pietto_semantic::semantic::aggregates::contains_semantic_aggregate(ast, clause_expression) {
        let mut diagnostics = vec![
            pietto_semantic::semantic::aggregates::invalid_context_diagnostic(
                ast,
                clause_expression,
                "where clause",
            ),
        ];
        diagnostics.extend(analysis.diagnostics.iter().cloned());
        return refused(diagnostics);
    }
    let concrete = analysis.status == ProjectNoJoinScalarStatus::Concrete;
    let row_schema = (!concrete).then(|| {
        crate::_project::row_expression_type_facts::project_row_schema_to_semantic_row_schema(
            input_schema,
            false,
        )
    });
    if let Some(row_schema) = &row_schema
        && (analysis
            .value_type
            .as_ref()
            .is_none_or(|value_type| value_type.kind != ValueTypeKind::Unknown)
            || pietto_semantic::semantic::expressions::unknown_explained(
                ast,
                clause_expression,
                &analysis.diagnostics,
                row_schema,
                Some(pietto_semantic::semantic::expressions::Lets::Plain(
                    &let_values,
                )),
            ))
    {
        return Where::ProjectNoJoinScalarExpression(analysis);
    }
    // A WHERE of unknown type that no error explains is still refused where it
    // is known not to be a Bool, as in a single file.
    let bool_diagnostic = pietto_semantic::semantic::predicate_checks::_check_bool_expression(
        ast,
        clause_expression,
        "where clause",
        &analysis.value_types,
        None,
        concrete,
        row_schema.as_deref(),
        Some(&let_values),
    );
    if let Some(bool_diagnostic) = bool_diagnostic {
        let mut diagnostics = analysis.diagnostics.clone();
        diagnostics.push(bool_diagnostic);
        return refused(diagnostics);
    }
    if !concrete {
        return Where::ProjectNoJoinScalarExpression(analysis);
    }
    Where::ProjectConcreteNoJoinWhere(ProjectConcreteNoJoinWhere::new(
        ast,
        Arc::clone(owner),
        ProjectNoJoinWhereKind::AuthoredWhere,
        Some(Arc::clone(&analysis)),
        analysis.diagnostics.clone(),
        crate::_project::project_joined_row_filter::_SQL_ROW_RETENTION_EFFECTS.clone(),
    ))
}

/// py: `_project/project_final_outputs.py:3966`
pub fn _joined_type_symbols(
    aggregation: &Arc<
        crate::_project::project_joined_aggregation::ProjectConcreteJoinedAggregation,
    >,
) -> IndexMap<String, Arc<crate::_project::model::ProjectSymbol>> {
    let fields: Vec<_> = aggregation
        .input_filter
        .fields
        .iter()
        .map(|semantics| Arc::clone(&semantics.scalar_field.evidence))
        .collect();
    _project_type_symbols(&fields)
}

/// py: `_project/project_final_outputs.py:3977`
pub fn _direct_joined_field(
    ast: &Ast,
    name: &str,
    analysis: &Arc<
        crate::_project::project_scalar_namespaces::ProjectConcreteJoinedNamespaceExpression,
    >,
) -> Option<Arc<crate::_project::model::ProjectRowField>> {
    if !matches!(
        analysis.expression,
        Expr::NameExpr(_) | Expr::DottedNameExpr(_)
    ) || analysis.resolutions.len() != 1
    {
        return None;
    }
    let crate::_project::project_scalar_namespaces::ProjectJoinedNamespaceReferenceResolution::ProjectScalarReferenceResolution(resolution) = &analysis.resolutions[0] else {
        return None;
    };
    let source_field = &resolution.target.as_ref()?.evidence;
    Some(Arc::new(crate::_project::model::ProjectRowField {
        name: name.to_owned(),
        resolved_type: Arc::clone(&source_field.resolved_type),
        nullability: crate::_project::row_expression_schema::_project_nullability(
            analysis.value_type.nullability,
        ),
        field_def: source_field.field_def,
        provenance: Some(Arc::new(
            crate::_project::model::ProjectRowFieldProvenance {
                kind: crate::_project::model::ProjectRowFieldProvenanceKind::DirectProjection,
                symbol: None,
                location: Some(_source_location(ast, analysis.expression)),
                untyped_null: false,
            },
        )),
        result_role: crate::_project::model::ProjectRowResultRole::OrdinaryRowValue,
    }))
}

/// py: `_project/project_final_outputs.py:4005`
///
/// The Collect read whose value one carried output of ``owner`` is.
pub fn _carry_origin(
    ast: &Ast,
    completion: &Arc<crate::_project::project_completion::ProjectCompletion>,
    owner: &Arc<ProjectDeclarationOccurrence>,
    output_name: &str,
) -> Option<Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleCollectReadFact>> {
    let semantic = Arc::clone(&completion.plan.semantic_facts);
    let catalogs: IndexMap<pyvalue::PyStr, _> = semantic
        .authority
        .catalogs
        .catalogs
        .iter()
        .map(|catalog| (catalog.module_path(), Arc::clone(catalog)))
        .collect();
    let modules: crate::_project::module_semantic_fact_preservation::ProjectModuleResolutionScopes =
        semantic
            .environments
            .iter()
            .map(|item| {
                (
                    item.module.path.clone(),
                    (
                        Arc::clone(&item.resolution_environment),
                        Arc::clone(&catalogs[&item.module.path]),
                    ),
                )
            })
            .collect();
    let lookup = Arc::clone(&semantic);
    let relations: crate::_project::module_semantic_fact_preservation::ProjectRelationFactsLookup =
        Arc::new(move |target: &Arc<ProjectDeclarationOccurrence>| {
            let matches = lookup.find_owner(target);
            (matches.len() == 1).then(|| Arc::clone(&matches[0]))
        });
    crate::_project::module_semantic_fact_preservation::nested_collect_origin(
        ast,
        &_semantic_facts(completion, owner),
        output_name,
        &relations,
        &modules,
    )
}
