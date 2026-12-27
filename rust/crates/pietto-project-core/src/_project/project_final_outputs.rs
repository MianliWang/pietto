//! Mirror of `pietto._project.project_final_outputs` (`src/pietto/_project/project_final_outputs.py`, 8895 lines; Pietto 191f0eed).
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

/// `definition.<field>` of a table or query definition (`_DerivedRelation`).
macro_rules! derived {
    ($ast:expr, $definition:expr, $field:ident) => {
        match $definition {
            _DerivedRelation::TableDef(id) => &$ast.get(*id).$field,
            _DerivedRelation::QueryDef(id) => &$ast.get(*id).$field,
        }
    };
}

// py: line 362 `_CONCRETE_COMPUTATIONS` is the `_ConcreteComputation`
// variants of `WindowComputationAnalysisOrAggregateWindowComputationEtc306895`.

/// py: `_project/project_final_outputs.py:366`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum _DerivedRelation {
    TableDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::TableDef>),
    QueryDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::QueryDef>),
}

/// py: `_project/project_final_outputs.py:370`
pub struct ProjectDistinctFullRowUniqueness {
    /// Weak: the DISTINCT owns this witness (Python's reference cycle).
    pub distinct: std::sync::Weak<crate::_project::project_final_outputs::ProjectDistinct>,
    pub nulls_equal: bool,
}
impl PartialEq for ProjectDistinctFullRowUniqueness {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectDistinctFullRowUniqueness {}
impl std::hash::Hash for ProjectDistinctFullRowUniqueness {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectDistinctFullRowUniqueness {
    /// py: line 377
    pub fn fields(
        &self,
    ) -> Vec<std::sync::Arc<crate::_project::project_final_outputs::ProjectCompletedOutputField>>
    {
        self.distinct().fields.clone()
    }
    /// py: line 381
    pub fn equivalence(
        &self,
    ) -> std::sync::Arc<crate::_project::project_row_equivalence::ProjectRowEquivalence> {
        Arc::clone(&self.distinct().equivalence)
    }
    /// `self.distinct` (alive while its DISTINCT is).
    pub fn distinct(&self) -> Arc<ProjectDistinct> {
        self.distinct
            .upgrade()
            .expect("a DISTINCT uniqueness witness outlived its DISTINCT")
    }
}

/// py: `_project/project_final_outputs.py:386`
pub struct ProjectDistinct {
    pub owner: std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
    pub clause: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::DistinctClause>,
    pub root: crate::_project::project_final_outputs::ProjectFinalOutputRoot,
    pub fields:
        Vec<std::sync::Arc<crate::_project::project_final_outputs::ProjectCompletedOutputField>>,
    pub types: std::sync::Arc<crate::_project::module_resolution::ProjectTypeSourceResolutionSet>,
    pub equivalence:
        std::sync::Arc<crate::_project::project_row_equivalence::ProjectRowEquivalence>,
    pub ordering:
        Option<std::sync::Arc<crate::_project::project_final_outputs::ProjectRelationOrdering>>,
    pub order_proofs: Vec<ProjectDistinctOrderProof>,
    pub input_domain:
        std::sync::Arc<crate::_project::project_final_outputs::ProjectCompletedRowDomain>,
    pub global_input: bool,
    pub origin: Arc<crate::_project::project_grain::ProjectDistinctGrainOrigin>,
    pub uniqueness:
        std::sync::Arc<crate::_project::project_final_outputs::ProjectDistinctFullRowUniqueness>,
}

/// One retained reference target (Python `object`, compared by identity): a
/// DISTINCT ORDER proof target or an ORDER input target.
#[derive(Clone)]
pub enum ProjectRetainedTarget {
    /// An unresolved joined reference (`resolution.target` is `None`).
    None,
    EnvironmentField(
        Arc<crate::_project::project_scalar_references::ProjectScalarEnvironmentField>,
    ),
    LetValue(Arc<crate::_project::project_scalar_namespaces::ProjectJoinedLetValue>),
    Expression(Expr),
    RowField(Arc<crate::_project::model::ProjectRowField>),
    StageOutput(
        Arc<crate::_project::project_joined_aggregation::ProjectJoinedStageOutputOccurrence>,
    ),
    SelectItem(Id<pietto_ast::ast_nodes::SelectItem>),
    GroupByItem(Id<pietto_ast::ast_nodes::GroupByItem>),
    SelectedWindow(
        Arc<crate::_project::project_joined_windows::ProjectSelectedWindowResultBinding>,
    ),
    WindowOutput(
        Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleWindowOutputFact>,
    ),
    CollectRead(
        Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleCollectReadFact>,
    ),
    NestedCarry(
        Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleNestedCarryFact>,
    ),
    LetBinding(Id<pietto_ast::ast_nodes::LetBinding>),
    LetOccurrence(Arc<crate::_project::project_scalar_namespaces::ProjectJoinedLetOccurrence>),
    JoinedWindowInput(
        Arc<crate::_project::project_joined_windows::ProjectJoinedWindowInputBinding>,
    ),
    ClauseDependency(
        Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleClauseDependencyFact>,
    ),
}
impl ProjectRetainedTarget {
    /// Python `is`.
    pub fn is(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::None, Self::None) => true,
            (Self::EnvironmentField(a), Self::EnvironmentField(b)) => Arc::ptr_eq(a, b),
            (Self::LetValue(a), Self::LetValue(b)) => Arc::ptr_eq(a, b),
            (Self::Expression(a), Self::Expression(b)) => a == b,
            (Self::RowField(a), Self::RowField(b)) => Arc::ptr_eq(a, b),
            (Self::StageOutput(a), Self::StageOutput(b)) => Arc::ptr_eq(a, b),
            (Self::SelectItem(a), Self::SelectItem(b)) => a == b,
            (Self::GroupByItem(a), Self::GroupByItem(b)) => a == b,
            (Self::SelectedWindow(a), Self::SelectedWindow(b)) => Arc::ptr_eq(a, b),
            (Self::WindowOutput(a), Self::WindowOutput(b)) => Arc::ptr_eq(a, b),
            (Self::CollectRead(a), Self::CollectRead(b)) => Arc::ptr_eq(a, b),
            (Self::NestedCarry(a), Self::NestedCarry(b)) => Arc::ptr_eq(a, b),
            (Self::LetBinding(a), Self::LetBinding(b)) => a == b,
            (Self::LetOccurrence(a), Self::LetOccurrence(b)) => Arc::ptr_eq(a, b),
            (Self::JoinedWindowInput(a), Self::JoinedWindowInput(b)) => Arc::ptr_eq(a, b),
            (Self::ClauseDependency(a), Self::ClauseDependency(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }
}

/// One DISTINCT ORDER proof: `(item, visible, targets)` when the key is
/// visible, `(item, proof)` when the visible row determines it.
#[derive(Clone)]
pub enum ProjectDistinctOrderProof {
    Visible(
        Arc<ProjectRelationOrderItem>,
        Vec<ProjectRetainedTarget>,
        Vec<ProjectRetainedTarget>,
    ),
    Determined(
        Arc<ProjectRelationOrderItem>,
        Arc<crate::_project::project_ir_relational_properties::ProjectIROutputDeterminationResult>,
    ),
}
impl ProjectDistinctOrderProof {
    /// `proof[0]`.
    pub fn item(&self) -> &Arc<ProjectRelationOrderItem> {
        match self {
            Self::Visible(item, ..) | Self::Determined(item, _) => item,
        }
    }
}
impl PartialEq for ProjectDistinct {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectDistinct {}
impl std::hash::Hash for ProjectDistinct {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectDistinct {
    /// py: line 386 (with the `__post_init__` of line 402)
    pub fn new(
        ast: &Ast,
        owner: &Arc<ProjectDeclarationOccurrence>,
        clause: Id<pietto_ast::ast_nodes::DistinctClause>,
        root: ProjectFinalOutputRoot,
        fields: Vec<Arc<ProjectCompletedOutputField>>,
        types: Arc<crate::_project::module_resolution::ProjectTypeSourceResolutionSet>,
        ordering: Option<Arc<ProjectRelationOrdering>>,
        order_proofs: Vec<ProjectDistinctOrderProof>,
        input_domain: Arc<ProjectCompletedRowDomain>,
        global_input: bool,
    ) -> Arc<Self> {
        let equivalence = Arc::new(ProjectRowEquivalence::new(
            ast,
            fields.clone(),
            Arc::clone(&types),
        ));
        let definition = _derived_definition(owner);
        assert!(
            *derived!(ast, &definition, distinct_clause) == Some(clause)
                && equivalence.supported()
                && fields.len() == derived!(ast, &definition, select_items).len()
                && fields.iter().all(|item| Arc::ptr_eq(&item.owner, owner)),
            "ValueError: DISTINCT requires exact authored visible-row authority."
        );
        let base_entry = _root_base_entry(&root);
        _validate_projection_domain(owner, &base_entry, &root, &input_domain);
        assert!(
            fields
                .iter()
                .all(|item| _completed_field_source_is_rooted(&item.source, &root)),
            "ValueError: DISTINCT field sources must retain their exact root."
        );
        let order_clause = *derived!(ast, &definition, order_by_clause);
        assert!(
            order_clause.is_none() == ordering.is_none()
                && ordering.as_ref().is_none_or(|ordering| {
                    Arc::ptr_eq(&ordering.owner, owner)
                        && Some(ordering.clause) == order_clause
                        && ordering
                            .items
                            .iter()
                            .all(|item| _relation_order_source_is_rooted(item, &fields, &root))
                }),
            "ValueError: DISTINCT ORDER requires exact authored/source roots."
        );
        _validate_distinct_projection(ast, &root, &fields);
        assert!(
            global_input == _distinct_global_input(ast, &root, &input_domain),
            "ValueError: DISTINCT requires exact input cardinality evidence."
        );
        let distinct = Arc::new_cyclic(|weak| Self {
            origin: crate::_project::project_grain::ProjectDistinctGrainOrigin::new(
                weak.clone(),
                equivalence.supported(),
                global_input,
                || Arc::clone(&fields[0].identity.owner),
            ),
            uniqueness: Arc::new(ProjectDistinctFullRowUniqueness {
                distinct: weak.clone(),
                nulls_equal: true,
            }),
            owner: Arc::clone(owner),
            clause,
            root,
            fields,
            types,
            equivalence,
            ordering,
            order_proofs,
            input_domain,
            global_input,
        });
        _validate_distinct_order_proofs(ast, &distinct);
        distinct
    }
}

/// The exact base entry of a completed projection root (DISTINCT's check).
fn _root_base_entry(root: &ProjectFinalOutputRoot) -> ProjectEffectiveOutputEntry {
    match root {
        ProjectFinalOutputRoot::ProjectConcreteJoinedQualify(root) => {
            ProjectEffectiveOutputEntry::ProjectEffectiveOutputTerminal(Arc::clone(
                &root.window_stage.input_aggregation.input_filter.entry,
            ))
        }
        ProjectFinalOutputRoot::ProjectConcreteNoJoinReplay(root) => root.base_entry.clone(),
    }
}

/// py: `_project/project_final_outputs.py:457`
pub struct ProjectDistinctUnsupported {
    pub equivalence:
        std::sync::Arc<crate::_project::project_row_equivalence::ProjectRowEquivalence>,
    pub diagnostics: Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>>,
}
impl PartialEq for ProjectDistinctUnsupported {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectDistinctUnsupported {}
impl std::hash::Hash for ProjectDistinctUnsupported {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectDistinctUnsupported {
    /// py: line 457 (with the `__post_init__` of line 463)
    pub fn new(ast: &Ast, equivalence: Arc<ProjectRowEquivalence>) -> Self {
        assert!(
            !equivalence.supported(),
            "ValueError: Unsupported DISTINCT requires unsupported field evidence."
        );
        let mut diagnostics = Vec::new();
        for evidence in &equivalence.evidence {
            let Some(reason) = evidence.reason else {
                continue;
            };
            let crate::py::ProjectCompletedOutputFieldOrProjectRowEquivalenceInput::ProjectCompletedOutputField(selected) = &evidence.selected else {
                panic!("TypeError: SELECT DISTINCT diagnostics require selected field evidence.");
            };
            let expression = ast.get(selected.item).expression;
            if is_nested_relation_field(Some(&selected.field)) {
                // A collected relation has no equality (PIE-S2805), and its
                // type has no public name.
                diagnostics.push(match expression {
                    Expr::CollectRelationExpr(collect) => nested_distinct_diagnostic(ast, collect),
                    _ => nested_reference_diagnostic(
                        ast,
                        expression,
                        &_table_or_query(&_derived_definition(&selected.owner)),
                        None,
                        selected.owner.let_position.is_some(),
                    ),
                });
                continue;
            }
            diagnostics.push(Arc::new(Diagnostic::new(
                "PIE-S2339",
                Severity::Error,
                format!(
                    "DISTINCT field '{}' of type '{}' has unsupported row equivalence: {}.",
                    selected.output_name,
                    selected.field.resolved_type.name,
                    reason.value()
                ),
                _source_location(ast, expression),
                None,
            )));
        }
        Self {
            equivalence,
            diagnostics,
        }
    }
}

/// `_DerivedRelation` as the shared `TableDef | QueryDef` union.
fn _table_or_query(definition: &_DerivedRelation) -> crate::py::TableDefOrQueryDef {
    match *definition {
        _DerivedRelation::TableDef(id) => crate::py::TableDefOrQueryDef::TableDef(id),
        _DerivedRelation::QueryDef(id) => crate::py::TableDefOrQueryDef::QueryDef(id),
    }
}

/// py: `_project/project_final_outputs.py:507`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectCompletedRowDomainKind {
    /// `PRESERVED`
    Preserved,
    /// `GROUPED`
    Grouped,
    /// `GLOBAL`
    Global,
    /// `DISTINCT`
    Distinct,
    /// `SET`
    Set,
    /// `VALUES`
    Values,
}
impl ProjectCompletedRowDomainKind {
    pub const ALL: &'static [Self] = &[
        Self::Preserved,
        Self::Grouped,
        Self::Global,
        Self::Distinct,
        Self::Set,
        Self::Values,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::Preserved => "preserved",
            Self::Grouped => "grouped",
            Self::Global => "global",
            Self::Distinct => "distinct",
            Self::Set => "set",
            Self::Values => "values",
        }
    }
}
impl PartialOrd for ProjectCompletedRowDomainKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectCompletedRowDomainKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_final_outputs.py:518`
#[derive(Clone)]
pub enum ProjectPreservedRowDomainAuthority {
    ProjectIRProvidedIntrinsicGrain(
        std::sync::Arc<
            crate::_project::project_ir_relational_properties::ProjectIRProvidedIntrinsicGrain,
        >,
    ),
    ProjectCompletedRowDomain(
        std::sync::Arc<crate::_project::project_final_outputs::ProjectCompletedRowDomain>,
    ),
}

/// py: `_project/project_final_outputs.py:521`
#[derive(Clone, PartialEq, Eq)]
pub enum ProjectGroupedRowDomainBasis {
    ProjectJoinedGroupKeyOccurrence(
        std::sync::Arc<
            crate::_project::project_joined_aggregation::ProjectJoinedGroupKeyOccurrence,
        >,
    ),
    ProjectJoinedComputedGroupKeyOccurrence(
        std::sync::Arc<
            crate::_project::project_joined_aggregation::ProjectJoinedComputedGroupKeyOccurrence,
        >,
    ),
    ProjectRelationClauseDependencyFact(
        std::sync::Arc<
            crate::_project::aggregate_grouped_clause_facts::ProjectRelationClauseDependencyFact,
        >,
    ),
}

/// py: `_project/project_final_outputs.py:529`
pub struct ProjectCompletedRowDomain {
    pub kind: crate::_project::project_final_outputs::ProjectCompletedRowDomainKind,
    pub distinct: Option<std::sync::Arc<crate::_project::project_final_outputs::ProjectDistinct>>,
    pub set_origin: Option<std::sync::Arc<crate::_project::project_grain::ProjectSetGrainOrigin>>,
    pub preserved:
        Option<crate::_project::project_final_outputs::ProjectPreservedRowDomainAuthority>,
    pub grouped_basis: Vec<crate::_project::project_final_outputs::ProjectGroupedRowDomainBasis>,
}
impl PartialEq for ProjectCompletedRowDomain {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectCompletedRowDomain {}
impl std::hash::Hash for ProjectCompletedRowDomain {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectCompletedRowDomain {
    /// py: line 529 (with the `__post_init__` of line 548)
    pub fn new(
        kind: ProjectCompletedRowDomainKind,
        distinct: Option<Arc<ProjectDistinct>>,
        set_origin: Option<Arc<crate::_project::project_grain::ProjectSetGrainOrigin>>,
        preserved: Option<ProjectPreservedRowDomainAuthority>,
        grouped_basis: Vec<ProjectGroupedRowDomainBasis>,
    ) -> Arc<Self> {
        use ProjectCompletedRowDomainKind as Kind;
        let inherited = preserved.is_some() || !grouped_basis.is_empty();
        if kind == Kind::Set {
            assert!(
                set_origin.is_some() && distinct.is_none() && !inherited,
                "ValueError: Set row domain requires exact operation provenance."
            );
        } else {
            assert!(
                set_origin.is_none(),
                "ValueError: Non-set row domains cannot carry a set origin."
            );
            if kind == Kind::Values {
                assert!(
                    distinct.is_none() && !inherited,
                    "ValueError: VALUES row domain has no inherited row authority."
                );
            } else if let Some(distinct) = &distinct {
                let expected = if distinct.global_input {
                    Kind::Global
                } else {
                    Kind::Distinct
                };
                assert!(
                    kind == expected && !inherited,
                    "ValueError: DISTINCT row domain requires its exact quotient witness."
                );
            } else {
                match kind {
                    Kind::Distinct => {
                        panic!("ValueError: DISTINCT row domain requires an authored witness.")
                    }
                    Kind::Preserved => assert!(
                        preserved.is_some() && grouped_basis.is_empty(),
                        "ValueError: Preserved row domain requires one exact authority."
                    ),
                    Kind::Grouped => assert!(
                        preserved.is_none() && !grouped_basis.is_empty(),
                        "ValueError: Grouped row domain requires exact group-key evidence."
                    ),
                    _ => assert!(
                        !inherited,
                        "ValueError: GLOBAL row domain has no inherited or grouped factors."
                    ),
                }
            }
        }
        Arc::new(Self {
            kind,
            distinct,
            set_origin,
            preserved,
            grouped_basis,
        })
    }
}

/// py: `_project/project_final_outputs.py:616`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectNoJoinScalarStatus {
    /// `CONCRETE`
    Concrete,
    /// `TYPE_NON_CONCRETE`
    TypeNonConcrete,
}
impl ProjectNoJoinScalarStatus {
    pub const ALL: &'static [Self] = &[Self::Concrete, Self::TypeNonConcrete];
    pub fn value(self) -> &'static str {
        match self {
            Self::Concrete => "concrete",
            Self::TypeNonConcrete => "type_non_concrete",
        }
    }
}
impl PartialOrd for ProjectNoJoinScalarStatus {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectNoJoinScalarStatus {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_final_outputs.py:624`
pub struct ProjectNoJoinScalarExpression {
    pub owner: std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
    pub input_schema: std::sync::Arc<crate::_project::model::ProjectRowSchema>,
    pub let_scope: std::sync::Arc<crate::_project::let_scope_facts::ProjectRelationLetScopeFacts>,
    pub expression: pietto_ast::ast_nodes::Expr,
    pub status: crate::_project::project_final_outputs::ProjectNoJoinScalarStatus,
    pub value_type: Option<std::sync::Arc<pietto_semantic::semantic::model::ValueType>>,
    pub value_types: indexmap::IndexMap<pietto_ast::ast_nodes::Expr, std::sync::Arc<pietto_semantic::semantic::model::ValueType>>,
    pub diagnostics: Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>>,
    pub existence_values: Vec<std::sync::Arc<crate::_project::existence_values::ProjectAnyValue>>,
    pub predicate_expression: Option<std::sync::Arc<crate::_project::project_relationship_predicates::ProjectRelationshipPredicateExpression>>,
}
impl PartialEq for ProjectNoJoinScalarExpression {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectNoJoinScalarExpression {}
impl std::hash::Hash for ProjectNoJoinScalarExpression {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectNoJoinScalarExpression {
    /// The analysis of a SELECT item that is only None, with the types of `type_unread_none`.
    fn unread_none(&self, ast: &Ast) -> Arc<Self> {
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
    pub fn normalized_expression(
        &self,
        _ast: &pietto_ast::ast_nodes::Ast,
    ) -> pietto_ast::ast_nodes::Expr {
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

/// py: `_project/project_final_outputs.py:713`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectNoJoinWhereKind {
    /// `ABSENT`
    Absent,
    /// `AUTHORED_WHERE`
    AuthoredWhere,
}
impl ProjectNoJoinWhereKind {
    pub const ALL: &'static [Self] = &[Self::Absent, Self::AuthoredWhere];
    pub fn value(self) -> &'static str {
        match self {
            Self::Absent => "absent",
            Self::AuthoredWhere => "authored_where",
        }
    }
}
impl PartialOrd for ProjectNoJoinWhereKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectNoJoinWhereKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_final_outputs.py:719`
pub struct ProjectConcreteNoJoinWhere {
    pub owner: std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
    pub kind: crate::_project::project_final_outputs::ProjectNoJoinWhereKind,
    pub expression_analysis: Option<
        std::sync::Arc<crate::_project::project_final_outputs::ProjectNoJoinScalarExpression>,
    >,
    pub diagnostics: Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>>,
    pub retention_effects: Vec<
        std::sync::Arc<crate::_project::project_joined_row_filter::ProjectJoinedRowRetentionEffect>,
    >,
}
impl PartialEq for ProjectConcreteNoJoinWhere {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectConcreteNoJoinWhere {}
impl std::hash::Hash for ProjectConcreteNoJoinWhere {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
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
    pub readiness: std::sync::Arc<
        crate::_project::aggregate_grouped_clause_facts::ProjectAggregateGroupedClauseReadiness,
    >,
    pub select_fact:
        std::sync::Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleSelectFact>,
    pub field: std::sync::Arc<crate::_project::model::ProjectRowField>,
}
impl PartialEq for ProjectNoJoinGroupedOutput {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectNoJoinGroupedOutput {}
impl std::hash::Hash for ProjectNoJoinGroupedOutput {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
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
    pub owner: std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
    pub scope: std::sync::Arc<pietto_semantic::semantic::window_input_analysis::WindowInputScope>,
    pub input_schema: std::sync::Arc<crate::_project::model::ProjectRowSchema>,
    pub let_scope: std::sync::Arc<crate::_project::let_scope_facts::ProjectRelationLetScopeFacts>,
    pub base_schema: std::sync::Arc<crate::_project::model::ProjectRowSchema>,
    pub targets: Vec<crate::py::ProjectRowFieldOrLetBindingOrSelectItem>,
}
impl PartialEq for ProjectNoJoinWindowInput {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectNoJoinWindowInput {}
impl std::hash::Hash for ProjectNoJoinWindowInput {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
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

/// py: `_project/project_final_outputs.py:840`
pub struct ProjectNoJoinHiddenWindowInputUse {
    pub context: std::sync::Arc<crate::_project::project_final_outputs::ProjectNoJoinWindowInput>,
    pub hidden: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::WindowExpr>,
    pub expression: pietto_ast::ast_nodes::Expr,
    pub role: crate::_project::window_semantics::WindowDependencyRole,
    pub global_ordinal: i64,
    pub role_ordinal: i64,
    pub binding: Option<
        std::sync::Arc<pietto_semantic::semantic::window_input_analysis::WindowInputBinding>,
    >,
    pub target: Option<crate::py::ProjectRowFieldOrLetBindingOrSelectItem>,
}
impl PartialEq for ProjectNoJoinHiddenWindowInputUse {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectNoJoinHiddenWindowInputUse {}
impl std::hash::Hash for ProjectNoJoinHiddenWindowInputUse {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectNoJoinHiddenWindowInputUse {
    /// py: line 840 (with the `__post_init__` of line 852)
    pub fn new(
        ast: &Ast,
        context: Arc<ProjectNoJoinWindowInput>,
        hidden: Id<WindowExpr>,
        expression: Expr,
        role: crate::_project::window_semantics::WindowDependencyRole,
        global_ordinal: i64,
        role_ordinal: i64,
        binding: Option<Arc<WindowInputBinding>>,
        target: Option<crate::py::ProjectRowFieldOrLetBindingOrSelectItem>,
    ) -> Arc<Self> {
        assert!(
            global_ordinal >= 0 && role_ordinal >= 0,
            "ValueError: Hidden window input use requires exact roots and ordinals."
        );
        if role == crate::_project::window_semantics::WindowDependencyRole::RelationInput {
            assert!(
                Expr::CallExpr(ast.get(hidden).call) == expression
                    && binding.is_none()
                    && target.is_none(),
                "ValueError: Hidden relation membership cannot invent a field binding."
            );
        } else if !matches!(expression, Expr::NameExpr(_) | Expr::DottedNameExpr(_)) {
            panic!("ValueError: Hidden field preparation requires a direct reference.");
        } else if let Some(binding) = &binding {
            let matches: Vec<_> = context
                .scope
                .bindings
                .iter()
                .zip(&context.targets)
                .filter(|(item, _)| Arc::ptr_eq(item, binding))
                .map(|(_, target)| target)
                .collect();
            assert!(
                matches.len() == 1 && target.as_ref().is_some_and(|target| target == matches[0]),
                "ValueError: Hidden binding requires its original Project correspondence."
            );
        } else {
            assert!(
                target.is_none(),
                "ValueError: An unresolved hidden input cannot have a Project target."
            );
        }
        Arc::new(Self {
            context,
            hidden,
            expression,
            role,
            global_ordinal,
            role_ordinal,
            binding,
            target,
        })
    }
}

/// py: `_project/project_final_outputs.py:896`
pub struct ProjectNoJoinHiddenWindowComputation {
    pub scope: std::sync::Arc<pietto_semantic::semantic::window_input_analysis::WindowInputScope>,
    pub expression: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::WindowExpr>,
    pub analysis: Option<crate::py::WindowComputationAnalysisOrAggregateWindowComputationEtc306895>,
    pub value_types: indexmap::IndexMap<
        pietto_ast::ast_nodes::Expr,
        std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
    >,
    pub diagnostics: Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>>,
    pub input_context:
        Option<std::sync::Arc<crate::_project::project_final_outputs::ProjectNoJoinWindowInput>>,
    pub input_uses: Option<
        Vec<
            std::sync::Arc<
                crate::_project::project_final_outputs::ProjectNoJoinHiddenWindowInputUse,
            >,
        >,
    >,
}
impl PartialEq for ProjectNoJoinHiddenWindowComputation {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectNoJoinHiddenWindowComputation {}
impl std::hash::Hash for ProjectNoJoinHiddenWindowComputation {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectNoJoinHiddenWindowComputation {
    /// py: line 896 (with the `__post_init__` of line 929); `construction`
    /// is the `InitVar` (context and uses).
    pub fn new(
        ast: &Ast,
        scope: Arc<WindowInputScope>,
        expression: Id<WindowExpr>,
        analysis: Option<crate::py::WindowComputationAnalysisOrAggregateWindowComputationEtc306895>,
        value_types: IndexMap<Expr, Arc<ValueType>>,
        diagnostics: Vec<Arc<Diagnostic>>,
        construction: Option<(
            Arc<ProjectNoJoinWindowInput>,
            Option<Vec<Arc<ProjectNoJoinHiddenWindowInputUse>>>,
        )>,
    ) -> Arc<Self> {
        use crate::py::WindowComputationAnalysisOrAggregateWindowComputationEtc306895 as Analysis;
        if ast.get(expression).use_kind != pietto_ast::ast_nodes::WindowUseKind::Inline {
            assert!(
                analysis.is_none() && value_types.is_empty() && diagnostics.is_empty(),
                "ValueError: Hidden named window rejection cannot invent a site."
            );
        } else {
            let concrete = match &analysis {
                None => panic!("ValueError: Hidden inline window requires a kernel result."),
                Some(Analysis::WindowComputationAnalysis(item)) => {
                    Some((item.expression, item.result.value_type.is_some()))
                }
                Some(Analysis::AggregateWindowComputation(item)) => {
                    Some((item.expression, item.result.value_type.is_some()))
                }
                Some(Analysis::WindowComputationUnsupported(_)) => None,
            };
            assert!(
                concrete.is_none_or(|(site, typed)| site == expression && typed),
                "ValueError: Concrete hidden window lost its exact result type."
            );
        }
        let (input_context, input_uses) = match construction {
            None => (None, None),
            Some((context, uses)) => {
                assert!(
                    Arc::ptr_eq(&context.scope, &scope)
                        && uses.as_ref().is_none_or(|uses| {
                            uses.iter().enumerate().all(|(index, item)| {
                                Arc::ptr_eq(&item.context, &context)
                                    && item.hidden == expression
                                    && usize::try_from(item.global_ordinal) == Ok(index)
                            })
                        }),
                    "ValueError: Hidden preparation must retain its original scope and use."
                );
                (Some(context), uses)
            }
        };
        Arc::new(Self {
            scope,
            expression,
            analysis,
            value_types,
            diagnostics,
            input_context,
            input_uses,
        })
    }
    /// py: line 985
    pub fn value_type(
        &self,
    ) -> Option<std::sync::Arc<pietto_semantic::semantic::model::ValueType>> {
        use crate::py::WindowComputationAnalysisOrAggregateWindowComputationEtc306895 as Analysis;
        match self.analysis.as_ref()? {
            Analysis::WindowComputationAnalysis(item) => item.result.value_type.clone(),
            Analysis::AggregateWindowComputation(item) => item.result.value_type.clone(),
            Analysis::WindowComputationUnsupported(_) => None,
        }
    }
}

/// py: `_project/project_final_outputs.py:993`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ProjectNoJoinQualifyCandidate {
    WindowInputBinding(
        std::sync::Arc<pietto_semantic::semantic::window_input_analysis::WindowInputBinding>,
    ),
    ProjectModuleWindowOutputFact(
        std::sync::Arc<
            crate::_project::module_semantic_fact_preservation::ProjectModuleWindowOutputFact,
        >,
    ),
    /// A computed SELECT output, which has no value before the projection.
    SelectItem(Id<pietto_ast::ast_nodes::SelectItem>),
}

/// py: `_project/project_final_outputs.py:997`
#[derive(Debug)]
pub struct ProjectNoJoinQualifyReferenceResolution {
    pub owner: std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
    pub scope: std::sync::Arc<pietto_semantic::semantic::window_input_analysis::WindowInputScope>,
    pub selected_windows: Vec<
        std::sync::Arc<
            crate::_project::module_semantic_fact_preservation::ProjectModuleWindowOutputFact,
        >,
    >,
    pub expression: crate::py::NameExprOrDottedNameExpr,
    pub candidates: Vec<crate::_project::project_final_outputs::ProjectNoJoinQualifyCandidate>,
    pub status:
        crate::_project::module_semantic_fact_preservation::ProjectModuleCandidateBucketStatus,
    pub target: Option<crate::_project::project_final_outputs::ProjectNoJoinQualifyCandidate>,
}
impl PartialEq for ProjectNoJoinQualifyReferenceResolution {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectNoJoinQualifyReferenceResolution {}
impl std::hash::Hash for ProjectNoJoinQualifyReferenceResolution {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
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

/// py: `_project/project_final_outputs.py:1060`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectNoJoinQualifyKind {
    /// `ABSENT`
    Absent,
    /// `AUTHORED_QUALIFY`
    AuthoredQualify,
}
impl ProjectNoJoinQualifyKind {
    pub const ALL: &'static [Self] = &[Self::Absent, Self::AuthoredQualify];
    pub fn value(self) -> &'static str {
        match self {
            Self::Absent => "absent",
            Self::AuthoredQualify => "authored_qualify",
        }
    }
}
impl PartialOrd for ProjectNoJoinQualifyKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectNoJoinQualifyKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_final_outputs.py:1066`
pub struct ProjectNoJoinQualify {
    pub owner: std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
    pub kind: crate::_project::project_final_outputs::ProjectNoJoinQualifyKind,
    pub mode: crate::_project::project_joined_aggregation::ProjectJoinedAggregationMode,
    pub scope: std::sync::Arc<pietto_semantic::semantic::window_input_analysis::WindowInputScope>,
    pub selected_windows: Vec<
        std::sync::Arc<
            crate::_project::module_semantic_fact_preservation::ProjectModuleWindowOutputFact,
        >,
    >,
    pub clause: Option<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::QualifyClause>>,
    pub references: Vec<
        std::sync::Arc<
            crate::_project::project_final_outputs::ProjectNoJoinQualifyReferenceResolution,
        >,
    >,
    pub hidden_attempts: Vec<
        std::sync::Arc<
            crate::_project::project_final_outputs::ProjectNoJoinHiddenWindowComputation,
        >,
    >,
    pub predicate: Option<
        std::sync::Arc<crate::_project::project_joined_qualify::_ProjectQualifyPredicateAnalysis>,
    >,
    pub input_context:
        Option<std::sync::Arc<crate::_project::project_final_outputs::ProjectNoJoinWindowInput>>,
}
impl PartialEq for ProjectNoJoinQualify {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectNoJoinQualify {}
impl std::hash::Hash for ProjectNoJoinQualify {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectNoJoinQualify {
    /// py: line 1066 (with the `__post_init__` of line 1093); `construction`
    /// is the `InitVar`.
    pub fn new(
        ast: &Ast,
        owner: Arc<ProjectDeclarationOccurrence>,
        kind: ProjectNoJoinQualifyKind,
        mode: ProjectJoinedAggregationMode,
        scope: Arc<WindowInputScope>,
        selected_windows: Vec<
            Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleWindowOutputFact>,
        >,
        clause: Option<Id<pietto_ast::ast_nodes::QualifyClause>>,
        references: Vec<Arc<ProjectNoJoinQualifyReferenceResolution>>,
        hidden_attempts: Vec<Arc<ProjectNoJoinHiddenWindowComputation>>,
        predicate: Option<
            Arc<crate::_project::project_joined_qualify::_ProjectQualifyPredicateAnalysis>,
        >,
        construction: Option<Arc<ProjectNoJoinWindowInput>>,
    ) -> Arc<Self> {
        use crate::_project::project_joined_qualify::_QualifyOperand as Operand;
        use pietto_semantic::semantic::window_input_analysis::WindowInputScopeKind;
        if let Some(context) = &construction {
            assert!(
                Arc::ptr_eq(&context.owner, &owner) && Arc::ptr_eq(&context.scope, &scope),
                "ValueError: QUALIFY input correspondence requires its original scope."
            );
        }
        let qualify_clause = *derived!(ast, &_derived_definition(&owner), qualify_clause);
        let expected_scope_kind = if mode == ProjectJoinedAggregationMode::Absent {
            WindowInputScopeKind::Row
        } else {
            WindowInputScopeKind::GroupedResult
        };
        assert!(
            scope.kind == expected_scope_kind
                && !(mode == ProjectJoinedAggregationMode::Global && !selected_windows.is_empty()),
            "ValueError: No-JOIN QUALIFY scope must match its exact stage mode."
        );
        let result = Arc::new(Self {
            owner,
            kind,
            mode,
            scope,
            selected_windows,
            clause,
            references,
            hidden_attempts,
            predicate,
            input_context: construction,
        });
        if kind == ProjectNoJoinQualifyKind::Absent {
            assert!(
                qualify_clause.is_none()
                    && result.clause.is_none()
                    && result.references.is_empty()
                    && result.hidden_attempts.is_empty()
                    && result.predicate.is_none(),
                "ValueError: Absent no-JOIN QUALIFY cannot manufacture evidence."
            );
            return result;
        }
        let clause = result
            .clause
            .filter(|clause| Some(*clause) == qualify_clause)
            .filter(|clause| {
                result
                    .predicate
                    .as_ref()
                    .is_some_and(|predicate| predicate.clause == *clause)
            })
            .expect("ValueError: Authored no-JOIN QUALIFY requires the shared kernel.");
        let operands = crate::_project::project_joined_qualify::_qualify_operands(
            ast,
            ast.get(clause).expression,
        );
        let reference_operands: Vec<Expr> = operands
            .iter()
            .filter_map(|operand| match *operand {
                Operand::NameExpr(id) => Some(Expr::NameExpr(id)),
                Operand::DottedNameExpr(id) => Some(Expr::DottedNameExpr(id)),
                _ => None,
            })
            .collect();
        let hidden_operands: Vec<Id<WindowExpr>> = operands
            .iter()
            .filter_map(|operand| match *operand {
                Operand::WindowExpr(id) => Some(id),
                _ => None,
            })
            .collect();
        assert!(
            result.references.len() == reference_operands.len()
                && result.references.iter().zip(&reference_operands).all(
                    |(resolution, expression)| {
                        crate::_project::project_scalar_references::_name_expr(
                            &resolution.expression,
                        ) == *expression
                            && Arc::ptr_eq(&resolution.owner, &result.owner)
                            && Arc::ptr_eq(&resolution.scope, &result.scope)
                            && _same_objects(&resolution.selected_windows, &result.selected_windows)
                    }
                ),
            "ValueError: No-JOIN QUALIFY references lost source order."
        );
        assert!(
            result.hidden_attempts.len() == hidden_operands.len()
                && result.hidden_attempts.iter().zip(&hidden_operands).all(
                    |(attempt, expression)| {
                        attempt.expression == *expression
                            && Arc::ptr_eq(&attempt.scope, &result.scope)
                    }
                ),
            "ValueError: No-JOIN hidden windows lost source order."
        );
        _validate_no_join_qualify_predicate(ast, &result);
        result
    }
    /// py: line 1176
    pub fn concrete(&self) -> bool {
        self.predicate
            .as_ref()
            .is_none_or(|predicate| predicate.reason.is_none())
    }
}

/// py: `_project/project_final_outputs.py:1180`
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectCompletedOutputSource {
    ProjectConcreteJoinedNamespaceExpression(
        std::sync::Arc<
            crate::_project::project_scalar_namespaces::ProjectConcreteJoinedNamespaceExpression,
        >,
    ),
    ProjectJoinedStageOutputOccurrence(
        std::sync::Arc<
            crate::_project::project_joined_aggregation::ProjectJoinedStageOutputOccurrence,
        >,
    ),
    ProjectSelectedWindowResultBinding(
        std::sync::Arc<crate::_project::project_joined_windows::ProjectSelectedWindowResultBinding>,
    ),
    ProjectNoJoinScalarExpression(
        std::sync::Arc<crate::_project::project_final_outputs::ProjectNoJoinScalarExpression>,
    ),
    ProjectNoJoinGroupedOutput(
        std::sync::Arc<crate::_project::project_final_outputs::ProjectNoJoinGroupedOutput>,
    ),
    ProjectModuleWindowOutputFact(
        std::sync::Arc<
            crate::_project::module_semantic_fact_preservation::ProjectModuleWindowOutputFact,
        >,
    ),
    ProjectModuleCollectReadFact(
        std::sync::Arc<
            crate::_project::module_semantic_fact_preservation::ProjectModuleCollectReadFact,
        >,
    ),
    ProjectModuleNestedCarryFact(
        std::sync::Arc<
            crate::_project::module_semantic_fact_preservation::ProjectModuleNestedCarryFact,
        >,
    ),
}

/// py: `_project/project_final_outputs.py:1193`
pub struct ProjectCompletedOutputField {
    pub owner: std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
    pub select_fact:
        std::sync::Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleSelectFact>,
    pub selected_output_ordinal: i64,
    pub item: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SelectItem>,
    pub output_name: String,
    pub identity: std::sync::Arc<crate::_project::model::ProjectModuleRowFieldIdentity>,
    pub source: crate::_project::project_final_outputs::ProjectCompletedOutputSource,
    pub type_sources:
        Vec<std::sync::Arc<crate::_project::project_row_equivalence::ProjectRowEquivalenceField>>,
    pub field: std::sync::Arc<crate::_project::model::ProjectRowField>,
    pub result_role: crate::_project::model::ProjectRowResultRole,
}
impl PartialEq for ProjectCompletedOutputField {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectCompletedOutputField {}
impl std::hash::Hash for ProjectCompletedOutputField {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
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

/// py: `_project/project_final_outputs.py:1273`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectRelationOrderDirection {
    /// `ASC`
    Asc,
    /// `DESC`
    Desc,
}
impl ProjectRelationOrderDirection {
    pub const ALL: &'static [Self] = &[Self::Asc, Self::Desc];
    pub fn value(self) -> &'static str {
        match self {
            Self::Asc => "asc",
            Self::Desc => "desc",
        }
    }
}
impl PartialOrd for ProjectRelationOrderDirection {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectRelationOrderDirection {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_final_outputs.py:1278`
#[derive(Clone, PartialEq, Eq)]
pub enum ProjectRelationOrderSource {
    ProjectModuleSelectFact(
        std::sync::Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleSelectFact>,
    ),
    ProjectConcreteJoinedNamespaceExpression(
        std::sync::Arc<
            crate::_project::project_scalar_namespaces::ProjectConcreteJoinedNamespaceExpression,
        >,
    ),
    ProjectJoinedWindowInputBinding(
        std::sync::Arc<crate::_project::project_joined_windows::ProjectJoinedWindowInputBinding>,
    ),
    ProjectSelectedWindowResultBinding(
        std::sync::Arc<crate::_project::project_joined_windows::ProjectSelectedWindowResultBinding>,
    ),
    ProjectNoJoinScalarExpression(
        std::sync::Arc<crate::_project::project_final_outputs::ProjectNoJoinScalarExpression>,
    ),
    ProjectModuleClauseDependencyFact(
        std::sync::Arc<
            crate::_project::module_semantic_fact_preservation::ProjectModuleClauseDependencyFact,
        >,
    ),
    ProjectModuleWindowOutputFact(
        std::sync::Arc<
            crate::_project::module_semantic_fact_preservation::ProjectModuleWindowOutputFact,
        >,
    ),
}

/// py: `_project/project_final_outputs.py:1289`
pub struct ProjectRelationOrderItem {
    pub owner: std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
    pub clause: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::OrderByClause>,
    pub source_ordinal: i64,
    pub item: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::OrderItem>,
    pub expression: pietto_ast::ast_nodes::Expr,
    pub direction: crate::_project::project_final_outputs::ProjectRelationOrderDirection,
    pub value_type: std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
    pub source: crate::_project::project_final_outputs::ProjectRelationOrderSource,
}
impl PartialEq for ProjectRelationOrderItem {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectRelationOrderItem {}
impl std::hash::Hash for ProjectRelationOrderItem {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectRelationOrderItem {
    /// py: line 1289 (with the `__post_init__` of line 1309)
    pub fn new(
        ast: &Ast,
        owner: Arc<ProjectDeclarationOccurrence>,
        clause: Id<pietto_ast::ast_nodes::OrderByClause>,
        source_ordinal: i64,
        item: Id<pietto_ast::ast_nodes::OrderItem>,
        expression: Expr,
        direction: ProjectRelationOrderDirection,
        value_type: Arc<ValueType>,
        source: ProjectRelationOrderSource,
    ) -> Arc<Self> {
        let authored = ast.get(item);
        let expected = match authored.direction.as_deref() {
            None | Some("asc") => ProjectRelationOrderDirection::Asc,
            Some("desc") => ProjectRelationOrderDirection::Desc,
            Some(other) => {
                panic!("ValueError: '{other}' is not a valid ProjectRelationOrderDirection")
            }
        };
        assert!(
            *derived!(ast, &_derived_definition(&owner), order_by_clause) == Some(clause)
                && usize::try_from(source_ordinal).is_ok_and(|ordinal| ast
                    .get(clause)
                    .items
                    .get(ordinal)
                    == Some(&item))
                && authored.expression == expression
                && direction == expected
                && value_type.kind == ValueTypeKind::Known,
            "ValueError: Relation order item lost exact source/type authority."
        );
        let result = Arc::new(Self {
            owner,
            clause,
            source_ordinal,
            item,
            expression,
            direction,
            value_type,
            source,
        });
        _validate_relation_order_source(ast, &result);
        result
    }
}

/// py: `_project/project_final_outputs.py:1342`
pub struct ProjectRelationOrderInput {
    pub item: std::sync::Arc<crate::_project::project_final_outputs::ProjectRelationOrderItem>,
    pub expression: pietto_ast::ast_nodes::Expr,
    pub position: i64,
    pub resolution:
        crate::py::ProjectModuleExpressionReferenceFactOrProjectScalarReferenceResolutionEtc47d45b,
    pub target: ProjectRetainedTarget,
    pub determination_target: ProjectRetainedTarget,
    pub value_type: std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
}
impl PartialEq for ProjectRelationOrderInput {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectRelationOrderInput {}
impl std::hash::Hash for ProjectRelationOrderInput {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_final_outputs.py:1363`
pub struct ProjectRelationOrdering {
    pub owner: std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
    pub clause: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::OrderByClause>,
    pub items:
        Vec<std::sync::Arc<crate::_project::project_final_outputs::ProjectRelationOrderItem>>,
    pub inputs: Option<
        Vec<Vec<std::sync::Arc<crate::_project::project_final_outputs::ProjectRelationOrderInput>>>,
    >,
}
impl PartialEq for ProjectRelationOrdering {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectRelationOrdering {}
impl std::hash::Hash for ProjectRelationOrdering {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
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

/// py: `_project/project_final_outputs.py:1419`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectRelationOrderingNonConcreteReason {
    /// `EXPRESSION_NON_CONCRETE`
    ExpressionNonConcrete,
    /// `GROUPED_ORDER_UNSUPPORTED`
    GroupedOrderUnsupported,
    /// `GLOBAL_ORDER_UNSUPPORTED`
    GlobalOrderUnsupported,
    /// `DISTINCT_ORDER_NOT_DETERMINED`
    DistinctOrderNotDetermined,
    /// `KEY_UNRESOLVED`
    KeyUnresolved,
}
impl ProjectRelationOrderingNonConcreteReason {
    pub const ALL: &'static [Self] = &[
        Self::ExpressionNonConcrete,
        Self::GroupedOrderUnsupported,
        Self::GlobalOrderUnsupported,
        Self::DistinctOrderNotDetermined,
        Self::KeyUnresolved,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::ExpressionNonConcrete => "expression_non_concrete",
            Self::GroupedOrderUnsupported => "grouped_order_unsupported",
            Self::GlobalOrderUnsupported => "global_order_unsupported",
            Self::DistinctOrderNotDetermined => "distinct_order_not_determined",
            Self::KeyUnresolved => "key_unresolved",
        }
    }
}
impl PartialOrd for ProjectRelationOrderingNonConcreteReason {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectRelationOrderingNonConcreteReason {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_final_outputs.py:1437`
#[derive(Debug)]
pub struct ProjectNonConcreteRelationOrdering {
    pub owner: std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
    pub clause: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::OrderByClause>,
    pub reason: crate::_project::project_final_outputs::ProjectRelationOrderingNonConcreteReason,
    pub blocker: ProjectRelationOrderingBlocker,
    pub diagnostics: Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>>,
}
impl PartialEq for ProjectNonConcreteRelationOrdering {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectNonConcreteRelationOrdering {}
impl std::hash::Hash for ProjectNonConcreteRelationOrdering {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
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
    ProjectRelationOrdering(
        std::sync::Arc<crate::_project::project_final_outputs::ProjectRelationOrdering>,
    ),
    ProjectNonConcreteRelationOrdering(
        std::sync::Arc<crate::_project::project_final_outputs::ProjectNonConcreteRelationOrdering>,
    ),
    None,
}

/// py: `_project/project_final_outputs.py:1478`
#[derive(Debug)]
pub struct ProjectRelationLimit {
    pub owner: std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
    pub clause: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::LimitClause>,
    pub operand: pietto_semantic::py::LiteralExprOrParameterRefExpr,
    /// None for a header parameter, whose bound is the largest LIMIT.
    pub value: Option<i64>,
    pub row_count_upper_bound: i64,
}
impl PartialEq for ProjectRelationLimit {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectRelationLimit {}
impl std::hash::Hash for ProjectRelationLimit {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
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
    pub owner: std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
    pub clause: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::LimitClause>,
    pub diagnostics: Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>>,
}
impl PartialEq for ProjectNonConcreteRelationLimit {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectNonConcreteRelationLimit {}
impl std::hash::Hash for ProjectNonConcreteRelationLimit {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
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
    ProjectRelationLimit(
        std::sync::Arc<crate::_project::project_final_outputs::ProjectRelationLimit>,
    ),
    ProjectNonConcreteRelationLimit(
        std::sync::Arc<crate::_project::project_final_outputs::ProjectNonConcreteRelationLimit>,
    ),
    None,
}

/// py: `_project/project_final_outputs.py:1532`
pub struct ProjectNoJoinReplayRoot {
    pub owner: std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
    pub base_entry: crate::_project::project_completion::ProjectEffectiveOutputEntry,
    pub upstream_entry: crate::_project::project_final_outputs::ProjectConcreteEffectiveOutputEntry,
    pub semantic_facts: std::sync::Arc<
        crate::_project::module_semantic_fact_preservation::ProjectModuleRelationSemanticFacts,
    >,
    pub blocker: Option<ProjectCompletionBlocker>,
}
impl PartialEq for ProjectNoJoinReplayRoot {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectNoJoinReplayRoot {}
impl std::hash::Hash for ProjectNoJoinReplayRoot {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectNoJoinReplayRoot {
    /// py: line 1532 (with the `__post_init__` of line 1557)
    pub fn new(
        ast: &Ast,
        owner: Arc<ProjectDeclarationOccurrence>,
        base_entry: ProjectEffectiveOutputEntry,
        upstream_entry: ProjectConcreteEffectiveOutputEntry,
        semantic_facts: Arc<
            crate::_project::module_semantic_fact_preservation::ProjectModuleRelationSemanticFacts,
        >,
        blocker: Option<ProjectCompletionBlocker>,
    ) -> Arc<Self> {
        use crate::py::ProjectResolvedModuleRelationReferenceOrProjectRelationBindingOccurrenceEtc16094c as Evidence;
        assert!(
            derived!(ast, &_derived_definition(&owner), join_clauses).is_empty(),
            "ValueError: No-JOIN replay root cannot reopen authored JOIN."
        );
        let dependencies = base_entry.dependencies();
        let valid = Arc::ptr_eq(&base_entry.owner(), &owner)
            && Arc::ptr_eq(&semantic_facts.owner, &owner)
            && match (&semantic_facts.resolution, &dependencies[..]) {
                (Some(resolution), [dependency]) => {
                    matches!(&dependency.evidence,
                        Evidence::ProjectResolvedModuleRelationReference(evidence)
                            if Arc::ptr_eq(evidence, resolution))
                        && Arc::ptr_eq(&dependency.target, &upstream_entry.owner())
                }
                _ => false,
            };
        assert!(
            valid,
            "ValueError: No-JOIN replay root requires exact retained authority."
        );
        Arc::new(Self {
            owner,
            base_entry,
            upstream_entry,
            semantic_facts,
            blocker,
        })
    }
}

/// py: `_project/project_final_outputs.py:1584`
pub struct ProjectConcreteNoJoinReplay {
    pub owner: std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
    pub replay_root: std::sync::Arc<crate::_project::project_final_outputs::ProjectNoJoinReplayRoot>,
    pub base_entry: crate::_project::project_completion::ProjectEffectiveOutputEntry,
    pub upstream_entry: crate::_project::project_final_outputs::ProjectConcreteEffectiveOutputEntry,
    pub semantic_facts: std::sync::Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleRelationSemanticFacts>,
    pub input_schema: std::sync::Arc<crate::_project::model::ProjectRowSchema>,
    pub let_scope: std::sync::Arc<crate::_project::let_scope_facts::ProjectRelationLetScopeFacts>,
    pub r#where: std::sync::Arc<crate::_project::project_final_outputs::ProjectConcreteNoJoinWhere>,
    pub mode: crate::_project::project_joined_aggregation::ProjectJoinedAggregationMode,
    pub aggregate_readiness: Option<std::sync::Arc<crate::_project::aggregate_grouped_clause_facts::ProjectAggregateGroupedClauseReadiness>>,
    pub base_state: std::sync::Arc<crate::_project::model::ProjectRelationRowSchemaState>,
    pub window_state: std::sync::Arc<crate::_project::model::ProjectRelationRowSchemaState>,
    pub window_outputs: Vec<std::sync::Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleWindowOutputFact>>,
    pub window_scope: std::sync::Arc<pietto_semantic::semantic::window_input_analysis::WindowInputScope>,
    pub clause_dependencies: Vec<std::sync::Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleClauseDependencyFact>>,
    pub qualify: std::sync::Arc<crate::_project::project_final_outputs::ProjectNoJoinQualify>,
    pub predicate_expressions: Vec<std::sync::Arc<crate::_project::project_relationship_predicates::ProjectRelationshipPredicateExpression>>,
}
impl PartialEq for ProjectConcreteNoJoinReplay {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectConcreteNoJoinReplay {}
impl std::hash::Hash for ProjectConcreteNoJoinReplay {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectConcreteNoJoinReplay {
    /// py: line 1584 (with the `__post_init__` of line 1629)
    pub fn new(ast: &Ast, replay: Self) -> Arc<Self> {
        use crate::_project::model::ProjectRelationRowSchemaStatus as Status;
        let definition = _derived_definition(&replay.owner);
        let let_clause = *derived!(ast, &definition, let_clause);
        let bindings: &[Id<pietto_ast::ast_nodes::LetBinding>] = match let_clause {
            Some(clause) => &ast.get(clause).bindings,
            None => &[],
        };
        let where_clause = *derived!(ast, &definition, where_clause);
        let contexts: Vec<(pietto_ast::ast_nodes::NodeId, Expr)> = bindings
            .iter()
            .map(|binding| (binding.raw(), ast.get(*binding).expression))
            .chain(where_clause.map(|clause| (clause.raw(), ast.get(clause).expression)))
            .chain(
                derived!(ast, &definition, select_items)
                    .iter()
                    .map(|item| (item.raw(), ast.get(*item).expression)),
            )
            .collect();
        let predicates = &replay.predicate_expressions;
        assert!(
            predicates.is_empty()
                || (predicates.len() == contexts.len()
                    && predicates
                        .iter()
                        .zip(&contexts)
                        .all(|(record, (context, expression))| {
                            Arc::ptr_eq(&record.owner, &replay.owner)
                                && record.context == *context
                                && record.authored == *expression
                        })),
            "ValueError: No-JOIN predicate inventory requires complete exact clause ownership."
        );
        let root = &replay.replay_root;
        let valid = Arc::ptr_eq(&root.owner, &replay.owner)
            && root.base_entry == replay.base_entry
            && root.upstream_entry == replay.upstream_entry
            && Arc::ptr_eq(&root.semantic_facts, &replay.semantic_facts)
            && root.blocker.is_none()
            && Arc::ptr_eq(&_entry_schema(&replay.upstream_entry), &replay.input_schema)
            && !replay.input_schema.is_unknown
            && matches!(
                replay.let_scope.status,
                crate::_project::let_scope_facts::ProjectLetScopeFactsStatus::Absent
                    | crate::_project::let_scope_facts::ProjectLetScopeFactsStatus::Concrete
            )
            && Arc::ptr_eq(&replay.r#where.owner, &replay.owner)
            && replay.base_state.status == Status::Concrete
            && replay.window_state.status == Status::Concrete
            && Arc::ptr_eq(&replay.qualify.owner, &replay.owner)
            && replay.qualify.mode == replay.mode
            && Arc::ptr_eq(&replay.qualify.scope, &replay.window_scope)
            && _same_objects(&replay.qualify.selected_windows, &replay.window_outputs)
            && replay.qualify.concrete();
        assert!(
            valid,
            "ValueError: Concrete no-JOIN replay requires every closed stage."
        );
        let normalized: Vec<Expr> = if predicates.is_empty() {
            bindings
                .iter()
                .map(|binding| ast.get(*binding).expression)
                .collect()
        } else {
            predicates[..bindings.len()]
                .iter()
                .map(|record| record.expression)
                .collect()
        };
        let let_scope = &replay.let_scope;
        let let_definition = let_scope.definition.as_ref().map(|item| match *item {
            crate::_project::let_scope_facts::_DerivedRelation::TableDef(id) => {
                _DerivedRelation::TableDef(id)
            }
            crate::_project::let_scope_facts::_DerivedRelation::QueryDef(id) => {
                _DerivedRelation::QueryDef(id)
            }
        });
        let valid = let_definition.as_ref() == Some(&definition)
            && let_scope.clause == let_clause
            && let_scope
                .input_schema
                .as_ref()
                .is_some_and(|schema| Arc::ptr_eq(schema, &replay.input_schema))
            && let_scope.bindings == bindings
            && let_scope
                .binding_expressions
                .keys()
                .eq(bindings.iter().map(|binding| &ast.get(*binding).name))
            && bindings
                .iter()
                .zip(&normalized)
                .all(|(binding, expression)| {
                    let_scope.binding_expressions.get(&ast.get(*binding).name) == Some(expression)
                });
        assert!(
            valid,
            "ValueError: No-JOIN replay requires complete exact LET normalization."
        );
        let expected_windows: Vec<_> = derived!(ast, &definition, select_items)
            .iter()
            .filter(|item| matches!(ast.get(**item).expression, Expr::WindowExpr(_)))
            .collect();
        assert!(
            replay.window_outputs.len() == expected_windows.len()
                && replay.window_outputs.iter().zip(&expected_windows).all(|(output, item)| {
                    Arc::ptr_eq(&output.owner, &replay.owner)
                        && output.item == **item
                        && output.status
                            == crate::_project::module_semantic_fact_preservation::ProjectModuleCandidateBucketStatus::Concrete
                }),
            "ValueError: No-JOIN replay windows must be complete and concrete."
        );
        assert!(
            replay
                .clause_dependencies
                .iter()
                .all(|item| Arc::ptr_eq(&item.owner, &replay.owner)),
            "ValueError: No-JOIN replay clause facts require the exact owner."
        );
        match &replay.aggregate_readiness {
            None => {}
            Some(_) if replay.mode == ProjectJoinedAggregationMode::Absent => {
                panic!("ValueError: Absent aggregation cannot retain grouped readiness.")
            }
            Some(readiness) => assert!(
                readiness.definition == _table_or_query(&definition)
                    && Arc::ptr_eq(&readiness.finalization.state, &replay.base_state),
                "ValueError: Aggregate replay requires exact current readiness."
            ),
        }
        assert!(
            replay.mode == ProjectJoinedAggregationMode::Absent
                || replay.aggregate_readiness.is_some(),
            "ValueError: Aggregate replay requires exact current readiness."
        );
        Arc::new(replay)
    }
}

/// py: `_project/project_final_outputs.py:1755`
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectFinalOutputRoot {
    ProjectConcreteJoinedQualify(
        std::sync::Arc<crate::_project::project_joined_qualify::ProjectConcreteJoinedQualify>,
    ),
    ProjectConcreteNoJoinReplay(
        std::sync::Arc<crate::_project::project_final_outputs::ProjectConcreteNoJoinReplay>,
    ),
}

/// py: `_project/project_final_outputs.py:1759`
pub struct ProjectCompletedEffectiveOutput {
    pub owner: std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
    pub base_entry: crate::_project::project_completion::ProjectEffectiveOutputEntry,
    pub root: crate::_project::project_final_outputs::ProjectFinalOutputRoot,
    pub fields:
        Vec<std::sync::Arc<crate::_project::project_final_outputs::ProjectCompletedOutputField>>,
    pub schema: std::sync::Arc<crate::_project::model::ProjectRowSchema>,
    pub row_domain:
        std::sync::Arc<crate::_project::project_final_outputs::ProjectCompletedRowDomain>,
    pub ordering:
        Option<std::sync::Arc<crate::_project::project_final_outputs::ProjectRelationOrdering>>,
    pub limit: Option<std::sync::Arc<crate::_project::project_final_outputs::ProjectRelationLimit>>,
    pub dependencies:
        Vec<std::sync::Arc<crate::_project::project_completion::ProjectCompletionDependency>>,
}
impl PartialEq for ProjectCompletedEffectiveOutput {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectCompletedEffectiveOutput {}
impl std::hash::Hash for ProjectCompletedEffectiveOutput {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectCompletedEffectiveOutput {
    /// py: line 1759 (with the `__post_init__` of line 1780)
    pub fn new(ast: &Ast, output: Self) -> Arc<Self> {
        let definition = _derived_definition(&output.owner);
        assert!(
            Arc::ptr_eq(&output.base_entry.owner(), &output.owner)
                && !output.schema.is_unknown
                && _same_objects(&output.dependencies, &output.base_entry.dependencies()),
            "ValueError: Completed effective output requires exact base authority."
        );
        let items = derived!(ast, &definition, select_items);
        assert!(
            output.fields.len() == items.len()
                && output
                    .fields
                    .iter()
                    .zip(items)
                    .enumerate()
                    .all(|(ordinal, (field, item))| {
                        Arc::ptr_eq(&field.owner, &output.owner)
                            && usize::try_from(field.selected_output_ordinal) == Ok(ordinal)
                            && field.item == *item
                    }),
            "ValueError: Completed effective output must cover every select once."
        );
        assert!(
            output
                .schema
                .fields
                .keys()
                .eq(output.fields.iter().map(|field| &field.output_name))
                && output.fields.iter().all(|field| {
                    output
                        .schema
                        .fields
                        .get(&field.output_name)
                        .is_some_and(|member| Arc::ptr_eq(member, &field.field))
                }),
            "ValueError: Final schema must project the exact ordered field tuple."
        );
        assert!(
            derived!(ast, &definition, order_by_clause).is_none() == output.ordering.is_none()
                && output
                    .ordering
                    .as_ref()
                    .is_none_or(|ordering| Arc::ptr_eq(&ordering.owner, &output.owner)),
            "ValueError: Final relation ordering must match exact authorship."
        );
        assert!(
            _limit_clause(ast, &definition).is_none() == output.limit.is_none()
                && output
                    .limit
                    .as_ref()
                    .is_none_or(|limit| Arc::ptr_eq(&limit.owner, &output.owner)),
            "ValueError: Final relation limit must match exact authorship."
        );
        let output = Arc::new(output);
        _validate_completed_output_root(ast, &output);
        output
    }
}

/// py: `_project/project_final_outputs.py:1828`: a canonical non-SELECT field
/// with complete positional operand provenance.
pub struct ProjectCompletedSetOutputField {
    pub root: std::sync::Arc<crate::_project::project_set_operations::ProjectSetOperation>,
    pub source: std::sync::Arc<crate::_project::project_set_operations::ProjectSetColumn>,
    pub output_position: i64,
    pub owner: std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
    pub output_name: String,
    pub identity: std::sync::Arc<crate::_project::model::ProjectModuleRowFieldIdentity>,
    pub field: std::sync::Arc<crate::_project::model::ProjectRowField>,
}
impl PartialEq for ProjectCompletedSetOutputField {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectCompletedSetOutputField {}
impl std::hash::Hash for ProjectCompletedSetOutputField {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectCompletedSetOutputField {
    /// py: line 1828 (with the `__post_init__` of line 1839)
    pub fn new(
        root: Arc<crate::_project::project_set_operations::ProjectSetOperation>,
        source: Arc<crate::_project::project_set_operations::ProjectSetColumn>,
        output_position: i64,
    ) -> Arc<Self> {
        #[cfg(feature = "forge-counters")]
        pietto_semantic::forge_counters::hit("ProjectCompletedSetOutputField.__post_init__");
        assert!(
            usize::try_from(output_position).is_ok_and(|position| root
                .columns
                .get(position)
                .is_some_and(|column| Arc::ptr_eq(column, &source))),
            "ValueError: Set field requires its exact operation column."
        );
        let crate::py::ProjectCompletedOutputFieldOrProjectRowEquivalenceInput::ProjectRowEquivalenceInput(first) =
            &source.inputs[0].selected
        else {
            panic!("TypeError: Set label requires the first completed operand field.");
        };
        let owner = Arc::clone(&root.owner);
        let output_name = first.identity.name.clone();
        let identity = _completed_field_identity(&owner, output_position, &output_name);
        let field = Arc::new(crate::_project::model::ProjectRowField {
            name: output_name.clone(),
            resolved_type: Arc::clone(&source.resolved_type),
            nullability: source.nullability,
            field_def: None,
            provenance: None,
            result_role: crate::_project::model::ProjectRowResultRole::OrdinaryRowValue,
        });
        Arc::new(Self {
            root,
            source,
            output_position,
            owner,
            output_name,
            identity,
            field,
        })
    }
    /// py: line 1870
    pub fn type_sources(
        &self,
    ) -> Vec<std::sync::Arc<crate::_project::project_row_equivalence::ProjectRowEquivalenceField>>
    {
        self.source.inputs.clone()
    }
}

/// py: `_project/project_final_outputs.py:1875`
pub struct ProjectSetFullRowUniqueness {
    /// Weak: the set output owns this witness (Python's reference cycle).
    pub output: std::sync::Weak<crate::_project::project_final_outputs::ProjectCompletedSetOutput>,
    pub nulls_equal: bool,
}
impl PartialEq for ProjectSetFullRowUniqueness {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSetFullRowUniqueness {}
impl std::hash::Hash for ProjectSetFullRowUniqueness {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectSetFullRowUniqueness {
    /// py: line 1874 (with the `__post_init__` of line 1879); `root` is the
    /// output's root (the output is still being built).
    pub fn new(
        output: std::sync::Weak<ProjectCompletedSetOutput>,
        root: &crate::_project::project_set_operations::ProjectSetOperation,
    ) -> Arc<Self> {
        assert!(
            root.full_row_unique && root.requires_equivalence,
            "ValueError: Set uniqueness requires an exact DISTINCT set operator."
        );
        Arc::new(Self {
            output,
            nulls_equal: true,
        })
    }
    /// `self.output` (alive while the set output is).
    pub fn output(&self) -> Arc<ProjectCompletedSetOutput> {
        self.output
            .upgrade()
            .expect("a set uniqueness witness outlived its output")
    }
    /// py: line 1887
    pub fn fields(
        &self,
    ) -> Vec<std::sync::Arc<crate::_project::project_final_outputs::ProjectCompletedSetOutputField>>
    {
        self.output().fields.clone()
    }
}

/// py: `_project/project_final_outputs.py:1892`: the non-SELECT variant in the
/// canonical effective-output ledger.
pub struct ProjectCompletedSetOutput {
    pub root: std::sync::Arc<crate::_project::project_set_operations::ProjectSetOperation>,
    pub fields:
        Vec<std::sync::Arc<crate::_project::project_final_outputs::ProjectCompletedSetOutputField>>,
    pub schema: std::sync::Arc<crate::_project::model::ProjectRowSchema>,
    pub row_domain:
        std::sync::Arc<crate::_project::project_final_outputs::ProjectCompletedRowDomain>,
    pub uniqueness:
        Option<std::sync::Arc<crate::_project::project_final_outputs::ProjectSetFullRowUniqueness>>,
    pub ordering: (),
    pub limit: (),
}
impl PartialEq for ProjectCompletedSetOutput {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectCompletedSetOutput {}
impl std::hash::Hash for ProjectCompletedSetOutput {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectCompletedSetOutput {
    /// py: line 1892 (with the `__post_init__` of line 1903)
    pub fn new(
        ast: &Ast,
        root: Arc<crate::_project::project_set_operations::ProjectSetOperation>,
    ) -> Arc<Self> {
        #[cfg(feature = "forge-counters")]
        pietto_semantic::forge_counters::hit("ProjectCompletedSetOutput.__post_init__");
        let fields: Vec<_> = root
            .columns
            .iter()
            .enumerate()
            .map(|(position, column)| {
                ProjectCompletedSetOutputField::new(
                    Arc::clone(&root),
                    Arc::clone(column),
                    i64::try_from(position).expect("a column position fits i64"),
                )
            })
            .collect();
        let schema = Arc::new(crate::_project::model::ProjectRowSchema {
            fields: fields
                .iter()
                .map(|field| (field.output_name.clone(), Arc::clone(&field.field)))
                .collect(),
            is_unknown: false,
        });
        let origin = crate::_project::project_grain::ProjectSetGrainOrigin::new(
            ast,
            Arc::clone(&root),
            _set_input_domains(&root),
        );
        let row_domain = ProjectCompletedRowDomain::new(
            ProjectCompletedRowDomainKind::Set,
            None,
            Some(origin),
            None,
            Vec::new(),
        );
        let output = Arc::new_cyclic(|weak| Self {
            uniqueness: root
                .full_row_unique
                .then(|| ProjectSetFullRowUniqueness::new(weak.clone(), &root)),
            root,
            fields,
            schema,
            row_domain,
            ordering: (),
            limit: (),
        });
        output.validate();
        output
    }
    /// py: line 1943
    pub fn owner(
        &self,
    ) -> std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence> {
        std::sync::Arc::clone(&self.root.owner)
    }
    /// py: line 1947
    pub fn base_entry(&self) -> crate::_project::project_completion::ProjectEffectiveOutputEntry {
        self.root.scope.base_entry.clone()
    }
    /// py: line 1951
    pub fn dependencies(
        &self,
    ) -> Vec<std::sync::Arc<crate::_project::project_completion::ProjectCompletionDependency>> {
        self.base_entry().dependencies()
    }
    /// py: line 1954
    pub fn validate(&self) {
        let owner = self.owner();
        assert!(
            self.fields.len() == self.root.columns.len()
                && self.fields.iter().zip(&self.root.columns).enumerate().all(
                    |(position, (field, column))| {
                        Arc::ptr_eq(&field.root, &self.root)
                            && Arc::ptr_eq(&field.source, column)
                            && usize::try_from(field.output_position) == Ok(position)
                            && Arc::ptr_eq(&field.owner, &owner)
                            && self
                                .schema
                                .fields
                                .get(&field.output_name)
                                .is_some_and(|member| Arc::ptr_eq(member, &field.field))
                            && Arc::ptr_eq(&field.field.resolved_type, &column.resolved_type)
                            && field.field.nullability == column.nullability
                            && field.field.result_role
                                == crate::_project::model::ProjectRowResultRole::OrdinaryRowValue
                    }
                ),
            "ValueError: Completed set output lost exact source/field/type mappings."
        );
        assert!(
            self.schema
                .fields
                .keys()
                .eq(self.fields.iter().map(|field| &field.output_name)),
            "ValueError: Set output labels must retain first-operand positional order."
        );
        assert!(
            self.row_domain.set_origin.as_ref().is_some_and(|origin| {
                Arc::ptr_eq(&origin.witness, &self.root)
                    && _same_objects(&origin.input_domains, &_set_input_domains(&self.root))
            }),
            "ValueError: Set output lost its exact row-domain provenance."
        );
        assert!(
            self.uniqueness
                .as_ref()
                .is_none_or(|uniqueness| std::ptr::eq(uniqueness.output.as_ptr(), self)),
            "ValueError: Set uniqueness cannot be grafted from another output."
        );
    }
}

/// `tuple(_entry_row_domain(use.authority.entry) for use in root.uses)`.
fn _set_input_domains(
    root: &crate::_project::project_set_operations::ProjectSetOperation,
) -> Vec<ProjectPreservedRowDomainAuthority> {
    root.uses
        .iter()
        .map(|item| _entry_row_domain(&item.authority.entry))
        .collect()
}

/// py: `_project/project_final_outputs.py:1990`: one typed VALUES header
/// column, or one Unnest element field, as a canonical non-SELECT field.
#[derive(Debug)]
pub struct ProjectCompletedValuesOutputField {
    pub owner: std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
    pub source: crate::py::ProjectValuesColumnOrProjectUnnestColumn,
    pub output_name: String,
    pub identity: std::sync::Arc<crate::_project::model::ProjectModuleRowFieldIdentity>,
    pub field: std::sync::Arc<crate::_project::model::ProjectRowField>,
}
impl PartialEq for ProjectCompletedValuesOutputField {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectCompletedValuesOutputField {}
impl std::hash::Hash for ProjectCompletedValuesOutputField {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectCompletedValuesOutputField {
    /// py: line 1990 (with the `__post_init__` of line 2000)
    pub fn new(
        owner: Arc<ProjectDeclarationOccurrence>,
        source: crate::py::ProjectValuesColumnOrProjectUnnestColumn,
    ) -> Arc<Self> {
        use crate::py::ProjectValuesColumnOrProjectUnnestColumn as Column;
        let (position, name, field) = match &source {
            Column::ProjectValuesColumn(column) => (column.position, &column.name, &column.field),
            Column::ProjectUnnestColumn(column) => (column.position, &column.name, &column.field),
        };
        let identity = _completed_field_identity(&owner, position, name);
        let (output_name, field) = (name.clone(), Arc::clone(field));
        Arc::new(Self {
            owner,
            source,
            output_name,
            identity,
            field,
        })
    }
    /// py: line 2014
    pub fn output_position(&self) -> i64 {
        match &self.source {
            crate::py::ProjectValuesColumnOrProjectUnnestColumn::ProjectValuesColumn(column) => {
                column.position
            }
            crate::py::ProjectValuesColumnOrProjectUnnestColumn::ProjectUnnestColumn(column) => {
                column.position
            }
        }
    }
    /// py: line 2018
    pub fn type_sources(
        &self,
    ) -> Vec<std::sync::Arc<crate::_project::project_row_equivalence::ProjectRowEquivalenceField>>
    {
        Vec::new()
    }
    /// `f.source is column` for a VALUES/table-function or Unnest column.
    fn is_source(&self, column: &_ValuesColumn<'_>) -> bool {
        use crate::py::ProjectValuesColumnOrProjectUnnestColumn as Column;
        match (&self.source, column) {
            (Column::ProjectValuesColumn(a), _ValuesColumn::Values(b)) => Arc::ptr_eq(a, b),
            (Column::ProjectUnnestColumn(a), _ValuesColumn::Unnest(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }
}

/// One column of a VALUES, table-function or Unnest root.
enum _ValuesColumn<'a> {
    Values(&'a Arc<crate::_project::project_values::ProjectValuesColumn>),
    Unnest(&'a Arc<crate::_project::project_unnest::ProjectUnnestColumn>),
}
impl _ValuesColumn<'_> {
    fn source(&self) -> crate::py::ProjectValuesColumnOrProjectUnnestColumn {
        use crate::py::ProjectValuesColumnOrProjectUnnestColumn as Column;
        match self {
            Self::Values(column) => Column::ProjectValuesColumn(Arc::clone(column)),
            Self::Unnest(column) => Column::ProjectUnnestColumn(Arc::clone(column)),
        }
    }
    fn field(&self) -> &Arc<crate::_project::model::ProjectRowField> {
        match self {
            Self::Values(column) => &column.field,
            Self::Unnest(column) => &column.field,
        }
    }
}

/// `root.columns`, `root.schema`, `root.diagnostics` and the definition of a
/// VALUES, table-function or Unnest root.
fn _values_root(
    root: &crate::py::ProjectValuesRelationOrProjectTableFunctionRelationEtce9cafe,
) -> (
    Vec<_ValuesColumn<'_>>,
    Option<&Arc<crate::_project::model::ProjectRowSchema>>,
    &[Arc<Diagnostic>],
    crate::py::DefinitionOrValuesRelationDefEtcab6652,
) {
    use crate::py::DefinitionOrValuesRelationDefEtcab6652 as Occurrence;
    use crate::py::ProjectValuesRelationOrProjectTableFunctionRelationEtce9cafe as Root;
    match root {
        Root::ProjectValuesRelation(root) => (
            root.columns.iter().map(_ValuesColumn::Values).collect(),
            root.schema.as_ref(),
            &root.diagnostics,
            Occurrence::ValuesRelationDef(root.definition),
        ),
        Root::ProjectTableFunctionRelation(root) => (
            root.columns.iter().map(_ValuesColumn::Values).collect(),
            root.schema.as_ref(),
            &root.diagnostics,
            Occurrence::TableFunctionRelationDef(root.definition),
        ),
        Root::ProjectUnnestRelation(root) => (
            root.columns.iter().map(_ValuesColumn::Unnest).collect(),
            root.schema.as_ref(),
            &root.diagnostics,
            Occurrence::UnnestRelationDef(root.definition),
        ),
    }
}

/// py: `_project/project_final_outputs.py:2023`: VALUES, generated series or
/// Unnest element rows have no row identity of their own.
pub struct ProjectValuesGrainOrigin {
    pub witness: crate::py::ProjectValuesRelationOrProjectTableFunctionRelationEtce9cafe,
}
impl PartialEq for ProjectValuesGrainOrigin {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectValuesGrainOrigin {}
impl std::hash::Hash for ProjectValuesGrainOrigin {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl crate::_project::project_grain::ProjectGrainOriginAuthority for ProjectValuesGrainOrigin {}

/// py: `_project/project_final_outputs.py:2033`: the zero-input typed variant
/// in the canonical effective-output ledger.
pub struct ProjectCompletedValuesOutput {
    pub base_entry:
        std::sync::Arc<crate::_project::project_completion::ProjectEffectiveOutputTerminal>,
    pub root: crate::py::ProjectValuesRelationOrProjectTableFunctionRelationEtce9cafe,
    pub fields: Vec<
        std::sync::Arc<crate::_project::project_final_outputs::ProjectCompletedValuesOutputField>,
    >,
    pub schema: std::sync::Arc<crate::_project::model::ProjectRowSchema>,
    pub row_domain:
        std::sync::Arc<crate::_project::project_final_outputs::ProjectCompletedRowDomain>,
    pub origin: std::sync::Arc<crate::_project::project_final_outputs::ProjectValuesGrainOrigin>,
    pub uniqueness: (),
    pub ordering: (),
    pub limit: (),
}
impl PartialEq for ProjectCompletedValuesOutput {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectCompletedValuesOutput {}
impl std::hash::Hash for ProjectCompletedValuesOutput {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectCompletedValuesOutput {
    /// py: line 2033 (with the `__post_init__` of line 2058)
    pub fn new(
        base_entry: Arc<crate::_project::project_completion::ProjectEffectiveOutputTerminal>,
        root: crate::py::ProjectValuesRelationOrProjectTableFunctionRelationEtce9cafe,
    ) -> Arc<Self> {
        let (columns, schema, diagnostics, definition) = _values_root(&root);
        assert!(
            base_entry.owner.definition == definition && diagnostics.is_empty(),
            "TypeError: Completed VALUES output requires its exact typed body."
        );
        let fields = columns
            .iter()
            .map(|column| {
                ProjectCompletedValuesOutputField::new(
                    Arc::clone(&base_entry.owner),
                    column.source(),
                )
            })
            .collect();
        let schema = Arc::clone(
            schema.expect("ValueError: Completed VALUES output requires its typed schema."),
        );
        drop(columns);
        let origin = Arc::new(ProjectValuesGrainOrigin {
            witness: root.clone(),
        });
        let output = Arc::new(Self {
            base_entry,
            root,
            fields,
            schema,
            row_domain: ProjectCompletedRowDomain::new(
                ProjectCompletedRowDomainKind::Values,
                None,
                None,
                None,
                Vec::new(),
            ),
            origin,
            uniqueness: (),
            ordering: (),
            limit: (),
        });
        output.validate();
        output
    }
    /// py: line 2088
    pub fn owner(
        &self,
    ) -> std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence> {
        std::sync::Arc::clone(&self.base_entry.owner)
    }
    /// py: line 2092
    pub fn dependencies(
        &self,
    ) -> Vec<std::sync::Arc<crate::_project::project_completion::ProjectCompletionDependency>> {
        self.base_entry.dependencies.clone()
    }
    /// py: line 2095
    pub fn validate(&self) {
        use crate::py::ProjectValuesRelationOrProjectTableFunctionRelationEtce9cafe as Root;
        let owner = self.owner();
        let (columns, _, _, _) = _values_root(&self.root);
        let valid =
            self.base_entry.dependencies.is_empty()
                && matches!(
                owner.definition,
                crate::py::DefinitionOrValuesRelationDefEtcab6652::ValuesRelationDef(_)
                    | crate::py::DefinitionOrValuesRelationDefEtcab6652::TableFunctionRelationDef(_)
                    | crate::py::DefinitionOrValuesRelationDefEtcab6652::UnnestRelationDef(_)
            ) && self.fields.len() == columns.len()
                && self.fields.iter().zip(&columns).all(|(field, column)| {
                    Arc::ptr_eq(&field.owner, &owner)
                        && field.is_source(column)
                        && self
                            .schema
                            .fields
                            .get(&field.output_name)
                            .is_some_and(|member| Arc::ptr_eq(member, &field.field))
                        && Arc::ptr_eq(&field.field, column.field())
                })
                && self
                    .schema
                    .fields
                    .keys()
                    .eq(self.fields.iter().map(|field| &field.output_name))
                && self.row_domain.kind == ProjectCompletedRowDomainKind::Values
                && self.origin.witness == self.root
                && match &self.root {
                    Root::ProjectUnnestRelation(root) => {
                        self.fields.len() == root.fact.element_fields.len()
                            && self
                                .fields
                                .iter()
                                .zip(&root.fact.element_fields)
                                .all(|(field, identity)| *field.identity == **identity)
                    }
                    _ => true,
                };
        assert!(
            valid,
            "ValueError: Completed VALUES output lost its exact typed header."
        );
    }
}

/// py: `_project/project_final_outputs.py:2119`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectEffectiveOutputCompletionTerminalReason {
    /// `CURRENT_JOIN_CONDITION_NON_CONCRETE`
    CurrentJoinConditionNonConcrete,
    /// `CURRENT_JOIN_INPUT_NON_CONCRETE`
    CurrentJoinInputNonConcrete,
    /// `CURRENT_JOIN_TAIL_NON_CONCRETE`
    CurrentJoinTailNonConcrete,
    /// `JOINED_QUALIFY_NON_CONCRETE`
    JoinedQualifyNonConcrete,
    /// `UPSTREAM_EFFECTIVE_OUTPUT_NON_CONCRETE`
    UpstreamEffectiveOutputNonConcrete,
    /// `LET_NON_CONCRETE`
    LetNonConcrete,
    /// `WHERE_NON_CONCRETE`
    WhereNonConcrete,
    /// `AGGREGATION_NON_CONCRETE`
    AggregationNonConcrete,
    /// `WINDOW_NON_CONCRETE`
    WindowNonConcrete,
    /// `QUALIFY_NON_CONCRETE`
    QualifyNonConcrete,
    /// `PROJECTION_NON_CONCRETE`
    ProjectionNonConcrete,
    /// `ORDER_NON_CONCRETE`
    OrderNonConcrete,
    /// `LIMIT_NON_CONCRETE`
    LimitNonConcrete,
    /// `DISTINCT_NON_CONCRETE`
    DistinctNonConcrete,
    /// `SET_NON_CONCRETE`
    SetNonConcrete,
}
impl ProjectEffectiveOutputCompletionTerminalReason {
    pub const ALL: &'static [Self] = &[
        Self::CurrentJoinConditionNonConcrete,
        Self::CurrentJoinInputNonConcrete,
        Self::CurrentJoinTailNonConcrete,
        Self::JoinedQualifyNonConcrete,
        Self::UpstreamEffectiveOutputNonConcrete,
        Self::LetNonConcrete,
        Self::WhereNonConcrete,
        Self::AggregationNonConcrete,
        Self::WindowNonConcrete,
        Self::QualifyNonConcrete,
        Self::ProjectionNonConcrete,
        Self::OrderNonConcrete,
        Self::LimitNonConcrete,
        Self::DistinctNonConcrete,
        Self::SetNonConcrete,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::CurrentJoinConditionNonConcrete => "current_join_condition_non_concrete",
            Self::CurrentJoinInputNonConcrete => "current_join_input_non_concrete",
            Self::CurrentJoinTailNonConcrete => "current_join_tail_non_concrete",
            Self::JoinedQualifyNonConcrete => "joined_qualify_non_concrete",
            Self::UpstreamEffectiveOutputNonConcrete => "upstream_effective_output_non_concrete",
            Self::LetNonConcrete => "let_non_concrete",
            Self::WhereNonConcrete => "where_non_concrete",
            Self::AggregationNonConcrete => "aggregation_non_concrete",
            Self::WindowNonConcrete => "window_non_concrete",
            Self::QualifyNonConcrete => "qualify_non_concrete",
            Self::ProjectionNonConcrete => "projection_non_concrete",
            Self::OrderNonConcrete => "order_non_concrete",
            Self::LimitNonConcrete => "limit_non_concrete",
            Self::DistinctNonConcrete => "distinct_non_concrete",
            Self::SetNonConcrete => "set_non_concrete",
        }
    }
}
impl PartialOrd for ProjectEffectiveOutputCompletionTerminalReason {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectEffectiveOutputCompletionTerminalReason {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// Python `is` on a blocker's payload.
pub trait SameObject {
    fn same(&self, other: &Self) -> bool;
}
impl<T: ?Sized> SameObject for Arc<T> {
    fn same(&self, other: &Self) -> bool {
        Arc::ptr_eq(self, other)
    }
}
impl<T> SameObject for Id<T> {
    fn same(&self, other: &Self) -> bool {
        self == other
    }
}
impl<T: SameObject> SameObject for Vec<T> {
    /// A retained tuple: the same members in the same order.
    fn same(&self, other: &Self) -> bool {
        self.len() == other.len() && self.iter().zip(other).all(|(left, right)| left.same(right))
    }
}

/// `ProjectCompletionBlocker`: Python's `blocker: object` of a completion terminal and its
/// no-JOIN replay root, closed over every object a builder stops on. `==` is Python `is`;
/// `class_name` is `type(blocker).__name__`.
macro_rules! completion_blocker {
    ($($variant:ident($ty:ty) $(= $class:literal)?),* $(,)?) => {
        #[derive(Clone)]
        pub enum ProjectCompletionBlocker {
            $($variant($ty)),*
        }
        impl ProjectCompletionBlocker {
            /// `type(blocker).__name__`.
            #[must_use]
            pub fn class_name(&self) -> &'static str {
                match self {
                    $(Self::$variant(_) => completion_blocker!(@class $variant $($class)?)),*
                }
            }
        }
        impl PartialEq for ProjectCompletionBlocker {
            fn eq(&self, other: &Self) -> bool {
                match (self, other) {
                    $((Self::$variant(left), Self::$variant(right)) => left.same(right),)*
                    _ => false,
                }
            }
        }
        impl Eq for ProjectCompletionBlocker {}
        impl std::fmt::Debug for ProjectCompletionBlocker {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(self.class_name())
            }
        }
    };
    (@class $variant:ident $class:literal) => { $class };
    (@class $variant:ident) => { stringify!($variant) };
}
completion_blocker! {
    ProjectConcreteJoinedWindowStage(
        Arc<crate::_project::project_joined_windows::ProjectConcreteJoinedWindowStage>
    ),
    ProjectConcreteJoinedAggregation(
        Arc<crate::_project::project_joined_aggregation::ProjectConcreteJoinedAggregation>
    ),
    ProjectModuleCollectReadFact(
        Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleCollectReadFact>
    ),
    ProjectRelationOrdering(Arc<ProjectRelationOrdering>),
    ProjectNonConcreteRelationOrdering(Arc<ProjectNonConcreteRelationOrdering>),
    ProjectScalarReferenceResolution(
        Arc<crate::_project::project_scalar_references::ProjectScalarReferenceResolution>
    ),
    ProjectConcreteJoinedNamespaceExpression(
        Arc<crate::_project::project_scalar_namespaces::ProjectConcreteJoinedNamespaceExpression>
    ),
    ProjectNonConcreteJoinedNamespaceExpression(
        Arc<crate::_project::project_scalar_namespaces::ProjectNonConcreteJoinedNamespaceExpression>
    ),
    ProjectSelectedWindowResultBinding(
        Arc<crate::_project::project_joined_windows::ProjectSelectedWindowResultBinding>
    ),
    ProjectJoinedStageOutputOccurrence(
        Arc<crate::_project::project_joined_aggregation::ProjectJoinedStageOutputOccurrence>
    ),
    ProjectNonConcreteJoinedQualify(
        Arc<crate::_project::project_joined_qualify::ProjectNonConcreteJoinedQualify>
    ),
    ProjectNonConcreteRelationLimit(Arc<ProjectNonConcreteRelationLimit>),
    ProjectDistinctUnsupported(Arc<ProjectDistinctUnsupported>),
    ProjectRelationLetScopeFacts(
        Arc<crate::_project::let_scope_facts::ProjectRelationLetScopeFacts>
    ),
    ProjectNoJoinScalarExpression(Arc<ProjectNoJoinScalarExpression>),
    ProjectNoJoinGroupedOutput(Arc<ProjectNoJoinGroupedOutput>),
    ProjectModuleWindowOutputFact(
        Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleWindowOutputFact>
    ),
    ProjectModuleNestedCarryFact(
        Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleNestedCarryFact>
    ),
    // The ANY values of a refused `let:` binding (a tuple).
    AnyValues(Vec<Arc<crate::_project::existence_values::ProjectAnyValue>>) = "tuple",
    NamedWindowResolutionFailure(
        Arc<pietto_semantic::semantic::window_semantics::NamedWindowResolutionFailure>
    ),
    ProjectNoJoinQualify(Arc<ProjectNoJoinQualify>),
    ProjectConcreteNoJoinWhere(Arc<ProjectConcreteNoJoinWhere>),
    // The selected window outputs (`window_outputs`, a tuple) when one is missing.
    WindowOutputs(
        Vec<Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleWindowOutputFact>>
    ) = "tuple",
    // A SELECT item whose nested carry is refused (`_no_join_carry`).
    SelectItem(Id<pietto_ast::ast_nodes::SelectItem>),
    ProjectAggregateGroupedClauseReadiness(
        Arc<crate::_project::aggregate_grouped_clause_facts::ProjectAggregateGroupedClauseReadiness>
    ),
    ProjectRelationRowSchemaState(Arc<crate::_project::model::ProjectRelationRowSchemaState>),
    SatisfyingClause(Id<pietto_ast::ast_nodes::SatisfyingClause>),
    // `definition.select_items`.
    SelectItems(Vec<Id<pietto_ast::ast_nodes::SelectItem>>) = "tuple",
    // The upstream terminal (`UPSTREAM_EFFECTIVE_OUTPUT_NON_CONCRETE`).
    ProjectEffectiveOutputTerminal(
        Arc<crate::_project::project_completion::ProjectEffectiveOutputTerminal>
    ),
    ProjectEffectiveOutputCompletionTerminal(Arc<ProjectEffectiveOutputCompletionTerminal>),
    ProjectSetFailure(Arc<crate::_project::project_set_operations::ProjectSetFailure>),
    ProjectCurrentJoinInputFailure(
        Arc<crate::_project::project_current_join_inputs::ProjectCurrentJoinInputFailure>
    ),
    // The unready JOIN conditions.
    JoinConditions(Vec<Arc<crate::_project::project_join_conditions::ProjectJoinCondition>>) = "tuple",
    ProjectNonConcreteJoinedRowSemantics(
        Arc<crate::_project::project_joined_row_semantics::ProjectNonConcreteJoinedRowSemantics>
    ),
}

/// py: `_project/project_final_outputs.py:2138`
pub struct ProjectEffectiveOutputCompletionTerminal {
    pub owner: std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
    pub base_entry: crate::_project::project_completion::ProjectEffectiveOutputEntry,
    pub reason:
        crate::_project::project_final_outputs::ProjectEffectiveOutputCompletionTerminalReason,
    pub blocker: ProjectCompletionBlocker,
    pub dependencies:
        Vec<std::sync::Arc<crate::_project::project_completion::ProjectCompletionDependency>>,
    pub joined_qualify: Option<crate::_project::project_joined_qualify::ProjectJoinedQualifyResult>,
    pub replay_root:
        Option<std::sync::Arc<crate::_project::project_final_outputs::ProjectNoJoinReplayRoot>>,
    pub upstream_entry:
        Option<crate::_project::project_final_outputs::ProjectEffectiveOutputCompletionEntry>,
    pub diagnostics: Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>>,
    pub current_region:
        Option<std::sync::Arc<crate::_project::project_current_joins::ProjectCurrentJoinRegion>>,
    pub current_inputs: Option<
        std::sync::Arc<crate::_project::project_current_join_inputs::ProjectCurrentJoinInputScope>,
    >,
    /// The relation analysed past its refused WHERE or `let:` clause, for the
    /// diagnostics of its later clauses only; never an output. shortcut: only a
    /// terminal twin is kept, as its one reader (`_twin_diagnostics`) reads no
    /// other; keep the completed one too if a reader ever needs it.
    pub twin: Option<Arc<ProjectEffectiveOutputCompletionTerminal>>,
    pub output: (),
}
impl PartialEq for ProjectEffectiveOutputCompletionTerminal {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectEffectiveOutputCompletionTerminal {}
impl std::hash::Hash for ProjectEffectiveOutputCompletionTerminal {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectEffectiveOutputCompletionTerminal {
    /// py: line 2138 (with the `__post_init__` of line 2179)
    pub fn new(
        owner: Arc<ProjectDeclarationOccurrence>,
        base_entry: crate::_project::project_completion::ProjectEffectiveOutputEntry,
        reason: ProjectEffectiveOutputCompletionTerminalReason,
        blocker: ProjectCompletionBlocker,
        dependencies: Vec<Arc<crate::_project::project_completion::ProjectCompletionDependency>>,
        joined_qualify: Option<crate::_project::project_joined_qualify::ProjectJoinedQualifyResult>,
        replay_root: Option<Arc<ProjectNoJoinReplayRoot>>,
        upstream_entry: Option<ProjectEffectiveOutputCompletionEntry>,
        diagnostics: Vec<Arc<Diagnostic>>,
        current_region: Option<
            Arc<crate::_project::project_current_joins::ProjectCurrentJoinRegion>,
        >,
        current_inputs: Option<
            Arc<crate::_project::project_current_join_inputs::ProjectCurrentJoinInputScope>,
        >,
        twin: Option<Arc<ProjectEffectiveOutputCompletionTerminal>>,
    ) -> Arc<Self> {
        let result = Arc::new(Self {
            owner,
            base_entry,
            reason,
            blocker,
            dependencies,
            joined_qualify,
            replay_root,
            upstream_entry,
            diagnostics,
            current_region,
            current_inputs,
            twin,
            output: (),
        });
        result.__post_init__();
        result
    }

    /// py: line 2179
    pub fn __post_init__(self: &Arc<Self>) {
        use crate::_project::project_completion::{
            ProjectEffectiveOutputEntry as Base, ProjectEffectiveOutputTerminalReason,
        };
        use crate::_project::project_joined_qualify::ProjectJoinedQualifyResult as Qualify;
        use ProjectCompletionBlocker as Blocker;
        use ProjectEffectiveOutputCompletionEntry as Entry;
        use ProjectEffectiveOutputCompletionTerminalReason as Reason;
        assert!(
            Arc::ptr_eq(&self.base_entry.owner(), &self.owner)
                && self.dependencies.same(&self.base_entry.dependencies()),
            "ValueError: Completion terminal requires exact base authority."
        );
        if self.reason == Reason::SetNonConcrete {
            let valid = matches!(
                self.owner.definition,
                DefinitionOrValuesRelationDefEtcab6652::Definition(
                    pietto_ast::ast_nodes::Definition::SetRelationDef(_)
                )
            ) && match &self.blocker {
                Blocker::ProjectSetFailure(failure) => {
                    failure.scope.base_entry == self.base_entry
                        && failure.diagnostics.same(&self.diagnostics)
                }
                _ => false,
            } && self.joined_qualify.is_none()
                && self.replay_root.is_none()
                && self.upstream_entry.is_none()
                && self.current_region.is_none()
                && self.current_inputs.is_none();
            assert!(
                valid,
                "ValueError: Set terminal requires its exact failure scope and no partial output."
            );
            return;
        }
        if self.current_region.is_some() {
            _validate_current_terminal(self);
            return;
        }
        if let Some(current_inputs) = &self.current_inputs {
            assert!(
                Arc::ptr_eq(&current_inputs.ledger.owner, &self.owner)
                    && self.joined_qualify.is_none()
                    && self.replay_root.is_none()
                    && self.upstream_entry.is_none(),
                "ValueError: Current input terminal requires its exact complete blocker scope."
            );
            let valid = if self.reason == Reason::CurrentJoinInputNonConcrete {
                matches!(&self.blocker, Blocker::ProjectCurrentJoinInputFailure(failure)
                    if Arc::ptr_eq(&failure.scope, current_inputs))
            } else {
                self.reason == Reason::CurrentJoinConditionNonConcrete
                    && matches!(&self.blocker, Blocker::JoinConditions(conditions)
                    if !conditions.is_empty()
                        && conditions.iter().all(|item| {
                            !item.ready && Arc::ptr_eq(&item.ledger, &current_inputs.ledger)
                        }))
            };
            assert!(
                valid,
                "ValueError: Current terminal must retain its exact input/condition failure."
            );
            return;
        }
        let joined_tail = matches!(&self.base_entry, Base::ProjectEffectiveOutputTerminal(base)
            if base.reason == ProjectEffectiveOutputTerminalReason::JoinedTailPending);
        if joined_tail {
            let Some(result) = &self.joined_qualify else {
                panic!("ValueError: Joined completion terminal requires an exact Slice-11 result.");
            };
            assert!(
                Arc::ptr_eq(&_joined_result_owner(result), &self.owner)
                    && self.replay_root.is_none()
                    && self.upstream_entry.is_none(),
                "ValueError: Joined completion terminal requires an exact Slice-11 result."
            );
            if self.reason == Reason::JoinedQualifyNonConcrete {
                assert!(
                    matches!((result, &self.blocker), (
                        Qualify::ProjectNonConcreteJoinedQualify(result),
                        Blocker::ProjectNonConcreteJoinedQualify(blocker),
                    ) if Arc::ptr_eq(result, blocker)),
                    "ValueError: Joined terminal requires its exact Slice-11 blocker."
                );
            } else {
                assert!(
                    matches!(result, Qualify::ProjectConcreteJoinedQualify(_))
                        && matches!(
                            self.reason,
                            Reason::DistinctNonConcrete
                                | Reason::ProjectionNonConcrete
                                | Reason::OrderNonConcrete
                                | Reason::LimitNonConcrete
                        ),
                    "ValueError: Joined terminal reason requires exact concrete Slice-11 authority."
                );
            }
            return;
        }
        let Some(upstream) = &self.upstream_entry else {
            panic!("ValueError: No-JOIN terminal requires exact upstream authority.");
        };
        assert!(
            self.joined_qualify.is_none() && self.dependencies.len() == 1,
            "ValueError: No-JOIN terminal requires exact upstream authority."
        );
        assert!(
            Arc::ptr_eq(&self.dependencies[0].target, &upstream.owner()),
            "ValueError: No-JOIN terminal lost its exact upstream dependency."
        );
        if self.reason == Reason::UpstreamEffectiveOutputNonConcrete {
            let valid = self.replay_root.is_none()
                && match (upstream, &self.blocker) {
                    (
                        Entry::ProjectEffectiveOutputTerminal(upstream),
                        Blocker::ProjectEffectiveOutputTerminal(blocker),
                    ) => Arc::ptr_eq(upstream, blocker),
                    (
                        Entry::ProjectEffectiveOutputCompletionTerminal(upstream),
                        Blocker::ProjectEffectiveOutputCompletionTerminal(blocker),
                    ) => Arc::ptr_eq(upstream, blocker),
                    _ => false,
                };
            assert!(
                valid,
                "ValueError: Upstream terminal requires exact earlier evidence."
            );
            return;
        }
        assert!(
            !matches!(
                upstream,
                Entry::ProjectEffectiveOutputTerminal(_)
                    | Entry::ProjectEffectiveOutputCompletionTerminal(_)
            ) && self.reason != Reason::JoinedQualifyNonConcrete,
            "ValueError: Local no-JOIN blocker requires concrete upstream evidence."
        );
        assert!(
            self.replay_root.as_ref().is_some_and(|root| {
                Arc::ptr_eq(&root.owner, &self.owner)
                    && root.base_entry == self.base_entry
                    && root.upstream_entry.is_completion_entry(upstream)
                    && root.blocker.as_ref() == Some(&self.blocker)
            }),
            "ValueError: No-JOIN terminal requires its exact local replay blocker."
        );
    }
}

/// py: `_project/project_final_outputs.py:2354`
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectConcreteEffectiveOutputEntry {
    ProjectExistingEffectiveOutput(
        std::sync::Arc<crate::_project::project_completion::ProjectExistingEffectiveOutput>,
    ),
    ProjectCompletedEffectiveOutput(
        std::sync::Arc<crate::_project::project_final_outputs::ProjectCompletedEffectiveOutput>,
    ),
    ProjectCompletedSetOutput(
        std::sync::Arc<crate::_project::project_final_outputs::ProjectCompletedSetOutput>,
    ),
    ProjectCompletedValuesOutput(
        std::sync::Arc<crate::_project::project_final_outputs::ProjectCompletedValuesOutput>,
    ),
}

/// py: `_project/project_final_outputs.py:2360`
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectEffectiveOutputCompletionEntry {
    ProjectExistingEffectiveOutput(
        std::sync::Arc<crate::_project::project_completion::ProjectExistingEffectiveOutput>,
    ),
    ProjectEffectiveOutputTerminal(
        std::sync::Arc<crate::_project::project_completion::ProjectEffectiveOutputTerminal>,
    ),
    ProjectCompletedEffectiveOutput(
        std::sync::Arc<crate::_project::project_final_outputs::ProjectCompletedEffectiveOutput>,
    ),
    ProjectCompletedSetOutput(
        std::sync::Arc<crate::_project::project_final_outputs::ProjectCompletedSetOutput>,
    ),
    ProjectCompletedValuesOutput(
        std::sync::Arc<crate::_project::project_final_outputs::ProjectCompletedValuesOutput>,
    ),
    ProjectEffectiveOutputCompletionTerminal(
        std::sync::Arc<
            crate::_project::project_final_outputs::ProjectEffectiveOutputCompletionTerminal,
        >,
    ),
}

/// py: `_project/project_final_outputs.py:2371`
pub struct ProjectEffectiveJoinInputAuthority {
    pub completion: std::sync::Arc<crate::_project::project_completion::ProjectCompletion>,
    pub owner: std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
    pub entry: crate::_project::project_final_outputs::ProjectConcreteEffectiveOutputEntry,
    pub fields: Vec<crate::_project::project_current_join_inputs::ProjectCurrentSourceField>,
    pub historical_properties: Option<
        std::sync::Arc<
            crate::_project::project_ir_relational_properties::ProjectIROutputRelationalProperties,
        >,
    >,
}
impl PartialEq for ProjectEffectiveJoinInputAuthority {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectEffectiveJoinInputAuthority {}
impl std::hash::Hash for ProjectEffectiveJoinInputAuthority {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectEffectiveJoinInputAuthority {
    /// py: line 2371 (with the `__post_init__` of line 2382): the authority's input fields
    /// hold it weakly (Python's reference cycle).
    pub fn new(
        completion: Arc<crate::_project::project_completion::ProjectCompletion>,
        entry: ProjectConcreteEffectiveOutputEntry,
    ) -> Arc<Self> {
        #[cfg(feature = "forge-counters")]
        pietto_semantic::forge_counters::hit("ProjectEffectiveJoinInputAuthority.__post_init__");
        use crate::_project::project_current_join_inputs::{
            ProjectCurrentInputField, ProjectCurrentSourceField as Field,
        };
        _validate_effective_input(&completion, &entry);
        let parts = _field_parts(&completion, &entry);
        Arc::new_cyclic(|weak| {
            let (historical_properties, fields) = match &entry {
                ProjectConcreteEffectiveOutputEntry::ProjectExistingEffectiveOutput(existing) => (
                    Some(Arc::clone(&existing.properties)),
                    existing
                        .properties
                        .fields
                        .iter()
                        .map(|field| Field::ProjectIROutputFieldOccurrence(Arc::clone(field)))
                        .collect(),
                ),
                _ => (
                    None,
                    (0..parts.len())
                        .map(|position| {
                            Field::ProjectCurrentInputField(Arc::new(
                                ProjectCurrentInputField::new(
                                    weak.clone(),
                                    i64::try_from(position).expect("a field position fits i64"),
                                    &parts,
                                ),
                            ))
                        })
                        .collect(),
                ),
            };
            Self {
                owner: entry.owner(),
                completion,
                entry,
                fields,
                historical_properties,
            }
        })
    }
    /// py: line 2397
    pub fn validate(&self) {
        #[cfg(feature = "forge-counters")]
        pietto_semantic::forge_counters::hit("ProjectEffectiveJoinInputAuthority.validate");
        _validate_effective_input(&self.completion, &self.entry);
    }
    /// py: line 2426
    pub fn type_sources(
        &self,
        field_position: i64,
    ) -> Vec<std::sync::Arc<crate::_project::project_row_equivalence::ProjectRowEquivalenceField>>
    {
        _entry_type_sources(&self.entry, field_position)
    }
    /// py: line 2431
    pub fn field_parts(
        &self,
    ) -> Vec<(
        std::sync::Arc<crate::_project::model::ProjectModuleRowFieldIdentity>,
        std::sync::Arc<crate::_project::model::ProjectRowField>,
        crate::py::Witness,
    )> {
        #[cfg(feature = "forge-counters")]
        pietto_semantic::forge_counters::hit("ProjectEffectiveJoinInputAuthority.field_parts");
        self.validate();
        _field_parts(&self.completion, &self.entry)
    }
    /// py: line 2450
    pub fn materialized_properties(
        self: &Arc<Self>,
        ast: &Ast,
        output: &std::sync::Arc<
            crate::_project::project_current_join_inputs::ProjectCurrentMaterializedInput,
        >,
        incoming: Option<&std::sync::Arc<crate::_project::project_ir_relational_properties::ProjectIROutputRelationalProperties>>,
    ) -> std::sync::Arc<
        crate::_project::project_ir_relational_properties::ProjectIROutputRelationalProperties,
    > {
        _current_input_properties(ast, self, output, incoming)
    }
}

/// `ProjectEffectiveJoinInputAuthority.validate` over its two init fields. A completed SELECT
/// entry's `__post_init__` and DISTINCT projection checks are not replayed: its only
/// constructor ran them over the same frozen fields and arena.
fn _validate_effective_input(
    completion: &Arc<crate::_project::project_completion::ProjectCompletion>,
    entry: &ProjectConcreteEffectiveOutputEntry,
) {
    use ProjectConcreteEffectiveOutputEntry as Entry;
    let entries = completion.find_owner(&entry.owner());
    let base = match entry {
        Entry::ProjectExistingEffectiveOutput(existing) => {
            ProjectEffectiveOutputEntry::ProjectExistingEffectiveOutput(Arc::clone(existing))
        }
        _ => entry.completion_entry().base_entry(),
    };
    assert!(
        entries.len() == 1 && entries[0] == base,
        "ValueError: Effective input is detached from the exact completion snapshot."
    );
    match entry {
        Entry::ProjectCompletedSetOutput(output) => output.validate(),
        Entry::ProjectCompletedValuesOutput(output) => output.validate(),
        Entry::ProjectExistingEffectiveOutput(output) => output.__post_init__(),
        Entry::ProjectCompletedEffectiveOutput(_) => {}
    }
}

/// `ProjectEffectiveJoinInputAuthority.field_parts` after its `validate`.
pub fn _field_parts(
    completion: &Arc<crate::_project::project_completion::ProjectCompletion>,
    entry: &ProjectConcreteEffectiveOutputEntry,
) -> Vec<(
    Arc<crate::_project::model::ProjectModuleRowFieldIdentity>,
    Arc<crate::_project::model::ProjectRowField>,
    crate::py::Witness,
)> {
    use ProjectConcreteEffectiveOutputEntry as Entry;
    // `original` is the member itself.
    match entry {
        Entry::ProjectExistingEffectiveOutput(existing) => existing
            .properties
            .fields
            .iter()
            .map(|member| {
                (
                    crate::_project::project_joined_row_semantics::_canonical_field(
                        &completion.plan.attribution,
                        &existing.properties,
                        member,
                    ),
                    Arc::clone(&member.evidence),
                    crate::py::Witness::of(member),
                )
            })
            .collect(),
        Entry::ProjectCompletedEffectiveOutput(output) => output
            .fields
            .iter()
            .map(|member| {
                (
                    Arc::clone(&member.identity),
                    Arc::clone(&member.field),
                    crate::py::Witness::of(member),
                )
            })
            .collect(),
        Entry::ProjectCompletedSetOutput(output) => output
            .fields
            .iter()
            .map(|member| {
                (
                    Arc::clone(&member.identity),
                    Arc::clone(&member.field),
                    crate::py::Witness::of(member),
                )
            })
            .collect(),
        Entry::ProjectCompletedValuesOutput(output) => output
            .fields
            .iter()
            .map(|member| {
                (
                    Arc::clone(&member.identity),
                    Arc::clone(&member.field),
                    crate::py::Witness::of(member),
                )
            })
            .collect(),
    }
}

/// py: `_project/project_final_outputs.py:2459`
pub struct ProjectCurrentInputGroupedContext {
    pub authority:
        std::sync::Arc<crate::_project::project_final_outputs::ProjectEffectiveJoinInputAuthority>,
    pub node: std::sync::Arc<crate::_project::project_ir::ProjectIRPlanNodeOccurrence>,
}
impl PartialEq for ProjectCurrentInputGroupedContext {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectCurrentInputGroupedContext {}
impl std::hash::Hash for ProjectCurrentInputGroupedContext {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectCurrentInputGroupedContext {
    /// py: line 2459 (with the `__post_init__` of line 2465)
    pub fn new(
        authority: Arc<ProjectEffectiveJoinInputAuthority>,
        node: Arc<crate::_project::project_ir::ProjectIRPlanNodeOccurrence>,
    ) -> Arc<Self> {
        let ProjectConcreteEffectiveOutputEntry::ProjectCompletedEffectiveOutput(entry) =
            &authority.entry
        else {
            panic!("ValueError: Grouped input context requires exact completed group evidence.");
        };
        assert!(
            _projection_domain(entry).kind == ProjectCompletedRowDomainKind::Grouped
                && node.anchor.identity
                    == crate::_project::project_ir::_declaration_identity(&authority.owner)
                && Arc::ptr_eq(
                    &node.r#ref.scope,
                    &authority.completion.plan.structural_stage.scope
                ),
            "ValueError: Grouped input context requires exact completed group evidence."
        );
        Arc::new(Self { authority, node })
    }
}
impl crate::_project::project_ir_evaluation_context::ProjectIRGroupedEvaluationContext
    for ProjectCurrentInputGroupedContext
{
}
impl crate::_project::project_ir_evaluation_context::ProjectIRGroupedEvaluationContextMethods
    for ProjectCurrentInputGroupedContext
{
    /// py: line 2480
    fn grouped_operator_node(
        &self,
    ) -> Arc<crate::_project::project_ir::ProjectIRPlanNodeOccurrence> {
        Arc::clone(&self.node)
    }
    /// py: line 2484
    fn grouped_owner(&self) -> Arc<crate::_project::model::ProjectDeclarationOccurrenceIdentity> {
        crate::_project::project_ir::_declaration_identity(&self.authority.owner)
    }
    /// py: line 2488: `_projection_domain(entry).grouped_basis` (only its length is read).
    fn grouped_keys(&self) -> Vec<crate::py::Object> {
        let ProjectConcreteEffectiveOutputEntry::ProjectCompletedEffectiveOutput(entry) =
            &self.authority.entry
        else {
            panic!("TypeError: Grouped input requires completed semantic fields.");
        };
        vec![crate::py::Object; _projection_domain(entry).grouped_basis.len()]
    }
}

/// py: `_project/project_final_outputs.py:2496`
pub struct ProjectCurrentInputGrainAuthority {
    pub source:
        std::sync::Arc<crate::_project::project_final_outputs::ProjectEffectiveJoinInputAuthority>,
    pub incoming: std::sync::Arc<
        crate::_project::project_ir_relational_properties::ProjectIRProvidedIntrinsicGrain,
    >,
    pub context: Option<
        std::sync::Arc<crate::_project::project_final_outputs::ProjectCurrentInputGroupedContext>,
    >,
}
impl PartialEq for ProjectCurrentInputGrainAuthority {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectCurrentInputGrainAuthority {}
impl std::hash::Hash for ProjectCurrentInputGrainAuthority {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl crate::_project::project_grain::ProjectGrainOriginAuthority
    for ProjectCurrentInputGrainAuthority
{
}

/// py: `_project/project_final_outputs.py:2502`
pub fn _input_source_class(
    properties: &std::sync::Arc<
        crate::_project::project_ir_relational_properties::ProjectIROutputRelationalProperties,
    >,
    position: i64,
) -> std::sync::Arc<crate::_project::project_ir_relational_properties::ProjectIROutputValueClass> {
    let field =
        &properties.fields[usize::try_from(position).expect("a field position is non-negative")];
    let matches: Vec<_> = properties
        .value_classes
        .iter()
        .filter(|group| {
            group
                .members
                .iter()
                .any(|member| Arc::ptr_eq(member, field))
        })
        .collect();
    assert!(
        matches.len() == 1,
        "ValueError: Input image requires an exact incoming value class."
    );
    Arc::clone(matches[0])
}

/// py: `_project/project_final_outputs.py:2515`
pub fn _current_input_properties(
    ast: &Ast,
    authority: &std::sync::Arc<
        crate::_project::project_final_outputs::ProjectEffectiveJoinInputAuthority,
    >,
    output: &std::sync::Arc<
        crate::_project::project_current_join_inputs::ProjectCurrentMaterializedInput,
    >,
    incoming: Option<
        &std::sync::Arc<
            crate::_project::project_ir_relational_properties::ProjectIROutputRelationalProperties,
        >,
    >,
) -> std::sync::Arc<
    crate::_project::project_ir_relational_properties::ProjectIROutputRelationalProperties,
> {
    use crate::_project::project_current_join_inputs::{
        ProjectCurrentInputAuthority, materialized_input,
    };
    use crate::_project::project_grain::{
        ProjectGrainBasisState as State, ProjectGrainDependencyFact, ProjectGrainDomainFactor,
        ProjectGrainFactorIdentity, ProjectGroupedGrainFactorIdentity,
        ProjectRelationGrainFactorIdentity,
    };
    use crate::_project::project_ir_relational_properties as props;
    use ProjectConcreteEffectiveOutputEntry as Entry;
    let row_output = props::ProjectIRRelationalRowOutput::ProjectIRRelationalRowOutputExtension(
        Arc::clone(output) as Arc<dyn props::ProjectIRRelationalRowOutputExtension>,
    );
    let own_authority = matches!(&output.authority,
        ProjectCurrentInputAuthority::ProjectEffectiveJoinInputAuthority(item) if Arc::ptr_eq(item, authority));
    let entry = match &authority.entry {
        Entry::ProjectCompletedValuesOutput(entry) => {
            assert!(
                own_authority && incoming.is_none() && output.set_inputs.is_empty(),
                "ValueError: VALUES materialization reads no input properties."
            );
            let fields = props::_field_occurrences(&row_output);
            let classes = props::_singleton_classes(&row_output, &fields);
            let grain = props::ProjectIRProvidedIntrinsicGrain::make(
                &row_output,
                State::Unknown,
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Arc::clone(&entry.origin) as _,
                crate::py::Witness::of(authority),
            );
            return props::ProjectIROutputRelationalProperties::make(
                &row_output,
                fields,
                classes,
                Vec::new(),
                Vec::new(),
                grain,
            );
        }
        Entry::ProjectCompletedSetOutput(entry) => {
            assert!(
                own_authority
                    && incoming.is_none()
                    && output.set_inputs.len() == entry.root.uses.len(),
                "ValueError: Set materialization requires its exact operand property tuple."
            );
            for (operand, properties) in entry.root.uses.iter().zip(&output.set_inputs) {
                let valid = match &operand.authority.historical_properties {
                    Some(historical) => Arc::ptr_eq(properties, historical),
                    None => materialized_input(&properties.output).is_some_and(|input| {
                        matches!(&input.authority,
                            ProjectCurrentInputAuthority::ProjectEffectiveJoinInputAuthority(item)
                                if Arc::ptr_eq(item, &operand.authority))
                            && input.has_properties(properties)
                    }),
                };
                assert!(
                    valid,
                    "ValueError: Set properties cannot borrow another operand producer."
                );
            }
            let origin = entry
                .row_domain
                .set_origin
                .as_ref()
                .expect("ValueError: Set materialization lost its exact grain origin.");
            return props::transfer_set_properties(ast, &row_output, &output.set_inputs, origin);
        }
        Entry::ProjectCompletedEffectiveOutput(entry) => {
            assert!(
                output.set_inputs.is_empty(),
                "ValueError: SELECT materialization cannot acquire set operand properties."
            );
            assert!(
                own_authority,
                "ValueError: Current input properties require the exact completed producer."
            );
            entry
        }
        Entry::ProjectExistingEffectiveOutput(_) => {
            assert!(
                output.set_inputs.is_empty(),
                "ValueError: SELECT materialization cannot acquire set operand properties."
            );
            panic!("ValueError: Current input properties require the exact completed producer.");
        }
    };
    let incoming = match &entry.root {
        ProjectFinalOutputRoot::ProjectConcreteJoinedQualify(root) => {
            let source = root
                .window_stage
                .input_aggregation
                .input_filter
                .joined_semantics
                .property_bridge
                .relational();
            assert!(
                incoming.is_none_or(|incoming| Arc::ptr_eq(incoming, &source)),
                "ValueError: Current joined input cannot substitute its property root."
            );
            source
        }
        ProjectFinalOutputRoot::ProjectConcreteNoJoinReplay(root) => {
            let incoming =
                Arc::clone(incoming.expect(
                    "ValueError: Replayed input properties require an exact upstream image.",
                ));
            let valid = match &root.upstream_entry {
                Entry::ProjectExistingEffectiveOutput(upstream) => {
                    Arc::ptr_eq(&incoming, &upstream.properties)
                }
                upstream => materialized_input(&incoming.output).is_some_and(|input| {
                    input.authority.entry() == *upstream && input.has_properties(&incoming)
                }),
            };
            assert!(
                valid,
                "ValueError: Current replay input cannot borrow a stale upstream image."
            );
            // The input's keys of the rows its own WHERE keeps.
            props::with_where_fixed(
                ast,
                &incoming,
                &root.owner,
                Some(&root.let_scope),
                props::ProjectIRSupport::Opaque(crate::py::Witness::of(authority)),
            )
        }
    };
    let name_of = |expression: Expr| match expression {
        Expr::NameExpr(id) => Some(ast.get(id).name.clone()),
        Expr::DottedNameExpr(id) => ast.get(id).parts.last().cloned(),
        _ => None,
    };
    let fields = props::_field_occurrences(&row_output);
    let mut domain = Arc::clone(&entry.row_domain);
    let distinct = domain.distinct.clone();
    if let Some(distinct) = &distinct {
        domain = Arc::clone(&distinct.input_domain);
    }
    let original = Arc::clone(&incoming.grain);
    let (classes, keys, fds, grain) = if domain.kind == ProjectCompletedRowDomainKind::Preserved {
        let source_classes: Vec<_> = entry
            .fields
            .iter()
            .map(|selected| {
                let mut position = None;
                match (&selected.source, &entry.root) {
                    (ProjectCompletedOutputSource::ProjectConcreteJoinedNamespaceExpression(source), _)
                        if matches!(source.expression, Expr::NameExpr(_) | Expr::DottedNameExpr(_))
                            && source.resolutions.len() == 1 =>
                    {
                        if let crate::_project::project_scalar_namespaces::ProjectJoinedNamespaceReferenceResolution::ProjectScalarReferenceResolution(resolution) = &source.resolutions[0]
                            && let Some(target) = &resolution.target
                        {
                            position = Some(target.position);
                        }
                    }
                    (
                        ProjectCompletedOutputSource::ProjectNoJoinScalarExpression(source),
                        ProjectFinalOutputRoot::ProjectConcreteNoJoinReplay(root),
                    ) if matches!(source.expression, Expr::NameExpr(_) | Expr::DottedNameExpr(_)) => {
                        // A selected `let` name that renames an input field selects
                        // that field, as P11's group-key candidate reads it.
                        let expression = match source.expression {
                            Expr::NameExpr(id) => crate::_project::aggregate_grouped_clause_facts::_effective_field_let_expression(
                                ast,
                                id,
                                &root.let_scope.binding_expressions,
                                &Default::default(),
                            )
                            .map(|effective| match effective {
                                crate::py::NameExprOrDottedNameExpr::NameExpr(id) => Expr::NameExpr(id),
                                crate::py::NameExprOrDottedNameExpr::DottedNameExpr(id) => Expr::DottedNameExpr(id),
                            }),
                            other => Some(other),
                        };
                        let name = expression.map(|expression| name_of(expression).expect("a name or dotted name"));
                        if let (Some(expression), Some(name)) = (expression, name)
                            && (!matches!(expression, Expr::NameExpr(_))
                                || !root.let_scope.value_types.contains_key(&name))
                        {
                            let member = root.input_schema.fields.get(&name);
                            let matches: Vec<usize> = incoming
                                .fields
                                .iter()
                                .enumerate()
                                .filter(|(_, value)| member.is_some_and(|member| Arc::ptr_eq(&value.evidence, member)))
                                .map(|(i, _)| i)
                                .collect();
                            if let [found] = matches[..] {
                                position = Some(found as i64);
                            }
                        }
                    }
                    _ => {}
                }
                position.map(|position| _input_source_class(&incoming, position))
            })
            .collect();
        let (classes, images) = props::_projection_classes_from_sources(
            &incoming,
            &row_output,
            &fields,
            &source_classes,
        );
        let (keys, fds) = props::_image_keys_and_fds(
            &incoming,
            &row_output,
            &classes,
            &images,
            Some(crate::py::Witness::of(authority)),
            false,
        );
        let grain = original.preserving(
            &row_output,
            Arc::clone(&original.origin_set),
            crate::py::Witness::of(authority),
        );
        (classes, keys, fds, grain)
    } else {
        let mut classes = props::_singleton_classes(&row_output, &fields);
        let context = (domain.kind == ProjectCompletedRowDomainKind::Grouped).then(|| {
            ProjectCurrentInputGroupedContext::new(Arc::clone(authority), Arc::clone(&output.node))
        });
        let origins = Arc::new(ProjectCurrentInputGrainAuthority {
            source: Arc::clone(authority),
            incoming: Arc::clone(&original),
            context: context.clone(),
        });
        let mut dependencies = original.dependencies.clone();
        let (active, factors, keys, state) = match &context {
            None => (
                Vec::new(),
                original.factors.clone(),
                Vec::new(),
                State::Global,
            ),
            Some(context) => {
                use crate::_project::project_ir_evaluation_context::ProjectIRGroupedEvaluationContextMethods;
                let factor = ProjectGrainFactorIdentity::ProjectGroupedGrainFactorIdentity(
                    ProjectGroupedGrainFactorIdentity::new(
                        context.grouped_owner(),
                        Arc::clone(&output.node.r#ref),
                        Arc::clone(context) as _,
                    ),
                );
                let active = vec![factor.clone()];
                let mut factors = original.factors.clone();
                factors.push(Arc::new(ProjectGrainDomainFactor { identity: factor }));
                let several_sets = props::has_grouping_sets(ast, &entry.owner.definition);
                if !original.active.is_empty() && !several_sets {
                    let fact = ProjectGrainDependencyFact {
                        determinants: original.active.clone(),
                        dependents: active.clone(),
                        relied: Relied::default(),
                    };
                    fact.__post_init__();
                    dependencies.push(Arc::new(fact));
                }
                // Every selected output that projects one GROUP BY key is one
                // member of that key's value class, however the selection spells
                // it, as the query-block IR and the compiled replay read it.
                let mut members: Vec<Vec<Arc<props::ProjectIROutputFieldOccurrence>>> =
                    vec![Vec::new(); domain.grouped_basis.len()];
                for (position, selected) in entry.fields.iter().enumerate() {
                    let Some(basis) = _selected_group_basis(&entry.root, &domain, selected) else {
                        continue;
                    };
                    let index: Vec<usize> = domain
                        .grouped_basis
                        .iter()
                        .enumerate()
                        .filter(|(_, item)| _same_basis(item, &basis))
                        .map(|(i, _)| i)
                        .collect();
                    if let [index] = index[..] {
                        members[index].push(Arc::clone(&fields[position]));
                    }
                }
                let replay = matches!(
                    entry.root,
                    ProjectFinalOutputRoot::ProjectConcreteNoJoinReplay(_)
                );
                let input_class = |evidence: &Arc<crate::_project::model::ProjectRowField>| {
                    incoming
                        .value_classes
                        .iter()
                        .find(|value| {
                            value
                                .members
                                .iter()
                                .any(|member| Arc::ptr_eq(&member.evidence, evidence))
                        })
                        .cloned()
                };
                // A body without JOIN has the links of its GROUP BY keys
                // (`group_key_links`); a JOIN query's keys read no input class.
                let mut sources = vec![None; members.len()];
                let mut links = None;
                if let ProjectFinalOutputRoot::ProjectConcreteNoJoinReplay(root) = &entry.root
                    && let Some(readiness) = &root.aggregate_readiness
                {
                    let (found, equal, constant) =
                        crate::_project::aggregate_grouped_clause_facts::group_key_links(
                            ast,
                            readiness,
                            Some(&root.let_scope),
                        );
                    sources = found;
                    links = Some((equal, constant));
                }
                let key_inputs: Vec<_> = sources
                    .iter()
                    .map(|source| source.as_ref().and_then(input_class))
                    .collect();
                // The class each key compares itself, not through a closed form.
                let compared: Vec<_> =
                    domain
                        .grouped_basis
                        .iter()
                        .map(|item| match item {
                            ProjectGroupedRowDomainBasis::ProjectRelationClauseDependencyFact(
                                fact,
                            ) if replay => input_class(&fact.target_field),
                            _ => None,
                        })
                        .collect();
                let (grouped_classes, keys) = props::grouped_key_classes(
                    &row_output,
                    &fields,
                    (!several_sets).then_some(&members[..]),
                    &key_inputs,
                    &incoming,
                    &[
                        props::ProjectIRSupport::Opaque(crate::py::Witness::of(authority)),
                        props::ProjectIRSupport::GroupedContext(Arc::clone(context) as _),
                    ],
                    links
                        .as_ref()
                        .map(|(equal, constant)| (&equal[..], &constant[..])),
                    Some(&compared),
                );
                classes = grouped_classes;
                (active, factors, keys, State::Factorized)
            }
        };
        let fds = props::_key_fds(&row_output, &classes, &keys, Vec::new());
        let witness = crate::py::Witness::of(&origins);
        let grain = props::ProjectIRProvidedIntrinsicGrain::make(
            &row_output,
            state,
            factors,
            active,
            dependencies,
            origins,
            witness,
        );
        (classes, keys, fds, grain)
    };
    let grain = grain.finished(|| {
        ProjectGrainFactorIdentity::ProjectRelationGrainFactorIdentity(
            ProjectRelationGrainFactorIdentity::new(
                crate::_project::project_ir::_declaration_identity(&entry.owner),
            ),
        )
    });
    let grain = match &distinct {
        Some(distinct) => props::distinct_output_grain(
            &row_output,
            &crate::py::ProjectDistinctGrainOriginOrCompiledGrainChange::ProjectDistinctGrainOrigin(
                Arc::clone(&distinct.origin),
            ),
            crate::py::Witness::of(authority),
        ),
        None => grain,
    };
    let properties = props::ProjectIROutputRelationalProperties::make(
        &row_output,
        fields,
        classes,
        keys,
        fds,
        grain,
    );
    let mut properties = match &distinct {
        None => properties,
        Some(distinct) => props::with_distinct_row_key(
            &properties,
            props::ProjectIRSupport::Opaque(crate::py::Witness::of(&distinct.origin)),
        ),
    };
    if let Some(limit) = &entry.limit
        && props::limit_at_most_one(ast, &limit.owner)
    {
        properties = props::with_at_most_one_row(
            &properties,
            props::ProjectIRSupport::Opaque(crate::py::Witness::of(limit)),
        );
    }
    properties
}

/// py: `_project/project_final_outputs.py:2516`
///
/// The GROUP BY basis item that one selected grouped output projects, or
/// None. A joined grouped output names its key; a replayed one is the key that
/// its select item projects in the grouped finalization, as the query-block IR
/// reads it, so a field, `x = id`, a `let` name that renames the field and the
/// `let` of a computed key all select that key.
fn _selected_group_basis(
    root: &ProjectFinalOutputRoot,
    domain: &ProjectCompletedRowDomain,
    selected: &ProjectCompletedOutputField,
) -> Option<ProjectGroupedRowDomainBasis> {
    match &selected.source {
        ProjectCompletedOutputSource::ProjectJoinedStageOutputOccurrence(source) => {
            source.group_key.as_ref().map(|key| match key {
                ProjectJoinedAnyGroupKey::ProjectJoinedGroupKeyOccurrence(key) => {
                    ProjectGroupedRowDomainBasis::ProjectJoinedGroupKeyOccurrence(Arc::clone(key))
                }
                ProjectJoinedAnyGroupKey::ProjectJoinedComputedGroupKeyOccurrence(key) => {
                    ProjectGroupedRowDomainBasis::ProjectJoinedComputedGroupKeyOccurrence(
                        Arc::clone(key),
                    )
                }
            })
        }
        ProjectCompletedOutputSource::ProjectNoJoinGroupedOutput(source)
            if selected.result_role == crate::_project::model::ProjectRowResultRole::GroupKey
                && matches!(root, ProjectFinalOutputRoot::ProjectConcreteNoJoinReplay(_)) =>
        {
            let projected: Vec<_> = source
                .readiness
                .finalization
                .group_projections
                .iter()
                .filter(|(item, _)| *item == selected.item)
                .map(|(_, key)| key)
                .collect();
            let [projected] = projected[..] else {
                return None;
            };
            let item = crate::_project::project_ir_relational_properties::group_key_item(projected);
            let field = projected.key_field();
            let matches: Vec<_> = domain
                .grouped_basis
                .iter()
                .filter(|basis| matches!(basis,
                    ProjectGroupedRowDomainBasis::ProjectRelationClauseDependencyFact(fact)
                        if matches!(fact.source_occurrence,
                            crate::py::GroupByItemOrExpressionOrOrderItem::GroupByItem(source) if source == item)
                            && Arc::ptr_eq(&fact.target_field, &field)))
                .collect();
            match matches[..] {
                [found] => Some(found.clone()),
                _ => None,
            }
        }
        _ => None,
    }
}

/// Python `a is b` on two grouped-basis members.
fn _same_basis(a: &ProjectGroupedRowDomainBasis, b: &ProjectGroupedRowDomainBasis) -> bool {
    use ProjectGroupedRowDomainBasis as Basis;
    match (a, b) {
        (Basis::ProjectJoinedGroupKeyOccurrence(a), Basis::ProjectJoinedGroupKeyOccurrence(b)) => {
            Arc::ptr_eq(a, b)
        }
        (
            Basis::ProjectJoinedComputedGroupKeyOccurrence(a),
            Basis::ProjectJoinedComputedGroupKeyOccurrence(b),
        ) => Arc::ptr_eq(a, b),
        (
            Basis::ProjectRelationClauseDependencyFact(a),
            Basis::ProjectRelationClauseDependencyFact(b),
        ) => Arc::ptr_eq(a, b),
        _ => false,
    }
}

/// py: `_project/project_final_outputs.py:2773`
pub struct ProjectCurrentJoinAdmission {
    pub completion: std::sync::Arc<crate::_project::project_completion::ProjectCompletion>,
    pub region: std::sync::Arc<crate::_project::project_current_joins::ProjectCurrentJoinRegion>,
    pub semantic_facts: std::sync::Arc<
        crate::_project::module_semantic_fact_preservation::ProjectModuleRelationSemanticFacts,
    >,
    pub diagnostics: Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>>,
}
impl PartialEq for ProjectCurrentJoinAdmission {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectCurrentJoinAdmission {}
impl std::hash::Hash for ProjectCurrentJoinAdmission {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectCurrentJoinAdmission {
    /// py: line 2781 (`__post_init__`). Exact owner-held temporary diagnostics retired by a
    /// successful JOIN region.
    pub fn new(
        ast: &Ast,
        completion: Arc<crate::_project::project_completion::ProjectCompletion>,
        region: Arc<crate::_project::project_current_joins::ProjectCurrentJoinRegion>,
    ) -> Arc<Self> {
        use pietto_ast::ast_nodes::AuthoredJoinKind as Kind;
        assert!(
            Arc::ptr_eq(
                &region.conditions.uses,
                &completion.verification.root.join_regions.uses
            ),
            "ValueError: JOIN admission retirement requires exact completed operation roots."
        );
        let facts = _semantic_facts(&completion, &region.ledger.owner);
        let definition = match _derived_definition(&facts.owner) {
            _DerivedRelation::TableDef(id) => Definition::TableDef(id),
            _DerivedRelation::QueryDef(id) => Definition::QueryDef(id),
        };
        assert!(
            facts.helper_diagnostics
                == pietto_semantic::_flat_relational_admission::syntax_diagnostics(
                    ast, definition, true, false,
                )
                && region.joins.iter().all(|join| {
                    matches!(
                        join.r#use.kind(ast),
                        Kind::Inner
                            | Kind::Left
                            | Kind::Cross
                            | Kind::Right
                            | Kind::Full
                            | Kind::Semi
                            | Kind::Anti
                    )
                }),
            "ValueError: JOIN retirement requires its exact syntax-availability producer."
        );
        let diagnostics = facts.helper_diagnostics.clone();
        Arc::new(Self {
            completion,
            region,
            semantic_facts: facts,
            diagnostics,
        })
    }
}

/// py: `_project/project_final_outputs.py:2816`
pub struct ProjectEffectiveOutputCompletion {
    pub base: std::sync::Arc<crate::_project::project_completion::ProjectCompletion>,
    pub joined_qualifies:
        std::sync::Arc<crate::_project::project_joined_qualify::ProjectJoinedQualifySet>,
    pub replay_roots:
        Vec<std::sync::Arc<crate::_project::project_final_outputs::ProjectNoJoinReplayRoot>>,
    pub joined_route_stops: Vec<
        std::sync::Arc<
            crate::_project::project_final_outputs::ProjectEffectiveOutputCompletionTerminal,
        >,
    >,
    pub owners: Vec<std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>>,
    pub dependencies:
        Vec<std::sync::Arc<crate::_project::project_completion::ProjectCompletionDependency>>,
    pub schedule:
        Vec<std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>>,
    pub entries: Vec<crate::_project::project_final_outputs::ProjectEffectiveOutputCompletionEntry>,
    pub current_regions:
        Vec<std::sync::Arc<crate::_project::project_current_joins::ProjectCurrentJoinRegion>>,
    pub current_readiness: Vec<
        crate::py::ProjectConcreteJoinedRowSemanticsOrProjectNonConcreteJoinedRowSemanticsEtc7d2e43,
    >,
    pub current_tails:
        Vec<std::sync::Arc<crate::_project::project_joined_qualify::ProjectJoinedQualifySet>>,
    pub condition_authority:
        Option<std::sync::Arc<crate::_project::project_join_conditions::ProjectJoinConditionSet>>,
    pub operative_conditions:
        Option<crate::py::ProjectJoinConditionSetOrProjectJoinConditionCompletion>,
    pub input_scopes: Vec<
        std::sync::Arc<crate::_project::project_current_join_inputs::ProjectCurrentJoinInputScope>,
    >,
    pub allocation_events:
        Vec<crate::py::ProjectCurrentMaterializedInputOrProjectCurrentJoinRegion>,
    pub join_admissions:
        Vec<std::sync::Arc<crate::_project::project_final_outputs::ProjectCurrentJoinAdmission>>,
}
impl PartialEq for ProjectEffectiveOutputCompletion {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectEffectiveOutputCompletion {}
impl std::hash::Hash for ProjectEffectiveOutputCompletion {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectEffectiveOutputCompletion {
    /// py: line 2863 (`__post_init__`). `owners`, `dependencies` and `schedule` are the
    /// base's own (Python requires the identical tuples).
    pub fn new(
        ast: &Ast,
        base: Arc<crate::_project::project_completion::ProjectCompletion>,
        joined_qualifies: Arc<crate::_project::project_joined_qualify::ProjectJoinedQualifySet>,
        replay_roots: Vec<Arc<ProjectNoJoinReplayRoot>>,
        joined_route_stops: Vec<Arc<ProjectEffectiveOutputCompletionTerminal>>,
        entries: Vec<ProjectEffectiveOutputCompletionEntry>,
        current_regions: Vec<Arc<crate::_project::project_current_joins::ProjectCurrentJoinRegion>>,
        current_readiness: Vec<
            crate::py::ProjectConcreteJoinedRowSemanticsOrProjectNonConcreteJoinedRowSemanticsEtc7d2e43,
        >,
        current_tails: Vec<Arc<crate::_project::project_joined_qualify::ProjectJoinedQualifySet>>,
        condition_authority: Option<
            Arc<crate::_project::project_join_conditions::ProjectJoinConditionSet>,
        >,
        operative_conditions: Option<
            crate::py::ProjectJoinConditionSetOrProjectJoinConditionCompletion,
        >,
        input_scopes: Vec<
            Arc<crate::_project::project_current_join_inputs::ProjectCurrentJoinInputScope>,
        >,
        allocation_events: Vec<
            crate::py::ProjectCurrentMaterializedInputOrProjectCurrentJoinRegion,
        >,
    ) -> Arc<Self> {
        for (i, root) in replay_roots.iter().enumerate() {
            assert!(
                !replay_roots[..i]
                    .iter()
                    .any(|other| Arc::ptr_eq(other, root)),
                "ValueError: Completion overlay cannot repeat one replay root."
            );
        }
        assert!(
            joined_route_stops
                .iter()
                .all(|stop| { entries.iter().any(|entry| entry.is_base(&stop.base_entry)) }),
            "ValueError: A joined-route stop must keep its exact base entry."
        );
        assert!(
            Arc::ptr_eq(
                &joined_qualifies
                    .window_set
                    .aggregation_set
                    .filter_set
                    .completion,
                &base
            ),
            "ValueError: Completion overlay must retain exact Slice-7 authority."
        );
        assert!(
            entries.len() == base.owners.len()
                && entries
                    .iter()
                    .zip(&base.entries)
                    .zip(&base.owners)
                    .all(|((entry, base_entry), owner)| {
                        Arc::ptr_eq(&entry.owner(), owner)
                            && match entry {
                                ProjectEffectiveOutputCompletionEntry::ProjectExistingEffectiveOutput(_)
                                | ProjectEffectiveOutputCompletionEntry::ProjectEffectiveOutputTerminal(_) => {
                                    entry.is_base(base_entry)
                                }
                                _ => entry.base_entry() == *base_entry,
                            }
                    }),
            "ValueError: Completion overlay requires one exact entry per owner."
        );
        let join_admissions = current_regions
            .iter()
            .map(|region| {
                ProjectCurrentJoinAdmission::new(ast, Arc::clone(&base), Arc::clone(region))
            })
            .collect();
        let overlay = Self {
            owners: base.owners.clone(),
            dependencies: base.dependencies.clone(),
            schedule: base.schedule.clone(),
            base,
            joined_qualifies,
            replay_roots,
            joined_route_stops,
            entries,
            current_regions,
            current_readiness,
            current_tails,
            condition_authority,
            operative_conditions,
            input_scopes,
            allocation_events,
            join_admissions,
        };
        _validate_completion_overlay_membership(&overlay);
        Arc::new(overlay)
    }
    /// py: line 2945
    pub fn find_owner(
        &self,
        owner: &std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
    ) -> Vec<crate::_project::project_final_outputs::ProjectEffectiveOutputCompletionEntry> {
        self.entries
            .iter()
            .filter(|entry| Arc::ptr_eq(&entry.owner(), owner))
            .cloned()
            .collect()
    }
}

/// py: `_project/project_final_outputs.py:2954`
pub fn _derived_definition(
    owner: &std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
) -> crate::_project::project_final_outputs::_DerivedRelation {
    match &owner.definition {
        DefinitionOrValuesRelationDefEtcab6652::Definition(Definition::TableDef(id)) => {
            _DerivedRelation::TableDef(*id)
        }
        DefinitionOrValuesRelationDefEtcab6652::Definition(Definition::QueryDef(id)) => {
            _DerivedRelation::QueryDef(*id)
        }
        _ => panic!("TypeError: Final relation semantics require a table or query owner."),
    }
}

/// `definition.limit_clause`.
fn _limit_clause(ast: &Ast, definition: &_DerivedRelation) -> Option<Id<LimitClause>> {
    match *definition {
        _DerivedRelation::TableDef(id) => ast.get(id).limit_clause,
        _DerivedRelation::QueryDef(id) => ast.get(id).limit_clause,
    }
}

/// py: `_project/project_final_outputs.py:2964`
pub fn _source_location(
    ast: &pietto_ast::ast_nodes::Ast,
    expression: pietto_ast::ast_nodes::Expr,
) -> std::sync::Arc<pietto_diag::errors::SourceLocation> {
    let span = ast
        .node(expression.raw())
        .span()
        .expect("an expression is a Node");
    Arc::new(SourceLocation::new(
        span.path.as_deref().cloned(),
        span.line.into(),
        span.column.into(),
        Some(span.end_line.into()),
        Some(span.end_column.into()),
    ))
}

/// py: `_project/project_final_outputs.py:2975`
pub fn _validate_completed_field_source(
    ast: &Ast,
    output: &std::sync::Arc<crate::_project::project_final_outputs::ProjectCompletedOutputField>,
) {
    use crate::_project::model::ProjectRowResultRole as Role;
    use ProjectCompletedOutputSource as Source;
    let item_expression = ast.get(output.item).expression;
    let owner = &output.owner;
    let valid = match &output.source {
        Source::ProjectConcreteJoinedNamespaceExpression(source) => {
            Arc::ptr_eq(&source.namespace.binding_environment.ledger.owner, owner)
                && source.expression == item_expression
                && output.result_role == Role::OrdinaryRowValue
        }
        Source::ProjectJoinedStageOutputOccurrence(source) => {
            let expected_role = if source.role
                == crate::_project::project_joined_aggregation::ProjectJoinedStageOutputRole::GroupKey
            {
                Role::GroupKey
            } else {
                Role::AggregateResult
            };
            Arc::ptr_eq(&source.input_filter.entry.owner, owner)
                && source.selected_output_ordinal == output.selected_output_ordinal
                && source.item == output.item
                && source.output_name == output.output_name
                && output.result_role == expected_role
        }
        Source::ProjectSelectedWindowResultBinding(source) => {
            Arc::ptr_eq(
                &source
                    .computation
                    .input_namespace
                    .aggregation
                    .input_filter
                    .entry
                    .owner,
                owner,
            ) && source.selected_output_ordinal == output.selected_output_ordinal
                && source.item == output.item
                && source.output_name == output.output_name
                && output.result_role == Role::WindowResult
        }
        Source::ProjectNoJoinScalarExpression(source) => {
            Arc::ptr_eq(&source.owner, owner)
                && source.expression == item_expression
                && source.status == ProjectNoJoinScalarStatus::Concrete
                && output.result_role == Role::OrdinaryRowValue
        }
        Source::ProjectNoJoinGroupedOutput(source) => {
            Arc::ptr_eq(&source.select_fact, &output.select_fact)
                && Arc::ptr_eq(&source.field, &output.field)
                && _table_or_query(&_derived_definition(owner)) == source.readiness.definition
        }
        Source::ProjectModuleCollectReadFact(source) => {
            // The one Collect read of this SELECT item types its nested output.
            Arc::ptr_eq(&source.read.read.owner, owner)
                && Expr::CollectRelationExpr(source.expression(ast)) == item_expression
                && source
                    .resolved_type()
                    .is_some_and(|resolved| *output.field.resolved_type == *resolved)
                && output.field.nullability
                    == crate::_project::model::ProjectRowFieldNullability::NonNull
                && output.result_role == Role::OrdinaryRowValue
        }
        Source::ProjectModuleNestedCarryFact(source) => {
            Arc::ptr_eq(&source.owner, owner)
                && Arc::ptr_eq(&source.select_fact, &output.select_fact)
                && Arc::ptr_eq(&source.output_field, &output.field)
                && output.result_role == Role::OrdinaryRowValue
        }
        Source::ProjectModuleWindowOutputFact(source) => {
            Arc::ptr_eq(&source.owner, owner)
                && source.selected_output_ordinal == output.selected_output_ordinal
                && source.item == output.item
                && source.output_name.as_deref() == Some(output.output_name.as_str())
                && source.status
                    == crate::_project::module_semantic_fact_preservation::ProjectModuleCandidateBucketStatus::Concrete
                && output.result_role == Role::WindowResult
        }
    };
    assert!(
        valid,
        "ValueError: Completed field source must retain exact owner occurrence."
    );
}

/// py: `_project/project_final_outputs.py:3049`
pub fn _validate_relation_order_source(
    ast: &Ast,
    output: &std::sync::Arc<crate::_project::project_final_outputs::ProjectRelationOrderItem>,
) {
    use ProjectRelationOrderSource as Source;
    let owner = &output.owner;
    let name = match output.expression {
        Expr::NameExpr(id) => Some(ast.get(id).name.as_str()),
        _ => None,
    };
    let valid = match &output.source {
        Source::ProjectModuleSelectFact(source) => {
            Arc::ptr_eq(&source.owner, owner)
                && name.is_some()
                && source.output_name.as_deref() == name
                && source.aggregate_result_fact.is_none()
        }
        Source::ProjectConcreteJoinedNamespaceExpression(source) => {
            Arc::ptr_eq(&source.namespace.binding_environment.ledger.owner, owner)
                && source.expression == output.expression
                && Arc::ptr_eq(&source.value_type, &output.value_type)
        }
        Source::ProjectJoinedWindowInputBinding(source) => {
            Arc::ptr_eq(&source.aggregation.input_filter.entry.owner, owner)
                && name == Some(source.name.as_str())
                && Arc::ptr_eq(&source.value_type, &output.value_type)
        }
        Source::ProjectSelectedWindowResultBinding(source) => {
            Arc::ptr_eq(
                &source
                    .computation
                    .input_namespace
                    .aggregation
                    .input_filter
                    .entry
                    .owner,
                owner,
            ) && name == Some(source.output_name.as_str())
                && Arc::ptr_eq(&source.value_type, &output.value_type)
        }
        Source::ProjectNoJoinScalarExpression(source) => {
            Arc::ptr_eq(&source.owner, owner)
                && source.expression == output.expression
                && source.status == ProjectNoJoinScalarStatus::Concrete
                && source
                    .value_type
                    .as_ref()
                    .is_some_and(|value_type| Arc::ptr_eq(value_type, &output.value_type))
        }
        Source::ProjectModuleClauseDependencyFact(source) => {
            Arc::ptr_eq(&source.owner, owner)
                && source.role
                    == crate::_project::module_semantic_fact_preservation::ProjectModuleFactOccurrenceRole::GroupedOrder
                && source.source_occurrence
                    == crate::py::GroupByItemOrOrderItemOrNameExprOrCallExpr::OrderItem(output.item)
                && source.target_fields.len() == 1
                && *project_row_field_to_semantic_value_type(
                    &source.target_fields[0],
                    source.target_fields[0].nullability,
                    false,
                ) == *output.value_type
        }
        Source::ProjectModuleWindowOutputFact(source) => {
            Arc::ptr_eq(&source.owner, owner)
                && name.is_some()
                && source.output_name.as_deref() == name
                && Arc::ptr_eq(&_window_output_value_type(source), &output.value_type)
        }
    };
    assert!(
        valid,
        "ValueError: Relation order source must retain exact owner evidence."
    );
}

/// py: `_project/project_final_outputs.py:3103`
pub fn _collect_read(
    ast: &pietto_ast::ast_nodes::Ast,
    completion: &std::sync::Arc<crate::_project::project_completion::ProjectCompletion>,
    owner: &std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
    expression: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::CollectRelationExpr>,
) -> std::sync::Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleCollectReadFact>
{
    let matches: Vec<_> = _semantic_facts(completion, owner)
        .collect_reads
        .iter()
        .filter(|item| item.expression(ast) == expression)
        .cloned()
        .collect();
    assert!(
        matches.len() == 1,
        "ValueError: A Collect SELECT item requires its one read fact."
    );
    matches.into_iter().next().expect("one match")
}

/// py: `_project/project_final_outputs.py:3120`
///
/// The collected let's ORDER BY as its completion resolves it (D-S04-4 R4).
pub fn collect_read_ordering(
    ast: &Ast,
    read: &std::sync::Arc<
        crate::_project::module_semantic_fact_preservation::ProjectModuleCollectReadFact,
    >,
) -> crate::_project::project_final_outputs::ProjectRelationOrderingResult {
    use ProjectRelationOrderingResult as Result;
    let Some(target) = &read.target else {
        return Result::None;
    };
    if let Some(row) = &target.completed_row {
        return (row.ordering.clone()).map_or(Result::None, Result::ProjectRelationOrdering);
    }
    let (Some(input_state), Some(let_scope)) = (&target.input_state, &target.let_scope_facts)
    else {
        return Result::None;
    };
    let Some(input_schema) = &input_state.schema else {
        return Result::None;
    };
    let definition = _derived_definition(&target.owner);
    let nested = &target.nested_references.order;
    let ordering = _no_join_relation_ordering(
        ast,
        &target.owner,
        input_schema,
        let_scope,
        crate::_project::project_joined_aggregation::_mode(ast, &_table_or_query(&definition)),
        &target.clause_dependencies,
        &target.window_outputs,
        &existing_outputs(target),
        nested,
    );
    match &ordering {
        Result::ProjectRelationOrdering(concrete) if !nested.is_empty() => {
            Result::ProjectNonConcreteRelationOrdering(ProjectNonConcreteRelationOrdering::new(
                ast,
                Arc::clone(&target.owner),
                concrete.clause,
                ProjectRelationOrderingNonConcreteReason::ExpressionNonConcrete,
                ProjectRelationOrderingBlocker::Ordering(Arc::clone(concrete)),
                nested.clone(),
            ))
        }
        Result::ProjectNonConcreteRelationOrdering(refused) => {
            if let ProjectRelationOrderingBlocker::NoJoinScalar(blocker) = &refused.blocker
                && _no_join_fallback_is_absent(ast, blocker)
                && let Expr::NameExpr(name) = blocker.expression
                && derived!(ast, &definition, select_items)
                    .iter()
                    .any(|&item| {
                        crate::_project::model::_projection_output_name(ast, item).as_deref()
                            == Some(ast.get(name).name.as_str())
                    })
            {
                return Result::ProjectNonConcreteRelationOrdering(
                    ProjectNonConcreteRelationOrdering::new(
                        ast,
                        Arc::clone(&refused.owner),
                        refused.clause,
                        refused.reason,
                        ProjectRelationOrderingBlocker::Expression(blocker.expression),
                        nested.clone(),
                    ),
                );
            }
            ordering
        }
        _ => ordering,
    }
}

/// py: `_project/project_final_outputs.py:3174`
pub fn _semantic_facts(
    completion: &std::sync::Arc<crate::_project::project_completion::ProjectCompletion>,
    owner: &std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
) -> std::sync::Arc<
    crate::_project::module_semantic_fact_preservation::ProjectModuleRelationSemanticFacts,
> {
    let matches = completion.plan.semantic_facts.find_owner(owner);
    assert!(
        matches.len() == 1,
        "ValueError: Final output requires one exact historical semantic fact."
    );
    matches.into_iter().next().expect("one match")
}

/// py: `_project/project_final_outputs.py:3184`
pub fn _select_facts(
    ast: &Ast,
    completion: &std::sync::Arc<crate::_project::project_completion::ProjectCompletion>,
    owner: &std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
) -> Vec<std::sync::Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleSelectFact>>
{
    let facts = _semantic_facts(completion, owner).select_facts.clone();
    let items = derived!(ast, &_derived_definition(owner), select_items);
    assert!(
        facts.len() == items.len()
            && facts
                .iter()
                .zip(items)
                .enumerate()
                .all(|(ordinal, (fact, item))| {
                    Arc::ptr_eq(&fact.owner, owner)
                        && usize::try_from(fact.selected_output_ordinal) == Ok(ordinal)
                        && fact.item == *item
                }),
        "ValueError: Final output requires the exact historical select ledger."
    );
    facts
}

/// py: `_project/project_final_outputs.py:3202`
pub fn _output_names(
    ast: &Ast,
    definition: &crate::_project::project_final_outputs::_DerivedRelation,
) -> (
    Option<Vec<String>>,
    Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>>,
) {
    use pietto_semantic::semantic::relation_schemas::{
        _duplicate_projection_diagnostic, _projection_output_name, _unnamed_projection_diagnostic,
    };
    let items = derived!(ast, definition, select_items);
    let mut names = Vec::new();
    let mut diagnostics = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for item in items {
        let Some(name) = _projection_output_name(ast, *item) else {
            diagnostics.push(
                _unnamed_projection_diagnostic(
                    ast,
                    *item,
                    pietto_semantic::semantic::model::CheckMode::Strict,
                )
                .expect("AssertionError: Strict projection naming lost its diagnostic."),
            );
            continue;
        };
        if seen.contains(&name) {
            diagnostics.push(_duplicate_projection_diagnostic(ast, *item, &name));
        }
        seen.insert(name.clone());
        names.push(name);
    }
    if !diagnostics.is_empty() || names.len() != items.len() {
        return (None, diagnostics);
    }
    (Some(names), Vec::new())
}

/// py: `_project/project_final_outputs.py:3225`
pub fn _entry_schema(
    entry: &crate::_project::project_final_outputs::ProjectConcreteEffectiveOutputEntry,
) -> std::sync::Arc<crate::_project::model::ProjectRowSchema> {
    use ProjectConcreteEffectiveOutputEntry as Entry;
    match entry {
        Entry::ProjectCompletedEffectiveOutput(entry) => Arc::clone(&entry.schema),
        Entry::ProjectCompletedSetOutput(entry) => Arc::clone(&entry.schema),
        Entry::ProjectCompletedValuesOutput(entry) => Arc::clone(&entry.schema),
        Entry::ProjectExistingEffectiveOutput(entry) => {
            let state = &entry.fragment.semantic_facts().state;
            match &state.schema {
                Some(schema)
                    if state.status
                        == crate::_project::model::ProjectRelationRowSchemaStatus::Concrete
                        && !schema.is_unknown =>
                {
                    Arc::clone(schema)
                }
                _ => panic!("ValueError: Historical effective output requires a concrete schema."),
            }
        }
    }
}

/// py: `_project/project_final_outputs.py:3248`
pub fn _entry_row_domain(
    entry: &crate::_project::project_final_outputs::ProjectConcreteEffectiveOutputEntry,
) -> crate::_project::project_final_outputs::ProjectPreservedRowDomainAuthority {
    use ProjectConcreteEffectiveOutputEntry as Entry;
    use ProjectPreservedRowDomainAuthority as Authority;
    match entry {
        Entry::ProjectCompletedEffectiveOutput(entry) => {
            Authority::ProjectCompletedRowDomain(Arc::clone(&entry.row_domain))
        }
        Entry::ProjectCompletedSetOutput(entry) => {
            Authority::ProjectCompletedRowDomain(Arc::clone(&entry.row_domain))
        }
        Entry::ProjectCompletedValuesOutput(entry) => {
            Authority::ProjectCompletedRowDomain(Arc::clone(&entry.row_domain))
        }
        Entry::ProjectExistingEffectiveOutput(entry) => {
            Authority::ProjectIRProvidedIntrinsicGrain(Arc::clone(&entry.properties.grain))
        }
    }
}

/// py: `_project/project_final_outputs.py:3265` (`item is retained` pairwise;
/// `==` on these Arcs and union enums is Python identity).
pub fn _same_objects<T: PartialEq>(actual: &[T], expected: &[T]) -> bool {
    actual == expected
}

/// py: `_project/project_final_outputs.py:3271`
pub fn _is_exact_member<T: PartialEq>(value: &T, retained: &[T]) -> bool {
    retained.contains(value)
}

impl PartialEq for ProjectPreservedRowDomainAuthority {
    /// Python identity.
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (
                Self::ProjectIRProvidedIntrinsicGrain(a),
                Self::ProjectIRProvidedIntrinsicGrain(b),
            ) => Arc::ptr_eq(a, b),
            (Self::ProjectCompletedRowDomain(a), Self::ProjectCompletedRowDomain(b)) => {
                Arc::ptr_eq(a, b)
            }
            _ => false,
        }
    }
}

/// py: `_project/project_final_outputs.py:3275`
pub fn _validate_projection_domain(
    owner: &std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
    base_entry: &crate::_project::project_completion::ProjectEffectiveOutputEntry,
    root: &crate::_project::project_final_outputs::ProjectFinalOutputRoot,
    domain: &std::sync::Arc<crate::_project::project_final_outputs::ProjectCompletedRowDomain>,
) {
    use ProjectGroupedRowDomainBasis as Basis;
    let (mode, valid_root, grouped_basis, preserved) = match root {
        ProjectFinalOutputRoot::ProjectConcreteJoinedQualify(root) => {
            let aggregation = &root.window_stage.input_aggregation;
            let grouped_basis: Vec<Basis> = aggregation
                .group_keys
                .iter()
                .map(|key| match key {
                    ProjectJoinedAnyGroupKey::ProjectJoinedGroupKeyOccurrence(key) => {
                        Basis::ProjectJoinedGroupKeyOccurrence(Arc::clone(key))
                    }
                    ProjectJoinedAnyGroupKey::ProjectJoinedComputedGroupKeyOccurrence(key) => {
                        Basis::ProjectJoinedComputedGroupKeyOccurrence(Arc::clone(key))
                    }
                })
                .collect();
            (
                aggregation.mode,
                Arc::ptr_eq(&aggregation.input_filter.entry.owner, owner)
                    && *base_entry
                        == ProjectEffectiveOutputEntry::ProjectEffectiveOutputTerminal(Arc::clone(
                            &aggregation.input_filter.entry,
                        )),
                grouped_basis,
                ProjectPreservedRowDomainAuthority::ProjectIRProvidedIntrinsicGrain(
                    root.preservation.intrinsic_grain(),
                ),
            )
        }
        ProjectFinalOutputRoot::ProjectConcreteNoJoinReplay(root) => {
            let grouped_basis = root
                .aggregate_readiness
                .iter()
                .flat_map(|readiness| &readiness.dependency_facts)
                .filter(|fact| {
                    fact.kind
                        == crate::_project::aggregate_grouped_clause_facts::ProjectRelationClauseDependencyKind::GroupKeyInput
                })
                .map(|fact| Basis::ProjectRelationClauseDependencyFact(Arc::clone(fact)))
                .collect();
            (
                root.mode,
                Arc::ptr_eq(&root.owner, owner) && root.base_entry == *base_entry,
                grouped_basis,
                _entry_row_domain(&root.upstream_entry),
            )
        }
    };
    assert!(
        valid_root,
        "ValueError: Completed output root must retain the exact owner/base entry."
    );
    let valid_domain = match mode {
        ProjectJoinedAggregationMode::Absent => {
            domain.kind == ProjectCompletedRowDomainKind::Preserved
                && domain.preserved.as_ref() == Some(&preserved)
                && domain.grouped_basis.is_empty()
        }
        ProjectJoinedAggregationMode::Grouped => {
            domain.kind == ProjectCompletedRowDomainKind::Grouped
                && domain.preserved.is_none()
                && _same_objects(&domain.grouped_basis, &grouped_basis)
        }
        _ => {
            domain.kind == ProjectCompletedRowDomainKind::Global
                && domain.preserved.is_none()
                && domain.grouped_basis.is_empty()
        }
    };
    assert!(
        valid_domain,
        "ValueError: Completed output row domain must match its exact stage root."
    );
}

/// py: `_project/project_final_outputs.py:3331`
pub fn _validate_completed_output_root(
    ast: &Ast,
    output: &std::sync::Arc<
        crate::_project::project_final_outputs::ProjectCompletedEffectiveOutput,
    >,
) {
    let root = &output.root;
    let mut domain = &output.row_domain;
    let distinct = domain.distinct.as_ref();
    assert!(
        derived!(ast, &_derived_definition(&output.owner), distinct_clause).is_none()
            == distinct.is_none(),
        "ValueError: Completed output cannot erase authored DISTINCT."
    );
    if let Some(distinct) = distinct {
        assert!(
            distinct.root == *root
                && _same_objects(&distinct.fields, &output.fields)
                && Arc::ptr_eq(&distinct.owner, &output.owner),
            "ValueError: DISTINCT cannot substitute an alternate projection/root."
        );
        assert!(
            distinct.ordering == output.ordering,
            "ValueError: DISTINCT cannot substitute another ORDER root."
        );
        assert!(
            distinct.global_input == _distinct_global_input(ast, root, &distinct.input_domain),
            "ValueError: DISTINCT must retain exact input cardinality posture."
        );
        _validate_distinct_projection(ast, root, &output.fields);
        _validate_distinct_order_proofs(ast, distinct);
        domain = &distinct.input_domain;
    }
    _validate_projection_domain(&output.owner, &output.base_entry, root, domain);
    _validate_completed_output_sources(output);
    for selected in &output.fields {
        assert!(
            _same_objects(
                &selected.type_sources,
                &_selected_type_sources(ast, &output.root, selected)
            ),
            "ValueError: Completed SELECT type images lost their exact input fields."
        );
    }
}

/// py: `_project/project_final_outputs.py:3364`
pub fn _validate_completed_output_sources(
    output: &std::sync::Arc<
        crate::_project::project_final_outputs::ProjectCompletedEffectiveOutput,
    >,
) {
    assert!(
        output
            .fields
            .iter()
            .all(|field| _completed_field_source_is_rooted(&field.source, &output.root)),
        "ValueError: Completed field source must retain its exact entry root."
    );
    assert!(
        output.ordering.as_ref().is_none_or(|ordering| ordering
            .items
            .iter()
            .all(|item| _relation_order_source_is_rooted(item, &output.fields, &output.root))),
        "ValueError: Relation ORDER source must retain its exact entry root."
    );
}

/// py: `_project/project_final_outputs.py:3379`
pub fn _completed_field_source_is_rooted(
    source: &crate::_project::project_final_outputs::ProjectCompletedOutputSource,
    root: &crate::_project::project_final_outputs::ProjectFinalOutputRoot,
) -> bool {
    use ProjectCompletedOutputSource as Source;
    match (source, root) {
        (Source::ProjectModuleCollectReadFact(source), _) => {
            let owner = match root {
                ProjectFinalOutputRoot::ProjectConcreteJoinedQualify(root) => {
                    &root.window_stage.input_aggregation.input_filter.entry.owner
                }
                ProjectFinalOutputRoot::ProjectConcreteNoJoinReplay(root) => &root.owner,
            };
            Arc::ptr_eq(&source.read.read.owner, owner)
        }
        (
            Source::ProjectModuleNestedCarryFact(source),
            ProjectFinalOutputRoot::ProjectConcreteJoinedQualify(root),
        ) => {
            let input_filter = &root.window_stage.input_aggregation.input_filter;
            Arc::ptr_eq(&source.owner, &input_filter.entry.owner)
                && source
                    .namespace
                    .as_ref()
                    .is_some_and(|namespace| Arc::ptr_eq(namespace, &input_filter.namespace))
        }
        (
            Source::ProjectModuleNestedCarryFact(source),
            ProjectFinalOutputRoot::ProjectConcreteNoJoinReplay(root),
        ) => Arc::ptr_eq(&source.owner, &root.owner) && source.namespace.is_none(),
        (_, ProjectFinalOutputRoot::ProjectConcreteJoinedQualify(root)) => {
            let stage = &root.window_stage;
            let aggregation = &stage.input_aggregation;
            match source {
                Source::ProjectConcreteJoinedNamespaceExpression(source) => {
                    Arc::ptr_eq(&source.namespace, &aggregation.input_filter.namespace)
                }
                Source::ProjectJoinedStageOutputOccurrence(source) => {
                    _is_exact_member(source, &aggregation.stage_outputs)
                }
                Source::ProjectSelectedWindowResultBinding(source) => {
                    _is_exact_member(source, &stage.selected_results)
                }
                _ => false,
            }
        }
        (_, ProjectFinalOutputRoot::ProjectConcreteNoJoinReplay(root)) => match source {
            Source::ProjectNoJoinScalarExpression(source) => {
                Arc::ptr_eq(&source.input_schema, &root.input_schema)
                    && Arc::ptr_eq(&source.let_scope, &root.let_scope)
            }
            Source::ProjectNoJoinGroupedOutput(source) => root
                .aggregate_readiness
                .as_ref()
                .is_some_and(|readiness| Arc::ptr_eq(&source.readiness, readiness)),
            Source::ProjectModuleWindowOutputFact(source) => {
                _is_exact_member(source, &root.window_outputs)
            }
            _ => false,
        },
    }
}

/// py: `_project/project_final_outputs.py:3421`
pub fn _relation_order_source_is_rooted(
    item: &ProjectRelationOrderItem,
    fields: &[Arc<ProjectCompletedOutputField>],
    root: &crate::_project::project_final_outputs::ProjectFinalOutputRoot,
) -> bool {
    use ProjectRelationOrderSource as Source;
    let source = &item.source;
    if let Source::ProjectModuleSelectFact(source) = source {
        return _completed_outputs(fields).iter().any(|(fact, field)| {
            Arc::ptr_eq(fact, source) && *_output_type(field) == *item.value_type
        });
    }
    match root {
        ProjectFinalOutputRoot::ProjectConcreteJoinedQualify(root) => {
            let stage = &root.window_stage;
            match source {
                Source::ProjectConcreteJoinedNamespaceExpression(source) => Arc::ptr_eq(
                    &source.namespace,
                    &stage.input_aggregation.input_filter.namespace,
                ),
                Source::ProjectJoinedWindowInputBinding(source) => {
                    _is_exact_member(source, &stage.pre_window.bindings)
                }
                Source::ProjectSelectedWindowResultBinding(source) => {
                    _is_exact_member(source, &stage.selected_results)
                }
                _ => false,
            }
        }
        ProjectFinalOutputRoot::ProjectConcreteNoJoinReplay(root) => match source {
            Source::ProjectNoJoinScalarExpression(source) => {
                Arc::ptr_eq(&source.input_schema, &root.input_schema)
                    && Arc::ptr_eq(&source.let_scope, &root.let_scope)
            }
            Source::ProjectModuleClauseDependencyFact(source) => {
                _is_exact_member(source, &root.clause_dependencies)
            }
            Source::ProjectModuleWindowOutputFact(source) => {
                _is_exact_member(source, &root.window_outputs)
            }
            _ => false,
        },
    }
}

/// py: `_project/project_final_outputs.py:3448`
pub fn _entry_replay_root(
    entry: &crate::_project::project_final_outputs::ProjectEffectiveOutputCompletionEntry,
) -> Option<std::sync::Arc<crate::_project::project_final_outputs::ProjectNoJoinReplayRoot>> {
    match entry {
        ProjectEffectiveOutputCompletionEntry::ProjectCompletedEffectiveOutput(entry) => {
            match &entry.root {
                ProjectFinalOutputRoot::ProjectConcreteNoJoinReplay(root) => {
                    Some(Arc::clone(&root.replay_root))
                }
                ProjectFinalOutputRoot::ProjectConcreteJoinedQualify(_) => None,
            }
        }
        ProjectEffectiveOutputCompletionEntry::ProjectEffectiveOutputCompletionTerminal(entry) => {
            entry.replay_root.clone()
        }
        _ => None,
    }
}

/// py: `_project/project_final_outputs.py:3461`
pub fn _validate_completion_overlay_membership(
    overlay: &crate::_project::project_final_outputs::ProjectEffectiveOutputCompletion,
) {
    use ProjectEffectiveOutputCompletionEntry as E;
    use ProjectEffectiveOutputCompletionTerminalReason as Reason;
    let id = |owner: &Arc<ProjectDeclarationOccurrence>| Arc::as_ptr(owner) as usize;
    let by_owner: IndexMap<usize, &E> = overlay
        .entries
        .iter()
        .map(|entry| (id(&entry.owner()), entry))
        .collect();
    let mut available: Vec<E> = overlay
        .base
        .topology
        .blocked_owners
        .iter()
        .map(|owner| by_owner[&id(owner)].clone())
        .collect();
    for owner in &overlay.schedule {
        let entry = by_owner[&id(owner)];
        let scope = match entry {
            E::ProjectCompletedSetOutput(entry) => Some(&entry.root.scope),
            E::ProjectEffectiveOutputCompletionTerminal(entry) => match &entry.blocker {
                ProjectCompletionBlocker::ProjectSetFailure(failure) => Some(&failure.scope),
                _ => None,
            },
            _ => None,
        };
        if let Some(scope) = scope {
            assert!(
                Arc::ptr_eq(&scope.completion, &overlay.base)
                    && _same_objects(&scope.available, &available),
                "ValueError: Set scope must retain the exact current producer prefix."
            );
        }
        available.push(entry.clone());
    }
    let current = _validate_current_inventory(overlay);
    let expected_replay_roots: Vec<_> = overlay
        .schedule
        .iter()
        .flat_map(|owner| overlay.find_owner(owner))
        .filter_map(|entry| _entry_replay_root(&entry))
        .collect();
    assert!(
        overlay.replay_roots.len() == expected_replay_roots.len()
            && overlay
                .replay_roots
                .iter()
                .zip(&expected_replay_roots)
                .all(|(actual, expected)| Arc::ptr_eq(actual, expected)),
        "ValueError: Completion overlay requires every exact owner-local replay root."
    );
    for (entry, base_entry) in overlay.entries.iter().zip(&overlay.base.entries) {
        match entry {
            E::ProjectCompletedValuesOutput(entry) => {
                assert!(
                    matches!(base_entry, ProjectEffectiveOutputEntry::ProjectEffectiveOutputTerminal(base)
                        if Arc::ptr_eq(base, &entry.base_entry)),
                    "ValueError: VALUES output is detached from its exact completion root."
                );
                entry.validate();
                continue;
            }
            E::ProjectCompletedSetOutput(entry) => {
                assert!(
                    entry.base_entry() == *base_entry
                        && Arc::ptr_eq(&entry.root.scope.completion, &overlay.base),
                    "ValueError: Set output is detached from its exact completion root."
                );
                entry.validate();
                continue;
            }
            E::ProjectEffectiveOutputCompletionTerminal(terminal)
                if terminal.reason == Reason::SetNonConcrete =>
            {
                assert!(
                    matches!(&terminal.blocker, ProjectCompletionBlocker::ProjectSetFailure(failure)
                        if Arc::ptr_eq(&failure.scope.completion, &overlay.base)),
                    "ValueError: Set failure is detached from its exact completion root."
                );
                continue;
            }
            _ => {}
        }
        if let E::ProjectCompletedEffectiveOutput(completed) = entry
            && let Some(distinct) = &completed.row_domain.distinct
        {
            assert!(
                Arc::ptr_eq(
                    &distinct.types,
                    &overlay
                        .base
                        .plan
                        .attribution
                        ._authority
                        .type_source_resolutions
                ),
                "ValueError: DISTINCT type evidence must retain the exact completion root."
            );
        }
        if let E::ProjectEffectiveOutputCompletionTerminal(terminal) = entry
            && let Some(inputs) = &terminal.current_inputs
        {
            assert!(
                Arc::ptr_eq(&inputs.completion, &overlay.base)
                    && overlay
                        .input_scopes
                        .iter()
                        .any(|scope| Arc::ptr_eq(scope, inputs)),
                "ValueError: Current terminal requires its exact retained input scope."
            );
            if terminal.reason == Reason::CurrentJoinConditionNonConcrete {
                let retained = match &overlay.operative_conditions {
                    Some(crate::py::ProjectJoinConditionSetOrProjectJoinConditionCompletion::ProjectJoinConditionSet(set)) => Some(&set.entries),
                    Some(crate::py::ProjectJoinConditionSetOrProjectJoinConditionCompletion::ProjectJoinConditionCompletion(set)) => Some(&set.entries),
                    None => None,
                };
                assert!(
                    matches!((retained, &terminal.blocker), (Some(retained), ProjectCompletionBlocker::JoinConditions(items))
                        if items.iter().all(|item| retained.iter().any(|kept| Arc::ptr_eq(item, kept)))),
                    "ValueError: Current terminal cannot substitute alternate condition failures."
                );
            }
            continue;
        }
        let owner = entry.owner();
        if let Some((region, readiness, result)) = current.get(&id(&owner)) {
            let valid = match (result, entry) {
                (None, E::ProjectEffectiveOutputCompletionTerminal(terminal)) => {
                    terminal.current_region.as_ref().is_some_and(|found| Arc::ptr_eq(found, region))
                        && match (&terminal.blocker, readiness) {
                            (
                                ProjectCompletionBlocker::ProjectNonConcreteJoinedRowSemantics(blocker),
                                crate::py::ProjectConcreteJoinedRowSemanticsOrProjectNonConcreteJoinedRowSemanticsEtc7d2e43::ProjectNonConcreteJoinedRowSemantics(readiness),
                            ) => Arc::ptr_eq(blocker, readiness),
                            _ => false,
                        }
                }
                (Some(result), E::ProjectCompletedEffectiveOutput(completed)) => {
                    _same_root(&completed.root, result)
                }
                (Some(result), E::ProjectEffectiveOutputCompletionTerminal(terminal)) => {
                    terminal.current_region.as_ref().is_some_and(|found| Arc::ptr_eq(found, region))
                        && terminal.joined_qualify.as_ref() == Some(result)
                }
                _ => false,
            };
            assert!(
                valid,
                "ValueError: Current completion must retain its exact local tail root."
            );
            continue;
        }
        if let ProjectEffectiveOutputEntry::ProjectEffectiveOutputTerminal(base) = base_entry
            && base.reason
                == crate::_project::project_completion::ProjectEffectiveOutputTerminalReason::JoinedTailPending
        {
            let matches: Vec<_> = overlay
                .joined_qualifies
                .results
                .iter()
                .filter(|result| Arc::ptr_eq(&_joined_result_owner(result), &owner))
                .collect();
            let [result] = matches[..] else {
                panic!("ValueError: Completion overlay requires one exact Slice-11 result.");
            };
            let valid = match entry {
                E::ProjectCompletedEffectiveOutput(completed) => {
                    matches!(result, crate::_project::project_joined_qualify::ProjectJoinedQualifyResult::ProjectConcreteJoinedQualify(_))
                        && _same_root(&completed.root, result)
                }
                E::ProjectEffectiveOutputCompletionTerminal(terminal) => {
                    terminal.joined_qualify.as_ref() == Some(result)
                }
                _ => false,
            };
            assert!(
                valid,
                "ValueError: Completion entry must retain its exact Slice-11 result."
            );
            continue;
        }
        if !matches!(
            entry,
            E::ProjectCompletedEffectiveOutput(_) | E::ProjectEffectiveOutputCompletionTerminal(_)
        ) {
            continue;
        }
        let dependencies = base_entry.dependencies();
        assert!(
            dependencies.len() == 1,
            "ValueError: No-JOIN completion requires one exact upstream entry."
        );
        let upstream = overlay.find_owner(&dependencies[0].target);
        let [retained] = &upstream[..] else {
            panic!("ValueError: No-JOIN completion requires one exact upstream entry.");
        };
        let valid = match entry {
            E::ProjectCompletedEffectiveOutput(completed) => matches!(&completed.root,
                ProjectFinalOutputRoot::ProjectConcreteNoJoinReplay(root)
                    if root.upstream_entry.is_completion_entry(retained)),
            E::ProjectEffectiveOutputCompletionTerminal(terminal) => {
                terminal.joined_qualify.is_none()
                    && terminal.upstream_entry.as_ref() == Some(retained)
            }
            _ => unreachable!("filtered above"),
        };
        assert!(
            valid,
            "ValueError: No-JOIN completion requires its exact upstream overlay entry."
        );
    }
}

/// `root is result` across the completed-root and joined-QUALIFY unions.
fn _same_root(
    root: &ProjectFinalOutputRoot,
    result: &crate::_project::project_joined_qualify::ProjectJoinedQualifyResult,
) -> bool {
    matches!((root, result), (
        ProjectFinalOutputRoot::ProjectConcreteJoinedQualify(root),
        crate::_project::project_joined_qualify::ProjectJoinedQualifyResult::ProjectConcreteJoinedQualify(result),
    ) if Arc::ptr_eq(root, result))
}

/// py: `_project/project_final_outputs.py:3644`
pub fn _project_type_symbols(
    fields: &[std::sync::Arc<crate::_project::model::ProjectRowField>],
) -> indexmap::IndexMap<String, std::sync::Arc<crate::_project::model::ProjectSymbol>> {
    let mut symbols: indexmap::IndexMap<String, Arc<crate::_project::model::ProjectSymbol>> =
        indexmap::IndexMap::new();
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
    value_type: &std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
    role: crate::_project::model::ProjectRowResultRole,
    type_symbols: &indexmap::IndexMap<
        String,
        std::sync::Arc<crate::_project::model::ProjectSymbol>,
    >,
    provenance_kind: crate::_project::model::ProjectRowFieldProvenanceKind,
    location: &std::sync::Arc<pietto_diag::errors::SourceLocation>,
    field_def: Option<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::FieldDef>>,
) -> Option<std::sync::Arc<crate::_project::model::ProjectRowField>> {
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

/// py: `_project/project_final_outputs.py:3696`
pub fn _completed_field_identity(
    owner: &std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
    position: i64,
    name: &str,
) -> std::sync::Arc<crate::_project::model::ProjectModuleRowFieldIdentity> {
    let identity = crate::_project::model::ProjectModuleRowFieldIdentity {
        owner: crate::_project::module_attribution::_declaration_identity(owner),
        kind: crate::_project::model::ProjectModuleRowFieldKind::RelationOutput,
        field_position: position,
        name: name.to_owned(),
    };
    identity
        .__post_init__()
        .expect("a relation output is a valid row field identity");
    Arc::new(identity)
}

/// py: `_project/project_final_outputs.py:3708`
pub fn _completed_field(
    ast: &Ast,
    owner: &std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
    select_fact: &std::sync::Arc<
        crate::_project::module_semantic_fact_preservation::ProjectModuleSelectFact,
    >,
    name: &str,
    row_field: &std::sync::Arc<crate::_project::model::ProjectRowField>,
    source: &crate::_project::project_final_outputs::ProjectCompletedOutputSource,
) -> std::sync::Arc<crate::_project::project_final_outputs::ProjectCompletedOutputField> {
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
    owner: &std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
    completion: Option<&std::sync::Arc<crate::_project::project_completion::ProjectCompletion>>,
    available: &[crate::_project::project_final_outputs::ProjectEffectiveOutputCompletionEntry],
    input_schema: &std::sync::Arc<crate::_project::model::ProjectRowSchema>,
    let_scope: &std::sync::Arc<crate::_project::let_scope_facts::ProjectRelationLetScopeFacts>,
    let_values: &indexmap::IndexMap<String, pietto_ast::ast_nodes::Expr>,
    expression: pietto_ast::ast_nodes::Expr,
    read_types: Option<
        &indexmap::IndexMap<
            pietto_ast::ast_nodes::Expr,
            std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
        >,
    >,
    captures: Option<
        &indexmap::IndexMap<
            pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::CapturedFieldExpr>,
            crate::py::ValueTypeOrDiagnostic,
        >,
    >,
    predicate_expressions: &[std::sync::Arc<
        crate::_project::project_relationship_predicates::ProjectRelationshipPredicateExpression,
    >],
) -> std::sync::Arc<crate::_project::project_final_outputs::ProjectNoJoinScalarExpression> {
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

/// `_analyze_no_join_scalar` after its predicate record is selected; with no predicate
/// expressions (the ORDER keys) the record is `None` and the arena is not written.
pub fn _analyze_no_join_scalar_record(
    ast: &Ast,
    owner: &Arc<ProjectDeclarationOccurrence>,
    completion: Option<&Arc<crate::_project::project_completion::ProjectCompletion>>,
    available: &[ProjectEffectiveOutputCompletionEntry],
    input_schema: &Arc<crate::_project::model::ProjectRowSchema>,
    let_scope: &Arc<crate::_project::let_scope_facts::ProjectRelationLetScopeFacts>,
    let_values: &IndexMap<String, Expr>,
    expression: Expr,
    read_types: Option<&IndexMap<Expr, Arc<ValueType>>>,
    captures: Option<
        &IndexMap<Id<pietto_ast::ast_nodes::CapturedFieldExpr>, crate::py::ValueTypeOrDiagnostic>,
    >,
    record: Option<Arc<crate::_project::project_relationship_predicates::ProjectRelationshipPredicateExpression>>,
) -> Arc<ProjectNoJoinScalarExpression> {
    let _frames = pietto_semantic::semantic::expressions::PythonFrames::enter(1); // py: `_analyze_no_join_scalar`
    use crate::_project::existence_values::{ProjectAnyField, ProjectAnyLetValue};
    let definition = _derived_definition(owner);
    let normalized = record
        .as_ref()
        .map_or(expression, |record| record.expression);
    let failed_calls: &[_] = record.as_ref().map_or(&[], |record| &record.failed_calls);
    let mut any_values = Vec::new();
    if let Some(completion) = completion {
        let root = &completion
            .verification
            .root
            .join_regions
            .uses
            .semantic_result;
        let resolution = _semantic_facts(completion, owner).resolution.clone();
        let outer_fields: Vec<_> = resolution
            .map(|resolution| {
                input_schema
                    .fields
                    .values()
                    .map(|field| {
                        Arc::new(ProjectAnyField {
                            binding: crate::py::ProjectAnyRowBindingOrProjectRelationBindingOccurrenceEtc091b0c::ProjectResolvedModuleRelationReference(Arc::clone(&resolution)),
                            source_field: crate::py::ProjectRowFieldOrProjectJoinConditionFieldEtc1f7dc7::ProjectRowField(Arc::clone(field)),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        let let_value_facts: Vec<_> = let_scope
            .bindings
            .iter()
            .filter_map(|&binding| {
                let name = &ast.get(binding).name;
                let value_type = let_scope.value_types.get(name)?;
                Some(Arc::new(ProjectAnyLetValue {
                    binding,
                    expression: *let_values.get(name).expect("KeyError: let value"),
                    value_type: Arc::clone(value_type),
                    authority: crate::py::ProjectJoinedLetValueOrProjectRelationLetScopeFacts::ProjectRelationLetScopeFacts(Arc::clone(let_scope)),
                }))
            })
            .collect();
        any_values = crate::_project::existence_values::analyze_any_values(
            ast,
            root,
            owner,
            expression,
            normalized,
            &outer_fields,
            &let_value_facts,
            available,
            record
                .as_ref()
                .map_or(&[], |record| &record.any_expressions),
            record.as_ref().map(|record| record.any_bindings.as_slice()),
            failed_calls,
        );
    }
    let mut value_types = crate::_project::row_expression_type_facts::scalar_read_types_within(
        ast, normalized, read_types,
    );
    for value in &any_values {
        value_types.extend(
            value
                .value_types
                .iter()
                .map(|(key, item)| (*key, Arc::clone(item))),
        );
    }
    let mut diagnostics: Vec<Arc<Diagnostic>> = record
        .as_ref()
        .map(|record| record.diagnostics.clone())
        .unwrap_or_default();
    diagnostics.extend(
        any_values
            .iter()
            .flat_map(|value| value.diagnostics.iter().cloned()),
    );
    let seed_types = value_types.clone();
    let from_clause = ast.get(*derived!(ast, &definition, from_clause));
    let qualifier = from_clause
        .binding_name
        .as_deref()
        .unwrap_or(&from_clause.source_name);
    // shortcut: sem's plain `infer_row_expression` (`let:` values as a plain map, although
    // `checked_let_values` may give a `LetValues`: one keeps the forms it writes in one arena,
    // and the callers share it across analyses that each type a fresh copy); move to
    // `infer_row_expression_in` once the project threads one arena with its `Lets`.
    let infer = |schema: &pietto_semantic::semantic::model::RowSchema,
                 found: &mut Vec<Arc<Diagnostic>>,
                 types: &mut IndexMap<Expr, Arc<ValueType>>| {
        let _frames = pietto_semantic::semantic::expressions::PythonFrames::enter(1); // py: `infer`
        pietto_semantic::semantic::expressions::infer_row_expression(
            ast,
            normalized,
            schema,
            types,
            found,
            true,
            Some(qualifier),
            Some(&let_scope.value_types),
            Some(let_values),
            None,
            None,
            read_types,
            captures,
            failed_calls,
        )
    };
    let start = crate::_project::row_expression_type_facts::each_diagnostic_once(&mut diagnostics);
    let value_type = infer(
        &crate::_project::row_expression_type_facts::project_row_schema_to_semantic_row_schema(
            input_schema,
            false,
        ),
        &mut diagnostics,
        &mut value_types,
    );
    crate::_project::row_expression_type_facts::add_shape_typed_diagnostics(
        input_schema,
        &mut diagnostics,
        start,
        &mut |schema, found| {
            infer(schema, found, &mut seed_types.clone());
        },
    );
    value_types.insert(expression, Arc::clone(&value_type));
    let status = if value_type.kind == ValueTypeKind::Unknown
        || diagnostics
            .iter()
            .any(|item| item.severity == Severity::Error)
    {
        ProjectNoJoinScalarStatus::TypeNonConcrete
    } else {
        ProjectNoJoinScalarStatus::Concrete
    };
    ProjectNoJoinScalarExpression::new(
        ast,
        Arc::clone(owner),
        Arc::clone(input_schema),
        Arc::clone(let_scope),
        expression,
        status,
        Some(value_type),
        value_types,
        diagnostics,
        any_values,
        record,
    )
}

/// py: `_project/project_final_outputs.py:3839`
pub fn _no_join_where(
    ast: &mut Ast,
    owner: &std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
    completion: Option<&std::sync::Arc<crate::_project::project_completion::ProjectCompletion>>,
    available: &[crate::_project::project_final_outputs::ProjectEffectiveOutputCompletionEntry],
    input_schema: &std::sync::Arc<crate::_project::model::ProjectRowSchema>,
    let_scope: &std::sync::Arc<crate::_project::let_scope_facts::ProjectRelationLetScopeFacts>,
    read_types: Option<
        &indexmap::IndexMap<
            pietto_ast::ast_nodes::Expr,
            std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
        >,
    >,
    captures: Option<
        &indexmap::IndexMap<
            pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::CapturedFieldExpr>,
            crate::py::ValueTypeOrDiagnostic,
        >,
    >,
    predicate_expressions: &[std::sync::Arc<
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

/// py: `_project/project_final_outputs.py:3935`
pub fn _relation_limit(
    ast: &Ast,
    owner: &std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
) -> crate::_project::project_final_outputs::ProjectRelationLimitResult {
    let Some(clause) = _limit_clause(ast, &_derived_definition(owner)) else {
        return ProjectRelationLimitResult::None;
    };
    let expression = ast.get(clause).expression;
    // `check_relation_limits(Script(definitions=(definition,)))`: the one
    // definition's limit is its only possible diagnostic.
    let Some((operand, value)) = resolved_limit(ast, expression) else {
        let span = ast
            .node(expression.raw())
            .span()
            .expect("an expression is a Node");
        let diagnostic = Diagnostic::new(
            "PIE-S2307",
            Severity::Error,
            _INVALID_LIMIT_MESSAGE,
            Arc::new(SourceLocation::new(
                span.path.as_deref().cloned(),
                span.line.into(),
                span.column.into(),
                Some(span.end_line.into()),
                Some(span.end_column.into()),
            )),
            None,
        );
        return ProjectRelationLimitResult::ProjectNonConcreteRelationLimit(
            ProjectNonConcreteRelationLimit::new(ast, owner, clause, vec![Arc::new(diagnostic)]),
        );
    };
    ProjectRelationLimitResult::ProjectRelationLimit(ProjectRelationLimit::new(
        ast, owner, clause, operand, value,
    ))
}

/// py: `_project/project_final_outputs.py:3966`
pub fn _joined_type_symbols(
    aggregation: &std::sync::Arc<
        crate::_project::project_joined_aggregation::ProjectConcreteJoinedAggregation,
    >,
) -> indexmap::IndexMap<String, std::sync::Arc<crate::_project::model::ProjectSymbol>> {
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
    analysis: &std::sync::Arc<
        crate::_project::project_scalar_namespaces::ProjectConcreteJoinedNamespaceExpression,
    >,
) -> Option<std::sync::Arc<crate::_project::model::ProjectRowField>> {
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
    completion: &std::sync::Arc<crate::_project::project_completion::ProjectCompletion>,
    owner: &std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
    output_name: &str,
) -> Option<
    std::sync::Arc<
        crate::_project::module_semantic_fact_preservation::ProjectModuleCollectReadFact,
    >,
> {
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

/// py: `_project/project_final_outputs.py:4034`
///
/// The exact nested input field carried by one no-JOIN SELECT item.
pub fn _no_join_carry(
    ast: &Ast,
    completion: &std::sync::Arc<crate::_project::project_completion::ProjectCompletion>,
    owner: &std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
    select_fact: &std::sync::Arc<
        crate::_project::module_semantic_fact_preservation::ProjectModuleSelectFact,
    >,
    input_schema: &std::sync::Arc<crate::_project::model::ProjectRowSchema>,
    let_scope: &std::sync::Arc<crate::_project::let_scope_facts::ProjectRelationLetScopeFacts>,
    output_field: Option<&std::sync::Arc<crate::_project::model::ProjectRowField>>,
) -> Option<crate::py::ProjectModuleNestedCarryFactOrSelectItem> {
    use crate::_project::module_semantic_fact_preservation as facts;
    let definition = _derived_definition(owner);
    let item = select_fact.item;
    let expression = ast.get(item).expression;
    if !crate::_project::row_expression_type_facts::admits_nested_carry(
        ast,
        expression,
        &_table_or_query(&definition),
        owner.let_position.is_some(),
    ) {
        return None;
    }
    let from_clause = ast.get(*derived!(ast, &definition, from_clause));
    let references = facts::_expression_reference_facts(
        ast,
        owner,
        &crate::py::Role::ProjectModuleFactOccurrenceRole(
            facts::ProjectModuleFactOccurrenceRole::SelectValue,
        ),
        select_fact.selected_output_ordinal,
        expression,
        from_clause
            .binding_name
            .as_deref()
            .unwrap_or(&from_clause.source_name),
        Some(input_schema),
        facts::ProjectModuleCandidateBucketStatus::Concrete,
        let_scope,
        &let_scope.bindings,
        &[],
    );
    if references.len() != 1
        || references[0].status != facts::ProjectModuleCandidateBucketStatus::Concrete
        || !crate::_project::row_expression_type_facts::is_nested_relation_field(
            references[0].input_field.as_ref(),
        )
    {
        return None;
    }
    let output_name = select_fact
        .output_name
        .as_deref()
        .expect("AssertionError: a carried SELECT item has its output name");
    let origin = _carry_origin(ast, completion, owner, output_name);
    let (Some(origin), Some(output_field)) = (origin, output_field) else {
        return Some(crate::py::ProjectModuleNestedCarryFactOrSelectItem::SelectItem(item));
    };
    let evidence = Arc::clone(
        references[0]
            .input_field
            .as_ref()
            .expect("a nested relation field"),
    );
    Some(
        crate::py::ProjectModuleNestedCarryFactOrSelectItem::ProjectModuleNestedCarryFact(
            facts::ProjectModuleNestedCarryFact::new(
                ast,
                Arc::clone(owner),
                Arc::clone(select_fact),
                facts::ProjectNestedCarryReference::ProjectModuleExpressionReferenceFact(
                    Arc::clone(&references[0]),
                ),
                Arc::clone(&evidence),
                Arc::clone(output_field),
                evidence.nullability,
                origin,
                None,
            ),
        ),
    )
}

/// py: `_project/project_final_outputs.py:4086`
///
/// The exact nested input field carried by one joined SELECT item.
pub fn _joined_carry(
    ast: &Ast,
    completion: &std::sync::Arc<crate::_project::project_completion::ProjectCompletion>,
    aggregation: &std::sync::Arc<
        crate::_project::project_joined_aggregation::ProjectConcreteJoinedAggregation,
    >,
    select_fact: &std::sync::Arc<
        crate::_project::module_semantic_fact_preservation::ProjectModuleSelectFact,
    >,
) -> Option<crate::py::ProjectModuleNestedCarryFactOrProjectScalarReferenceResolution> {
    use crate::_project::project_scalar_namespaces::ProjectJoinedNamespaceReferenceResolution as Resolution;
    use crate::py::ProjectModuleNestedCarryFactOrProjectScalarReferenceResolution as Carry;
    let owner = Arc::clone(&aggregation.input_filter.entry.owner);
    let expression = ast.get(select_fact.item).expression;
    if !crate::_project::row_expression_type_facts::admits_nested_carry(
        ast,
        expression,
        &_table_or_query(&_derived_definition(&owner)),
        owner.let_position.is_some(),
    ) {
        return None;
    }
    let leaf = match expression {
        Expr::NameExpr(id) => crate::py::NameExprOrDottedNameExpr::NameExpr(id),
        Expr::DottedNameExpr(id) => crate::py::NameExprOrDottedNameExpr::DottedNameExpr(id),
        _ => panic!("cast: an admitted nested carry is a name"),
    };
    let namespace = &aggregation.input_filter.namespace;
    let resolution =
        crate::_project::project_scalar_namespaces::resolve_project_joined_namespace_reference(
            ast,
            namespace,
            &Arc::new(
                crate::_project::project_scalar_references::ProjectScalarReferenceOccurrence::new(
                    Arc::clone(&namespace.binding_environment.scalar_environment),
                    leaf,
                ),
            ),
        );
    let Resolution::ProjectScalarReferenceResolution(resolution) = resolution else {
        return None;
    };
    let target = Arc::clone(resolution.target.as_ref()?);
    if !crate::_project::row_expression_type_facts::is_nested_relation_field(Some(&target.evidence))
    {
        return None;
    }
    let output_name = select_fact
        .output_name
        .as_deref()
        .expect("AssertionError: a carried SELECT item has its output name");
    let Some(origin) = _carry_origin(ast, completion, &owner, output_name) else {
        return Some(Carry::ProjectScalarReferenceResolution(resolution));
    };
    let nullability =
        crate::_project::project_scalar_references::_source_field_parts(&target.source_field).2;
    let output_field = Arc::new(crate::_project::model::ProjectRowField {
        name: output_name.to_owned(),
        resolved_type: Arc::clone(&target.evidence.resolved_type),
        nullability,
        field_def: target.evidence.field_def,
        provenance: Some(Arc::new(
            crate::_project::model::ProjectRowFieldProvenance {
                kind: crate::_project::model::ProjectRowFieldProvenanceKind::DirectProjection,
                symbol: None,
                location: Some(_source_location(ast, expression)),
                untyped_null: false,
            },
        )),
        result_role: crate::_project::model::ProjectRowResultRole::OrdinaryRowValue,
    });
    Some(Carry::ProjectModuleNestedCarryFact(
        crate::_project::module_semantic_fact_preservation::ProjectModuleNestedCarryFact::new(
            ast,
            Arc::clone(&owner),
            Arc::clone(select_fact),
            crate::_project::module_semantic_fact_preservation::ProjectNestedCarryReference::ProjectScalarReferenceResolution(resolution),
            Arc::clone(&target.evidence),
            output_field,
            nullability,
            origin,
            Some(Arc::clone(namespace)),
        ),
    ))
}

/// py: `_project/project_final_outputs.py:4142`
///
/// Every SELECT item reports its own errors, as in a single file; the first one that is
/// not concrete blocks the outputs.
pub fn _joined_final_fields(
    ast: &mut Ast,
    completion: &std::sync::Arc<crate::_project::project_completion::ProjectCompletion>,
    result: &std::sync::Arc<crate::_project::project_joined_qualify::ProjectConcreteJoinedQualify>,
    names: &[String],
) -> (
    Option<
        Vec<std::sync::Arc<crate::_project::project_final_outputs::ProjectCompletedOutputField>>,
    >,
    Option<ProjectCompletionBlocker>,
    Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>>,
) {
    use crate::_project::model::{
        ProjectRowFieldProvenanceKind as Provenance, ProjectRowResultRole as Role,
    };
    use crate::_project::project_joined_aggregation::{
        ProjectJoinedAggregationMode as Mode, ProjectJoinedStageOutputRole,
    };
    use crate::_project::project_scalar_namespaces::{
        ProjectJoinedNamespaceExpressionResult as Analysis,
        ProjectJoinedNamespaceReferenceResolution as Resolution,
    };
    use ProjectCompletedOutputSource as Source;
    use ProjectCompletionBlocker as Blocker;
    let stage = &result.window_stage;
    let aggregation = &stage.input_aggregation;
    let owner = Arc::clone(&aggregation.input_filter.entry.owner);
    let definition = _derived_definition(&owner);
    let select_facts = _select_facts(ast, completion, &owner);
    let select_items = derived!(ast, &definition, select_items).clone();
    assert!(
        select_items.len() == names.len() && names.len() == select_facts.len(),
        "ValueError: zip() arguments differ in length"
    );
    let type_symbols = _joined_type_symbols(aggregation);
    // DISTINCT needs a type of each column.
    let distinct = derived!(ast, &definition, distinct_clause).is_some();
    let mut completed = Vec::new();
    let mut blocker: Option<Blocker> = None;
    let mut blocked: Vec<Arc<Diagnostic>> = Vec::new();
    for (ordinal, ((&item, name), select_fact)) in select_items
        .iter()
        .zip(names)
        .zip(&select_facts)
        .enumerate()
    {
        let ordinal = i64::try_from(ordinal).expect("a SELECT ordinal fits i64");
        let expression = ast.get(item).expression;
        let location = _source_location(ast, expression);
        // An output that is only None, whose value has the type of `type_unread_none`.
        let mut untyped = false;
        let (source, row_field): (Source, Option<Arc<crate::_project::model::ProjectRowField>>) =
            if matches!(expression, Expr::WindowExpr(_)) {
                let Some(source) = stage
                    .selected_results
                    .iter()
                    .find(|item| item.selected_output_ordinal == ordinal)
                else {
                    let mut diagnostics = blocked;
                    diagnostics.extend(stage.diagnostics.iter().cloned());
                    return (
                        None,
                        Some(blocker.unwrap_or(Blocker::ProjectConcreteJoinedWindowStage(
                            Arc::clone(stage),
                        ))),
                        diagnostics,
                    );
                };
                let row_field = _field_from_value_type(
                    name,
                    &source.value_type,
                    Role::WindowResult,
                    &type_symbols,
                    Provenance::DerivedExpression,
                    &location,
                    None,
                );
                (
                    Source::ProjectSelectedWindowResultBinding(Arc::clone(source)),
                    row_field,
                )
            } else if let Expr::CollectRelationExpr(collect) = expression {
                let source = _collect_read(ast, completion, &owner, collect);
                let resolved = source.resolved_type();
                let ordering = match &resolved {
                    None => ProjectRelationOrderingResult::None,
                    Some(_) => collect_read_ordering(ast, &source),
                };
                let (
                    Some(resolved),
                    ProjectRelationOrderingResult::ProjectRelationOrdering(_),
                    Mode::Absent,
                ) = (&resolved, &ordering, aggregation.mode)
                else {
                    // The read reports its own refusal; later items still report
                    // theirs.
                    if blocker.is_none() {
                        blocker = Some(match ordering {
                            ProjectRelationOrderingResult::None => {
                                Blocker::ProjectModuleCollectReadFact(source)
                            }
                            ProjectRelationOrderingResult::ProjectRelationOrdering(ordering) => {
                                Blocker::ProjectRelationOrdering(ordering)
                            }
                            ProjectRelationOrderingResult::ProjectNonConcreteRelationOrdering(
                                ordering,
                            ) => Blocker::ProjectNonConcreteRelationOrdering(ordering),
                        });
                    }
                    continue;
                };
                let row_field =
                    crate::_project::model::project_collect_output_field(name, resolved, &location)
                        .expect("a resolved Collect read is a nested relation");
                (
                    Source::ProjectModuleCollectReadFact(source),
                    Some(row_field),
                )
            } else if aggregation.mode == Mode::Absent
                && let Some(carried) = _joined_carry(ast, completion, aggregation, select_fact)
            {
                match carried {
                    crate::py::ProjectModuleNestedCarryFactOrProjectScalarReferenceResolution::ProjectModuleNestedCarryFact(carried) => {
                        let row_field = Arc::clone(&carried.output_field);
                        (Source::ProjectModuleNestedCarryFact(carried), Some(row_field))
                    }
                    crate::py::ProjectModuleNestedCarryFactOrProjectScalarReferenceResolution::ProjectScalarReferenceResolution(carried) => {
                        blocker.get_or_insert(Blocker::ProjectScalarReferenceResolution(carried));
                        continue;
                    }
                }
            } else if aggregation.mode == Mode::Absent {
                let read_types = _semantic_facts(completion, &owner).scalar_read_types(ast);
                let analysis = match crate::_project::project_scalar_namespaces::analyze_project_joined_namespace_expression(
                    ast,
                    &aggregation.input_filter.namespace,
                    expression,
                    Some(&read_types),
                ) {
                    Analysis::ProjectNonConcreteJoinedNamespaceExpression(analysis) => {
                        if let Some(none) = analysis.unread_none(ast) {
                            untyped = true;
                            none
                        } else {
                            blocked.extend(analysis.diagnostics.iter().cloned());
                            blocker.get_or_insert(Blocker::ProjectNonConcreteJoinedNamespaceExpression(analysis));
                            continue;
                        }
                    }
                    Analysis::ProjectConcreteJoinedNamespaceExpression(analysis) => analysis,
                };
                let row_field = _direct_joined_field(ast, name, &analysis).or_else(|| {
                    _field_from_value_type(
                        name,
                        &analysis.value_type,
                        Role::OrdinaryRowValue,
                        &type_symbols,
                        if analysis.resolutions.iter().any(|resolution| {
                            matches!(
                                resolution,
                                Resolution::ProjectJoinedLetReferenceResolution(_)
                            )
                        }) {
                            Provenance::LetDerived
                        } else {
                            Provenance::DerivedExpression
                        },
                        &location,
                        None,
                    )
                });
                (
                    Source::ProjectConcreteJoinedNamespaceExpression(analysis),
                    row_field,
                )
            } else {
                let Some(source) = aggregation
                    .stage_outputs
                    .iter()
                    .find(|item| item.selected_output_ordinal == ordinal)
                else {
                    let mut diagnostics = blocked;
                    diagnostics.extend(aggregation.diagnostics.iter().cloned());
                    return (
                        None,
                        Some(blocker.unwrap_or(Blocker::ProjectConcreteJoinedAggregation(
                            Arc::clone(aggregation),
                        ))),
                        diagnostics,
                    );
                };
                let role = if source.role == ProjectJoinedStageOutputRole::GroupKey {
                    Role::GroupKey
                } else {
                    Role::AggregateResult
                };
                let mut value_type = &source.value_type;
                if let Some(composition) = &source.composition
                    && value_type.kind == ValueTypeKind::Unknown
                {
                    untyped = true;
                    value_type = &composition.expression_value_types[&expression];
                }
                let row_field = _field_from_value_type(
                    name,
                    value_type,
                    role,
                    &type_symbols,
                    if role == Role::GroupKey {
                        Provenance::DirectProjection
                    } else {
                        Provenance::Aggregate
                    },
                    &location,
                    None,
                );
                (
                    Source::ProjectJoinedStageOutputOccurrence(Arc::clone(source)),
                    row_field,
                )
            };
        let Some(row_field) = row_field else {
            return (
                None,
                Some(blocker.unwrap_or_else(|| _source_blocker(&source))),
                blocked,
            );
        };
        if untyped && distinct {
            let blocker = blocker.unwrap_or_else(|| _source_blocker(&source));
            return (None, Some(blocker), blocked);
        }
        let row_field = if untyped {
            Arc::new(row_field.untyped_none())
        } else {
            row_field
        };
        completed.push(_completed_field(
            ast,
            &owner,
            select_fact,
            name,
            &row_field,
            &source,
        ));
    }
    if blocker.is_some() {
        return (None, blocker, blocked);
    }
    (Some(completed), None, Vec::new())
}

/// The source of a SELECT item whose type has no project field, as its blocker.
fn _source_blocker(source: &ProjectCompletedOutputSource) -> ProjectCompletionBlocker {
    use ProjectCompletedOutputSource as Source;
    use ProjectCompletionBlocker as Blocker;
    match source {
        Source::ProjectConcreteJoinedNamespaceExpression(source) => {
            Blocker::ProjectConcreteJoinedNamespaceExpression(Arc::clone(source))
        }
        Source::ProjectJoinedStageOutputOccurrence(source) => {
            Blocker::ProjectJoinedStageOutputOccurrence(Arc::clone(source))
        }
        Source::ProjectSelectedWindowResultBinding(source) => {
            Blocker::ProjectSelectedWindowResultBinding(Arc::clone(source))
        }
        Source::ProjectNoJoinScalarExpression(source) => {
            Blocker::ProjectNoJoinScalarExpression(Arc::clone(source))
        }
        Source::ProjectNoJoinGroupedOutput(source) => {
            Blocker::ProjectNoJoinGroupedOutput(Arc::clone(source))
        }
        Source::ProjectModuleWindowOutputFact(source) => {
            Blocker::ProjectModuleWindowOutputFact(Arc::clone(source))
        }
        Source::ProjectModuleCollectReadFact(source) => {
            Blocker::ProjectModuleCollectReadFact(Arc::clone(source))
        }
        Source::ProjectModuleNestedCarryFact(source) => {
            Blocker::ProjectModuleNestedCarryFact(Arc::clone(source))
        }
    }
}

/// `result.window_stage.input_aggregation` of either window stage.
fn _stage_aggregation(
    stage: &crate::_project::project_joined_windows::ProjectJoinedWindowStageResult,
) -> crate::_project::project_joined_aggregation::ProjectJoinedAggregationResult {
    use crate::_project::project_joined_aggregation::ProjectJoinedAggregationResult as Aggregation;
    use crate::_project::project_joined_windows::ProjectJoinedWindowStageResult as Stage;
    match stage {
        Stage::ProjectConcreteJoinedWindowStage(stage) => {
            Aggregation::ProjectConcreteJoinedAggregation(Arc::clone(&stage.input_aggregation))
        }
        Stage::ProjectNonConcreteJoinedWindowStage(stage) => stage.input_aggregation.clone(),
    }
}

/// py: `_project/project_final_outputs.py:4534`
///
/// The diagnostics of a joined relation whose SELECT repeats an output name, every item
/// named, where an item's own errors are those `_joined_final_fields` would report of it.
pub fn _repeated_joined_select_diagnostics(
    ast: &mut Ast,
    completion: &std::sync::Arc<crate::_project::project_completion::ProjectCompletion>,
    result: &std::sync::Arc<crate::_project::project_joined_qualify::ProjectConcreteJoinedQualify>,
) -> Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>> {
    use crate::_project::project_scalar_namespaces::ProjectJoinedNamespaceExpressionResult as Analysis;
    let aggregation = Arc::clone(&result.window_stage.input_aggregation);
    assert!(
        aggregation.mode
            == crate::_project::project_joined_aggregation::ProjectJoinedAggregationMode::Absent,
        "AssertionError: A concrete joined aggregation repeats no output name."
    );
    let owner = Arc::clone(&aggregation.input_filter.entry.owner);
    let read_types = _semantic_facts(completion, &owner).scalar_read_types(ast);
    let items = derived!(ast, &_derived_definition(&owner), select_items).clone();
    let select_facts = _select_facts(ast, completion, &owner);
    // One select fact per SELECT item, in order, as `_joined_final_fields`
    // zips them.
    assert!(
        select_facts.len() == items.len(),
        "AssertionError: Joined projection lost a select fact."
    );
    _select_item_diagnostics(ast, &items, &mut |ast, ordinal, item, _| {
        let expression = ast.get(item).expression;
        let ordinal = usize::try_from(ordinal).expect("an ordinal is non-negative");
        if matches!(
            expression,
            Expr::WindowExpr(_) | Expr::CollectRelationExpr(_)
        ) || _joined_carry(ast, completion, &aggregation, &select_facts[ordinal]).is_some()
        {
            return Vec::new();
        }
        match crate::_project::project_scalar_namespaces::analyze_project_joined_namespace_expression(
            ast,
            &aggregation.input_filter.namespace,
            expression,
            Some(&read_types),
        ) {
            Analysis::ProjectNonConcreteJoinedNamespaceExpression(analysis) => {
                let mut found = analysis.diagnostics.clone();
                found.sort_by_key(pietto_semantic::semantic::analyzer::_diagnostic_order);
                found
            }
            // As in `_joined_final_fields`, a concrete item types its output and
            // reports nothing.
            Analysis::ProjectConcreteJoinedNamespaceExpression(_) => Vec::new(),
        }
    })
}

/// py: `_project/project_final_outputs.py:4580`
///
/// The diagnostics of a joined relation with GROUP BY or aggregates whose WHERE holds and
/// whose SELECT repeats an output name, as a single file reports them.
pub fn _repeated_aggregated_select_diagnostics(
    ast: &mut Ast,
    completion: &std::sync::Arc<crate::_project::project_completion::ProjectCompletion>,
    result: &std::sync::Arc<
        crate::_project::project_joined_qualify::ProjectNonConcreteJoinedQualify,
    >,
) -> Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>> {
    use crate::_project::project_joined_aggregation::{
        ProjectJoinedAggregateResult, ProjectJoinedAggregationMode, ProjectJoinedAggregationResult,
        ProjectJoinedSelectedOutputIssueKind,
    };
    use crate::_project::project_scalar_namespaces::ProjectJoinedNamespaceExpressionResult as Analysis;
    let ProjectJoinedAggregationResult::ProjectNonConcreteJoinedAggregation(aggregation) =
        _stage_aggregation(&result.window_stage)
    else {
        return Vec::new();
    };
    let repeats: Vec<_> = aggregation
        .selected_output_issues
        .iter()
        .filter(|issue| issue.kind == ProjectJoinedSelectedOutputIssueKind::DuplicateOutputName)
        .collect();
    let Some(first) = repeats.first() else {
        return Vec::new();
    };
    let input_filter = Arc::clone(&first.input_filter);
    let owner = Arc::clone(&input_filter.entry.owner);
    let grouped = crate::_project::project_joined_aggregation::_mode(
        ast,
        &_table_or_query(&_derived_definition(&owner)),
    ) == ProjectJoinedAggregationMode::Grouped;
    let read_types = _semantic_facts(completion, &owner).scalar_read_types(ast);
    let mut groups: IndexMap<i64, Vec<Arc<Diagnostic>>> = IndexMap::new();
    let mut ordinals: std::collections::HashMap<*const Diagnostic, i64> =
        std::collections::HashMap::new();
    for issue in repeats {
        let (Some(ordinal), Some(item)) = (issue.selected_output_ordinal, issue.item) else {
            panic!("AssertionError: A repeated output name is one SELECT item.");
        };
        let mut reported = issue.diagnostics.clone();
        for aggregate in &aggregation.aggregate_results {
            if let ProjectJoinedAggregateResult::ProjectJoinedAggregateIssue(aggregate) = aggregate
                && aggregate.selected_output_ordinal == ordinal
            {
                reported.extend(aggregate.diagnostics.iter().cloned());
            }
        }
        ordinals.extend(
            reported
                .iter()
                .map(|diagnostic| (Arc::as_ptr(diagnostic), ordinal)),
        );
        let expression = ast.get(item).expression;
        if grouped
            && !matches!(expression, Expr::WindowExpr(_) | Expr::CollectRelationExpr(_))
            && !pietto_semantic::semantic::aggregates::contains_semantic_aggregate(ast, expression)
            && let Analysis::ProjectNonConcreteJoinedNamespaceExpression(analysis) =
                crate::_project::project_scalar_namespaces::analyze_project_joined_namespace_expression(
                    ast,
                    &input_filter.namespace,
                    expression,
                    Some(&read_types),
                )
        {
            reported.extend(analysis.diagnostics.iter().cloned());
        }
        groups.insert(ordinal, _repeated_item_diagnostics(ast, item, &reported));
    }
    let mut found = Vec::new();
    for diagnostic in &aggregation.diagnostics {
        match ordinals.get(&Arc::as_ptr(diagnostic)) {
            None => found.push(Arc::clone(diagnostic)),
            Some(ordinal) => {
                if let Some(group) = groups.shift_remove(ordinal) {
                    found.extend(group);
                }
            }
        }
    }
    assert!(
        groups.is_empty(),
        "AssertionError: A repeated output name lost its PIE-S2305."
    );
    found
}

/// py: `_project/project_final_outputs.py:4649`
///
/// `own` gets the arena: an item's own errors may normalize its predicate.
pub fn _select_item_diagnostics(
    ast: &mut Ast,
    items: &[pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SelectItem>],
    own: &mut dyn FnMut(
        &mut Ast,
        i64,
        pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SelectItem>,
        bool,
    ) -> Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>>,
) -> Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>> {
    let mut outputs = std::collections::BTreeSet::new();
    let mut found = Vec::new();
    for (ordinal, item) in items.iter().enumerate() {
        let mut repeated = _repeated_output_name(ast, *item, &mut outputs);
        let ordinal = i64::try_from(ordinal).expect("ordinal fits");
        let errors = own(ast, ordinal, *item, !repeated.is_empty());
        if repeated.is_empty() {
            found.extend(errors);
        } else {
            repeated.extend(errors);
            found.extend(_repeated_item_diagnostics(ast, *item, &repeated));
        }
    }
    found
}

/// py: `_project/project_final_outputs.py:4675`
pub fn _repeated_item_diagnostics(
    ast: &pietto_ast::ast_nodes::Ast,
    item: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SelectItem>,
    diagnostics: &[std::sync::Arc<pietto_diag::errors::Diagnostic>],
) -> Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>> {
    let bare = matches!(ast.get(item).expression, Expr::NameExpr(_));
    let mut kept: Vec<_> = diagnostics
        .iter()
        .filter(|diagnostic| !bare || diagnostic.code != "PIE-S2102")
        .cloned()
        .collect();
    kept.sort_by_key(pietto_semantic::semantic::analyzer::_diagnostic_order);
    kept
}

/// py: `_project/project_final_outputs.py:4706`
pub fn _repeated_output_name(
    ast: &pietto_ast::ast_nodes::Ast,
    item: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SelectItem>,
    outputs: &mut std::collections::BTreeSet<String>,
) -> Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>> {
    use pietto_semantic::semantic::relation_schemas::{
        _duplicate_projection_diagnostic, _projection_output_name,
    };
    let Some(output) = _projection_output_name(ast, item) else {
        return Vec::new();
    };
    // `set.add` after the membership test: a new name joins `outputs`.
    if outputs.insert(output.clone()) {
        Vec::new()
    } else {
        vec![_duplicate_projection_diagnostic(ast, item, &output)]
    }
}

/// py: `_project/project_final_outputs.py:4721`
pub fn _order_direction(
    ast: &pietto_ast::ast_nodes::Ast,
    item: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::OrderItem>,
) -> crate::_project::project_final_outputs::ProjectRelationOrderDirection {
    match ast.get(item).direction.as_deref() {
        None | Some("asc") => ProjectRelationOrderDirection::Asc,
        Some("desc") => ProjectRelationOrderDirection::Desc,
        Some(other) => panic!("ValueError: {other:?} is not a valid ProjectRelationOrderDirection"),
    }
}

/// py: `_project/project_final_outputs.py:4727`
///
/// NEW binding preparation only where no resolved occurrence ledger exists.
pub fn _prepare_relation_order_inputs(
    ast: &Ast,
    item: &std::sync::Arc<crate::_project::project_final_outputs::ProjectRelationOrderItem>,
) -> Vec<std::sync::Arc<crate::_project::project_final_outputs::ProjectRelationOrderInput>> {
    use crate::_project::project_scalar_namespaces::ProjectJoinedNamespaceReferenceResolution as Joined;
    use crate::py::ProjectModuleExpressionReferenceFactOrProjectScalarReferenceResolutionEtc47d45b as Resolution;
    use ProjectRelationOrderSource as Source;
    use ProjectRetainedTarget as Target;
    #[cfg(feature = "forge-counters")]
    pietto_semantic::forge_counters::hit("project_final_outputs._prepare_relation_order_inputs");
    let leaf = |expression: &crate::py::NameExprOrDottedNameExpr| -> Expr {
        match *expression {
            crate::py::NameExprOrDottedNameExpr::NameExpr(id) => id.into(),
            crate::py::NameExprOrDottedNameExpr::DottedNameExpr(id) => id.into(),
        }
    };
    let typed = |value_types: &IndexMap<Expr, Arc<ValueType>>, expression: Expr| {
        Arc::clone(
            value_types
                .get(&expression)
                .expect("KeyError: ORDER reference type"),
        )
    };
    let mut values: Vec<(Expr, Resolution, Target, Target, Arc<ValueType>)> = Vec::new();
    match &item.source {
        Source::ProjectNoJoinScalarExpression(source) => {
            let definition = _derived_definition(&item.owner);
            let from_clause = ast.get(*derived!(ast, &definition, from_clause));
            let references =
                crate::_project::module_semantic_fact_preservation::_order_expression_reference_facts(
                    ast,
                    &item.owner,
                    item.source_ordinal,
                    item.item,
                    from_clause.binding_name.as_deref().unwrap_or(&from_clause.source_name),
                    &source.input_schema,
                    &source.let_scope,
                );
            for reference in references {
                let (target, determination) = match &reference.input_field {
                    Some(field) => (
                        Target::RowField(Arc::clone(field)),
                        Target::RowField(Arc::clone(field)),
                    ),
                    None if reference.let_candidates.len() == 1 => {
                        let binding = reference.let_candidates[0];
                        (
                            Target::LetBinding(binding),
                            Target::Expression(ast.get(binding).expression),
                        )
                    }
                    None => (Target::None, Target::None),
                };
                let expression = leaf(&reference.expression);
                values.push((
                    expression,
                    Resolution::ProjectModuleExpressionReferenceFact(Arc::clone(&reference)),
                    target,
                    determination,
                    typed(&source.value_types, expression),
                ));
            }
        }
        Source::ProjectConcreteJoinedNamespaceExpression(source) => {
            for reference in &source.resolutions {
                let (expression, resolution, target, determination) = match reference {
                    Joined::ProjectJoinedLetReferenceResolution(reference) => (
                        leaf(&reference.reference.expression),
                        Resolution::ProjectJoinedLetReferenceResolution(Arc::clone(reference)),
                        Target::LetOccurrence(Arc::clone(&reference.target.occurrence)),
                        Target::LetValue(Arc::clone(&reference.target)),
                    ),
                    Joined::ProjectScalarReferenceResolution(reference) => {
                        let target = reference.target.as_ref().map_or(Target::None, |field| {
                            Target::EnvironmentField(Arc::clone(field))
                        });
                        (
                            leaf(&reference.reference.expression),
                            Resolution::ProjectScalarReferenceResolution(Arc::clone(reference)),
                            target.clone(),
                            target,
                        )
                    }
                };
                values.push((
                    expression,
                    resolution,
                    target,
                    determination,
                    typed(&source.value_types, expression),
                ));
            }
        }
        // The normal ORDER resolver already chose this exact group/window target.
        Source::ProjectModuleClauseDependencyFact(source) => {
            let target = match source.target_occurrences[0] {
                crate::py::SelectItemOrGroupByItem::SelectItem(id) => Target::SelectItem(id),
                crate::py::SelectItemOrGroupByItem::GroupByItem(id) => Target::GroupByItem(id),
            };
            values.push((
                item.expression,
                Resolution::ProjectModuleClauseDependencyFact(Arc::clone(source)),
                target.clone(),
                target,
                Arc::clone(&item.value_type),
            ));
        }
        Source::ProjectModuleSelectFact(source) => values.push((
            item.expression,
            Resolution::ProjectModuleSelectFact(Arc::clone(source)),
            Target::SelectItem(source.item),
            Target::SelectItem(source.item),
            Arc::clone(&item.value_type),
        )),
        Source::ProjectJoinedWindowInputBinding(source) => values.push((
            item.expression,
            Resolution::ProjectJoinedWindowInputBinding(Arc::clone(source)),
            Target::JoinedWindowInput(Arc::clone(source)),
            source.stage_output.as_ref().map_or(Target::None, |output| {
                Target::StageOutput(Arc::clone(output))
            }),
            Arc::clone(&item.value_type),
        )),
        Source::ProjectSelectedWindowResultBinding(source) => values.push((
            item.expression,
            Resolution::ProjectSelectedWindowResultBinding(Arc::clone(source)),
            Target::SelectedWindow(Arc::clone(source)),
            Target::SelectedWindow(Arc::clone(source)),
            Arc::clone(&item.value_type),
        )),
        Source::ProjectModuleWindowOutputFact(source) => values.push((
            item.expression,
            Resolution::ProjectModuleWindowOutputFact(Arc::clone(source)),
            Target::WindowOutput(Arc::clone(source)),
            Target::WindowOutput(Arc::clone(source)),
            Arc::clone(&item.value_type),
        )),
    }
    values
        .into_iter()
        .enumerate()
        .map(
            |(position, (expression, resolution, target, determination_target, value_type))| {
                Arc::new(ProjectRelationOrderInput {
                    item: Arc::clone(item),
                    expression,
                    position: i64::try_from(position).expect("an ORDER input position fits i64"),
                    resolution,
                    target,
                    determination_target,
                    value_type,
                })
            },
        )
        .collect()
}

/// py: `_project/project_final_outputs.py:4800`
///
/// Refuse an ungrouped ORDER BY key, named alone, that is both an input field and a
/// SELECT output of another value, as a single file does.
pub fn _joined_order_output_ambiguity(
    ast: &pietto_ast::ast_nodes::Ast,
    namespace: &std::sync::Arc<
        crate::_project::project_scalar_namespaces::ProjectJoinedScalarNamespace,
    >,
    definition: &crate::_project::project_final_outputs::_DerivedRelation,
    key: pietto_ast::ast_nodes::Expr,
) -> Option<std::sync::Arc<pietto_diag::errors::Diagnostic>> {
    let Expr::NameExpr(key_id) = key else {
        return None;
    };
    let key_name = &ast.get(key_id).name;
    if namespace
        .let_values
        .iter()
        .any(|value| ast.get(value.occurrence.binding).name == *key_name)
    {
        return None;
    }
    let environment = &namespace.binding_environment;
    let field = |expression: Expr| {
        let leaf = match expression {
            Expr::NameExpr(id) => crate::py::NameExprOrDottedNameExpr::NameExpr(id),
            Expr::DottedNameExpr(id) => crate::py::NameExprOrDottedNameExpr::DottedNameExpr(id),
            _ => return None,
        };
        crate::_project::project_scalar_bindings::resolve_project_joined_scalar_reference(
            ast,
            environment,
            &Arc::new(
                crate::_project::project_scalar_references::ProjectScalarReferenceOccurrence::new(
                    Arc::clone(&environment.scalar_environment),
                    leaf,
                ),
            ),
        )
        .target
        .clone()
    };
    let target = field(key)?;
    let empty = pietto_semantic::semantic::model::RowSchema::default();
    if derived!(ast, definition, select_items)
        .iter()
        .filter(|&&selected| {
            crate::_project::model::_projection_output_name(ast, selected).as_deref()
                == Some(key_name.as_str())
        })
        .all(|&selected| {
            let expression = ast.get(selected).expression;
            !matches!(expression, Expr::WindowExpr(_))
                && field(pietto_semantic::semantic::expressions::let_value(
                    ast,
                    expression,
                    &empty,
                    namespace.written_lets.as_ref().map(|values| &values.items),
                ))
                .is_some_and(|found| Arc::ptr_eq(&found, &target))
        })
    {
        return None;
    }
    let binding = environment
        .bindings
        .iter()
        .find(|item| {
            item.fields
                .iter()
                .any(|candidate| Arc::ptr_eq(candidate, &target))
        })
        .map(|item| item.binding.name.clone())
        .expect("StopIteration: the target's binding");
    Some(
        pietto_semantic::semantic::expressions::order_output_ambiguity_diagnostic(
            ast,
            key_id,
            &format!("{binding}.{key_name}"),
            true,
        ),
    )
}

/// py: `_project/project_final_outputs.py:4901`
///
/// The ORDER BY output-name ambiguity of a no-JOIN relation, as a single file reports it.
pub fn _no_join_order_output_ambiguity(
    ast: &pietto_ast::ast_nodes::Ast,
    definition: &crate::_project::project_final_outputs::_DerivedRelation,
    input_schema: &std::sync::Arc<crate::_project::model::ProjectRowSchema>,
    let_scope: &std::sync::Arc<crate::_project::let_scope_facts::ProjectRelationLetScopeFacts>,
    key: pietto_ast::ast_nodes::Expr,
) -> Option<std::sync::Arc<pietto_diag::errors::Diagnostic>> {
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
    analysis: &std::sync::Arc<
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
fn _completed_outputs(fields: &[Arc<ProjectCompletedOutputField>]) -> Vec<ScalarOutput> {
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

fn _output_type(field: &Arc<crate::_project::model::ProjectRowField>) -> Arc<ValueType> {
    project_row_field_to_semantic_value_type(field, field.nullability, false)
}

/// The one scalar output that an ORDER BY key names alone, with its type. No other place in a
/// key reads an output name.
fn _named_output(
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
fn none_output_key(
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

/// py: `_project/project_final_outputs.py:4961`
pub fn _joined_relation_ordering(
    ast: &mut Ast,
    result: &std::sync::Arc<crate::_project::project_joined_qualify::ProjectConcreteJoinedQualify>,
    outputs: &[ScalarOutput],
) -> crate::_project::project_final_outputs::ProjectRelationOrderingResult {
    use crate::_project::project_joined_aggregation::ProjectJoinedAggregationMode as Mode;
    use crate::_project::project_scalar_namespaces::ProjectJoinedNamespaceExpressionResult as Analysis;
    use ProjectRelationOrderingNonConcreteReason as Reason;
    use ProjectRelationOrderingResult as Result;
    let stage = Arc::clone(&result.window_stage);
    let aggregation = Arc::clone(&stage.input_aggregation);
    let owner = Arc::clone(&aggregation.input_filter.entry.owner);
    let definition = _derived_definition(&owner);
    let Some(clause) = *derived!(ast, &definition, order_by_clause) else {
        return Result::None;
    };
    let refuse = |ast: &Ast, reason, blocker, diagnostics| {
        Result::ProjectNonConcreteRelationOrdering(ProjectNonConcreteRelationOrdering::new(
            ast,
            Arc::clone(&owner),
            clause,
            reason,
            blocker,
            diagnostics,
        ))
    };
    if aggregation.mode == Mode::Global {
        return refuse(
            ast,
            Reason::GlobalOrderUnsupported,
            ProjectRelationOrderingBlocker::JoinedAggregation(Arc::clone(&aggregation)),
            Vec::new(),
        );
    }
    let namespace = Arc::clone(&aggregation.input_filter.namespace);
    let items = ast.get(clause).items.clone();
    let mut ordered = Vec::new();
    // The first key that stops the order, and each error of every key, as a single file reports
    // them.
    let mut stopped = None;
    let mut found: Vec<Arc<Diagnostic>> = Vec::new();
    for (ordinal, &item) in items.iter().enumerate() {
        let expression = ast.get(item).expression;
        let (source, value_type) = if aggregation.mode == Mode::Grouped {
            let Expr::NameExpr(name) = expression else {
                let diagnostic =
                    pietto_semantic::semantic::group_by::_grouped_order_by_unsupported_diagnostic(
                        ast,
                        expression.raw(),
                    );
                found.push(diagnostic);
                stopped.get_or_insert((
                    Reason::GroupedOrderUnsupported,
                    ProjectRelationOrderingBlocker::OrderItem(item),
                ));
                continue;
            };
            let input_candidates = stage
                .post_window
                .pre_window
                .candidates(ast, &crate::py::NameExprOrDottedNameExpr::NameExpr(name));
            let selected_candidates = stage.post_window.selected_candidates(&ast.get(name).name);
            if input_candidates.len() == 1 {
                let source = Arc::clone(&input_candidates[0]);
                let value_type = Arc::clone(&source.value_type);
                (
                    ProjectRelationOrderSource::ProjectJoinedWindowInputBinding(source),
                    value_type,
                )
            } else if input_candidates.is_empty() && selected_candidates.len() == 1 {
                let source = Arc::clone(&selected_candidates[0]);
                let value_type = Arc::clone(&source.value_type);
                (
                    ProjectRelationOrderSource::ProjectSelectedWindowResultBinding(source),
                    value_type,
                )
            } else {
                let diagnostic =
                    pietto_semantic::semantic::group_by::_grouped_order_by_unsupported_diagnostic(
                        ast,
                        expression.raw(),
                    );
                found.push(diagnostic);
                stopped.get_or_insert((
                    Reason::GroupedOrderUnsupported,
                    ProjectRelationOrderingBlocker::JoinedCandidates(
                        input_candidates,
                        selected_candidates,
                    ),
                ));
                continue;
            }
        } else {
            if let Some(ambiguity) =
                _joined_order_output_ambiguity(ast, &namespace, &definition, expression)
            {
                found.push(ambiguity);
                stopped.get_or_insert((
                    Reason::ExpressionNonConcrete,
                    ProjectRelationOrderingBlocker::OrderItem(item),
                ));
                continue;
            }
            let reported = found.len();
            pietto_semantic::semantic::expressions::_append_invalid_count_context_diagnostic(
                ast, expression, &mut found, "order by",
            );
            match crate::_project::project_scalar_namespaces::analyze_project_joined_namespace_expression(
                ast, &namespace, expression, None,
            ) {
                Analysis::ProjectConcreteJoinedNamespaceExpression(_) if found.len() > reported => {
                    stopped.get_or_insert((
                        Reason::ExpressionNonConcrete,
                        ProjectRelationOrderingBlocker::OrderItem(item),
                    ));
                    continue;
                }
                Analysis::ProjectConcreteJoinedNamespaceExpression(analysis) => {
                    let value_type = Arc::clone(&analysis.value_type);
                    (ProjectRelationOrderSource::ProjectConcreteJoinedNamespaceExpression(analysis), value_type)
                }
                Analysis::ProjectNonConcreteJoinedNamespaceExpression(analysis) => {
                    let fallback = match expression {
                        Expr::NameExpr(name) if _joined_fallback_is_absent(&analysis) => Some(name),
                        _ => None,
                    };
                    let selected_candidates = fallback
                        .map(|name| stage.post_window.selected_candidates(&ast.get(name).name))
                        .unwrap_or_default();
                    let named = fallback
                        .filter(|_| selected_candidates.is_empty())
                        .and_then(|name| _named_output(outputs, &ast.get(name).name));
                    if let Some(named) = named {
                        named
                    } else if selected_candidates.len() != 1 {
                        let name = fallback.map(|name| ast.get(name).name.as_str());
                        if let Some(diagnostics) = none_output_key(ast, outputs, name, expression) {
                            found.extend(diagnostics);
                            stopped.get_or_insert((
                                Reason::ExpressionNonConcrete,
                                ProjectRelationOrderingBlocker::OrderItem(item),
                            ));
                            continue;
                        }
                        found.extend(analysis.diagnostics.iter().cloned());
                        stopped.get_or_insert((
                            Reason::ExpressionNonConcrete,
                            ProjectRelationOrderingBlocker::JoinedNamespace(analysis),
                        ));
                        continue;
                    } else {
                        let source = Arc::clone(&selected_candidates[0]);
                        let value_type = Arc::clone(&source.value_type);
                        (ProjectRelationOrderSource::ProjectSelectedWindowResultBinding(source), value_type)
                    }
                }
            }
        };
        ordered.push(ProjectRelationOrderItem::new(
            ast,
            Arc::clone(&owner),
            clause,
            i64::try_from(ordinal).expect("an ORDER ordinal fits i64"),
            item,
            expression,
            _order_direction(ast, item),
            value_type,
            source,
        ));
    }
    if let Some((reason, blocker)) = stopped {
        return refuse(ast, reason, blocker, found);
    }
    let prepared = ordered
        .iter()
        .map(|item| _prepare_relation_order_inputs(ast, item))
        .collect();
    Result::ProjectRelationOrdering(ProjectRelationOrdering::new(
        ast,
        owner,
        clause,
        ordered,
        Some(prepared),
    ))
}

/// py: `_project/project_final_outputs.py:5092`
pub fn mixed_aggregate_diagnostics(
    ast: &mut Ast,
    aggregation: &std::sync::Arc<
        crate::_project::project_joined_aggregation::ProjectNonConcreteJoinedAggregation,
    >,
    read_types: Option<
        &indexmap::IndexMap<
            pietto_ast::ast_nodes::Expr,
            std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
        >,
    >,
) -> (Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>>, bool) {
    use crate::_project::module_semantic_fact_preservation::ProjectModuleCandidateBucketStatus as Status;
    use crate::_project::project_joined_aggregation::{
        ProjectJoinedAggregateResult as Aggregate,
        ProjectJoinedSelectedOutputIssueKind as IssueKind,
    };
    use crate::_project::project_joined_row_filter::ProjectJoinedRowFilterResult as Filter;
    use crate::_project::project_scalar_namespaces::{
        ProjectJoinedNamespaceExpressionResult as Analysis,
        ProjectJoinedNamespaceReferenceResolution as Resolution,
        analyze_project_joined_namespace_expression as analyze,
    };
    use crate::py::NameExprOrDottedNameExpr as Leaf;
    use std::collections::BTreeSet;
    let Filter::ProjectConcreteJoinedRowFilter(input_filter) = &aggregation.input_filter else {
        return (Vec::new(), false);
    };
    let namespace = &input_filter.namespace;
    let definition = _derived_definition(&input_filter.entry.owner);
    let keys: Vec<Expr> = derived!(ast, &definition, order_by_clause)
        .map(|clause| {
            ast.get(clause)
                .items
                .iter()
                .map(|&item| ast.get(item).expression)
                .collect()
        })
        .unwrap_or_default();
    let predicate =
        derived!(ast, &definition, qualify_clause).map(|clause| ast.get(clause).expression);
    let hidden = predicate.map_or_else(Vec::new, |predicate| {
        pietto_semantic::semantic::expressions::_window_expressions(ast, predicate)
    });
    let reported: BTreeSet<i64> = aggregation
        .selected_output_issues
        .iter()
        .filter(|issue| {
            matches!(
                issue.kind,
                IssueKind::CollectReadProjection | IssueKind::NestedFieldProjection
            )
        })
        .filter_map(|issue| issue.selected_output_ordinal)
        .collect();
    let mut found: Vec<Arc<Diagnostic>> = Vec::new();
    // A refused WHERE or `let:` binding reports its own errors, and its reads
    // fail as others do.
    let bound: Vec<Analysis> = namespace
        .refused
        .iter()
        .map(|&ordinal| {
            let expression = namespace.occurrences[ordinal as usize].expression;
            analyze(ast, namespace, expression, read_types)
        })
        .collect();
    let mut analyses: Vec<Analysis> = input_filter
        .refused
        .iter()
        .map(|refused| refused.expression_analysis.clone())
        .chain(bound.iter().cloned())
        .collect();
    let mut failed: BTreeSet<Arc<SourceLocation>> = BTreeSet::new();
    let fails = |analysis: &Analysis| {
        _analysis_parts(analysis).1.iter().any(|resolution| {
            matches!(resolution, Resolution::ProjectScalarReferenceResolution(resolution)
                if resolution.target.is_none()
                    && (resolution.status == Status::Ambiguous
                        || (resolution.status == Status::Absent
                            && matches!(resolution.reference.expression, Leaf::DottedNameExpr(_)))))
        })
    };
    // A window, named or not, selected or hidden in QUALIFY, and QUALIFY
    // outside its windows report here only the reads that fail, as a single
    // file's JOIN reads check them.
    let select_items = derived!(ast, &definition, select_items).clone();
    let mut read_roots: Vec<Expr> = Vec::new();
    let windows = select_items
        .iter()
        .filter_map(|&selected| match ast.get(selected).expression {
            Expr::WindowExpr(window) => Some(window),
            _ => None,
        })
        .chain(hidden.iter().copied());
    for window in windows {
        let window = ast.get(window);
        let spec = ast.get(window.spec);
        read_roots.extend(ast.get(window.call).arguments.iter().copied());
        read_roots.extend(spec.partition_by.iter().copied());
        read_roots.extend(spec.order_by.iter().map(|&item| ast.get(item).expression));
    }
    for &declaration in derived!(ast, &definition, named_windows) {
        if let Some(spec) = ast.get(declaration).spec {
            let spec = ast.get(spec);
            read_roots.extend(spec.partition_by.iter().copied());
            read_roots.extend(spec.order_by.iter().map(|&item| ast.get(item).expression));
        }
    }
    read_roots.extend(predicate);
    for root in read_roots {
        for leaf in
            crate::_project::row_expression_type_facts::scalar_field_reference_leaves(ast, root)
        {
            let leaf = match leaf {
                Leaf::NameExpr(id) => Expr::NameExpr(id),
                Leaf::DottedNameExpr(id) => Expr::DottedNameExpr(id),
            };
            let analysis = analyze(ast, namespace, leaf, read_types);
            if fails(&analysis) {
                found.extend(_analysis_parts(&analysis).0.iter().cloned());
                failed.insert(_source_location(ast, leaf));
            }
            analyses.push(analysis);
        }
    }
    let mut item_types: IndexMap<i64, Arc<ValueType>> = aggregation
        .aggregate_results
        .iter()
        .filter_map(|aggregate| match aggregate {
            Aggregate::ProjectJoinedAggregateOccurrence(aggregate) => Some((
                aggregate.selected_output_ordinal,
                Arc::clone(&aggregate.result_value_type),
            )),
            _ => None,
        })
        .collect();
    let mut output_names = BTreeSet::new();
    for (ordinal, &selected) in select_items.iter().enumerate() {
        // Only selects which of the item's errors are kept: its PIE-S2305 is
        // reported with the aggregation's own diagnostics.
        let ordinal = i64::try_from(ordinal).expect("a SELECT ordinal fits i64");
        let repeats = !_repeated_output_name(ast, selected, &mut output_names).is_empty();
        let expression = ast.get(selected).expression;
        if matches!(
            expression,
            Expr::CollectRelationExpr(_) | Expr::WindowExpr(_)
        ) {
            continue;
        }
        let analysis = analyze(ast, namespace, expression, read_types);
        if let Analysis::ProjectConcreteJoinedNamespaceExpression(concrete) = &analysis {
            item_types
                .entry(ordinal)
                .or_insert_with(|| Arc::clone(&concrete.value_type));
        }
        if !(reported.contains(&ordinal)
            || pietto_semantic::semantic::aggregates::contains_semantic_aggregate(ast, expression))
        {
            let diagnostics = _analysis_parts(&analysis).0;
            if repeats {
                found.extend(_repeated_item_diagnostics(ast, selected, diagnostics));
            } else {
                found.extend(diagnostics.iter().cloned());
            }
        }
        analyses.push(analysis);
    }
    // A binding without an error of its own is inlined as written (`k = None`).
    let mut lets: IndexMap<String, Expr> = namespace
        .unadmitted_types
        .keys()
        .map(|name| {
            let written = namespace
                .written_lets
                .as_ref()
                .and_then(|written| written.items.get(name).copied())
                .unwrap_or_else(|| panic!("KeyError: {name}"));
            (name.clone(), written)
        })
        .collect();
    lets.extend(namespace.let_values.iter().map(|value| {
        (
            ast.get(value.occurrence.binding).name.clone(),
            value.normalized_expression(),
        )
    }));
    if let Some(predicate) = predicate {
        let qualify = _mixed_qualify_diagnostics(
            ast,
            namespace,
            &definition,
            predicate,
            &hidden,
            &lets,
            &item_types,
        );
        // As a single file keeps only a failed read's own error there.
        found.extend(
            qualify
                .into_iter()
                .filter(|diagnostic| !failed.contains(&diagnostic.location)),
        );
    }
    let input_schema = pietto_semantic::semantic::model::RowSchema {
        is_unknown: true,
        ..Default::default()
    };
    // The names `analysis` reads that resolve to nothing.
    let nothing = |ast: &Ast, analysis: &Analysis| -> BTreeSet<String> {
        _analysis_parts(analysis)
            .1
            .iter()
            .filter_map(|resolution| match resolution {
                Resolution::ProjectScalarReferenceResolution(resolution)
                    if resolution.target.is_none() && resolution.status == Status::Absent =>
                {
                    match resolution.reference.expression {
                        Leaf::NameExpr(id) => Some(ast.get(id).name.clone()),
                        Leaf::DottedNameExpr(_) => None,
                    }
                }
                _ => None,
            })
            .collect()
    };
    // As in a single file, a key reads a binding refused for its value as
    // written, and what that value reads resolves as the key's own reads do.
    let mut order_lets = namespace.written_let_expressions(ast);
    order_lets.extend(
        lets.iter()
            .map(|(name, expression)| (name.clone(), *expression)),
    );
    let unbound: BTreeSet<String> = bound
        .iter()
        .flat_map(|analysis| nothing(ast, analysis))
        .collect();
    for key in keys {
        let mut resolve = |ast: &mut Ast, found: &mut Vec<Arc<Diagnostic>>| {
            if let Some(ambiguity) =
                _joined_order_output_ambiguity(ast, namespace, &definition, key)
            {
                found.push(ambiguity);
                return (order_lets.clone(), BTreeSet::new());
            }
            let first = analyze(ast, namespace, key, read_types);
            analyses.push(first.clone());
            // A name that PIE-S2329 refused reads the field it shadows, if
            // any, and never a SELECT output.
            let name = match (key, &first) {
                (
                    Expr::NameExpr(id),
                    Analysis::ProjectNonConcreteJoinedNamespaceExpression(analysis),
                ) if !order_lets.contains_key(&ast.get(id).name)
                    && !namespace.rejected.contains(&ast.get(id).name)
                    && _joined_fallback_is_absent(analysis) =>
                {
                    Some(ast.get(id).name.clone())
                }
                _ => None,
            };
            let outputs: Vec<Expr> = name.as_ref().map_or_else(Vec::new, |name| {
                select_items
                    .iter()
                    .filter(|&&selected| {
                        crate::_project::model::_projection_output_name(ast, selected).as_ref()
                            == Some(name)
                    })
                    .map(|&selected| ast.get(selected).expression)
                    .collect()
            });
            let mut key_lets = order_lets.clone();
            let analysis = match (name, outputs.as_slice()) {
                (Some(name), &[output]) if !matches!(output, Expr::WindowExpr(_)) => {
                    // The key reads that output, as a single file types it with the
                    // output's type: the name's own unknown-field error is dropped,
                    // the output's errors stand at its SELECT item, and PIE-S2380
                    // inlines the output, whose names that read nothing are no input
                    // fields.
                    key_lets.insert(name, output);
                    analyze(ast, namespace, output, read_types)
                }
                _ => {
                    if outputs.len() < 2 {
                        found.extend(_analysis_parts(&first).0.iter().cloned());
                    }
                    first
                }
            };
            let mut absent = nothing(ast, &analysis);
            absent.extend(unbound.iter().cloned());
            (key_lets, absent)
        };
        // The relation has an aggregate, as its PIE-S2312 says.
        pietto_semantic::semantic::expressions::append_order_key_diagnostics(
            ast,
            key,
            &mut found,
            &mut resolve,
            &input_schema,
            true,
            true,
        );
    }
    let read_fails = analyses.iter().any(fails);
    (found, read_fails)
}

/// `(analysis.diagnostics, analysis.resolutions)` of either joined namespace result.
fn _analysis_parts(
    analysis: &crate::_project::project_scalar_namespaces::ProjectJoinedNamespaceExpressionResult,
) -> (
    &[Arc<Diagnostic>],
    &[crate::_project::project_scalar_namespaces::ProjectJoinedNamespaceReferenceResolution],
) {
    use crate::_project::project_scalar_namespaces::ProjectJoinedNamespaceExpressionResult as Analysis;
    match analysis {
        Analysis::ProjectConcreteJoinedNamespaceExpression(analysis) => {
            (&analysis.diagnostics, &analysis.resolutions)
        }
        Analysis::ProjectNonConcreteJoinedNamespaceExpression(analysis) => {
            (&analysis.diagnostics, &analysis.resolutions)
        }
    }
}

/// py: `_project/project_final_outputs.py:5316`
pub fn _mixed_qualify_diagnostics(
    ast: &mut Ast,
    namespace: &std::sync::Arc<
        crate::_project::project_scalar_namespaces::ProjectJoinedScalarNamespace,
    >,
    definition: &crate::_project::project_final_outputs::_DerivedRelation,
    predicate: pietto_ast::ast_nodes::Expr,
    hidden: &[pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::WindowExpr>],
    lets: &indexmap::IndexMap<String, pietto_ast::ast_nodes::Expr>,
    item_types: &indexmap::IndexMap<
        i64,
        std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
    >,
) -> Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>> {
    use pietto_semantic::semantic::expressions::{_UNKNOWN_VALUE_TYPE, Lets};
    use pietto_semantic::semantic::model::{RowField, RowSchema};
    let semantic_definition = match *definition {
        _DerivedRelation::TableDef(id) => pietto_semantic::py::TableDefOrQueryDef::TableDef(id),
        _DerivedRelation::QueryDef(id) => pietto_semantic::py::TableDefOrQueryDef::QueryDef(id),
    };
    let mut found = Vec::new();
    let mut value_types = pietto_semantic::semantic::expressions::ValueTypes::new();
    let select_items = derived!(ast, definition, select_items).clone();
    let from_clause = ast.get(*derived!(ast, definition, from_clause));
    let field_qualifier = from_clause
        .binding_name
        .clone()
        .unwrap_or_else(|| from_clause.source_name.clone());
    let definition_name = derived!(ast, definition, name).clone();
    let unknown_input = Arc::new(RowSchema {
        is_unknown: true,
        ..Default::default()
    });
    let no_types = IndexMap::new();
    let no_lets = IndexMap::new();
    for (ordinal, &window) in (select_items.len()..).zip(hidden) {
        let span = ast.get(window).span.clone();
        let source_id = span.path.as_deref().map_or_else(
            || pyvalue::PyStr::from(&definition_name),
            pyvalue::PyStr::clone,
        );
        let item = ast.push(SelectItem {
            span,
            alias: None,
            expression: Expr::WindowExpr(window),
        });
        pietto_semantic::semantic::window_analysis::analyze_window_expression(
            ast,
            &semantic_definition,
            item,
            i64::try_from(ordinal).expect("a hidden ordinal fits i64"),
            &source_id,
            &unknown_input,
            &field_qualifier,
            &mut IndexMap::new(),
            &mut found,
            Some(&no_types),
            Some(Lets::Plain(&no_lets)),
            None,
            None,
            false,
            true,
            true,
            false,
        );
        value_types
            .items
            .insert(Expr::WindowExpr(window), Arc::clone(&_UNKNOWN_VALUE_TYPE));
    }
    let mut fields = IndexMap::new();
    for binding in &namespace.binding_environment.bindings {
        for item in &binding.fields {
            let key = format!("{}.{}", binding.binding.name, item.evidence.name);
            fields.insert(
                key.clone(),
                Arc::new(RowField {
                    name: key,
                    resolved_type: Arc::clone(&item.value_type.resolved_type),
                    nullability: item.value_type.nullability,
                    definition: item.evidence.field_def,
                    elements: None,
                    digits: item.value_type.digits,
                }),
            );
        }
    }
    let names: Vec<Option<String>> = select_items
        .iter()
        .map(|&selected| crate::_project::model::_projection_output_name(ast, selected))
        .collect();
    let output_types: IndexMap<String, Arc<ValueType>> = names
        .iter()
        .enumerate()
        .filter_map(|(ordinal, name)| {
            let name = name.as_ref()?;
            (names
                .iter()
                .filter(|other| other.as_ref() == Some(name))
                .count()
                == 1)
                .then(|| {
                    let ordinal = i64::try_from(ordinal).expect("a SELECT ordinal fits i64");
                    let value_type = item_types.get(&ordinal).unwrap_or(&_UNKNOWN_VALUE_TYPE);
                    (name.clone(), Arc::clone(value_type))
                })
        })
        .collect();
    let let_value_types: IndexMap<String, Arc<ValueType>> = namespace
        .let_values
        .iter()
        .map(|value| {
            (
                ast.get(value.occurrence.binding).name.clone(),
                Arc::clone(&value.value_type),
            )
        })
        .collect();
    pietto_semantic::semantic::expressions::append_qualify_diagnostics(
        ast,
        &pietto_semantic::_builtin_shadows::ShadowScope::current(),
        predicate,
        semantic_definition,
        &RowSchema {
            fields,
            is_unknown: false,
            joined: true,
        },
        &mut value_types,
        &mut found,
        Some(&let_value_types),
        Some(Lets::Plain(lets)),
        // The bindings a refused `let:` clause does not admit; one without an
        // error of its own is still typed as written (`lets`).
        &namespace.refused_names(ast),
        &output_types,
        true,
        None,
    );
    found
}

/// py: `_project/project_final_outputs.py:5388`
pub fn _joined_row_domain(
    result: &std::sync::Arc<crate::_project::project_joined_qualify::ProjectConcreteJoinedQualify>,
) -> std::sync::Arc<crate::_project::project_final_outputs::ProjectCompletedRowDomain> {
    use crate::_project::project_joined_aggregation::{
        ProjectJoinedAggregationMode as Mode, ProjectJoinedAnyGroupKey as Key,
    };
    use ProjectCompletedRowDomainKind as Kind;
    let aggregation = &result.window_stage.input_aggregation;
    match aggregation.mode {
        Mode::Absent => ProjectCompletedRowDomain::new(
            Kind::Preserved,
            None,
            None,
            Some(
                ProjectPreservedRowDomainAuthority::ProjectIRProvidedIntrinsicGrain(
                    result.preservation.intrinsic_grain(),
                ),
            ),
            Vec::new(),
        ),
        Mode::Global => ProjectCompletedRowDomain::new(Kind::Global, None, None, None, Vec::new()),
        Mode::Grouped => ProjectCompletedRowDomain::new(
            Kind::Grouped,
            None,
            None,
            None,
            aggregation
                .group_keys
                .iter()
                .map(|key| match key {
                    Key::ProjectJoinedGroupKeyOccurrence(key) => {
                        ProjectGroupedRowDomainBasis::ProjectJoinedGroupKeyOccurrence(Arc::clone(
                            key,
                        ))
                    }
                    Key::ProjectJoinedComputedGroupKeyOccurrence(key) => {
                        ProjectGroupedRowDomainBasis::ProjectJoinedComputedGroupKeyOccurrence(
                            Arc::clone(key),
                        )
                    }
                })
                .collect(),
        ),
    }
}

/// py: `_project/project_final_outputs.py:5405`
pub fn _window_output_value_type(
    output: &std::sync::Arc<
        crate::_project::module_semantic_fact_preservation::ProjectModuleWindowOutputFact,
    >,
) -> std::sync::Arc<pietto_semantic::semantic::model::ValueType> {
    output
        .project_fact
        .as_ref()
        .filter(|_| {
            output.status
                == crate::_project::module_semantic_fact_preservation::ProjectModuleCandidateBucketStatus::Concrete
        })
        .and_then(|fact| fact.semantic_fact.result.value_type.clone())
        .expect("ValueError: Concrete replay window requires one exact result type.")
}

/// py: `_project/project_final_outputs.py:5416`
pub fn _no_join_window_scope(
    ast: &Ast,
    definition: &crate::_project::project_final_outputs::_DerivedRelation,
    input_schema: &std::sync::Arc<crate::_project::model::ProjectRowSchema>,
    let_scope: &std::sync::Arc<crate::_project::let_scope_facts::ProjectRelationLetScopeFacts>,
    mode: crate::_project::project_joined_aggregation::ProjectJoinedAggregationMode,
    base_schema: &std::sync::Arc<crate::_project::model::ProjectRowSchema>,
) -> std::sync::Arc<pietto_semantic::semantic::window_input_analysis::WindowInputScope> {
    use crate::_project::row_expression_type_facts::project_row_schema_to_semantic_row_schema as semantic_schema;
    use pietto_semantic::semantic::window_input_analysis::WindowInputScopeKind;
    let semantic_input = semantic_schema(input_schema, false);
    let mut value_types = IndexMap::new();
    for &item in derived!(ast, definition, select_items) {
        let expression = ast.get(item).expression;
        if matches!(expression, Expr::WindowExpr(_)) {
            continue;
        }
        let field = crate::_project::model::_projection_output_name(ast, item)
            .and_then(|name| base_schema.fields.get(&name));
        if let Some(field) = field {
            value_types.insert(
                expression,
                project_row_field_to_semantic_value_type(field, field.nullability, false),
            );
        }
    }
    if mode != ProjectJoinedAggregationMode::Global {
        let from_clause = ast.get(*derived!(ast, definition, from_clause));
        let semantic_definition = match *definition {
            _DerivedRelation::TableDef(id) => {
                pietto_semantic::semantic::group_by::DerivedRelation::TableDef(id)
            }
            _DerivedRelation::QueryDef(id) => {
                pietto_semantic::semantic::group_by::DerivedRelation::QueryDef(id)
            }
        };
        return pietto_semantic::semantic::window_input_analysis::build_window_input_scope(
            ast,
            &semantic_definition,
            &semantic_input,
            from_clause
                .binding_name
                .as_deref()
                .unwrap_or(&from_clause.source_name),
            &value_types,
            Some(&let_scope.value_types),
            Some(&let_scope.binding_expressions),
            None,
            true,
        );
    }
    let bindings = base_schema
        .fields
        .values()
        .map(|field| {
            Arc::new(
                WindowInputBinding::new(
                    &field.name,
                    project_row_field_to_semantic_value_type(field, field.nullability, false),
                    WindowInputOriginKind::AggregateResult,
                    &field.name,
                    None,
                )
                .expect("a grouped result binding validates"),
            )
        })
        .collect();
    Arc::new(
        WindowInputScope::new(
            WindowInputScopeKind::GroupedResult,
            semantic_schema(base_schema, false),
            bindings,
            false,
            true,
            Vec::new(),
        )
        .expect("a grouped result scope validates"),
    )
}

/// py: `_project/project_final_outputs.py:5467`
pub fn _no_join_qualify_candidates(
    ast: &Ast,
    owner: &std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
    scope: &std::sync::Arc<pietto_semantic::semantic::window_input_analysis::WindowInputScope>,
    selected_windows: &[std::sync::Arc<
        crate::_project::module_semantic_fact_preservation::ProjectModuleWindowOutputFact,
    >],
    expression: &crate::py::NameExprOrDottedNameExpr,
) -> Vec<crate::_project::project_final_outputs::ProjectNoJoinQualifyCandidate> {
    use crate::py::NameExprOrDottedNameExpr as Leaf;
    use ProjectNoJoinQualifyCandidate as Candidate;
    let definition = _derived_definition(owner);
    let inputs = |leaf: &Leaf| -> Vec<Candidate> {
        let parts = match *leaf {
            Leaf::NameExpr(id) => {
                let name = &ast.get(id).name;
                return (scope.bindings.iter())
                    .filter(|item| item.name == *name)
                    .map(|item| Candidate::WindowInputBinding(Arc::clone(item)))
                    .collect();
            }
            Leaf::DottedNameExpr(id) => &ast.get(id).parts,
        };
        let from_clause = ast.get(*derived!(ast, &definition, from_clause));
        if !scope.allows_qualified_fields
            || parts.len() != 2
            || parts[0]
                != *from_clause
                    .binding_name
                    .as_ref()
                    .unwrap_or(&from_clause.source_name)
        {
            return Vec::new();
        }
        (scope.bindings.iter())
            .filter(|item| {
                item.name == parts[1] && item.origin == WindowInputOriginKind::UpstreamField
            })
            .map(|item| Candidate::WindowInputBinding(Arc::clone(item)))
            .collect()
    };
    let mut candidates = inputs(expression);
    let Leaf::NameExpr(key) = *expression else {
        return candidates;
    };
    let name = &ast.get(key).name;
    candidates.extend(
        selected_windows
            .iter()
            .filter(|item| item.output_name.as_ref() == Some(name))
            .map(|item| Candidate::ProjectModuleWindowOutputFact(Arc::clone(item))),
    );
    crate::_project::project_joined_qualify::add_row_outputs(
        ast,
        &_table_or_query(&definition),
        key,
        inputs,
        Candidate::SelectItem,
        &mut candidates,
    );
    candidates
}

/// py: `_project/project_final_outputs.py:5495`
pub fn _no_join_qualify_candidate_value_type(
    candidate: &crate::_project::project_final_outputs::ProjectNoJoinQualifyCandidate,
) -> std::sync::Arc<pietto_semantic::semantic::model::ValueType> {
    match candidate {
        ProjectNoJoinQualifyCandidate::WindowInputBinding(item) => Arc::clone(&item.value_type),
        ProjectNoJoinQualifyCandidate::ProjectModuleWindowOutputFact(item) => {
            _window_output_value_type(item)
        }
        ProjectNoJoinQualifyCandidate::SelectItem(_) => {
            panic!("AssertionError: A computed output is no QUALIFY target.")
        }
    }
}

/// py: `_project/project_final_outputs.py:5505`
pub fn _validate_no_join_qualify_predicate(
    ast: &Ast,
    result: &std::sync::Arc<crate::_project::project_final_outputs::ProjectNoJoinQualify>,
) {
    use crate::_project::project_joined_qualify::_ProjectQualifyPredicateNonConcreteReason as Reason;
    use crate::py::WindowComputationAnalysisOrAggregateWindowComputationEtc306895 as Analysis;
    let same = |value_types: &IndexMap<Expr, Arc<ValueType>>, key: Expr, value: &Arc<ValueType>| {
        value_types
            .get(&key)
            .is_some_and(|found| Arc::ptr_eq(found, value))
    };
    let (Some(predicate), Some(clause)) = (&result.predicate, result.clause) else {
        panic!("ValueError: Authored no-JOIN QUALIFY requires a predicate result.");
    };
    let hidden_blocked = result.hidden_attempts.iter().any(|attempt| {
        !matches!(
            attempt.analysis,
            Some(Analysis::WindowComputationAnalysis(_) | Analysis::AggregateWindowComputation(_))
        )
    });
    let reference_blocked = result
        .references
        .iter()
        .any(|resolution| resolution.target.is_none());
    let has_window = !(result.selected_windows.is_empty() && result.hidden_attempts.is_empty());
    let expected_early = if !has_window {
        Some(Reason::WindowComputationRequired)
    } else if hidden_blocked {
        Some(Reason::HiddenWindowNonConcrete)
    } else if reference_blocked {
        Some(Reason::ReferenceNonConcrete)
    } else {
        None
    };
    if expected_early.is_some() {
        assert!(
            predicate.reason == expected_early
                && predicate.kernel_value_type.is_none()
                && predicate.value_types.is_empty()
                && predicate.retention_effects.is_empty(),
            "ValueError: No-JOIN QUALIFY blocker precedence must remain exact."
        );
        return;
    }
    for resolution in &result.references {
        let expression = match resolution.expression {
            crate::py::NameExprOrDottedNameExpr::NameExpr(id) => Expr::NameExpr(id),
            crate::py::NameExprOrDottedNameExpr::DottedNameExpr(id) => Expr::DottedNameExpr(id),
        };
        assert!(
            resolution.target.as_ref().is_some_and(|target| same(
                &predicate.value_types,
                expression,
                &_no_join_qualify_candidate_value_type(target)
            )),
            "ValueError: No-JOIN QUALIFY references require exact type seeds."
        );
    }
    for attempt in &result.hidden_attempts {
        assert!(
            attempt.value_type().is_some_and(|value_type| same(
                &predicate.value_types,
                Expr::WindowExpr(attempt.expression),
                &value_type
            )),
            "ValueError: No-JOIN hidden windows require exact type seeds."
        );
    }
    let value_type = predicate
        .kernel_value_type
        .as_ref()
        .filter(|value_type| {
            same(
                &predicate.value_types,
                ast.get(clause).expression,
                value_type,
            )
        })
        .expect("ValueError: No-JOIN QUALIFY requires its exact kernel root type.");
    let has_error = predicate
        .diagnostics
        .iter()
        .any(|item| item.severity == Severity::Error);
    let valid = match predicate.reason {
        None => {
            value_type.kind == ValueTypeKind::Known
                && value_type.resolved_type.name == "Bool"
                && crate::_project::project_joined_qualify::is_sql_row_retention(
                    &predicate.retention_effects,
                )
                && !has_error
        }
        Some(Reason::ScalarKernelNonConcrete) => {
            predicate.retention_effects.is_empty()
                && (value_type.kind == ValueTypeKind::Unknown || has_error)
        }
        Some(reason) => {
            reason == Reason::KnownNonBoolPredicate
                && value_type.kind == ValueTypeKind::Known
                && value_type.resolved_type.name != "Bool"
                && predicate.retention_effects.is_empty()
                && predicate
                    .diagnostics
                    .iter()
                    .any(|item| item.code == "PIE-S2202")
        }
    };
    assert!(
        valid,
        "ValueError: No-JOIN QUALIFY predicate result lost exact semantics."
    );
}

/// py: `_project/project_final_outputs.py:5587`
pub fn _hidden_no_join_window(
    ast: &mut Ast,
    owner: &std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
    mode: crate::_project::project_joined_aggregation::ProjectJoinedAggregationMode,
    scope: &std::sync::Arc<pietto_semantic::semantic::window_input_analysis::WindowInputScope>,
    expression: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::WindowExpr>,
    input_context: &std::sync::Arc<
        crate::_project::project_final_outputs::ProjectNoJoinWindowInput,
    >,
    nested_leaves: &std::collections::BTreeSet<
        Option<std::sync::Arc<pietto_diag::errors::SourceLocation>>,
    >,
) -> std::sync::Arc<crate::_project::project_final_outputs::ProjectNoJoinHiddenWindowComputation> {
    #[cfg(feature = "forge-counters")]
    pietto_semantic::forge_counters::hit("project_final_outputs._hidden_no_join_window");
    use crate::_project::window_semantics::WindowDependencyRole as Role;
    use crate::py::WindowComputationAnalysisOrAggregateWindowComputationEtc306895 as Analysis;
    use pietto_semantic::py::WindowComputationAnalysisOrAggregateWindowComputationEtc306895 as Outcome;
    use pietto_semantic::semantic::window_input_analysis::WindowInputScopeKind;
    use pietto_semantic::semantic::window_semantics::WindowComputationUnsupported;
    if ast.get(expression).use_kind != pietto_ast::ast_nodes::WindowUseKind::Inline {
        return ProjectNoJoinHiddenWindowComputation::new(
            ast,
            Arc::clone(scope),
            expression,
            None,
            IndexMap::new(),
            Vec::new(),
            Some((Arc::clone(input_context), None)),
        );
    }
    let mut value_types = IndexMap::new();
    let mut diagnostics: Vec<Arc<Diagnostic>> = Vec::new();
    let mut input_uses: Option<Vec<Arc<ProjectNoJoinHiddenWindowInputUse>>> = None;
    let from_clause = ast.get(*derived!(ast, &_derived_definition(owner), from_clause));
    let qualifier = from_clause
        .binding_name
        .clone()
        .unwrap_or_else(|| from_clause.source_name.clone());
    let mut prepare_inputs =
        |ast: &Ast, effective: Id<WindowExpr>, _: &mut IndexMap<Expr, Arc<ValueType>>| {
            let mut uses: Vec<Arc<ProjectNoJoinHiddenWindowInputUse>> = Vec::new();
            let mut ordinals: IndexMap<Role, i64> = IndexMap::new();
            for (role, source) in
                crate::_project::window_semantics::window_dependency_sources(ast, effective)
            {
                if role != Role::RelationInput
                    && !matches!(source, Expr::NameExpr(_) | Expr::DottedNameExpr(_))
                {
                    continue;
                }
                let binding = if role == Role::RelationInput {
                    None
                } else {
                    // The lookups Python's hidden-preparation window tests observe.
                    #[cfg(feature = "forge-counters")]
                    pietto_semantic::forge_counters::hit(
                        "project_final_outputs.prepare_inputs.resolve",
                    );
                    scope.resolve(ast, source, &qualifier)
                };
                let ordinal = ordinals.get(&role).copied().unwrap_or(0);
                ordinals.insert(role, ordinal + 1);
                // `targets[id(binding)]`: the target zipped with that exact binding.
                let target = binding.as_ref().map(|binding| {
                    scope
                        .bindings
                        .iter()
                        .zip(&input_context.targets)
                        .find(|(item, _)| Arc::ptr_eq(item, binding))
                        .map(|(_, target)| target.clone())
                        .expect("KeyError: a resolved binding is one of the scope's")
                });
                uses.push(ProjectNoJoinHiddenWindowInputUse::new(
                    ast,
                    Arc::clone(input_context),
                    effective,
                    source,
                    role,
                    i64::try_from(uses.len()).expect("a use ordinal fits i64"),
                    ordinal,
                    binding,
                    target,
                ));
            }
            input_uses = Some(uses);
        };
    let let_scope = &input_context.let_scope;
    let row = scope.kind == WindowInputScopeKind::Row;
    let computed = pietto_semantic::semantic::window_input_analysis::computed_let_names(
        ast,
        &let_scope.binding_expressions,
    );
    let bare_value_types = scope.bare_value_types();
    let global = mode == ProjectJoinedAggregationMode::Global;
    let call = ast.get(expression).call;
    let output_reads = scope.qualified_output_reads(ast, call, &qualifier);
    let outcome = pietto_semantic::semantic::window_analysis::analyze_window_computation(
        ast,
        expression,
        Some(&scope.row_schema),
        &qualifier,
        &mut value_types,
        &mut diagnostics,
        Some(&bare_value_types),
        scope.allows_qualified_fields,
        None,
        // As in a single file (PIE-S2103 at the call).
        global.then_some(&*pietto_semantic::semantic::window_analysis::_NO_GROUP_HIDDEN_WINDOW),
        Some(&mut prepare_inputs),
        None,
        &computed,
        row.then_some(&let_scope.binding_expressions),
        true,
        // Its arguments read a ROW scope's `let:` names, as a selected one's do.
        row.then_some(&let_scope.binding_value_types),
        row.then_some(pietto_semantic::semantic::expressions::Lets::Plain(
            &let_scope.binding_expressions,
        )),
        &std::collections::BTreeSet::new(),
    );
    let mut analysis = match outcome {
        Outcome::WindowComputationAnalysis(item) => Analysis::WindowComputationAnalysis(item),
        Outcome::AggregateWindowComputation(item) => Analysis::AggregateWindowComputation(item),
        Outcome::WindowComputationUnsupported(item) => Analysis::WindowComputationUnsupported(item),
    };
    let window = ast.get(expression);
    let spec = ast.get(window.spec);
    let values = std::iter::once(Expr::CallExpr(window.call))
        .chain(spec.partition_by.iter().copied())
        .chain(spec.order_by.iter().map(|&item| ast.get(item).expression));
    let unsupported = |reason: &str| {
        Analysis::WindowComputationUnsupported(Arc::new(WindowComputationUnsupported {
            expression,
            identity: Arc::new(window.identity.clone()),
            reason: reason.to_owned(),
        }))
    };
    let reads_nested = values.into_iter().any(|value| {
        scalar_field_reference_leaves(ast, value)
            .into_iter()
            .any(|leaf| {
                let leaf = match leaf {
                    crate::py::NameExprOrDottedNameExpr::NameExpr(id) => Expr::NameExpr(id),
                    crate::py::NameExprOrDottedNameExpr::DottedNameExpr(id) => {
                        Expr::DottedNameExpr(id)
                    }
                };
                nested_leaves.contains(&Some(_source_location(ast, leaf)))
            })
    });
    let ambiguous =
        pietto_semantic::semantic::window_analysis::ambiguous_reads(ast, scope, expression, None);
    if !ambiguous.is_empty() {
        diagnostics = ambiguous;
        analysis = unsupported("window reads a name an output and an input field share");
    } else if reads_nested {
        diagnostics = match &analysis {
            Analysis::WindowComputationUnsupported(refused) => {
                let leaves: Vec<_> = nested_leaves.iter().cloned().collect();
                crate::_project::row_expression_type_facts::without_nested_window_refusal(
                    ast,
                    &diagnostics,
                    refused.expression,
                    &refused.reason,
                    &leaves,
                )
            }
            _ => Vec::new(),
        };
        if diagnostics.is_empty() {
            analysis = unsupported("window input reads a nested relation field");
        }
    } else if matches!(analysis, Analysis::AggregateWindowComputation(_))
        && !output_reads.is_empty()
    {
        diagnostics.extend(output_reads);
        analysis = unsupported("window argument names an output as a field");
    } else {
        let wide = match &analysis {
            Analysis::WindowComputationAnalysis(item) => Some(
                pietto_semantic::py::WindowExpressionAnalysisOrAggregateWindowAnalysisEtcddcd29::WindowComputationAnalysis(Arc::clone(item)),
            ),
            Analysis::AggregateWindowComputation(item) => Some(
                pietto_semantic::py::WindowExpressionAnalysisOrAggregateWindowAnalysisEtcddcd29::AggregateWindowComputation(Arc::clone(item)),
            ),
            Analysis::WindowComputationUnsupported(_) => None,
        };
        if let Some(wide) = wide {
            // A frame offset and a count literal are checked as in a single file (PIE-S2104).
            let refused = pietto_semantic::semantic::expressions::_window_literal_range_diagnostics(
                ast,
                expression,
                &wide,
                Some(&scope.row_schema),
                &let_scope.binding_expressions,
                &std::collections::BTreeSet::new(),
            );
            if !refused.is_empty() {
                diagnostics.extend(refused);
                analysis = unsupported("window frame offset or count that no target emits");
            }
        }
    }
    ProjectNoJoinHiddenWindowComputation::new(
        ast,
        Arc::clone(scope),
        expression,
        Some(analysis),
        value_types,
        diagnostics,
        Some((Arc::clone(input_context), input_uses)),
    )
}

/// py: `_project/project_final_outputs.py:5735`
pub fn _no_join_qualify(
    ast: &mut Ast,
    owner: &std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
    mode: crate::_project::project_joined_aggregation::ProjectJoinedAggregationMode,
    scope: &std::sync::Arc<pietto_semantic::semantic::window_input_analysis::WindowInputScope>,
    selected_windows: &[std::sync::Arc<
        crate::_project::module_semantic_fact_preservation::ProjectModuleWindowOutputFact,
    >],
    input_context: &std::sync::Arc<
        crate::_project::project_final_outputs::ProjectNoJoinWindowInput,
    >,
    nested: &[std::sync::Arc<pietto_diag::errors::Diagnostic>],
) -> std::sync::Arc<crate::_project::project_final_outputs::ProjectNoJoinQualify> {
    use crate::_project::project_joined_qualify::_QualifyOperand as Operand;
    use crate::py::NameExprOrDottedNameExpr as Leaf;
    use crate::py::WindowComputationAnalysisOrAggregateWindowComputationEtc306895 as Analysis;
    let definition = _derived_definition(owner);
    let Some(clause) = *derived!(ast, &definition, qualify_clause) else {
        return ProjectNoJoinQualify::new(
            ast,
            Arc::clone(owner),
            ProjectNoJoinQualifyKind::Absent,
            mode,
            Arc::clone(scope),
            selected_windows.to_vec(),
            None,
            Vec::new(),
            Vec::new(),
            None,
            Some(Arc::clone(input_context)),
        );
    };
    let mut references: Vec<Arc<ProjectNoJoinQualifyReferenceResolution>> = Vec::new();
    let mut hidden: Vec<Arc<ProjectNoJoinHiddenWindowComputation>> = Vec::new();
    let mut diagnostics: Vec<Arc<Diagnostic>> = Vec::new();
    let nested_leaves: std::collections::BTreeSet<_> = nested
        .iter()
        .map(|item| Some(Arc::clone(&item.location)))
        .collect();
    let operands =
        crate::_project::project_joined_qualify::_qualify_operands(ast, ast.get(clause).expression);
    for operand in operands {
        let expression = match operand {
            Operand::WindowExpr(window) => {
                let attempt = _hidden_no_join_window(
                    ast,
                    owner,
                    mode,
                    scope,
                    window,
                    input_context,
                    &nested_leaves,
                );
                diagnostics.extend(attempt.diagnostics.iter().cloned());
                hidden.push(attempt);
                continue;
            }
            Operand::NameExpr(id) => Leaf::NameExpr(id),
            Operand::DottedNameExpr(id) => Leaf::DottedNameExpr(id),
        };
        let candidates =
            _no_join_qualify_candidates(ast, owner, scope, selected_windows, &expression);
        let resolution = ProjectNoJoinQualifyReferenceResolution::new(
            ast,
            Arc::clone(owner),
            Arc::clone(scope),
            selected_windows.to_vec(),
            expression.clone(),
            candidates,
        );
        if resolution.target.is_none() {
            diagnostics.push(
                crate::_project::project_joined_qualify::_qualify_reference_diagnostic(
                    ast,
                    owner,
                    &expression,
                    resolution.status,
                ),
            );
        }
        references.push(resolution);
    }
    let hidden_blocked = hidden.iter().any(|attempt| {
        !matches!(
            attempt.analysis,
            Some(Analysis::WindowComputationAnalysis(_) | Analysis::AggregateWindowComputation(_))
        )
    });
    let reference_blocked = references
        .iter()
        .any(|resolution| resolution.target.is_none());
    let mut value_types = IndexMap::new();
    if !hidden_blocked && !reference_blocked {
        for resolution in &references {
            let target = resolution
                .target
                .as_ref()
                .expect("AssertionError: Concrete replay QUALIFY reference lost target.");
            let expression = match resolution.expression {
                Leaf::NameExpr(id) => Expr::NameExpr(id),
                Leaf::DottedNameExpr(id) => Expr::DottedNameExpr(id),
            };
            value_types.insert(expression, _no_join_qualify_candidate_value_type(target));
        }
        for attempt in &hidden {
            let value_type = attempt
                .value_type()
                .expect("AssertionError: Concrete replay hidden window lost value type.");
            value_types.insert(Expr::WindowExpr(attempt.expression), value_type);
        }
    }
    let predicate = crate::_project::project_joined_qualify::_analyze_qualify_predicate(
        ast,
        clause,
        !(selected_windows.is_empty() && hidden.is_empty()),
        hidden_blocked,
        reference_blocked,
        &value_types,
        &crate::_project::module_semantic_fact_preservation::with_nested_references(
            &diagnostics,
            nested,
        ),
    );
    ProjectNoJoinQualify::new(
        ast,
        Arc::clone(owner),
        ProjectNoJoinQualifyKind::AuthoredQualify,
        mode,
        Arc::clone(scope),
        selected_windows.to_vec(),
        Some(clause),
        references,
        hidden,
        Some(predicate),
        Some(Arc::clone(input_context)),
    )
}

/// py: `_project/project_final_outputs.py:5837`
pub fn _no_join_final_fields(
    ast: &pietto_ast::ast_nodes::Ast,
    completion: &std::sync::Arc<crate::_project::project_completion::ProjectCompletion>,
    owner: &std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
    input_schema: &std::sync::Arc<crate::_project::model::ProjectRowSchema>,
    let_scope: &std::sync::Arc<crate::_project::let_scope_facts::ProjectRelationLetScopeFacts>,
    mode: crate::_project::project_joined_aggregation::ProjectJoinedAggregationMode,
    aggregate_readiness: Option<
        &std::sync::Arc<
            crate::_project::aggregate_grouped_clause_facts::ProjectAggregateGroupedClauseReadiness,
        >,
    >,
    base_schema: &std::sync::Arc<crate::_project::model::ProjectRowSchema>,
    window_outputs: &[std::sync::Arc<
        crate::_project::module_semantic_fact_preservation::ProjectModuleWindowOutputFact,
    >],
    names: &[String],
    pretyped_expressions: Option<
        &indexmap::IndexMap<
            pietto_ast::ast_nodes::Expr,
            std::sync::Arc<crate::_project::project_final_outputs::ProjectNoJoinScalarExpression>,
        >,
    >,
) -> (
    Option<
        Vec<std::sync::Arc<crate::_project::project_final_outputs::ProjectCompletedOutputField>>,
    >,
    Option<ProjectCompletionBlocker>,
    Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>>,
) {
    use crate::_project::model::{
        ProjectRowFieldProvenanceKind as Provenance, ProjectRowResultRole as Role,
    };
    use crate::py::ProjectModuleNestedCarryFactOrSelectItem as Carry;
    use ProjectCompletedOutputSource as Source;
    use ProjectCompletionBlocker as Blocker;
    use ProjectJoinedAggregationMode as Mode;
    let definition = _derived_definition(owner);
    let select_facts = _select_facts(ast, completion, owner);
    let windows_by_ordinal: IndexMap<i64, _> = window_outputs
        .iter()
        .map(|item| (item.selected_output_ordinal, item))
        .collect();
    let input_fields: Vec<_> = input_schema.fields.values().cloned().collect();
    let type_symbols = _project_type_symbols(&input_fields);
    let let_values = crate::_project::let_scope_facts::checked_let_values(
        ast,
        let_scope,
        &let_scope.binding_expressions,
    );
    let select_items = derived!(ast, &definition, select_items);
    assert!(
        select_items.len() == names.len() && names.len() == select_facts.len(),
        "ValueError: zip() arguments have different lengths"
    );
    let mut completed = Vec::new();
    for (ordinal, ((&item, name), select_fact)) in select_items
        .iter()
        .zip(names)
        .zip(&select_facts)
        .enumerate()
    {
        let expression = ast.get(item).expression;
        let base_field = base_schema.fields.get(name);
        // An output that is only None, or that reads one. DISTINCT needs a type of each column.
        let untyped = derived!(ast, &definition, distinct_clause).is_none()
            && base_field.is_some_and(|field| {
                field.resolved_type.kind == crate::_project::model::ProjectResolvedTypeKind::Unknown
            });
        let (source, row_field) = match expression {
            Expr::WindowExpr(_) => {
                let ordinal = i64::try_from(ordinal).expect("a SELECT ordinal fits i64");
                let Some(source) = windows_by_ordinal.get(&ordinal) else {
                    return (
                        None,
                        Some(Blocker::WindowOutputs(window_outputs.to_vec())),
                        Vec::new(),
                    );
                };
                let row_field = _field_from_value_type(
                    name,
                    &_window_output_value_type(source),
                    Role::WindowResult,
                    &type_symbols,
                    Provenance::DerivedExpression,
                    &_source_location(ast, expression),
                    None,
                );
                (
                    Source::ProjectModuleWindowOutputFact(Arc::clone(source)),
                    row_field,
                )
            }
            Expr::CollectRelationExpr(collect) => {
                let source = _collect_read(ast, completion, owner, collect);
                let resolved_type = source.resolved_type();
                if mode != Mode::Absent
                    || resolved_type.is_none()
                    || base_field
                        .is_none_or(|field| Some(&field.resolved_type) != resolved_type.as_ref())
                {
                    return (
                        None,
                        Some(Blocker::ProjectModuleCollectReadFact(source)),
                        Vec::new(),
                    );
                }
                match collect_read_ordering(ast, &source) {
                    ProjectRelationOrderingResult::ProjectRelationOrdering(_) => {}
                    ProjectRelationOrderingResult::ProjectNonConcreteRelationOrdering(ordering) => {
                        return (
                            None,
                            Some(Blocker::ProjectNonConcreteRelationOrdering(ordering)),
                            Vec::new(),
                        );
                    }
                    ProjectRelationOrderingResult::None => {
                        return (
                            None,
                            Some(Blocker::ProjectModuleCollectReadFact(source)),
                            Vec::new(),
                        );
                    }
                }
                (
                    Source::ProjectModuleCollectReadFact(source),
                    base_field.cloned(),
                )
            }
            _ if mode == Mode::Absent => {
                match _no_join_carry(
                    ast,
                    completion,
                    owner,
                    select_fact,
                    input_schema,
                    let_scope,
                    base_field,
                ) {
                    Some(Carry::ProjectModuleNestedCarryFact(carried)) => (
                        Source::ProjectModuleNestedCarryFact(carried),
                        base_field.cloned(),
                    ),
                    Some(Carry::SelectItem(refused)) => {
                        return (None, Some(Blocker::SelectItem(refused)), Vec::new());
                    }
                    None => {
                        let pretyped =
                            pretyped_expressions.and_then(|types| types.get(&expression));
                        let analysis = match pretyped {
                            Some(analysis) => Arc::clone(analysis),
                            None => {
                                let facts = _semantic_facts(completion, owner);
                                _analyze_no_join_scalar_record(
                                    ast,
                                    owner,
                                    Some(completion),
                                    &[],
                                    input_schema,
                                    let_scope,
                                    &let_values,
                                    expression,
                                    Some(&facts.scalar_read_types(ast)),
                                    Some(&facts.captured_value_types),
                                    // No predicate expressions: `select_project_predicate_expression(())`.
                                    None,
                                )
                            }
                        };
                        let analysis = if untyped {
                            analysis.unread_none(ast)
                        } else {
                            analysis
                        };
                        if analysis.status != ProjectNoJoinScalarStatus::Concrete {
                            let diagnostics = analysis.diagnostics.clone();
                            return (
                                None,
                                Some(Blocker::ProjectNoJoinScalarExpression(analysis)),
                                diagnostics,
                            );
                        }
                        (
                            Source::ProjectNoJoinScalarExpression(analysis),
                            base_field.cloned(),
                        )
                    }
                }
            }
            _ => {
                let readiness = aggregate_readiness
                    .expect("AssertionError: Grouped projection lost its exact readiness.");
                let Some(row_field) = base_field else {
                    return (
                        None,
                        Some(Blocker::ProjectAggregateGroupedClauseReadiness(Arc::clone(
                            readiness,
                        ))),
                        Vec::new(),
                    );
                };
                let source = ProjectNoJoinGroupedOutput::new(
                    Arc::clone(readiness),
                    Arc::clone(select_fact),
                    Arc::clone(row_field),
                );
                (
                    Source::ProjectNoJoinGroupedOutput(source),
                    Some(Arc::clone(row_field)),
                )
            }
        };
        // Only a Collect read, a carried nested field or a nested GROUP BY key
        // (D73.05) outputs a non-scalar value.
        let Some(row_field) = row_field.filter(|row_field| {
            crate::_project::model::SCALAR_RESOLVED_TYPE_KINDS
                .contains(&row_field.resolved_type.kind)
                || untyped
                || matches!(
                    source,
                    Source::ProjectModuleCollectReadFact(_)
                        | Source::ProjectModuleNestedCarryFact(_)
                )
                || (matches!(source, Source::ProjectNoJoinGroupedOutput(_))
                    && row_field.result_role == Role::GroupKey
                    && is_nested_relation_field(Some(row_field)))
        }) else {
            return (None, Some(_source_blocker(&source)), Vec::new());
        };
        completed.push(_completed_field(
            ast,
            owner,
            select_fact,
            name,
            &row_field,
            &source,
        ));
    }
    (Some(completed), None, Vec::new())
}

/// py: `_project/project_final_outputs.py:5956`
pub fn _no_join_fallback_is_absent(
    ast: &Ast,
    analysis: &std::sync::Arc<
        crate::_project::project_final_outputs::ProjectNoJoinScalarExpression,
    >,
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
    definition: &crate::_project::project_final_outputs::_DerivedRelation,
    input_schema: &std::sync::Arc<crate::_project::model::ProjectRowSchema>,
    let_scope: &std::sync::Arc<crate::_project::let_scope_facts::ProjectRelationLetScopeFacts>,
    key: pietto_ast::ast_nodes::Expr,
) -> Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>> {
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

/// py: `_project/project_final_outputs.py:6050`
///
/// The ORDER BY of a body without JOIN inputs; each read of a nested field of a replayed
/// body reports its PIE-S2805 (``nested``) in place of a key refusal.
pub fn _no_join_relation_ordering(
    ast: &Ast,
    owner: &std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
    input_schema: &std::sync::Arc<crate::_project::model::ProjectRowSchema>,
    let_scope: &std::sync::Arc<crate::_project::let_scope_facts::ProjectRelationLetScopeFacts>,
    mode: crate::_project::project_joined_aggregation::ProjectJoinedAggregationMode,
    clause_dependencies: &[std::sync::Arc<
        crate::_project::module_semantic_fact_preservation::ProjectModuleClauseDependencyFact,
    >],
    window_outputs: &[std::sync::Arc<
        crate::_project::module_semantic_fact_preservation::ProjectModuleWindowOutputFact,
    >],
    outputs: &[ScalarOutput],
    nested: &[std::sync::Arc<pietto_diag::errors::Diagnostic>],
) -> crate::_project::project_final_outputs::ProjectRelationOrderingResult {
    use crate::_project::module_semantic_fact_preservation::{
        ProjectModuleCandidateBucketStatus, ProjectModuleFactOccurrenceRole, with_nested_references,
    };
    use crate::_project::project_joined_aggregation::ProjectJoinedAggregationMode as Mode;
    use ProjectRelationOrderingNonConcreteReason as Reason;
    use ProjectRelationOrderingResult as Result;
    #[cfg(feature = "forge-counters")]
    pietto_semantic::forge_counters::hit("project_final_outputs._no_join_relation_ordering");
    let definition = _derived_definition(owner);
    let Some(clause) = *derived!(ast, &definition, order_by_clause) else {
        return Result::None;
    };
    let refuse = |reason, blocker, diagnostics| {
        Result::ProjectNonConcreteRelationOrdering(ProjectNonConcreteRelationOrdering::new(
            ast,
            Arc::clone(owner),
            clause,
            reason,
            blocker,
            diagnostics,
        ))
    };
    if mode == Mode::Global {
        return refuse(
            Reason::GlobalOrderUnsupported,
            ProjectRelationOrderingBlocker::Clause(clause),
            Vec::new(),
        );
    }
    let items = ast.get(clause).items.clone();
    let let_values = crate::_project::let_scope_facts::checked_let_values(
        ast,
        let_scope,
        &let_scope.binding_expressions,
    );
    if mode != Mode::Grouped {
        // Each key's errors, key by key, as a single file reports them.
        let mut found: Vec<Arc<Diagnostic>> = Vec::new();
        for &item in &items {
            let key = ast.get(item).expression;
            let ambiguity =
                _no_join_order_output_ambiguity(ast, &definition, input_schema, let_scope, key);
            for diagnostic in ambiguity.map_or_else(
                || _no_join_order_key_diagnostics(ast, &definition, input_schema, let_scope, key),
                |ambiguity| vec![ambiguity],
            ) {
                if !found.contains(&diagnostic) {
                    found.push(diagnostic);
                }
            }
        }
        if !found.is_empty() {
            return refuse(
                Reason::KeyUnresolved,
                ProjectRelationOrderingBlocker::Clause(clause),
                found,
            );
        }
    }
    let mut ordered = Vec::new();
    // The first grouped key that names no output, and the error of each.
    let mut stopped = None;
    let mut unsupported = Vec::new();
    for (ordinal, &item) in items.iter().enumerate() {
        let expression = ast.get(item).expression;
        let ordinal = i64::try_from(ordinal).expect("an ORDER ordinal fits i64");
        let (source, value_type) = if mode == Mode::Grouped {
            let facts: Vec<_> = clause_dependencies
                .iter()
                .filter(|fact| {
                    fact.role == ProjectModuleFactOccurrenceRole::GroupedOrder
                        && fact.source_ordinal == ordinal
                        && fact.source_occurrence
                            == crate::py::GroupByItemOrOrderItemOrNameExprOrCallExpr::OrderItem(
                                item,
                            )
                })
                .cloned()
                .collect();
            if !matches!(expression, Expr::NameExpr(_))
                || facts.len() != 1
                || facts[0].status != ProjectModuleCandidateBucketStatus::Concrete
                || facts[0].target_occurrences.len() != 1
                || facts[0].target_fields.len() != 1
                // A collected list may be a group key, but has no order.
                || is_nested_relation_field(facts[0].target_fields.first())
            {
                unsupported.push(
                    pietto_semantic::semantic::group_by::_grouped_order_by_unsupported_diagnostic(
                        ast,
                        expression.raw(),
                    ),
                );
                stopped.get_or_insert(ProjectRelationOrderingBlocker::ClauseDependencies(facts));
                continue;
            }
            let fact = Arc::clone(&facts[0]);
            let target = fact.target_occurrences[0].clone();
            let selected_window: Vec<_> = window_outputs
                .iter()
                .filter(|output| {
                    crate::py::SelectItemOrGroupByItem::SelectItem(output.item) == target
                })
                .collect();
            if selected_window.is_empty() {
                let target_field = &fact.target_fields[0];
                let value_type =
                    crate::_project::row_expression_type_facts::project_row_field_to_semantic_value_type(
                        target_field,
                        target_field.nullability,
                        false,
                    );
                (
                    ProjectRelationOrderSource::ProjectModuleClauseDependencyFact(fact),
                    value_type,
                )
            } else {
                assert!(
                    selected_window.len() == 1,
                    "ValueError: Grouped ORDER window target must be unique."
                );
                let source = Arc::clone(selected_window[0]);
                let value_type = _window_output_value_type(&source);
                (
                    ProjectRelationOrderSource::ProjectModuleWindowOutputFact(source),
                    value_type,
                )
            }
        } else {
            if pietto_semantic::semantic::aggregates::contains_semantic_aggregate(ast, expression) {
                let diagnostic = pietto_semantic::semantic::aggregates::invalid_context_diagnostic(
                    ast, expression, "order by",
                );
                return refuse(
                    Reason::ExpressionNonConcrete,
                    ProjectRelationOrderingBlocker::OrderItem(item),
                    vec![diagnostic],
                );
            }
            if crate::_project::row_expression_type_facts::reads_collected_list(
                ast,
                expression,
                input_schema,
            ) {
                // A list operation is typed on its own, but reads its row's
                // list only in a SELECT item: here that read is its PIE-S2805.
                return refuse(
                    Reason::ExpressionNonConcrete,
                    ProjectRelationOrderingBlocker::OrderItem(item),
                    nested.to_vec(),
                );
            }
            let analysis = _analyze_no_join_scalar_record(
                ast,
                owner,
                None,
                &[],
                input_schema,
                let_scope,
                &let_values,
                expression,
                None,
                None,
                None,
            );
            if analysis.status == ProjectNoJoinScalarStatus::Concrete {
                let value_type = analysis
                    .value_type
                    .clone()
                    .expect("AssertionError: Concrete no-JOIN ORDER lost its type.");
                (
                    ProjectRelationOrderSource::ProjectNoJoinScalarExpression(analysis),
                    value_type,
                )
            } else {
                let fallback = match expression {
                    Expr::NameExpr(name) if _no_join_fallback_is_absent(ast, &analysis) => {
                        Some(ast.get(name).name.as_str())
                    }
                    _ => None,
                };
                let selected: Vec<_> = fallback
                    .map(|name| {
                        window_outputs
                            .iter()
                            .filter(|output| output.output_name.as_deref() == Some(name))
                            .collect()
                    })
                    .unwrap_or_default();
                let named = fallback
                    .filter(|_| selected.is_empty())
                    .and_then(|name| _named_output(outputs, name));
                if let Some(named) = named {
                    named
                } else if let Some(diagnostics) =
                    none_output_key(ast, outputs, fallback, expression)
                {
                    return refuse(
                        Reason::ExpressionNonConcrete,
                        ProjectRelationOrderingBlocker::OrderItem(item),
                        diagnostics,
                    );
                } else if selected.len() != 1 {
                    let mut analysis = analysis;
                    if !nested.is_empty() {
                        let diagnostics = with_nested_references(&analysis.diagnostics, nested);
                        analysis = _replace_no_join_diagnostics(ast, &analysis, diagnostics);
                    }
                    let diagnostics = analysis.diagnostics.clone();
                    return refuse(
                        Reason::ExpressionNonConcrete,
                        ProjectRelationOrderingBlocker::NoJoinScalar(analysis),
                        diagnostics,
                    );
                } else {
                    let source = Arc::clone(selected[0]);
                    let value_type = _window_output_value_type(&source);
                    (
                        ProjectRelationOrderSource::ProjectModuleWindowOutputFact(source),
                        value_type,
                    )
                }
            }
        };
        if value_type.kind != ValueTypeKind::Known {
            // A None output of a grouped query.
            return refuse(
                Reason::ExpressionNonConcrete,
                ProjectRelationOrderingBlocker::OrderItem(item),
                Vec::new(),
            );
        }
        ordered.push(ProjectRelationOrderItem::new(
            ast,
            Arc::clone(owner),
            clause,
            ordinal,
            item,
            expression,
            _order_direction(ast, item),
            value_type,
            source,
        ));
    }
    if let Some(blocker) = stopped {
        return refuse(
            Reason::GroupedOrderUnsupported,
            blocker,
            with_nested_references(&unsupported, nested),
        );
    }
    let prepared = ordered
        .iter()
        .map(|item| _prepare_relation_order_inputs(ast, item))
        .collect();
    Result::ProjectRelationOrdering(ProjectRelationOrdering::new(
        ast,
        Arc::clone(owner),
        clause,
        ordered,
        Some(prepared),
    ))
}

/// `dataclasses.replace(analysis, diagnostics=...)`: the same analysis, checked again.
fn _replace_no_join_diagnostics(
    ast: &Ast,
    analysis: &Arc<ProjectNoJoinScalarExpression>,
    diagnostics: Vec<Arc<Diagnostic>>,
) -> Arc<ProjectNoJoinScalarExpression> {
    ProjectNoJoinScalarExpression::new(
        ast,
        Arc::clone(&analysis.owner),
        Arc::clone(&analysis.input_schema),
        Arc::clone(&analysis.let_scope),
        analysis.expression,
        analysis.status,
        analysis.value_type.clone(),
        analysis.value_types.clone(),
        diagnostics,
        analysis.existence_values.clone(),
        analysis.predicate_expression.clone(),
    )
}

/// py: `_project/project_final_outputs.py:6268`
pub fn _no_join_row_domain(
    upstream_entry: &crate::_project::project_final_outputs::ProjectConcreteEffectiveOutputEntry,
    mode: crate::_project::project_joined_aggregation::ProjectJoinedAggregationMode,
    readiness: Option<
        &std::sync::Arc<
            crate::_project::aggregate_grouped_clause_facts::ProjectAggregateGroupedClauseReadiness,
        >,
    >,
) -> std::sync::Arc<crate::_project::project_final_outputs::ProjectCompletedRowDomain> {
    use crate::_project::project_joined_aggregation::ProjectJoinedAggregationMode as Mode;
    use ProjectCompletedRowDomainKind as Kind;
    match mode {
        Mode::Absent => ProjectCompletedRowDomain::new(
            Kind::Preserved,
            None,
            None,
            Some(_entry_row_domain(upstream_entry)),
            Vec::new(),
        ),
        Mode::Global => ProjectCompletedRowDomain::new(Kind::Global, None, None, None, Vec::new()),
        Mode::Grouped => {
            let readiness =
                readiness.expect("AssertionError: Grouped row domain lost its exact readiness.");
            let basis: Vec<_> = readiness
                .dependency_facts
                .iter()
                .filter(|fact| {
                    fact.kind
                        == crate::_project::aggregate_grouped_clause_facts::ProjectRelationClauseDependencyKind::GroupKeyInput
                })
                .map(|fact| ProjectGroupedRowDomainBasis::ProjectRelationClauseDependencyFact(Arc::clone(fact)))
                .collect();
            assert!(
                !basis.is_empty(),
                "ValueError: Grouped row domain requires exact group-key occurrences."
            );
            ProjectCompletedRowDomain::new(Kind::Grouped, None, None, None, basis)
        }
    }
}

/// py: `_project/project_final_outputs.py:6296`
pub fn _terminal(
    base_entry: &crate::_project::project_completion::ProjectEffectiveOutputEntry,
    reason: crate::_project::project_final_outputs::ProjectEffectiveOutputCompletionTerminalReason,
    blocker: ProjectCompletionBlocker,
    diagnostics: Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>>,
    joined_qualify: Option<&crate::_project::project_joined_qualify::ProjectJoinedQualifyResult>,
    replay_root: Option<
        &std::sync::Arc<crate::_project::project_final_outputs::ProjectNoJoinReplayRoot>,
    >,
    upstream_entry: Option<
        &crate::_project::project_final_outputs::ProjectEffectiveOutputCompletionEntry,
    >,
    current_region: Option<
        &std::sync::Arc<crate::_project::project_current_joins::ProjectCurrentJoinRegion>,
    >,
    current_inputs: Option<
        &std::sync::Arc<crate::_project::project_current_join_inputs::ProjectCurrentJoinInputScope>,
    >,
) -> std::sync::Arc<crate::_project::project_final_outputs::ProjectEffectiveOutputCompletionTerminal>
{
    _terminal_twin(
        base_entry,
        reason,
        blocker,
        diagnostics,
        joined_qualify,
        replay_root,
        upstream_entry,
        current_region,
        current_inputs,
        None,
    )
}

/// `_terminal` with the `twin` it keeps.
fn _terminal_twin(
    base_entry: &crate::_project::project_completion::ProjectEffectiveOutputEntry,
    reason: ProjectEffectiveOutputCompletionTerminalReason,
    blocker: ProjectCompletionBlocker,
    diagnostics: Vec<Arc<Diagnostic>>,
    joined_qualify: Option<&crate::_project::project_joined_qualify::ProjectJoinedQualifyResult>,
    replay_root: Option<&Arc<ProjectNoJoinReplayRoot>>,
    upstream_entry: Option<&ProjectEffectiveOutputCompletionEntry>,
    current_region: Option<&Arc<crate::_project::project_current_joins::ProjectCurrentJoinRegion>>,
    current_inputs: Option<
        &Arc<crate::_project::project_current_join_inputs::ProjectCurrentJoinInputScope>,
    >,
    twin: Option<Arc<ProjectEffectiveOutputCompletionTerminal>>,
) -> Arc<ProjectEffectiveOutputCompletionTerminal> {
    let current_region = current_region
        .cloned()
        .or_else(|| joined_qualify.and_then(_current_region_for_result));
    ProjectEffectiveOutputCompletionTerminal::new(
        base_entry.owner(),
        base_entry.clone(),
        reason,
        blocker,
        base_entry.dependencies(),
        joined_qualify.cloned(),
        replay_root.cloned(),
        upstream_entry.cloned(),
        diagnostics,
        current_region,
        current_inputs.cloned(),
        twin,
    )
}

/// py: `_project/project_final_outputs.py:6325`
pub fn _no_join_terminal(
    ast: &Ast,
    semantic_facts: &std::sync::Arc<
        crate::_project::module_semantic_fact_preservation::ProjectModuleRelationSemanticFacts,
    >,
    base_entry: &crate::_project::project_completion::ProjectEffectiveOutputEntry,
    upstream_entry: &crate::_project::project_final_outputs::ProjectConcreteEffectiveOutputEntry,
    reason: crate::_project::project_final_outputs::ProjectEffectiveOutputCompletionTerminalReason,
    blocker: ProjectCompletionBlocker,
    diagnostics: Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>>,
) -> std::sync::Arc<crate::_project::project_final_outputs::ProjectEffectiveOutputCompletionTerminal>
{
    let replay_root = ProjectNoJoinReplayRoot::new(
        ast,
        base_entry.owner(),
        base_entry.clone(),
        upstream_entry.clone(),
        Arc::clone(semantic_facts),
        Some(blocker.clone()),
    );
    _terminal(
        base_entry,
        reason,
        blocker,
        diagnostics,
        None,
        Some(&replay_root),
        Some(&upstream_entry.completion_entry()),
        None,
        None,
    )
}

/// py: `_project/project_final_outputs.py:6351`
pub fn _entry_type_sources(
    entry: &crate::_project::project_final_outputs::ProjectConcreteEffectiveOutputEntry,
    position: i64,
) -> Vec<std::sync::Arc<crate::_project::project_row_equivalence::ProjectRowEquivalenceField>> {
    use ProjectConcreteEffectiveOutputEntry as Entry;
    let position = usize::try_from(position).expect("a field position is non-negative");
    match entry {
        Entry::ProjectExistingEffectiveOutput(_) => Vec::new(),
        Entry::ProjectCompletedEffectiveOutput(entry) => {
            entry.fields[position].type_sources.clone()
        }
        Entry::ProjectCompletedSetOutput(entry) => entry.fields[position].type_sources(),
        Entry::ProjectCompletedValuesOutput(entry) => entry.fields[position].type_sources(),
    }
}

/// py: `_project/project_final_outputs.py:6359`
pub fn _selected_type_sources(
    ast: &Ast,
    root: &crate::_project::project_final_outputs::ProjectFinalOutputRoot,
    selected: &std::sync::Arc<crate::_project::project_final_outputs::ProjectCompletedOutputField>,
) -> Vec<std::sync::Arc<crate::_project::project_row_equivalence::ProjectRowEquivalenceField>> {
    let expression = ast.get(selected.item).expression;
    let name = match expression {
        Expr::NameExpr(id) => ast.get(id).name.clone(),
        Expr::DottedNameExpr(id) => ast
            .get(id)
            .parts
            .last()
            .expect("a dotted name has parts")
            .clone(),
        _ => return Vec::new(),
    };
    match (root, &selected.source) {
        (
            ProjectFinalOutputRoot::ProjectConcreteNoJoinReplay(root),
            ProjectCompletedOutputSource::ProjectNoJoinScalarExpression(_),
        ) => {
            if matches!(expression, Expr::NameExpr(_))
                && root.let_scope.value_types.contains_key(&name)
            {
                return Vec::new();
            }
            let member = root.input_schema.fields.get(&name);
            let positions: Vec<usize> = root
                .input_schema
                .fields
                .values()
                .enumerate()
                .filter(|(_, field)| member.is_some_and(|member| Arc::ptr_eq(member, field)))
                .map(|(position, _)| position)
                .collect();
            match positions[..] {
                [position] => _entry_type_sources(
                    &root.upstream_entry,
                    i64::try_from(position).expect("a schema position fits i64"),
                ),
                _ => Vec::new(),
            }
        }
        (
            ProjectFinalOutputRoot::ProjectConcreteJoinedQualify(root),
            ProjectCompletedOutputSource::ProjectConcreteJoinedNamespaceExpression(source),
        ) if source.resolutions.len() == 1 => {
            let crate::_project::project_scalar_namespaces::ProjectJoinedNamespaceReferenceResolution::ProjectScalarReferenceResolution(resolution) = &source.resolutions[0] else {
                return Vec::new();
            };
            let Some(target) = &resolution.target else {
                return Vec::new();
            };
            let semantic = &root
                .window_stage
                .input_aggregation
                .input_filter
                .joined_semantics
                .fields
                [usize::try_from(target.position).expect("a field position is non-negative")];
            match &semantic.current_input {
                Some(current) => {
                    let crate::_project::project_current_join_inputs::ProjectCurrentInputAuthority::ProjectEffectiveJoinInputAuthority(authority) = current.authority();
                    _entry_type_sources(&authority.entry, current.field_position)
                }
                None => Vec::new(),
            }
        }
        _ => Vec::new(),
    }
}

/// py: `_project/project_final_outputs.py:6408`
pub fn _projection_domain(
    entry: &std::sync::Arc<crate::_project::project_final_outputs::ProjectCompletedEffectiveOutput>,
) -> std::sync::Arc<crate::_project::project_final_outputs::ProjectCompletedRowDomain> {
    match &entry.row_domain.distinct {
        None => Arc::clone(&entry.row_domain),
        Some(distinct) => Arc::clone(&distinct.input_domain),
    }
}

/// py: `_project/project_final_outputs.py:6415`: bind type and Decimal
/// provenance to the exact selected source value.
pub fn _validate_distinct_projection(
    ast: &Ast,
    root: &crate::_project::project_final_outputs::ProjectFinalOutputRoot,
    fields: &[std::sync::Arc<
        crate::_project::project_final_outputs::ProjectCompletedOutputField,
    >],
) {
    use ProjectCompletedOutputSource as Source;
    for selected in fields {
        let row_field = &selected.field;
        let value_type = match &selected.source {
            Source::ProjectModuleCollectReadFact(source) => {
                // A Collect output is typed by its read alone (D-S04-4).
                assert!(
                    source
                        .resolved_type()
                        .is_some_and(|resolved| *row_field.resolved_type == *resolved)
                        && row_field.nullability
                            == crate::_project::model::ProjectRowFieldNullability::NonNull,
                    "ValueError: A Collect output keeps its read's nested type."
                );
                continue;
            }
            Source::ProjectModuleNestedCarryFact(source) => {
                assert!(
                    Arc::ptr_eq(&row_field.resolved_type, &source.evidence.resolved_type)
                        && row_field.nullability == source.nullability,
                    "ValueError: A carried output keeps its field's nested type."
                );
                continue;
            }
            Source::ProjectNoJoinScalarExpression(_) | Source::ProjectNoJoinGroupedOutput(_)
                if matches!(root, ProjectFinalOutputRoot::ProjectConcreteNoJoinReplay(_)) =>
            {
                let ProjectFinalOutputRoot::ProjectConcreteNoJoinReplay(root) = root else {
                    unreachable!()
                };
                assert!(
                    root.base_state
                        .schema
                        .as_ref()
                        .and_then(|schema| schema.fields.get(&selected.output_name))
                        .is_some_and(|member| Arc::ptr_eq(member, row_field)),
                    "ValueError: DISTINCT field requires its exact pre-projection type/source."
                );
                continue;
            }
            Source::ProjectConcreteJoinedNamespaceExpression(source) => {
                if let Some(direct) = _direct_joined_field(ast, &selected.output_name, source) {
                    assert!(
                        Arc::ptr_eq(&row_field.resolved_type, &direct.resolved_type)
                            && row_field.field_def == direct.field_def
                            && row_field.nullability == direct.nullability,
                        "ValueError: DISTINCT field cannot borrow another source type."
                    );
                    continue;
                }
                Arc::clone(&source.value_type)
            }
            Source::ProjectJoinedStageOutputOccurrence(source) => Arc::clone(&source.value_type),
            Source::ProjectSelectedWindowResultBinding(source) => Arc::clone(&source.value_type),
            Source::ProjectModuleWindowOutputFact(source) => _window_output_value_type(source),
            _ => panic!("ValueError: DISTINCT field requires an exact completed source."),
        };
        // A selected window reads its input with shapes typed (`_window_output_facts`).
        let actual = project_row_field_to_semantic_value_type(
            row_field,
            row_field.nullability,
            matches!(selected.source, Source::ProjectModuleWindowOutputFact(_)),
        );
        assert!(
            row_field.field_def.is_none()
                && actual.resolved_type == value_type.resolved_type
                && actual.nullability == value_type.nullability,
            "ValueError: DISTINCT computed field cannot substitute its type evidence."
        );
    }
}

/// py: `_project/project_final_outputs.py:6486`
pub fn _validate_distinct_order_proofs(
    ast: &Ast,
    distinct: &std::sync::Arc<crate::_project::project_final_outputs::ProjectDistinct>,
) {
    #[cfg(feature = "forge-counters")]
    pietto_semantic::forge_counters::hit("project_final_outputs._validate_distinct_order_proofs");
    let (expected, failure) = _distinct_ordering(
        ast,
        &distinct.root,
        &distinct.fields,
        distinct.ordering.as_ref(),
    );
    assert!(
        failure.is_none() && distinct.order_proofs.len() == expected.len(),
        "ValueError: DISTINCT ORDER requires complete determination evidence."
    );
    let same = |actual: &[ProjectRetainedTarget], required: &[ProjectRetainedTarget]| {
        actual.len() == required.len()
            && actual
                .iter()
                .zip(required)
                .all(|(item, retained)| item.is(retained))
    };
    for (actual, required) in distinct.order_proofs.iter().zip(&expected) {
        match (actual, required) {
            (
                ProjectDistinctOrderProof::Visible(item, visible, targets),
                ProjectDistinctOrderProof::Visible(
                    required_item,
                    required_visible,
                    required_targets,
                ),
            ) => {
                assert!(
                    Arc::ptr_eq(item, required_item),
                    "ValueError: DISTINCT ORDER proof lost its exact item."
                );
                assert!(
                    same(visible, required_visible) && same(targets, required_targets),
                    "ValueError: DISTINCT ORDER proof lost its visible source roots."
                );
            }
            (
                ProjectDistinctOrderProof::Determined(item, proof),
                ProjectDistinctOrderProof::Determined(required_item, current),
            ) => {
                assert!(
                    Arc::ptr_eq(item, required_item),
                    "ValueError: DISTINCT ORDER proof lost its exact item."
                );
                let facts = |result: &crate::_project::project_ir_relational_properties::ProjectIROutputDeterminationResult| {
                    result
                        .closure
                        .witness
                        .iter()
                        .map(|step| Arc::clone(&step.fact))
                        .collect::<Vec<_>>()
                };
                assert!(
                    Arc::ptr_eq(&proof.seed.index, &current.seed.index)
                        && _same_objects(&proof.seed.classes, &current.seed.classes)
                        && _same_objects(&proof.requested.classes, &current.requested.classes)
                        && proof.status
                            == crate::_project::project_ir_relational_properties::ProjectIROutputDeterminationStatus::Proven
                        && _same_objects(
                            &proof.closure.classes.classes,
                            &current.closure.classes.classes
                        )
                        && {
                            let (actual, required) = (facts(proof), facts(current));
                            actual.len() == required.len()
                                && actual.iter().zip(&required).all(|(a, b)| Arc::ptr_eq(a, b))
                        },
                    "ValueError: DISTINCT ORDER FD proof must retain its exact property roots."
                );
            }
            _ => panic!("ValueError: DISTINCT ORDER proof lost its exact item."),
        }
    }
}

/// py: `_project/project_final_outputs.py:6527`. A set operation can read the one before it several
/// times, so each domain is looked at once.
pub fn _domain_is_global(
    ast: &Ast,
    domain: &crate::_project::project_final_outputs::ProjectPreservedRowDomainAuthority,
) -> bool {
    let mut pending = vec![domain];
    let mut seen = std::collections::HashSet::new();
    while let Some(domain) = pending.pop() {
        let domain = match domain {
            ProjectPreservedRowDomainAuthority::ProjectIRProvidedIntrinsicGrain(grain) => {
                if grain.state == crate::_project::project_grain::ProjectGrainBasisState::Global {
                    return true;
                }
                continue;
            }
            ProjectPreservedRowDomainAuthority::ProjectCompletedRowDomain(domain) => domain,
        };
        if !seen.insert(std::sync::Arc::as_ptr(domain)) {
            continue;
        }
        match domain.kind {
            ProjectCompletedRowDomainKind::Global => return true,
            ProjectCompletedRowDomainKind::Set => {
                let Some(origin) = &domain.set_origin else {
                    continue;
                };
                if origin.factor.is_some() {
                    continue;
                }
                let crate::py::DefinitionOrValuesRelationDefEtcab6652::Definition(
                    pietto_ast::ast_nodes::Definition::SetRelationDef(definition),
                ) = &origin.witness.owner.definition
                else {
                    panic!("AssertionError: a set origin's owner is a set relation");
                };
                let body = ast.get(ast.get(*definition).body);
                let read = match body.kind {
                    pietto_ast::ast_nodes::SetOperationKind::Intersect => usize::MAX,
                    _ => 1,
                };
                pending.extend(origin.input_domains.iter().take(read));
            }
            _ => pending.extend(&domain.preserved),
        }
    }
    false
}

/// py: `_project/project_final_outputs.py:6550`
pub fn _distinct_global_input(
    ast: &Ast,
    root: &crate::_project::project_final_outputs::ProjectFinalOutputRoot,
    domain: &std::sync::Arc<crate::_project::project_final_outputs::ProjectCompletedRowDomain>,
) -> bool {
    if _domain_is_global(
        ast,
        &ProjectPreservedRowDomainAuthority::ProjectCompletedRowDomain(Arc::clone(domain)),
    ) {
        return true;
    }
    let ProjectFinalOutputRoot::ProjectConcreteNoJoinReplay(root) = root else {
        return false;
    };
    if root.mode != ProjectJoinedAggregationMode::Absent {
        return false;
    }
    match &root.upstream_entry {
        ProjectConcreteEffectiveOutputEntry::ProjectCompletedEffectiveOutput(upstream) => upstream
            .limit
            .as_ref()
            .is_some_and(|limit| limit.row_count_upper_bound <= 1),
        ProjectConcreteEffectiveOutputEntry::ProjectExistingEffectiveOutput(upstream)
            if matches!(
                upstream.owner.definition,
                crate::py::DefinitionOrValuesRelationDefEtcab6652::Definition(
                    Definition::TableDef(_) | Definition::QueryDef(_)
                )
            ) =>
        {
            let bound = _relation_limit(ast, &upstream.owner);
            let operators = upstream
                .fragment
                .logical_stage
                .operators
                .iter()
                .filter(|operator| {
                    operator.kind
                        == crate::_project::project_ir_operators::ProjectIRLogicalOperatorKind::Limit
                        && Arc::ptr_eq(&operator.node, &upstream.fragment.root)
                })
                .count();
            matches!(bound, ProjectRelationLimitResult::ProjectRelationLimit(bound) if bound.row_count_upper_bound <= 1)
                && operators == 1
        }
        _ => false,
    }
}

/// A completed or ORDER source, as `_distinct_source_targets` reads it.
pub enum _DistinctSource<'a> {
    Completed(&'a ProjectCompletedOutputSource),
    Order(&'a ProjectRelationOrderSource),
}

/// py: `_project/project_final_outputs.py:6580`: read retained
/// scalar/group/window references; never infer inverse expressions.
pub fn _distinct_source_targets(
    ast: &Ast,
    source: _DistinctSource<'_>,
) -> Option<Vec<ProjectRetainedTarget>> {
    use crate::_project::project_scalar_namespaces::ProjectJoinedNamespaceReferenceResolution as Resolution;
    use ProjectCompletedOutputSource as Completed;
    use ProjectRelationOrderSource as Order;
    use ProjectRetainedTarget as Target;
    let joined = |source: &crate::_project::project_scalar_namespaces::ProjectConcreteJoinedNamespaceExpression| {
        source
            .resolutions
            .iter()
            .map(|resolution| match resolution {
                Resolution::ProjectScalarReferenceResolution(item) => item
                    .target
                    .as_ref()
                    .map_or(Target::None, |target| Target::EnvironmentField(Arc::clone(target))),
                Resolution::ProjectJoinedLetReferenceResolution(item) => {
                    Target::LetValue(Arc::clone(&item.target))
                }
            })
            .collect()
    };
    let scalar = |source: &ProjectNoJoinScalarExpression| {
        let mut targets = Vec::new();
        for leaf in scalar_field_reference_leaves(ast, source.expression) {
            let (name, bare) = match leaf {
                crate::py::NameExprOrDottedNameExpr::NameExpr(id) => {
                    (ast.get(id).name.clone(), true)
                }
                crate::py::NameExprOrDottedNameExpr::DottedNameExpr(id) => (
                    ast.get(id)
                        .parts
                        .last()
                        .expect("a dotted name has parts")
                        .clone(),
                    false,
                ),
            };
            let target = if bare && source.let_scope.value_types.contains_key(&name) {
                // The plan names a `let` by its authored expression, as an ORDER BY read does.
                (source.let_scope.bindings.iter())
                    .find(|binding| ast.get(**binding).name == name)
                    .map(|binding| Target::Expression(ast.get(*binding).expression))
            } else {
                source
                    .input_schema
                    .fields
                    .get(&name)
                    .map(|field| Target::RowField(Arc::clone(field)))
            };
            targets.push(target?);
        }
        Some(targets)
    };
    match source {
        _DistinctSource::Completed(Completed::ProjectConcreteJoinedNamespaceExpression(source))
        | _DistinctSource::Order(Order::ProjectConcreteJoinedNamespaceExpression(source)) => {
            Some(joined(source))
        }
        _DistinctSource::Completed(Completed::ProjectNoJoinScalarExpression(source))
        | _DistinctSource::Order(Order::ProjectNoJoinScalarExpression(source)) => scalar(source),
        _DistinctSource::Order(Order::ProjectJoinedWindowInputBinding(source)) => source
            .stage_output
            .as_ref()
            .map(|output| vec![Target::StageOutput(Arc::clone(output))]),
        _DistinctSource::Order(Order::ProjectModuleSelectFact(source)) => {
            Some(vec![Target::SelectItem(source.item)])
        }
        _DistinctSource::Order(Order::ProjectModuleClauseDependencyFact(source)) => Some(
            source
                .target_occurrences
                .iter()
                .map(|item| match *item {
                    crate::py::SelectItemOrGroupByItem::SelectItem(id) => Target::SelectItem(id),
                    crate::py::SelectItemOrGroupByItem::GroupByItem(id) => Target::GroupByItem(id),
                })
                .collect(),
        ),
        _DistinctSource::Completed(Completed::ProjectNoJoinGroupedOutput(source)) => {
            Some(vec![Target::SelectItem(source.select_fact.item)])
        }
        _DistinctSource::Completed(Completed::ProjectJoinedStageOutputOccurrence(source)) => {
            Some(vec![Target::StageOutput(Arc::clone(source))])
        }
        _DistinctSource::Completed(Completed::ProjectSelectedWindowResultBinding(source))
        | _DistinctSource::Order(Order::ProjectSelectedWindowResultBinding(source)) => {
            Some(vec![Target::SelectedWindow(Arc::clone(source))])
        }
        _DistinctSource::Completed(Completed::ProjectModuleWindowOutputFact(source))
        | _DistinctSource::Order(Order::ProjectModuleWindowOutputFact(source)) => {
            Some(vec![Target::WindowOutput(Arc::clone(source))])
        }
        _DistinctSource::Completed(Completed::ProjectModuleCollectReadFact(source)) => {
            Some(vec![Target::CollectRead(Arc::clone(source))])
        }
        _DistinctSource::Completed(Completed::ProjectModuleNestedCarryFact(source)) => {
            Some(vec![Target::NestedCarry(Arc::clone(source))])
        }
    }
}

/// py: `_project/project_final_outputs.py:6606`
pub fn _distinct_ordering(
    ast: &Ast,
    root: &crate::_project::project_final_outputs::ProjectFinalOutputRoot,
    fields: &[std::sync::Arc<
        crate::_project::project_final_outputs::ProjectCompletedOutputField,
    >],
    ordering: Option<
        &std::sync::Arc<crate::_project::project_final_outputs::ProjectRelationOrdering>,
    >,
) -> (
    Vec<ProjectDistinctOrderProof>,
    Option<
        std::sync::Arc<crate::_project::project_final_outputs::ProjectNonConcreteRelationOrdering>,
    >,
) {
    use crate::_project::project_ir_relational_properties::{
        ProjectIROutputDeterminationStatus, ProjectIROutputValueClass,
        ProjectIROutputValueClassSet, strictly_determines_output,
    };
    #[cfg(feature = "forge-counters")]
    pietto_semantic::forge_counters::hit("project_final_outputs._distinct_ordering");
    let Some(ordering) = ordering else {
        return (Vec::new(), None);
    };
    let mut visible: Vec<ProjectRetainedTarget> = Vec::new();
    for selected in fields {
        // A projected expression proves its result only, not its free inputs.
        let projected = match &selected.source {
            ProjectCompletedOutputSource::ProjectNoJoinScalarExpression(source) => {
                Some(source.expression)
            }
            ProjectCompletedOutputSource::ProjectConcreteJoinedNamespaceExpression(source) => {
                Some(source.expression)
            }
            _ => None,
        };
        if projected.is_some_and(|expression| {
            !matches!(expression, Expr::NameExpr(_) | Expr::DottedNameExpr(_))
        }) {
            continue;
        }
        if let Some(targets) =
            _distinct_source_targets(ast, _DistinctSource::Completed(&selected.source))
        {
            visible.extend(targets);
        }
    }
    let properties = match root {
        ProjectFinalOutputRoot::ProjectConcreteJoinedQualify(root) => Some(
            root.window_stage
                .input_aggregation
                .input_filter
                .joined_semantics
                .property_bridge
                .relational(),
        ),
        ProjectFinalOutputRoot::ProjectConcreteNoJoinReplay(root) => match &root.upstream_entry {
            ProjectConcreteEffectiveOutputEntry::ProjectExistingEffectiveOutput(upstream) => {
                Some(Arc::clone(&upstream.properties))
            }
            _ => None,
        },
    };
    let value_class = |target: &ProjectRetainedTarget| -> Option<Arc<ProjectIROutputValueClass>> {
        let properties = properties.as_ref()?;
        let matches: Vec<_> = properties
            .value_classes
            .iter()
            .filter(|group| {
                group.members.iter().any(|member| match target {
                    ProjectRetainedTarget::EnvironmentField(field) => {
                        field.position == member.field_position
                    }
                    ProjectRetainedTarget::RowField(field) => Arc::ptr_eq(field, &member.evidence),
                    _ => false,
                })
            })
            .collect();
        match matches[..] {
            [group] => Some(Arc::clone(group)),
            _ => None,
        }
    };
    let mut proofs = Vec::new();
    for item in &ordering.items {
        let targets = _distinct_source_targets(ast, _DistinctSource::Order(&item.source));
        if let ProjectRelationOrderSource::ProjectModuleSelectFact(_) = &item.source {
            // An output that the key names is itself a value of the merged row.
            let output = targets.unwrap_or_default();
            let mut shown = visible.clone();
            shown.extend(
                (output.iter())
                    .filter(|target| !visible.iter().any(|value| target.is(value)))
                    .cloned(),
            );
            proofs.push(ProjectDistinctOrderProof::Visible(
                Arc::clone(item),
                shown,
                output,
            ));
            continue;
        }
        if let Some(targets) = &targets
            && targets
                .iter()
                .all(|target| visible.iter().any(|value| target.is(value)))
        {
            proofs.push(ProjectDistinctOrderProof::Visible(
                Arc::clone(item),
                visible.clone(),
                targets.clone(),
            ));
            continue;
        }
        if let (Some(properties), Some(targets)) = (&properties, &targets) {
            let seed_classes: Vec<_> = visible.iter().map(value_class).collect();
            let requested_classes: Option<Vec<_>> = targets.iter().map(value_class).collect();
            if let Some(requested_classes) = requested_classes {
                let index = &properties.fd_index;
                let restrict = |classes: &[Arc<ProjectIROutputValueClass>]| {
                    index
                        .universe
                        .iter()
                        .filter(|value| classes.iter().any(|item| Arc::ptr_eq(item, value)))
                        .cloned()
                        .collect::<Vec<_>>()
                };
                let seed: Vec<_> = seed_classes.into_iter().flatten().collect();
                let proof = strictly_determines_output(
                    index,
                    &ProjectIROutputValueClassSet::new(index, restrict(&seed)),
                    &ProjectIROutputValueClassSet::new(index, restrict(&requested_classes)),
                );
                if proof.status == ProjectIROutputDeterminationStatus::Proven {
                    proofs.push(ProjectDistinctOrderProof::Determined(
                        Arc::clone(item),
                        proof,
                    ));
                    continue;
                }
            }
        }
        let diagnostic = Arc::new(Diagnostic::new(
            "PIE-S2340",
            Severity::Error,
            "DISTINCT ORDER value is not proved determined by the complete visible row; selecting a hidden representative is unsupported.",
            _source_location(ast, item.expression),
            None,
        ));
        return (
            Vec::new(),
            Some(ProjectNonConcreteRelationOrdering::new(
                ast,
                Arc::clone(&ordering.owner),
                ordering.clause,
                ProjectRelationOrderingNonConcreteReason::DistinctOrderNotDetermined,
                ProjectRelationOrderingBlocker::Item(Arc::clone(item)),
                vec![diagnostic],
            )),
        );
    }
    (proofs, None)
}

/// py: `_project/project_final_outputs.py:6707`
pub fn _finish_completed_output(
    ast: &Ast,
    completion: &std::sync::Arc<crate::_project::project_completion::ProjectCompletion>,
    owner: &std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
    base_entry: &crate::_project::project_completion::ProjectEffectiveOutputEntry,
    root: &crate::_project::project_final_outputs::ProjectFinalOutputRoot,
    fields: &[std::sync::Arc<
        crate::_project::project_final_outputs::ProjectCompletedOutputField,
    >],
    schema: &std::sync::Arc<crate::_project::model::ProjectRowSchema>,
    row_domain: &std::sync::Arc<crate::_project::project_final_outputs::ProjectCompletedRowDomain>,
    ordering: Option<
        &std::sync::Arc<crate::_project::project_final_outputs::ProjectRelationOrdering>,
    >,
    limit: Option<&std::sync::Arc<crate::_project::project_final_outputs::ProjectRelationLimit>>,
    dependencies: &[std::sync::Arc<
        crate::_project::project_completion::ProjectCompletionDependency,
    >],
) -> crate::py::ProjectCompletedEffectiveOutputOrProjectEffectiveOutputCompletionTerminalEtc1461a2 {
    use crate::py::ProjectCompletedEffectiveOutputOrProjectEffectiveOutputCompletionTerminalEtc1461a2 as Finished;
    use ProjectEffectiveOutputCompletionTerminalReason as Reason;
    let sources: Vec<_> = fields
        .iter()
        .map(|selected| _selected_type_sources(ast, root, selected))
        .collect();
    let mut fields = fields.to_vec();
    if sources.iter().any(|parents| !parents.is_empty()) {
        // `dataclasses.replace(selected, type_sources=parents)`.
        fields = fields
            .iter()
            .zip(sources)
            .map(|(selected, parents)| {
                ProjectCompletedOutputField::new(
                    ast,
                    Arc::clone(&selected.owner),
                    Arc::clone(&selected.select_fact),
                    selected.selected_output_ordinal,
                    selected.item,
                    selected.output_name.clone(),
                    Arc::clone(&selected.identity),
                    selected.source.clone(),
                    parents,
                    Arc::clone(&selected.field),
                    selected.result_role,
                )
            })
            .collect();
    }
    let stop = |reason, blocker: ProjectCompletionBlocker, diagnostics: Vec<Arc<Diagnostic>>| {
        Finished::ProjectEffectiveOutputCompletionTerminal(match root {
            ProjectFinalOutputRoot::ProjectConcreteJoinedQualify(result) => _terminal(
                base_entry,
                reason,
                blocker,
                diagnostics,
                Some(&crate::_project::project_joined_qualify::ProjectJoinedQualifyResult::ProjectConcreteJoinedQualify(Arc::clone(result))),
                None,
                None,
                None,
                None,
            ),
            ProjectFinalOutputRoot::ProjectConcreteNoJoinReplay(root) => _no_join_terminal(
                ast,
                &root.semantic_facts,
                base_entry,
                &root.upstream_entry,
                reason,
                blocker,
                diagnostics,
            ),
        })
    };
    let mut row_domain = Arc::clone(row_domain);
    if let Some(clause) = *derived!(ast, &_derived_definition(owner), distinct_clause) {
        _validate_distinct_projection(ast, root, &fields);
        let equivalence = Arc::new(
            crate::_project::project_row_equivalence::ProjectRowEquivalence::new(
                ast,
                fields.clone(),
                Arc::clone(
                    &completion
                        .plan
                        .attribution
                        ._authority
                        .type_source_resolutions,
                ),
            ),
        );
        if !equivalence.supported() {
            let failure = Arc::new(ProjectDistinctUnsupported::new(
                ast,
                Arc::clone(&equivalence),
            ));
            let diagnostics = failure.diagnostics.clone();
            return stop(
                Reason::DistinctNonConcrete,
                ProjectCompletionBlocker::ProjectDistinctUnsupported(failure),
                diagnostics,
            );
        }
        let (order_proofs, order_failure) = _distinct_ordering(ast, root, &fields, ordering);
        if let Some(order_failure) = order_failure {
            let diagnostics = order_failure.diagnostics.clone();
            return stop(
                Reason::OrderNonConcrete,
                ProjectCompletionBlocker::ProjectNonConcreteRelationOrdering(order_failure),
                diagnostics,
            );
        }
        let global_input = _distinct_global_input(ast, root, &row_domain);
        let distinct = ProjectDistinct::new(
            ast,
            owner,
            clause,
            root.clone(),
            fields.clone(),
            Arc::clone(&equivalence.types),
            ordering.cloned(),
            order_proofs,
            row_domain,
            global_input,
        );
        row_domain = ProjectCompletedRowDomain::new(
            if distinct.global_input {
                ProjectCompletedRowDomainKind::Global
            } else {
                ProjectCompletedRowDomainKind::Distinct
            },
            Some(distinct),
            None,
            None,
            Vec::new(),
        );
    }
    Finished::ProjectCompletedEffectiveOutput(ProjectCompletedEffectiveOutput::new(
        ast,
        ProjectCompletedEffectiveOutput {
            owner: Arc::clone(owner),
            base_entry: base_entry.clone(),
            root: root.clone(),
            fields,
            schema: Arc::clone(schema),
            row_domain,
            ordering: ordering.cloned(),
            limit: limit.cloned(),
            dependencies: dependencies.to_vec(),
        },
    ))
}

/// py: `_project/project_final_outputs.py:6799`
pub fn _complete_set_output(
    ast: &Ast,
    completion: &std::sync::Arc<crate::_project::project_completion::ProjectCompletion>,
    base_entry: &crate::_project::project_completion::ProjectEffectiveOutputEntry,
    available: &[crate::_project::project_final_outputs::ProjectEffectiveOutputCompletionEntry],
    mut current: Option<&mut crate::_project::project_final_outputs::_CurrentJoinBuild>,
) -> crate::py::ProjectCompletedSetOutputOrProjectEffectiveOutputCompletionTerminalEtc170a72 {
    use crate::_project::project_set_operations::{
        ProjectSetBlocker as Blocker, ProjectSetFailure, ProjectSetFailureReason as Reason,
        ProjectSetInputScope, ProjectSetOperandUse, ProjectSetOperation, set_diagnostic,
    };
    use crate::py::ProjectCompletedSetOutputOrProjectEffectiveOutputCompletionTerminalEtc170a72 as Completed;
    use crate::py::ProjectResolvedModuleRelationReferenceOrProjectRelationBindingOccurrenceEtc16094c as Evidence;
    let scope = Arc::new(ProjectSetInputScope::new(
        ast,
        Arc::clone(completion),
        base_entry.clone(),
        available.to_vec(),
    ));
    let owner = base_entry.owner();
    let DefinitionOrValuesRelationDefEtcab6652::Definition(Definition::SetRelationDef(set)) =
        owner.definition
    else {
        panic!("AssertionError: a set relation owner");
    };
    let set = ast.get(set);
    let body = ast.get(set.body);
    let failed = |reason: Reason, blockers: Vec<Blocker>, diagnostics: Vec<Arc<Diagnostic>>| {
        let failure = Arc::new(ProjectSetFailure {
            scope: Arc::clone(&scope),
            reason,
            blockers,
            diagnostics,
        });
        Completed::ProjectEffectiveOutputCompletionTerminal(_terminal(
            base_entry,
            ProjectEffectiveOutputCompletionTerminalReason::SetNonConcrete,
            ProjectCompletionBlocker::ProjectSetFailure(Arc::clone(&failure)),
            failure.diagnostics.clone(),
            None,
            None,
            None,
            None,
            None,
        ))
    };
    let environment = &scope.references[0].environment;
    let owner_symbols = environment.find_scoped_relation_name(&owner, &set.name);
    if owner_symbols.len() != 1 || !Arc::ptr_eq(&owner_symbols[0].target_occurrence, &owner) {
        let issues = environment.find_scoped_issues(&owner, &set.name);
        let owner_diagnostics = issues
            .iter()
            .flat_map(|issue| match &issue.diagnostic {
                Some(diagnostic) => vec![Arc::clone(diagnostic)],
                None => issue.suppressing_diagnostics.clone(),
            })
            .collect();
        let issues = issues.into_iter().map(Blocker::Issue).collect();
        return failed(Reason::InputUnavailable, issues, owner_diagnostics);
    }
    if body.quantifier.is_none() || body.operands.len() < 2 {
        let reason = if body.quantifier.is_none() {
            Reason::QuantifierRequired
        } else {
            Reason::OperandArity
        };
        return failed(
            reason,
            vec![Blocker::Body(set.body)],
            vec![set_diagnostic(
                ast,
                &scope,
                "PIE-S2341",
                "Set operations require explicit ALL/DISTINCT and at least two authored operands.",
                None,
            )],
        );
    }
    let mut uses: Vec<Arc<ProjectSetOperandUse>> = Vec::new();
    let mut blockers: Vec<Blocker> = Vec::new();
    let mut diagnostics: Vec<Arc<Diagnostic>> = Vec::new();
    let dependencies = base_entry.dependencies();
    for resolution in &scope.references {
        let ordinal = resolution.reference.operand_ordinal;
        let Some(target) = resolution.target_symbol() else {
            blockers.push(Blocker::Operand(Arc::clone(resolution)));
            diagnostics.extend(resolution.diagnostics.iter().cloned());
            continue;
        };
        let entries: Vec<_> = available
            .iter()
            .filter(|entry| Arc::ptr_eq(&entry.owner(), &target.target_occurrence))
            .collect();
        let concrete = match entries.as_slice() {
            [entry] => entry.concrete(),
            _ => None,
        };
        let Some(entry) = concrete else {
            if entries.is_empty() {
                blockers.push(Blocker::Operand(Arc::clone(resolution)));
            }
            blockers.extend(entries.iter().map(|entry| Blocker::Entry((*entry).clone())));
            // An operand relation that fails reports its own failure.
            if entries.len() != 1 {
                diagnostics.push(set_diagnostic(
                    ast,
                    &scope,
                    "PIE-S2342",
                    &format!(
                        "Set operand {} has no concrete completed output.",
                        ordinal + 1
                    ),
                    Some(usize::try_from(ordinal).expect("an operand ordinal is non-negative")),
                ));
            }
            continue;
        };
        let matching: Vec<_> = dependencies
            .iter()
            .filter(|dependency| {
                matches!(&dependency.evidence, Evidence::ProjectResolvedSetOperand(item) if Arc::ptr_eq(item, resolution))
            })
            .collect();
        assert!(
            matching.len() == 1,
            "ValueError: Set operand must have one exact pre-scheduling dependency."
        );
        let authority = match current.as_deref_mut() {
            Some(current) => current.provider(&entry),
            None => ProjectEffectiveJoinInputAuthority::new(Arc::clone(completion), entry),
        };
        uses.push(Arc::new(ProjectSetOperandUse::new(
            ast,
            Arc::clone(&scope),
            Arc::clone(resolution),
            Arc::clone(matching[0]),
            authority,
        )));
    }
    if !blockers.is_empty() {
        return failed(Reason::InputUnavailable, blockers, diagnostics);
    }
    // A set operation compares rows, and a nested field has no equality.
    for item in &uses {
        let ordinal = usize::try_from(item.resolution.reference.operand_ordinal)
            .expect("an operand ordinal is non-negative");
        let nested = item
            .fields
            .iter()
            .map(|field| crate::_project::project_row_equivalence::selected_field(&field.selected))
            .find(|field| is_nested_relation_field(Some(field)));
        if let Some(nested) = nested {
            blockers.push(Blocker::Use(Arc::clone(item)));
            let operand = body.operands[ordinal];
            diagnostics.push(
                crate::_project::row_expression_type_facts::nested_set_operand_diagnostic(
                    ast,
                    operand.raw(),
                    &ast.get(operand).relation_name,
                    &nested.name,
                ),
            );
        }
    }
    if !blockers.is_empty() {
        return failed(Reason::TypeMismatch, blockers, diagnostics);
    }
    let widths: Vec<usize> = uses.iter().map(|item| item.fields.len()).collect();
    if widths.iter().any(|width| *width != widths[0]) {
        let shown: Vec<String> = widths.iter().map(usize::to_string).collect();
        // Python's tuple repr: `(2,)` for one operand never reaches here (two at least).
        return failed(
            Reason::WidthMismatch,
            uses.iter()
                .map(|item| Blocker::Use(Arc::clone(item)))
                .collect(),
            vec![set_diagnostic(
                ast,
                &scope,
                "PIE-S2342",
                &format!("Set operand widths differ: ({}).", shown.join(", ")),
                None,
            )],
        );
    }
    for position in 0..widths[0] {
        use crate::_project::project_row_equivalence::{column_type, untyped_none};
        let column: Vec<_> = (uses.iter())
            .map(|item| Arc::clone(&item.fields[position]))
            .collect();
        // `coalesce(None, None)` has no SQL of its own, unlike a `None`.
        let computed = || {
            (uses.iter().zip(&column)).position(|(item, field)| {
                untyped_none(field) && {
                    let definition = _derived_definition(&item.authority.owner);
                    let item = derived!(ast, &definition, select_items)[position];
                    !pietto_semantic::semantic::expressions::_is_null_literal(
                        ast,
                        ast.get(item).expression,
                    )
                }
            })
        };
        let common = column_type(&column);
        let Some(operand) = common.as_ref().err().copied().or_else(computed) else {
            continue;
        };
        let field = &column[operand];
        let typed = (column[..operand].iter()).position(|field| !untyped_none(field));
        let place = format!("Set operand {}, field {}", operand + 1, position + 1);
        let name = &crate::_project::project_row_equivalence::selected_field(&field.selected).name;
        let message = if untyped_none(field) && common.is_ok() {
            format!(
                "{place}: `{name}` is None in every row; write `{name} = None`, which takes its type \
                 from the other operands"
            )
        } else if untyped_none(field) {
            format!(
                "Field {} of the set operation is None in every operand, which gives it no type; \
                 select a typed value in one of them, such as `x if test else None`",
                position + 1
            )
        } else if let Some(first) = typed.filter(|_| field.type_concrete()) {
            blockers.push(Blocker::Field(Arc::clone(&column[first])));
            let builtin = |place: usize| {
                let field = crate::_project::project_row_equivalence::selected_field(
                    &column[place].selected,
                );
                let kind = &field.resolved_type;
                let builtin = kind.kind == crate::_project::model::ProjectResolvedTypeKind::Builtin;
                builtin.then(|| (place, field.name.clone(), kind.name.clone()))
            };
            let way =
                (builtin(first).zip(builtin(operand))).map(|(one, other)| conversion(one, other));
            // Two enums of one name are told apart by their modules.
            let named = |place: usize| {
                let field = &column[place].selected;
                &crate::_project::project_row_equivalence::selected_field(field)
                    .resolved_type
                    .name
            };
            let alike = named(first) == named(operand);
            format!(
                "{place} needs a type that goes with the others: {} in operand {}, and {} in \
                 operand {}{}",
                set_field_type_text(&column[first], alike),
                first + 1,
                set_field_type_text(field, alike),
                operand + 1,
                way.unwrap_or_default()
            )
        } else if field.reason
            == Some(
                crate::_project::project_row_equivalence::ProjectRowEquivalenceReason::UnknownType,
            )
        {
            format!(
                "{place}: the type of `{name}` is not known, as where it comes from a None of an \
                 earlier query; give it a typed value there, such as `x if test else None`"
            )
        } else {
            format!(
                "{place}: {}; write its value as `Decimal(..., 18, 2)`, with the digits that it \
                 needs",
                set_field_type_text(field, false)
            )
        };
        blockers.push(Blocker::Field(Arc::clone(field)));
        diagnostics.push(set_diagnostic(
            ast,
            &scope,
            "PIE-S2343",
            &message,
            Some(operand),
        ));
    }
    if !blockers.is_empty() {
        return failed(Reason::TypeMismatch, blockers, diagnostics);
    }
    if body.kind != pietto_ast::ast_nodes::SetOperationKind::Union
        || body.quantifier == Some(pietto_ast::ast_nodes::SetOperationQuantifier::Distinct)
    {
        for (operand, item) in uses.iter().enumerate() {
            for (position, fact) in item.fields.iter().enumerate() {
                if crate::_project::project_row_equivalence::untyped_none(fact) {
                    continue;
                }
                if fact.reason.is_some() {
                    blockers.push(Blocker::Field(Arc::clone(fact)));
                    diagnostics.push(set_diagnostic(
                        ast,
                        &scope,
                        "PIE-S2344",
                        &format!(
                            "Set operand {}, field {}: {}, a type that only `union all` takes: the \
                             other set operations compare rows",
                            operand + 1,
                            position + 1,
                            set_field_type_text(fact, false)
                        ),
                        Some(operand),
                    ));
                }
            }
        }
    }
    if !blockers.is_empty() {
        return failed(Reason::EquivalenceUnsupported, blockers, diagnostics);
    }
    Completed::ProjectCompletedSetOutput(ProjectCompletedSetOutput::new(
        ast,
        Arc::new(ProjectSetOperation::new(ast, scope, uses)),
    ))
}

/// py: `_project/project_final_outputs.py:7000`
pub fn _complete_values_output(
    ast: &Ast,
    completion: &std::sync::Arc<crate::_project::project_completion::ProjectCompletion>,
    base_entry: &crate::_project::project_completion::ProjectEffectiveOutputEntry,
) -> crate::py::ProjectCompletedValuesOutputOrProjectEffectiveOutputEntry {
    use crate::py::DefinitionOrValuesRelationDefEtcab6652 as Occurrence;
    use crate::py::ProjectCompletedValuesOutputOrProjectEffectiveOutputEntry as Completed;
    use crate::py::ProjectValuesRelationOrProjectTableFunctionRelationEtce9cafe as Root;
    let owner = base_entry.owner();
    assert!(
        matches!(
            owner.definition,
            Occurrence::ValuesRelationDef(_)
                | Occurrence::TableFunctionRelationDef(_)
                | Occurrence::UnnestRelationDef(_)
        ),
        "AssertionError: a VALUES, table function or Unnest owner"
    );
    let terminal = match base_entry {
        ProjectEffectiveOutputEntry::ProjectEffectiveOutputTerminal(terminal)
            if terminal.dependencies.is_empty() =>
        {
            terminal
        }
        _ => panic!("ValueError: VALUES completion requires its dependency-free base terminal."),
    };
    let facts = _semantic_facts(completion, &owner);
    let root = match owner.definition {
        Occurrence::ValuesRelationDef(id) => Root::ProjectValuesRelation(Arc::new(
            crate::_project::project_values::ProjectValuesRelation::new(ast, id),
        )),
        Occurrence::TableFunctionRelationDef(id) => Root::ProjectTableFunctionRelation(Arc::new(
            crate::_project::project_table_function::ProjectTableFunctionRelation::new(ast, id),
        )),
        Occurrence::UnnestRelationDef(id) => {
            let unnest = facts
                .unnest_occurrence
                .clone()
                .expect("ValueError: Unnest completion requires its exact input fact.");
            Root::ProjectUnnestRelation(Arc::new(
                crate::_project::project_unnest::ProjectUnnestRelation::new(ast, id, unnest),
            ))
        }
        _ => unreachable!("checked above"),
    };
    let (_, schema, diagnostics, _) = _values_root(&root);
    assert!(
        facts.helper_diagnostics.as_slice() == diagnostics,
        "ValueError: VALUES completion lost its exact semantic diagnostics."
    );
    // An Unnest whose field is untyped also keeps its base terminal.
    if !diagnostics.is_empty() || schema.is_none() {
        return Completed::ProjectEffectiveOutputEntry(base_entry.clone());
    }
    Completed::ProjectCompletedValuesOutput(ProjectCompletedValuesOutput::new(
        Arc::clone(terminal),
        root,
    ))
}

/// `qualify.window_stage.input_aggregation.input_filter.namespace` of either
/// joined QUALIFY result.
pub fn qualify_namespace(
    qualify: &crate::_project::project_joined_qualify::ProjectJoinedQualifyResult,
) -> Arc<crate::_project::project_scalar_namespaces::ProjectJoinedScalarNamespace> {
    use crate::_project::project_joined_qualify::ProjectJoinedQualifyResult as Qualify;
    use crate::_project::project_joined_row_filter::ProjectJoinedRowFilterResult as Filter;
    match qualify {
        Qualify::ProjectConcreteJoinedQualify(qualify) => Arc::clone(
            &qualify
                .window_stage
                .input_aggregation
                .input_filter
                .namespace,
        ),
        Qualify::ProjectNonConcreteJoinedQualify(qualify) => {
            match _row_filter_of(qualify).expect("a joined aggregation keeps its filter") {
                Filter::ProjectConcreteJoinedRowFilter(filter) => Arc::clone(&filter.namespace),
                Filter::ProjectNonConcreteJoinedRowFilter(filter) => Arc::clone(&filter.namespace),
            }
        }
    }
}

/// `result.window_stage.input_aggregation.input_filter` of a refused joined
/// QUALIFY, None when its aggregation keeps no filter.
fn _row_filter_of(
    result: &crate::_project::project_joined_qualify::ProjectNonConcreteJoinedQualify,
) -> Option<crate::_project::project_joined_row_filter::ProjectJoinedRowFilterResult> {
    use crate::_project::project_joined_aggregation::ProjectJoinedAggregationResult as Aggregation;
    use crate::_project::project_joined_row_filter::ProjectJoinedRowFilterResult as Filter;
    match _stage_aggregation(&result.window_stage) {
        Aggregation::ProjectConcreteJoinedAggregation(aggregation) => Some(
            Filter::ProjectConcreteJoinedRowFilter(Arc::clone(&aggregation.input_filter)),
        ),
        Aggregation::ProjectNonConcreteJoinedAggregation(aggregation) => {
            Some(aggregation.input_filter.clone())
        }
    }
}

/// py: `_twin_output`: the relation completed from `row_filter`, a filter of
/// its refused WHERE's or `let:` clause's twin over `current`, for the
/// diagnostics of its later stages only: its own terminal keeps the refusal
/// and emits nothing. Only a terminal is kept (see `twin`).
fn _twin_output(
    ast: &mut Ast,
    completion: &Arc<crate::_project::project_completion::ProjectCompletion>,
    base_entry: &Arc<crate::_project::project_completion::ProjectEffectiveOutputTerminal>,
    row_filter: crate::_project::project_joined_row_filter::ProjectJoinedRowFilterResult,
    current: Arc<crate::_project::project_joined_row_semantics::ProjectConcreteJoinedRowSemantics>,
) -> Result<Option<Arc<ProjectEffectiveOutputCompletionTerminal>>, pyvalue::PyError> {
    use crate::py::ProjectCompletedEffectiveOutputOrProjectEffectiveOutputCompletionTerminalEtc1461a2 as Finished;
    let filters = crate::_project::project_joined_row_filter::ProjectJoinedRowFilterSet::new(
        Arc::clone(completion),
        vec![row_filter],
        Some(current),
    );
    let tail = crate::_project::project_joined_qualify::build_project_joined_tail(ast, &filters)?;
    Ok(
        match _complete_joined_output(ast, completion, base_entry, &tail.results[0])? {
            Finished::ProjectEffectiveOutputCompletionTerminal(terminal) => Some(terminal),
            Finished::ProjectCompletedEffectiveOutput(_) => None,
        },
    )
}

/// py: `joined_let_twin`: `_let_twin_output` of a historical joined terminal.
pub fn joined_let_twin(
    ast: &mut Ast,
    completion: &Arc<crate::_project::project_completion::ProjectCompletion>,
    entry: &ProjectEffectiveOutputCompletionEntry,
) -> Result<Option<Arc<ProjectEffectiveOutputCompletionTerminal>>, pyvalue::PyError> {
    use crate::_project::project_completion::ProjectJoinedCompletionReadiness as Readiness;
    use crate::_project::project_joined_row_semantics::ProjectJoinedRowSemanticsResult as Semantics;
    let ProjectEffectiveOutputCompletionEntry::ProjectEffectiveOutputTerminal(entry) = entry else {
        return Ok(None);
    };
    let Some(Readiness::ProjectJoinedRowSemanticsResult(
        Semantics::ProjectNonConcreteJoinedRowSemantics(semantics),
    )) = &entry.joined_completion
    else {
        return Ok(None);
    };
    _let_twin_output(ast, completion, entry, semantics)
}

/// py: `_let_twin_output`: `_twin_output` past a refused `let:` clause
/// (`refused_let_twin`); None when the joined row has no concrete lineage
/// either.
fn _let_twin_output(
    ast: &mut Ast,
    completion: &Arc<crate::_project::project_completion::ProjectCompletion>,
    base_entry: &Arc<crate::_project::project_completion::ProjectEffectiveOutputTerminal>,
    semantics: &crate::_project::project_joined_row_semantics::ProjectNonConcreteJoinedRowSemantics,
) -> Result<Option<Arc<ProjectEffectiveOutputCompletionTerminal>>, pyvalue::PyError> {
    use crate::_project::project_joined_row_semantics::ProjectJoinedRowSemanticsResult as Semantics;
    use crate::_project::project_scalar_namespaces::ProjectJoinedLetNamespaceResult as Namespaces;
    let Namespaces::ProjectNonConcreteJoinedLetNamespaces(namespaces) = &semantics.namespaces
    else {
        return Ok(None);
    };
    let twin = crate::_project::project_scalar_namespaces::refused_let_twin(ast, namespaces);
    let Semantics::ProjectConcreteJoinedRowSemantics(twin) =
        crate::_project::project_joined_row_semantics::build_project_joined_row_semantics(
            &Namespaces::ProjectConcreteJoinedLetNamespaces(twin),
            &semantics.attribution,
        )
    else {
        return Ok(None);
    };
    let row_filter = crate::_project::project_joined_row_filter::build_project_joined_row_filter(
        ast,
        completion,
        base_entry,
        Some(&twin),
    );
    _twin_output(ast, completion, base_entry, row_filter, twin)
}

/// py: `_project/project_final_outputs.py:7040`
pub fn _complete_joined_output(
    ast: &mut Ast,
    completion: &std::sync::Arc<crate::_project::project_completion::ProjectCompletion>,
    base_entry: &std::sync::Arc<
        crate::_project::project_completion::ProjectEffectiveOutputTerminal,
    >,
    result: &crate::_project::project_joined_qualify::ProjectJoinedQualifyResult,
) -> Result<
    crate::py::ProjectCompletedEffectiveOutputOrProjectEffectiveOutputCompletionTerminalEtc1461a2,
    pyvalue::PyError,
> {
    use crate::_project::project_joined_qualify::ProjectJoinedQualifyResult as Qualify;
    use crate::py::ProjectCompletedEffectiveOutputOrProjectEffectiveOutputCompletionTerminalEtc1461a2 as Finished;
    use ProjectCompletionBlocker as Blocker;
    use ProjectEffectiveOutputCompletionTerminalReason as Reason;
    let base = crate::_project::project_completion::ProjectEffectiveOutputEntry::ProjectEffectiveOutputTerminal(
        Arc::clone(base_entry),
    );
    let stop = |reason, blocker, diagnostics| {
        Finished::ProjectEffectiveOutputCompletionTerminal(_terminal(
            &base,
            reason,
            blocker,
            diagnostics,
            Some(result),
            None,
            None,
            None,
            None,
        ))
    };
    let concrete = match result {
        Qualify::ProjectNonConcreteJoinedQualify(refused) => {
            let mut diagnostics = refused.diagnostics.clone();
            diagnostics.extend(_repeated_aggregated_select_diagnostics(
                ast, completion, refused,
            ));
            let twin = match _row_filter_of(refused) {
                Some(crate::_project::project_joined_row_filter::ProjectJoinedRowFilterResult::ProjectNonConcreteJoinedRowFilter(row_filter)) => {
                    let twin_filter =
                        crate::_project::project_joined_row_filter::refused_where_twin(ast, &row_filter);
                    _twin_output(
                        ast,
                        completion,
                        base_entry,
                        crate::_project::project_joined_row_filter::ProjectJoinedRowFilterResult::ProjectConcreteJoinedRowFilter(twin_filter),
                        Arc::clone(&row_filter.joined_semantics),
                    )?
                }
                _ => None,
            };
            return Ok(Finished::ProjectEffectiveOutputCompletionTerminal(
                _terminal_twin(
                    &base,
                    Reason::JoinedQualifyNonConcrete,
                    Blocker::ProjectNonConcreteJoinedQualify(Arc::clone(refused)),
                    diagnostics,
                    Some(result),
                    None,
                    None,
                    None,
                    None,
                    twin,
                ),
            ));
        }
        Qualify::ProjectConcreteJoinedQualify(concrete) => Arc::clone(concrete),
    };
    let owner = Arc::clone(&base_entry.owner);
    let definition = _derived_definition(&owner);
    let (names, name_diagnostics) = _output_names(ast, &definition);
    let Some(names) = names else {
        let select_items = derived!(ast, &definition, select_items).clone();
        // With every item named, only a repeated name stops the outputs, so each
        // other item still reports its own errors, as in a single file.
        let diagnostics = if select_items
            .iter()
            .all(|&item| crate::_project::model::_projection_output_name(ast, item).is_some())
        {
            _repeated_joined_select_diagnostics(ast, completion, &concrete)
        } else {
            name_diagnostics
        };
        return Ok(stop(
            Reason::ProjectionNonConcrete,
            Blocker::SelectItems(select_items),
            diagnostics,
        ));
    };
    let (fields, blocker, diagnostics) = _joined_final_fields(ast, completion, &concrete, &names);
    let Some(fields) = fields else {
        return Ok(stop(
            Reason::ProjectionNonConcrete,
            blocker.expect("a refused projection has its blocker"),
            diagnostics,
        ));
    };
    let ordering = match _joined_relation_ordering(ast, &concrete, &_completed_outputs(&fields)) {
        ProjectRelationOrderingResult::ProjectNonConcreteRelationOrdering(ordering) => {
            let diagnostics = ordering.diagnostics.clone();
            return Ok(stop(
                Reason::OrderNonConcrete,
                Blocker::ProjectNonConcreteRelationOrdering(ordering),
                diagnostics,
            ));
        }
        ProjectRelationOrderingResult::ProjectRelationOrdering(ordering) => Some(ordering),
        ProjectRelationOrderingResult::None => None,
    };
    let limit = match _relation_limit(ast, &owner) {
        ProjectRelationLimitResult::ProjectNonConcreteRelationLimit(limit) => {
            let diagnostics = limit.diagnostics.clone();
            return Ok(stop(
                Reason::LimitNonConcrete,
                Blocker::ProjectNonConcreteRelationLimit(limit),
                diagnostics,
            ));
        }
        ProjectRelationLimitResult::ProjectRelationLimit(limit) => Some(limit),
        ProjectRelationLimitResult::None => None,
    };
    let schema = Arc::new(crate::_project::model::ProjectRowSchema {
        fields: fields
            .iter()
            .map(|output| (output.output_name.clone(), Arc::clone(&output.field)))
            .collect(),
        is_unknown: false,
    });
    Ok(_finish_completed_output(
        ast,
        completion,
        &owner,
        &base,
        &ProjectFinalOutputRoot::ProjectConcreteJoinedQualify(Arc::clone(&concrete)),
        &fields,
        &schema,
        &_joined_row_domain(&concrete),
        ordering.as_ref(),
        limit.as_ref(),
        &base_entry.dependencies,
    ))
}

/// py: `_project/project_final_outputs.py:7146`
pub fn _complete_no_join_output(
    ast: &mut Ast,
    predicate_catalog: &Arc<
        crate::_project::project_relationship_predicates::ProjectRelationshipPredicateCatalog,
    >,
    completion: &std::sync::Arc<crate::_project::project_completion::ProjectCompletion>,
    base_entry: &crate::_project::project_completion::ProjectEffectiveOutputEntry,
    upstream_entry: &crate::_project::project_final_outputs::ProjectConcreteEffectiveOutputEntry,
    available: &[crate::_project::project_final_outputs::ProjectEffectiveOutputCompletionEntry],
) -> crate::py::ProjectCompletedEffectiveOutputOrProjectEffectiveOutputCompletionTerminalEtc1461a2 {
    let _frames = pietto_semantic::semantic::expressions::PythonFrames::enter(1); // py: itself
    use crate::_project::aggregate_grouped_clause_facts::ProjectAggregateGroupedClauseReadinessStatus as ReadinessStatus;
    use crate::_project::existence_values::{ProjectAnyField, ProjectAnyLetValue};
    use crate::_project::model::{
        ProjectRelationRowSchemaReason as SchemaReason,
        ProjectRelationRowSchemaStatus as SchemaStatus,
    };
    use crate::_project::module_semantic_fact_preservation as facts;
    use crate::py::DefinitionOrValuesRelationDefEtcab6652 as Occurrence;
    use crate::py::ProjectCompletedEffectiveOutputOrProjectEffectiveOutputCompletionTerminalEtc1461a2 as Finished;
    use ProjectCompletionBlocker as Blocker;
    use ProjectEffectiveOutputCompletionTerminalReason as Reason;
    const LETS: usize = 0;
    const WHERE: usize = 1;
    const PROJECTION: usize = 2;
    const WINDOWS: usize = 3;
    const QUALIFY: usize = 4;
    const ORDER: usize = 5;
    let owner = base_entry.owner();
    let definition = _derived_definition(&owner);
    let table_or_query = _table_or_query(&definition);
    let semantic_definition = match definition {
        _DerivedRelation::TableDef(id) => pietto_semantic::py::TableDefOrQueryDef::TableDef(id),
        _DerivedRelation::QueryDef(id) => pietto_semantic::py::TableDefOrQueryDef::QueryDef(id),
    };
    let fact_definition = match definition {
        _DerivedRelation::TableDef(id) => facts::_DerivedRelation::TableDef(id),
        _DerivedRelation::QueryDef(id) => facts::_DerivedRelation::QueryDef(id),
    };
    assert!(
        derived!(ast, &definition, join_clauses).is_empty(),
        "ValueError: Effective no-JOIN replay cannot reopen authored JOIN."
    );
    let semantic = _semantic_facts(completion, &owner);
    let dependencies = base_entry.dependencies();
    let resolution = semantic
        .resolution
        .clone()
        .filter(|resolution| {
            dependencies.len() == 1
                && matches!(
                    &dependencies[0].evidence,
                    crate::py::ProjectResolvedModuleRelationReferenceOrProjectRelationBindingOccurrenceEtc16094c::ProjectResolvedModuleRelationReference(item)
                        if Arc::ptr_eq(item, resolution)
                )
                && Arc::ptr_eq(&dependencies[0].target, &upstream_entry.owner())
        })
        .expect("ValueError: No-JOIN replay requires one exact retained dependency.");
    let input_schema = _entry_schema(upstream_entry);
    macro_rules! upstream {
        ($ty:path) => {
            match resolution.target_symbol.target_occurrence.definition {
                Occurrence::Definition(Definition::SourceDef(id)) => <$ty>::SourceDef(id),
                Occurrence::Definition(Definition::TableDef(id)) => <$ty>::TableDef(id),
                Occurrence::Definition(Definition::QueryDef(id)) => <$ty>::QueryDef(id),
                Occurrence::Definition(Definition::SetRelationDef(id)) => <$ty>::SetRelationDef(id),
                Occurrence::ValuesRelationDef(id) => <$ty>::ValuesRelationDef(id),
                Occurrence::TableFunctionRelationDef(id) => <$ty>::TableFunctionRelationDef(id),
                _ => panic!("TypeError: No-JOIN replay upstream must produce rows."),
            }
        };
    }
    let let_upstream = upstream!(crate::_project::let_scope_facts::_RelationDefinition);
    let schema_upstream = upstream!(crate::py::SourceDefOrTableDefEtcd9442d);
    let uses = &completion.verification.root.join_regions.uses;
    assert!(Arc::ptr_eq(
        &predicate_catalog.semantic_result,
        &uses.semantic_result
    ));
    let predicate_expressions =
        crate::_project::project_relationship_predicates::bind_project_no_join_relationship_predicates(
            ast,
            predicate_catalog,
            &owner,
            Some(&uses.relational),
            Some(&input_schema),
        );
    let normalized_bindings: IndexMap<Id<pietto_ast::ast_nodes::LetBinding>, Expr> =
        predicate_expressions
            .iter()
            .filter_map(|record| Some((ast.cast(record.context)?, record.expression)))
            .collect();
    let failed_let_calls: Vec<_> = predicate_expressions
        .iter()
        .filter(|record| {
            ast.cast::<pietto_ast::ast_nodes::LetBinding>(record.context)
                .is_some()
        })
        .flat_map(|record| record.failed_calls.iter().cloned())
        .collect();
    let mut let_scope = crate::_project::let_scope_facts::build_project_relation_let_scope_facts(
        ast,
        &table_or_query,
        Some(&input_schema),
        Some(&let_upstream),
        None,
        (!normalized_bindings.is_empty()).then_some(&normalized_bindings),
        &failed_let_calls,
    );
    // A read of a nested field of the replayed input has no scalar value: the
    // stage that types its clause stops with its PIE-S2805 beside its own
    // diagnostics, as it stops for them. A stage that stops with neither
    // reports the later stages' instead, since a relation with a nested
    // field read reports no PIE-S2333 of its own.
    let nested = facts::nested_reference_facts(
        ast,
        &fact_definition,
        Some(&input_schema),
        &let_scope,
        owner.let_position.is_some(),
    );
    let stages: [&[Arc<Diagnostic>]; 6] = [
        &nested.lets,
        &nested.r#where,
        &nested.projection,
        &nested.windows,
        &nested.qualify,
        &nested.order,
    ];
    let stop =
        |ast: &Ast, stage: usize, reason: Reason, blocker: Blocker, own: &[Arc<Diagnostic>]| {
            let mut diagnostics = facts::with_nested_references(own, stages[stage]);
            if diagnostics.is_empty() {
                diagnostics = stages[stage + 1..]
                    .iter()
                    .flat_map(|later| later.iter().cloned())
                    .collect();
            }
            Finished::ProjectEffectiveOutputCompletionTerminal(_no_join_terminal(
                ast,
                &semantic,
                base_entry,
                upstream_entry,
                reason,
                blocker,
                diagnostics,
            ))
        };
    let (names, name_diagnostics) = _output_names(ast, &definition);
    let Some(names) = names else {
        return stop(
            ast,
            PROJECTION,
            Reason::ProjectionNonConcrete,
            Blocker::SelectItems(derived!(ast, &definition, select_items).clone()),
            &name_diagnostics,
        );
    };
    let mut let_any_values = Vec::new();
    let mut earlier_lets: Vec<Arc<ProjectAnyLetValue>> = Vec::new();
    let outer_fields: Vec<_> = input_schema
        .fields
        .values()
        .map(|field| {
            Arc::new(ProjectAnyField {
                binding: crate::py::ProjectAnyRowBindingOrProjectRelationBindingOccurrenceEtc091b0c::ProjectResolvedModuleRelationReference(Arc::clone(&resolution)),
                source_field: crate::py::ProjectRowFieldOrProjectJoinConditionFieldEtc1f7dc7::ProjectRowField(Arc::clone(field)),
            })
        })
        .collect();
    for binding in let_scope.bindings.clone() {
        let authored = ast.get(binding).expression;
        let record =
            crate::_project::project_relationship_predicates::select_project_predicate_expression(
                ast,
                &predicate_expressions,
                &owner,
                authored,
            );
        let normalized = record.as_ref().map_or(authored, |record| record.expression);
        let checked = crate::_project::existence_values::analyze_any_values(
            ast,
            &predicate_catalog.semantic_result,
            &owner,
            authored,
            normalized,
            &outer_fields,
            &earlier_lets,
            available,
            record
                .as_ref()
                .map_or(&[], |record| &record.any_expressions),
            record.as_ref().map(|record| record.any_bindings.as_slice()),
            record.as_ref().map_or(&[], |record| &record.failed_calls),
        );
        let_any_values.extend(checked.iter().cloned());
        // A typed ANY restates its rejected calls' errors, which the record owns.
        let owned_by_record: &[Arc<Diagnostic>] =
            record.as_ref().map_or(&[], |record| &record.diagnostics);
        let mut errors: Vec<Arc<Diagnostic>> = owned_by_record.to_vec();
        errors.extend(
            checked
                .iter()
                .flat_map(|value| value.diagnostics.iter())
                .filter(|item| !owned_by_record.iter().any(|own| Arc::ptr_eq(own, item)))
                .cloned(),
        );
        if !errors.is_empty() {
            let mut retained = errors.clone();
            if record
                .as_ref()
                .is_some_and(|record| !record.failed_calls.is_empty())
            {
                // A rejected call keeps the errors the LET scope scanned around
                // it; any other LET error keeps only its own diagnostics.
                retained.extend(
                    let_scope
                        .diagnostics
                        .iter()
                        .filter(|diagnostic| !errors.iter().any(|own| Arc::ptr_eq(own, diagnostic)))
                        .cloned(),
                );
            }
            return stop(
                ast,
                LETS,
                Reason::LetNonConcrete,
                Blocker::AnyValues(checked),
                &retained,
            );
        }
        if !checked.is_empty() {
            let mut next = (*let_scope).clone();
            next.existence_values = let_any_values.clone();
            for value in &checked {
                next.expression_value_types.extend(
                    value
                        .value_types
                        .iter()
                        .map(|(key, value)| (*key, Arc::clone(value))),
                );
            }
            if let [value] = checked.as_slice()
                && normalized == Expr::AnyExpr(value.expression)
            {
                // The binding is this ANY: the plan reads its type by identity, so the name and
                // the authored spelling keep the type that the check of the ANY recorded.
                let name = &ast.get(binding).name;
                for types in [&mut next.value_types, &mut next.binding_value_types] {
                    if let Some(known) = types.get_mut(name) {
                        *known = Arc::clone(&value.value_type);
                    }
                }
                next.expression_value_types
                    .insert(authored, Arc::clone(&value.value_type));
            }
            // `dataclasses.replace` runs `__post_init__` again.
            next.__post_init__(ast)
                .expect("a replaced let scope keeps its exact authority");
            let_scope = Arc::new(next);
        }
        if let Some(value_type) = let_scope.value_types.get(&ast.get(binding).name) {
            earlier_lets.push(Arc::new(ProjectAnyLetValue {
                binding,
                expression: normalized,
                value_type: Arc::clone(value_type),
                authority: crate::py::ProjectJoinedLetValueOrProjectRelationLetScopeFacts::ProjectRelationLetScopeFacts(Arc::clone(&let_scope)),
            }));
        }
    }
    use crate::_project::let_scope_facts::ProjectLetScopeFactsStatus as LetStatus;
    if !nested.lets.is_empty()
        || !matches!(let_scope.status, LetStatus::Absent | LetStatus::Concrete)
    {
        return stop(
            ast,
            LETS,
            Reason::LetNonConcrete,
            Blocker::ProjectRelationLetScopeFacts(Arc::clone(&let_scope)),
            &let_scope.diagnostics,
        );
    }
    let read_types = semantic.scalar_read_types(ast);
    let r#where = _no_join_where(
        ast,
        &owner,
        Some(completion),
        available,
        &input_schema,
        &let_scope,
        Some(&read_types),
        Some(&semantic.captured_value_types),
        &predicate_expressions,
    );
    let r#where = match r#where {
        crate::py::ProjectConcreteNoJoinWhereOrProjectNoJoinScalarExpression::ProjectNoJoinScalarExpression(refused) => {
            let diagnostics = refused.diagnostics.clone();
            return stop(ast, WHERE, Reason::WhereNonConcrete, Blocker::ProjectNoJoinScalarExpression(refused), &diagnostics);
        }
        crate::py::ProjectConcreteNoJoinWhereOrProjectNoJoinScalarExpression::ProjectConcreteNoJoinWhere(concrete) => {
            if !nested.r#where.is_empty() {
                let diagnostics = concrete.diagnostics.clone();
                return stop(ast, WHERE, Reason::WhereNonConcrete, Blocker::ProjectConcreteNoJoinWhere(concrete), &diagnostics);
            }
            concrete
        }
    };
    if let Some(no_group) = pietto_semantic::semantic::satisfying::no_group_satisfying_diagnostic(
        ast,
        semantic_definition,
    ) {
        let clause = derived!(ast, &definition, satisfying_clause).expect("a SATISFYING clause");
        return stop(
            ast,
            PROJECTION,
            Reason::AggregationNonConcrete,
            Blocker::SatisfyingClause(clause),
            &[no_group],
        );
    }
    let upstream_symbol = facts::_project_symbol_for_resolution(ast, &resolution);
    let mode = crate::_project::project_joined_aggregation::_mode(ast, &table_or_query);
    let limit = _relation_limit(ast, &owner);
    let mut aggregate_readiness = None;
    let mut pretyped_expressions: IndexMap<Expr, Arc<ProjectNoJoinScalarExpression>> =
        IndexMap::new();
    let mut pretyped_arguments: IndexMap<Expr, Arc<ProjectNoJoinScalarExpression>> =
        IndexMap::new();
    let let_values = crate::_project::let_scope_facts::checked_let_values(
        ast,
        &let_scope,
        &let_scope.binding_expressions,
    );
    let select_items = derived!(ast, &definition, select_items).clone();
    // Each error of the items that hold no aggregate, but one where an error is `reported`: what
    // stops the relation reports its own alone.
    let item_errors = |ast: &mut Ast, reported: &[Arc<Diagnostic>]| {
        let mut found: Vec<Arc<Diagnostic>> = Vec::new();
        for &item in &select_items {
            let expression = ast.get(item).expression;
            if matches!(
                expression,
                Expr::WindowExpr(_) | Expr::CollectRelationExpr(_)
            ) || pietto_semantic::semantic::aggregates::contains_semantic_aggregate(
                ast, expression,
            ) {
                continue;
            }
            let record = crate::_project::project_relationship_predicates::select_project_predicate_expression(
                ast,
                &predicate_expressions,
                &owner,
                expression,
            );
            let analysis = _analyze_no_join_scalar_record(
                ast,
                &owner,
                Some(completion),
                available,
                &input_schema,
                &let_scope,
                &let_values,
                expression,
                Some(&read_types),
                Some(&semantic.captured_value_types),
                record,
            );
            found.extend(
                (analysis.diagnostics.iter())
                    .filter(|error| {
                        error.severity == Severity::Error
                            && !(reported.iter()).any(|item| item.location == error.location)
                    })
                    .cloned(),
            );
        }
        found
    };
    let pretype =
        |ast: &mut Ast,
         expression: Expr,
         reason: Reason,
         into: &mut IndexMap<Expr, Arc<ProjectNoJoinScalarExpression>>| {
            let record = crate::_project::project_relationship_predicates::select_project_predicate_expression(
            ast,
            &predicate_expressions,
            &owner,
            expression,
        );
            if record.is_none()
                && !crate::_project::existence_values::expression_has_any_values(
                    ast,
                    &predicate_catalog.semantic_result,
                    &owner,
                    expression,
                )
            {
                return None;
            }
            let analysis = _analyze_no_join_scalar_record(
                ast,
                &owner,
                Some(completion),
                available,
                &input_schema,
                &let_scope,
                &let_values,
                expression,
                Some(&read_types),
                Some(&semantic.captured_value_types),
                record,
            );
            if analysis.status != ProjectNoJoinScalarStatus::Concrete {
                let found = item_errors(ast, &analysis.diagnostics);
                let diagnostics = facts::merge_in_source_order(&analysis.diagnostics, &found);
                return Some(stop(
                    ast,
                    PROJECTION,
                    reason,
                    Blocker::ProjectNoJoinScalarExpression(analysis),
                    &diagnostics,
                ));
            }
            into.insert(expression, analysis);
            None
        };
    if mode != ProjectJoinedAggregationMode::Absent {
        use pietto_semantic::semantic::aggregates::{
            aggregate_composition_leaves, is_semantic_aggregate_call,
        };
        for &item in &select_items {
            let Some(parts) = aggregate_composition_leaves(ast, ast.get(item).expression) else {
                continue;
            };
            for leaf in parts {
                let Expr::CallExpr(call) = leaf else {
                    continue;
                };
                if !is_semantic_aggregate_call(ast, leaf) {
                    continue;
                }
                let [argument] = ast.get(call).arguments[..] else {
                    continue;
                };
                if let Some(stopped) = pretype(
                    ast,
                    argument,
                    Reason::AggregationNonConcrete,
                    &mut pretyped_arguments,
                ) {
                    return stopped;
                }
            }
        }
    }
    let base_state;
    let aggregate_result_facts: Vec<crate::_project::model::ProjectAnyAggregateResultFact>;
    if mode == ProjectJoinedAggregationMode::Absent {
        for &item in &select_items {
            let expression = ast.get(item).expression;
            // The window stage types a window, whose call is no scalar one.
            if matches!(expression, Expr::WindowExpr(_)) {
                continue;
            }
            if let Some(stopped) = pretype(
                ast,
                expression,
                Reason::ProjectionNonConcrete,
                &mut pretyped_expressions,
            ) {
                return stopped;
            }
        }
        let schema_result = crate::_project::model::_project_direct_relation_row_schema(
            ast,
            &table_or_query,
            &input_schema,
            &upstream_symbol,
            &schema_upstream,
            None,
            &owner.identity.module_path,
            Some(&let_scope),
            Some(&read_types),
            Some(&semantic.captured_value_types),
            false,
            Some(&pretyped_expressions),
            Some(&semantic.collect_read_types(ast)),
            false,
        );
        base_state = crate::_project::model::_project_relation_row_schema_state_from_result(
            &schema_result,
            if matches!(
                schema_upstream,
                crate::py::SourceDefOrTableDefEtcd9442d::SourceDef(_)
            ) {
                SchemaReason::DirectSourceConcrete
            } else {
                SchemaReason::RelationUpstreamConcrete
            },
        )
        .expect("a direct row schema result has one exact state");
        if !nested.projection.is_empty() || base_state.status != SchemaStatus::Concrete {
            // The schema types each item and drops why one has no type.
            let mut diagnostics = schema_result.diagnostics.clone();
            diagnostics.extend(item_errors(ast, &schema_result.diagnostics));
            return stop(
                ast,
                PROJECTION,
                Reason::ProjectionNonConcrete,
                Blocker::ProjectRelationRowSchemaState(Arc::clone(&base_state)),
                &diagnostics,
            );
        }
        aggregate_result_facts = Vec::new();
    } else {
        let built = crate::_project::aggregate_grouped_clause_facts::build_project_aggregate_grouped_clause_readiness(
            ast,
            &table_or_query,
            &input_schema,
            &upstream_symbol,
            &owner.identity.module_path,
            Some(&let_scope),
            true,
            Some(&pretyped_arguments),
        );
        let readiness =
            crate::_project::aggregate_grouped_clause_facts::with_single_file_grouping_diagnostics(
                ast,
                &built,
                &semantic.base_row_fact.state,
                &input_schema,
                Some(&let_scope),
            );
        base_state = Arc::clone(&readiness.finalization.state);
        if !nested.projection.is_empty()
            || base_state.status != SchemaStatus::Concrete
            || (derived!(ast, &definition, satisfying_clause).is_some()
                && readiness.status != ReadinessStatus::Concrete)
            || (readiness.status != ReadinessStatus::Concrete
                && derived!(ast, &definition, order_by_clause).is_none()
                && !matches!(
                    limit,
                    ProjectRelationLimitResult::ProjectNonConcreteRelationLimit(_)
                ))
        {
            let found = item_errors(ast, &readiness.diagnostics);
            let diagnostics = facts::merge_in_source_order(&readiness.diagnostics, &found);
            return stop(
                ast,
                PROJECTION,
                Reason::AggregationNonConcrete,
                Blocker::ProjectAggregateGroupedClauseReadiness(readiness),
                &diagnostics,
            );
        }
        aggregate_result_facts = select_items
            .iter()
            .filter(|&&item| !matches!(ast.get(item).expression, Expr::WindowExpr(_)))
            .filter_map(|&item| {
                let name = crate::_project::model::_projection_output_name(ast, item)?;
                readiness
                    .finalization
                    .aggregate_result_facts
                    .get(&name)
                    .cloned()
            })
            .collect();
        aggregate_readiness = Some(readiness);
    }
    let base_schema = base_state
        .schema
        .clone()
        .filter(|schema| !schema.is_unknown)
        .expect("AssertionError: Concrete replay base state lost its schema.");
    let selected_window_items: Vec<_> = select_items
        .iter()
        .copied()
        .filter(|&item| matches!(ast.get(item).expression, Expr::WindowExpr(_)))
        .collect();
    if mode == ProjectJoinedAggregationMode::Global && !selected_window_items.is_empty() {
        return stop(
            ast,
            WINDOWS,
            Reason::WindowNonConcrete,
            Blocker::SelectItems(selected_window_items),
            &[],
        );
    }
    let named = match &semantic.named_window_namespace {
        Some(crate::py::ResolvedNamedWindowNamespaceOrNamedWindowResolutionFailure::NamedWindowResolutionFailure(failure)) => {
            let diagnostics = pietto_semantic::semantic::window_analysis::named_window_resolution_diagnostics(
                ast,
                &pietto_semantic::py::NamedWindowResolutionFailureOrNamedWindowUseResolutionFailure::NamedWindowResolutionFailure(Arc::clone(failure)),
            );
            return stop(ast, WINDOWS, Reason::WindowNonConcrete, Blocker::NamedWindowResolutionFailure(Arc::clone(failure)), &diagnostics);
        }
        Some(crate::py::ResolvedNamedWindowNamespaceOrNamedWindowResolutionFailure::ResolvedNamedWindowNamespace(named)) => Some(named),
        None => None,
    };
    let (window_state, window_outputs) = facts::_window_output_facts(
        ast,
        &owner,
        &fact_definition,
        &input_schema,
        &upstream_symbol,
        &let_scope,
        &base_state,
        &completion.plan.semantic_facts.capabilities,
        named,
    );
    if !nested.windows.is_empty()
        || window_state.status != SchemaStatus::Concrete
        || window_outputs
            .iter()
            .any(|output| output.status != facts::ProjectModuleCandidateBucketStatus::Concrete)
    {
        let diagnostics: Vec<_> = window_outputs
            .iter()
            .flat_map(|output| output.diagnostics.iter().cloned())
            .collect();
        return stop(
            ast,
            WINDOWS,
            Reason::WindowNonConcrete,
            Blocker::WindowOutputs(window_outputs),
            &diagnostics,
        );
    }
    let window_scope = _no_join_window_scope(
        ast,
        &definition,
        &input_schema,
        &let_scope,
        mode,
        &base_schema,
    );
    let clause_dependencies = facts::_clause_dependency_facts(
        ast,
        &owner,
        &fact_definition,
        Some(&input_schema),
        facts::ProjectModuleCandidateBucketStatus::Concrete,
        &base_state,
        Some(&window_state),
        &let_scope,
        &aggregate_result_facts,
        &facts::_computed_group_keys(aggregate_readiness.as_ref()),
    );
    let input_context = ProjectNoJoinWindowInput::new(
        ast,
        Arc::clone(&owner),
        Arc::clone(&window_scope),
        Arc::clone(&input_schema),
        Arc::clone(&let_scope),
        Arc::clone(&base_schema),
        facts::_window_project_targets(
            ast,
            &fact_definition,
            &window_scope,
            &input_schema,
            &let_scope,
            &base_schema,
        ),
    );
    let qualify = _no_join_qualify(
        ast,
        &owner,
        mode,
        &window_scope,
        &window_outputs,
        &input_context,
        &nested.qualify,
    );
    if !nested.qualify.is_empty() || !qualify.concrete() {
        let diagnostics = qualify
            .predicate
            .as_ref()
            .expect("AssertionError: Authored replay QUALIFY lost its predicate result.")
            .diagnostics
            .clone();
        return stop(
            ast,
            QUALIFY,
            Reason::QualifyNonConcrete,
            Blocker::ProjectNoJoinQualify(qualify),
            &diagnostics,
        );
    }
    let (fields, blocker, diagnostics) = _no_join_final_fields(
        ast,
        completion,
        &owner,
        &input_schema,
        &let_scope,
        mode,
        aggregate_readiness.as_ref(),
        &base_schema,
        &window_outputs,
        &names,
        Some(&pretyped_expressions),
    );
    let Some(fields) = fields else {
        return stop(
            ast,
            PROJECTION,
            Reason::ProjectionNonConcrete,
            blocker.expect("a refused projection names its blocker"),
            &diagnostics,
        );
    };
    let ordering = _no_join_relation_ordering(
        ast,
        &owner,
        &input_schema,
        &let_scope,
        mode,
        &clause_dependencies,
        &window_outputs,
        &_completed_outputs(&fields),
        &nested.order,
    );
    if let ProjectRelationLimitResult::ProjectNonConcreteRelationLimit(limit) = &limit {
        // A LIMIT error is reported whatever ORDER BY is, with the ORDER BY
        // errors a check reports of any relation without JOIN inputs, each
        // read of a nested field included.
        let checked: &[Arc<Diagnostic>] = match &ordering {
            ProjectRelationOrderingResult::ProjectNonConcreteRelationOrdering(ordering)
                if ordering.reason == ProjectRelationOrderingNonConcreteReason::KeyUnresolved =>
            {
                &ordering.diagnostics
            }
            _ => &[],
        };
        let mut diagnostics = facts::with_nested_references(checked, &nested.order);
        diagnostics.extend(limit.diagnostics.iter().cloned());
        return Finished::ProjectEffectiveOutputCompletionTerminal(_no_join_terminal(
            ast,
            &semantic,
            base_entry,
            upstream_entry,
            Reason::LimitNonConcrete,
            Blocker::ProjectNonConcreteRelationLimit(Arc::clone(limit)),
            diagnostics,
        ));
    }
    let ordering = match ordering {
        ProjectRelationOrderingResult::ProjectNonConcreteRelationOrdering(ordering) => {
            let diagnostics = ordering.diagnostics.clone();
            return stop(
                ast,
                ORDER,
                Reason::OrderNonConcrete,
                Blocker::ProjectNonConcreteRelationOrdering(ordering),
                &diagnostics,
            );
        }
        ProjectRelationOrderingResult::ProjectRelationOrdering(ordering) => {
            if !nested.order.is_empty() {
                return stop(
                    ast,
                    ORDER,
                    Reason::OrderNonConcrete,
                    Blocker::ProjectRelationOrdering(ordering),
                    &[],
                );
            }
            Some(ordering)
        }
        ProjectRelationOrderingResult::None => {
            assert!(
                nested.order.is_empty(),
                "a nested ORDER BY read has its ORDER BY"
            );
            None
        }
    };
    let replay_root = ProjectNoJoinReplayRoot::new(
        ast,
        Arc::clone(&owner),
        base_entry.clone(),
        upstream_entry.clone(),
        Arc::clone(&semantic),
        None,
    );
    let replay = ProjectConcreteNoJoinReplay::new(
        ast,
        ProjectConcreteNoJoinReplay {
            owner: Arc::clone(&owner),
            replay_root,
            base_entry: base_entry.clone(),
            upstream_entry: upstream_entry.clone(),
            semantic_facts: Arc::clone(&semantic),
            input_schema: Arc::clone(&input_schema),
            let_scope: Arc::clone(&let_scope),
            r#where,
            mode,
            aggregate_readiness: aggregate_readiness.clone(),
            base_state,
            window_state,
            window_outputs,
            window_scope,
            clause_dependencies,
            qualify,
            predicate_expressions,
        },
    );
    let schema = Arc::new(crate::_project::model::ProjectRowSchema {
        fields: fields
            .iter()
            .map(|output| (output.output_name.clone(), Arc::clone(&output.field)))
            .collect(),
        is_unknown: false,
    });
    let limit = match limit {
        ProjectRelationLimitResult::ProjectRelationLimit(limit) => Some(limit),
        _ => None,
    };
    _finish_completed_output(
        ast,
        completion,
        &owner,
        base_entry,
        &ProjectFinalOutputRoot::ProjectConcreteNoJoinReplay(replay),
        &fields,
        &schema,
        &_no_join_row_domain(upstream_entry, mode, aggregate_readiness.as_ref()),
        ordering.as_ref(),
        limit.as_ref(),
        &dependencies,
    )
}

/// py: `_project/project_final_outputs.py:7720`
pub fn _joined_consumer(
    ast: &Ast,
    completion: &std::sync::Arc<crate::_project::project_completion::ProjectCompletion>,
    owner: &std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
) -> bool {
    completion.dependencies.iter().any(|dependency| {
        Arc::ptr_eq(&dependency.target, owner)
            && match &dependency.consumer.definition {
                DefinitionOrValuesRelationDefEtcab6652::Definition(Definition::TableDef(id)) => {
                    !ast.get(*id).join_clauses.is_empty()
                }
                DefinitionOrValuesRelationDefEtcab6652::Definition(Definition::QueryDef(id)) => {
                    !ast.get(*id).join_clauses.is_empty()
                }
                _ => false,
            }
    })
}

/// py: `_project/project_final_outputs.py:7738`
pub fn _promoted_scalar_producer(
    ast: &mut Ast,
    predicate_catalog: &Arc<
        crate::_project::project_relationship_predicates::ProjectRelationshipPredicateCatalog,
    >,
    completion: &std::sync::Arc<crate::_project::project_completion::ProjectCompletion>,
    base_entry: &std::sync::Arc<
        crate::_project::project_completion::ProjectExistingEffectiveOutput,
    >,
    upstream: &crate::_project::project_final_outputs::ProjectEffectiveOutputCompletionEntry,
) -> Option<
    crate::py::ProjectCompletedEffectiveOutputOrProjectEffectiveOutputCompletionTerminalEtc1461a2,
> {
    let _frames = pietto_semantic::semantic::expressions::PythonFrames::enter(1); // py: itself
    use crate::_project::aggregate_grouped_clause_facts::ProjectAggregateGroupedClauseReadinessStatus as ReadinessStatus;
    use crate::py::ProjectCompletedEffectiveOutputOrProjectEffectiveOutputCompletionTerminalEtc1461a2 as Finished;
    use crate::py::WindowComputationAnalysisOrAggregateWindowComputationEtc306895 as Analysis;
    use ProjectCompletedOutputSource as Source;
    use ProjectEffectiveOutputCompletionEntry as Upstream;
    let definition = match &base_entry.owner.definition {
        DefinitionOrValuesRelationDefEtcab6652::Definition(Definition::TableDef(id)) => {
            _DerivedRelation::TableDef(*id)
        }
        DefinitionOrValuesRelationDefEtcab6652::Definition(Definition::QueryDef(id)) => {
            _DerivedRelation::QueryDef(*id)
        }
        _ => return None,
    };
    if !derived!(ast, &definition, join_clauses).is_empty() {
        return None;
    }
    let upstream = match upstream {
        Upstream::ProjectExistingEffectiveOutput(_)
        | Upstream::ProjectCompletedEffectiveOutput(_)
        | Upstream::ProjectCompletedSetOutput(_) => upstream.concrete()?,
        _ => return None,
    };
    let lineages = completion.plan.attribution.find_row_lineage(
        &crate::_project::module_attribution::_declaration_identity(&base_entry.owner),
    );
    // An absent or ambiguous lineage is not an evidenced non-concrete lineage.
    if lineages.len() != 1
        || lineages[0].status == crate::_project::model::ProjectRelationRowSchemaStatus::Concrete
    {
        return None;
    }
    let resolution = _semantic_facts(completion, &base_entry.owner)
        .resolution
        .clone()?;
    if base_entry.dependencies.len() != 1
        || !matches!(
            &base_entry.dependencies[0].evidence,
            crate::py::ProjectResolvedModuleRelationReferenceOrProjectRelationBindingOccurrenceEtc16094c::ProjectResolvedModuleRelationReference(item)
                if Arc::ptr_eq(item, &resolution)
        )
        || !Arc::ptr_eq(&base_entry.dependencies[0].target, &upstream.owner())
    {
        return None;
    }
    let replay = match _complete_no_join_output(
        ast,
        predicate_catalog,
        completion,
        &ProjectEffectiveOutputEntry::ProjectExistingEffectiveOutput(Arc::clone(base_entry)),
        &upstream,
        &[],
    ) {
        Finished::ProjectEffectiveOutputCompletionTerminal(terminal) => {
            return _joined_consumer(ast, completion, &base_entry.owner)
                .then_some(Finished::ProjectEffectiveOutputCompletionTerminal(terminal));
        }
        Finished::ProjectCompletedEffectiveOutput(replay) => replay,
    };
    // Hidden and unselected later-stage values count: a scalar-looking select list
    // does not prove the body introduces no window or QUALIFY stage.
    let ProjectFinalOutputRoot::ProjectConcreteNoJoinReplay(root) = &replay.root else {
        return None;
    };
    let qualify = &root.qualify;
    let admitted = |admit: &dyn Fn(&Source) -> bool| {
        !replay.fields.is_empty() && replay.fields.iter().all(|item| admit(&item.source))
    };
    if !root.window_outputs.is_empty() || qualify.kind != ProjectNoJoinQualifyKind::Absent {
        // A completed window or QUALIFY body transports its own window results:
        // admitted only concrete, and only where an authored JOIN consumes this producer.
        if !qualify.concrete()
            || qualify.hidden_attempts.iter().any(|attempt| {
                !matches!(
                    attempt.analysis,
                    Some(
                        Analysis::WindowComputationAnalysis(_)
                            | Analysis::AggregateWindowComputation(_)
                    )
                )
            })
            || !_joined_consumer(ast, completion, &base_entry.owner)
        {
            return None;
        }
        return admitted(&|source| {
            matches!(
                source,
                Source::ProjectNoJoinScalarExpression(_)
                    | Source::ProjectNoJoinGroupedOutput(_)
                    | Source::ProjectModuleWindowOutputFact(_)
                    | Source::ProjectModuleCollectReadFact(_)
                    | Source::ProjectModuleNestedCarryFact(_)
            )
        })
        .then_some(Finished::ProjectCompletedEffectiveOutput(replay));
    }
    if !qualify.selected_windows.is_empty() || !qualify.hidden_attempts.is_empty() {
        return None;
    }
    let fields_admitted = if root.mode == ProjectJoinedAggregationMode::Absent {
        if root.aggregate_readiness.is_some() {
            return None;
        }
        // A Collect read or carried nested field is an ordinary selected value.
        admitted(&|source| {
            matches!(
                source,
                Source::ProjectNoJoinScalarExpression(_)
                    | Source::ProjectModuleCollectReadFact(_)
                    | Source::ProjectModuleNestedCarryFact(_)
            )
        })
    } else {
        // A grouped or global result needs its own concrete readiness and an authored
        // JOIN that consumes this producer.
        if root
            .aggregate_readiness
            .as_ref()
            .is_none_or(|readiness| readiness.status != ReadinessStatus::Concrete)
            || !_joined_consumer(ast, completion, &base_entry.owner)
        {
            return None;
        }
        admitted(&|source| matches!(source, Source::ProjectNoJoinGroupedOutput(_)))
    };
    fields_admitted.then_some(Finished::ProjectCompletedEffectiveOutput(replay))
}

/// The joined row filter of a joined QUALIFY result: its terminal entry and joined
/// semantics (`result.window_stage.input_aggregation.input_filter`).
fn _result_filter(
    result: &crate::_project::project_joined_qualify::ProjectJoinedQualifyResult,
) -> (
    Arc<crate::_project::project_completion::ProjectEffectiveOutputTerminal>,
    Arc<crate::_project::project_joined_row_semantics::ProjectConcreteJoinedRowSemantics>,
) {
    use crate::_project::project_joined_aggregation::ProjectJoinedAggregationResult as Aggregation;
    use crate::_project::project_joined_qualify::ProjectJoinedQualifyResult as Qualify;
    use crate::_project::project_joined_row_filter::ProjectJoinedRowFilterResult as Filter;
    let aggregation = match result {
        Qualify::ProjectConcreteJoinedQualify(result) => {
            Aggregation::ProjectConcreteJoinedAggregation(Arc::clone(
                &result.window_stage.input_aggregation,
            ))
        }
        Qualify::ProjectNonConcreteJoinedQualify(result) => {
            _stage_aggregation(&result.window_stage)
        }
    };
    match aggregation {
        Aggregation::ProjectConcreteJoinedAggregation(aggregation) => (
            Arc::clone(&aggregation.input_filter.entry),
            Arc::clone(&aggregation.input_filter.joined_semantics),
        ),
        Aggregation::ProjectNonConcreteJoinedAggregation(aggregation) => {
            match &aggregation.input_filter {
                Filter::ProjectConcreteJoinedRowFilter(filter) => (
                    Arc::clone(&filter.entry),
                    Arc::clone(&filter.joined_semantics),
                ),
                Filter::ProjectNonConcreteJoinedRowFilter(filter) => (
                    Arc::clone(&filter.entry),
                    Arc::clone(&filter.joined_semantics),
                ),
            }
        }
    }
}

/// py: `_project/project_final_outputs.py:7870`
pub fn _joined_result_owner(
    result: &crate::_project::project_joined_qualify::ProjectJoinedQualifyResult,
) -> std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence> {
    Arc::clone(&_result_filter(result).0.owner)
}

/// py: `_project/project_final_outputs.py:7876`
///
/// A joined row source is always a current one in this crate's types.
pub fn _current_region_for_result(
    result: &crate::_project::project_joined_qualify::ProjectJoinedQualifyResult,
) -> Option<std::sync::Arc<crate::_project::project_current_joins::ProjectCurrentJoinRegion>> {
    Some(Arc::clone(&_result_filter(result).1.row_source().region))
}

/// py: `_project/project_final_outputs.py:7885`
pub fn _validate_current_terminal(
    terminal: &std::sync::Arc<
        crate::_project::project_final_outputs::ProjectEffectiveOutputCompletionTerminal,
    >,
) {
    use crate::_project::project_joined_qualify::ProjectJoinedQualifyResult as Qualify;
    use ProjectCompletionBlocker as Blocker;
    use ProjectEffectiveOutputCompletionTerminalReason as Reason;
    let region = terminal
        .current_region
        .as_ref()
        .expect("ValueError: Current terminal requires exact local JOIN authority.");
    assert!(
        Arc::ptr_eq(&region.ledger.owner, &terminal.owner)
            && matches!(&terminal.base_entry,
                crate::_project::project_completion::ProjectEffectiveOutputEntry::ProjectEffectiveOutputTerminal(base)
                    if base.cycle_blocker.is_none())
            && terminal.replay_root.is_none()
            && terminal.upstream_entry.is_none(),
        "ValueError: Current terminal requires exact local JOIN authority."
    );
    match &terminal.joined_qualify {
        None => {
            let Blocker::ProjectNonConcreteJoinedRowSemantics(blocker) = &terminal.blocker else {
                panic!("ValueError: Current readiness terminal requires its exact blocker.");
            };
            assert!(
                terminal.reason == Reason::CurrentJoinTailNonConcrete,
                "ValueError: Current readiness terminal requires its exact blocker."
            );
            let environment = match &blocker.namespaces {
                crate::_project::project_scalar_namespaces::ProjectJoinedLetNamespaceResult::ProjectConcreteJoinedLetNamespaces(namespaces) => &namespaces.binding_environment,
                crate::_project::project_scalar_namespaces::ProjectJoinedLetNamespaceResult::ProjectNonConcreteJoinedLetNamespaces(namespaces) => &namespaces.binding_environment,
            };
            assert!(
                Arc::ptr_eq(&environment.row_source.region, region),
                "ValueError: Current readiness blocker lost exact JOIN membership."
            );
        }
        Some(result) => {
            assert!(
                _current_region_for_result(result).is_some_and(|found| Arc::ptr_eq(&found, region)),
                "ValueError: Current terminal cannot substitute an alternate tail root."
            );
            if terminal.reason == Reason::JoinedQualifyNonConcrete {
                assert!(
                    matches!((result, &terminal.blocker), (
                        Qualify::ProjectNonConcreteJoinedQualify(result),
                        Blocker::ProjectNonConcreteJoinedQualify(blocker),
                    ) if Arc::ptr_eq(result, blocker)),
                    "ValueError: Current terminal must retain its exact QUALIFY blocker."
                );
            } else {
                assert!(
                    matches!(result, Qualify::ProjectConcreteJoinedQualify(_))
                        && matches!(
                            terminal.reason,
                            Reason::DistinctNonConcrete
                                | Reason::ProjectionNonConcrete
                                | Reason::OrderNonConcrete
                                | Reason::LimitNonConcrete
                        ),
                    "ValueError: Current terminal requires concrete tail evidence for finalization."
                );
            }
        }
    }
}

/// py: `_project/project_final_outputs.py:7935`. Each current region's owner (by `id`) with
/// its region, readiness and, for a concrete readiness, its one local tail result.
///
/// A binding's adapter is checked by its own `validate()`; the field-graft replay is not
/// repeated: the adapter's only constructor built its fields from the same entry.
pub fn _validate_current_inventory(
    overlay: &crate::_project::project_final_outputs::ProjectEffectiveOutputCompletion,
) -> IndexMap<
    usize,
    (
        Arc<crate::_project::project_current_joins::ProjectCurrentJoinRegion>,
        crate::py::ProjectConcreteJoinedRowSemanticsOrProjectNonConcreteJoinedRowSemanticsEtc7d2e43,
        Option<crate::_project::project_joined_qualify::ProjectJoinedQualifyResult>,
    ),
> {
    use crate::_project::project_current_join_inputs::{
        ProjectCurrentInputAuthority, materialized_input,
    };
    use crate::py::ProjectConcreteJoinedRowSemanticsOrProjectNonConcreteJoinedRowSemanticsEtc7d2e43 as Readiness;
    use crate::py::ProjectCurrentMaterializedInputOrProjectCurrentJoinRegion as Event;
    use crate::py::ProjectJoinConditionSetOrProjectJoinConditionCompletion as Operative;
    let id = |owner: &Arc<ProjectDeclarationOccurrence>| Arc::as_ptr(owner) as usize;
    let in_schedule_order = |owners: Vec<Arc<ProjectDeclarationOccurrence>>| {
        let expected: Vec<_> = overlay
            .schedule
            .iter()
            .filter(|owner| owners.iter().any(|item| Arc::ptr_eq(owner, item)))
            .collect();
        owners.len() == expected.len()
            && owners.iter().zip(expected).all(|(a, b)| Arc::ptr_eq(a, b))
    };
    let Some(historical) = &overlay.condition_authority else {
        assert!(
            overlay.current_regions.is_empty()
                && overlay.current_readiness.is_empty()
                && overlay.current_tails.is_empty()
                && overlay.input_scopes.is_empty()
                && overlay.allocation_events.is_empty()
                && overlay.operative_conditions.is_none(),
            "ValueError: Current completion requires its exact condition authority."
        );
        return IndexMap::new();
    };
    assert!(
        Arc::ptr_eq(
            &historical.uses,
            &overlay.base.verification.root.join_regions.uses
        ),
        "ValueError: Current completion roots must share exact historical authority."
    );
    let operative = match &overlay.operative_conditions {
        Some(Operative::ProjectJoinConditionSet(set)) if Arc::ptr_eq(set, historical) => {
            &set.entries
        }
        Some(Operative::ProjectJoinConditionCompletion(set))
            if Arc::ptr_eq(&set.historical, historical) =>
        {
            &set.entries
        }
        _ => panic!("ValueError: Current completion requires its exact operative condition tuple."),
    };
    assert!(
        in_schedule_order(
            overlay
                .input_scopes
                .iter()
                .map(|scope| Arc::clone(&scope.ledger.owner))
                .collect()
        ),
        "ValueError: Current input scopes require unique scheduled owner order."
    );
    let entries: IndexMap<usize, &ProjectEffectiveOutputCompletionEntry> = overlay
        .entries
        .iter()
        .map(|entry| (id(&entry.owner()), entry))
        .collect();
    let mut prefix: Vec<ProjectEffectiveOutputCompletionEntry> = overlay
        .base
        .topology
        .blocked_owners
        .iter()
        .map(|owner| entries[&id(owner)].clone())
        .collect();
    for owner in &overlay.schedule {
        if let Some(scope) = overlay
            .input_scopes
            .iter()
            .find(|scope| Arc::ptr_eq(&scope.ledger.owner, owner))
        {
            assert!(
                Arc::ptr_eq(&scope.completion, &overlay.base)
                    && Arc::ptr_eq(&scope.uses, &historical.uses)
                    && _same_objects(&scope.available_entries, &prefix),
                "ValueError: Current input scope must retain the exact available prefix."
            );
            scope.__post_init__();
            for binding in &scope.bindings {
                if let Some(ProjectCurrentInputAuthority::ProjectEffectiveJoinInputAuthority(
                    authority,
                )) = &binding.authority
                {
                    authority.validate();
                }
            }
        }
        prefix.push(entries[&id(owner)].clone());
    }
    for condition in operative {
        let Some(inputs) = &condition.inputs else {
            continue;
        };
        assert!(
            overlay
                .input_scopes
                .iter()
                .any(|scope| Arc::ptr_eq(&inputs.scope, scope)),
            "ValueError: Operative condition lost its exact retained input scope."
        );
        let position = condition.r#use.identity.join_position;
        let expected: Vec<_> = operative
            .iter()
            .filter(|item| {
                Arc::ptr_eq(&item.ledger, &condition.ledger)
                    && item.r#use.identity.join_position < position
            })
            .collect();
        assert!(
            inputs.prefix.len() == expected.len()
                && inputs
                    .prefix
                    .iter()
                    .zip(expected)
                    .all(|(a, b)| Arc::ptr_eq(a, b)),
            "ValueError: Operative condition cannot substitute an alternate prefix."
        );
    }
    let event_regions: Vec<_> = overlay
        .allocation_events
        .iter()
        .filter_map(|event| match event {
            Event::ProjectCurrentJoinRegion(region) => Some(region),
            Event::ProjectCurrentMaterializedInput(_) => None,
        })
        .collect();
    assert!(
        event_regions.len() == overlay.current_regions.len()
            && event_regions
                .iter()
                .zip(&overlay.current_regions)
                .all(|(a, b)| Arc::ptr_eq(a, b))
            && overlay.current_regions.len() == overlay.current_readiness.len(),
        "ValueError: Current allocation ledger must retain every exact region once."
    );
    let mut allocation = &overlay
        .base
        .verification
        .root
        .join_regions
        .ending_allocation;
    let mut materialized: Vec<
        &Arc<crate::_project::project_current_join_inputs::ProjectCurrentMaterializedInput>,
    > = Vec::new();
    for event in &overlay.allocation_events {
        let (starting, ending) = match event {
            Event::ProjectCurrentJoinRegion(region) => {
                (&region.starting_allocation, &region.ending_allocation)
            }
            Event::ProjectCurrentMaterializedInput(input) => {
                (&input.starting_allocation, &input.ending_allocation)
            }
        };
        assert!(
            Arc::ptr_eq(starting, allocation),
            "ValueError: Current allocations require exact contiguous construction roots."
        );
        allocation = ending;
        if let Event::ProjectCurrentMaterializedInput(input) = event {
            assert!(
                !materialized
                    .iter()
                    .any(|item| item.authority.entry() == input.authority.entry()),
                "ValueError: One current producer cannot have competing materializations."
            );
            materialized.push(input);
        }
    }
    let is_item = |output: &crate::_project::project_ir_relational_properties::ProjectIRRelationalRowOutput,
                   item: &Arc<crate::_project::project_current_join_inputs::ProjectCurrentMaterializedInput>| {
        materialized_input(output).is_some_and(|found| Arc::ptr_eq(&found, item))
    };
    for item in &materialized {
        let consumed = overlay.current_regions.iter().any(|region| {
            region
                .input_properties
                .iter()
                .any(|properties| is_item(&properties.output, item))
        }) || materialized.iter().any(|other| {
            other
                .incoming
                .as_ref()
                .is_some_and(|incoming| is_item(&incoming.output, item))
                || other
                    .set_inputs
                    .iter()
                    .any(|parent| is_item(&parent.output, item))
        });
        assert!(
            consumed,
            "ValueError: Current input materialization requires an exact consumer."
        );
    }
    assert!(
        in_schedule_order(
            overlay
                .current_regions
                .iter()
                .map(|region| Arc::clone(&region.ledger.owner))
                .collect()
        ),
        "ValueError: Current JOIN regions must retain complete scheduled order."
    );
    let mut results = IndexMap::new();
    let mut tails = overlay.current_tails.iter();
    for (region, readiness) in overlay
        .current_regions
        .iter()
        .zip(&overlay.current_readiness)
    {
        assert!(
            Arc::ptr_eq(&region.conditions, historical)
                && region.input_scope.as_ref().is_some_and(|scope| {
                    overlay
                        .input_scopes
                        .iter()
                        .any(|item| Arc::ptr_eq(item, scope))
                }),
            "ValueError: Current JOIN region lost exact condition/input authority."
        );
        let selected: Vec<_> = operative
            .iter()
            .filter(|item| Arc::ptr_eq(&item.ledger, &region.ledger))
            .collect();
        assert!(
            region.operative.len() == selected.len()
                && region
                    .operative
                    .iter()
                    .zip(selected)
                    .all(|(a, b)| Arc::ptr_eq(a, b)),
            "ValueError: Current JOIN cannot consume stale condition readiness."
        );
        let source = match readiness {
            Readiness::ProjectConcreteJoinedRowSemantics(item) => {
                &item.namespaces.binding_environment.row_source
            }
            Readiness::ProjectNonConcreteJoinedRowSemantics(item) => match &item.namespaces {
                crate::_project::project_scalar_namespaces::ProjectJoinedLetNamespaceResult::ProjectConcreteJoinedLetNamespaces(item) => &item.binding_environment.row_source,
                crate::_project::project_scalar_namespaces::ProjectJoinedLetNamespaceResult::ProjectNonConcreteJoinedLetNamespaces(item) => &item.binding_environment.row_source,
            },
        };
        assert!(
            Arc::ptr_eq(&source.region, region)
                && Arc::ptr_eq(&source.base_verification, &overlay.base.verification),
            "ValueError: Current readiness must retain its exact input region."
        );
        let mut result = None;
        if let Readiness::ProjectConcreteJoinedRowSemantics(readiness) = readiness {
            let tail = tails
                .next()
                .filter(|tail| tail.results.len() == 1)
                .expect("ValueError: Current completion requires each exact local tail once.");
            let filters = &tail.window_set.aggregation_set.filter_set;
            assert!(
                Arc::ptr_eq(&filters.completion, &overlay.base)
                    && filters
                        .current_semantics
                        .as_ref()
                        .is_some_and(|semantics| Arc::ptr_eq(semantics, readiness)),
                "ValueError: Current tail cannot use foreign owner-local readiness."
            );
            result = Some(tail.results[0].clone());
        }
        results.insert(
            id(&region.ledger.owner),
            (Arc::clone(region), readiness.clone(), result),
        );
    }
    assert!(
        tails.next().is_none(),
        "ValueError: Current completion cannot retain an unrelated tail."
    );
    results
}

/// py: `_project/project_final_outputs.py:8134`
///
/// Transient work state inside the existing completion schedule. `operative` is keyed by
/// `id(use)`; `providers`/`materialized` by the entry (identity hash).
#[derive(Clone)]
pub struct _CurrentJoinBuild {
    pub completion: std::sync::Arc<crate::_project::project_completion::ProjectCompletion>,
    pub conditions:
        std::sync::Arc<crate::_project::project_join_conditions::ProjectJoinConditionSet>,
    pub allocation:
        std::sync::Arc<crate::_project::project_ir_construction::ProjectIRAllocationState>,
    pub providers: indexmap::IndexMap<
        ProjectConcreteEffectiveOutputEntry,
        std::sync::Arc<crate::_project::project_final_outputs::ProjectEffectiveJoinInputAuthority>,
    >,
    pub materialized: indexmap::IndexMap<
        ProjectConcreteEffectiveOutputEntry,
        (
            Arc<crate::_project::project_current_join_inputs::ProjectCurrentMaterializedInput>,
            Arc<crate::_project::project_ir_relational_properties::ProjectIROutputRelationalProperties>,
        ),
    >,
    pub operative: indexmap::IndexMap<
        usize,
        std::sync::Arc<crate::_project::project_join_conditions::ProjectJoinCondition>,
    >,
    pub scopes: Vec<
        std::sync::Arc<crate::_project::project_current_join_inputs::ProjectCurrentJoinInputScope>,
    >,
    pub events: Vec<crate::py::ProjectCurrentMaterializedInputOrProjectCurrentJoinRegion>,
    pub regions:
        Vec<std::sync::Arc<crate::_project::project_current_joins::ProjectCurrentJoinRegion>>,
    pub readiness: Vec<
        crate::py::ProjectConcreteJoinedRowSemanticsOrProjectNonConcreteJoinedRowSemanticsEtc7d2e43,
    >,
    pub tails:
        Vec<std::sync::Arc<crate::_project::project_joined_qualify::ProjectJoinedQualifySet>>,
}
impl _CurrentJoinBuild {
    /// py: line 8157 (`__post_init__`)
    pub fn new(
        completion: Arc<crate::_project::project_completion::ProjectCompletion>,
        conditions: Arc<crate::_project::project_join_conditions::ProjectJoinConditionSet>,
    ) -> Self {
        let roots = &completion.verification.root.join_regions;
        assert!(
            Arc::ptr_eq(&conditions.uses, &roots.uses),
            "ValueError: Current JOIN work requires exact completion/condition roots."
        );
        let allocation = Arc::clone(&roots.ending_allocation);
        let operative = conditions
            .entries
            .iter()
            .map(|item| (Arc::as_ptr(&item.r#use) as usize, Arc::clone(item)))
            .collect();
        Self {
            completion,
            conditions,
            allocation,
            providers: IndexMap::new(),
            materialized: IndexMap::new(),
            operative,
            scopes: Vec::new(),
            events: Vec::new(),
            regions: Vec::new(),
            readiness: Vec::new(),
            tails: Vec::new(),
        }
    }
    /// py: line 8170
    pub fn provider(
        &mut self,
        entry: &crate::_project::project_final_outputs::ProjectConcreteEffectiveOutputEntry,
    ) -> std::sync::Arc<crate::_project::project_final_outputs::ProjectEffectiveJoinInputAuthority>
    {
        let completion = &self.completion;
        Arc::clone(self.providers.entry(entry.clone()).or_insert_with(|| {
            ProjectEffectiveJoinInputAuthority::new(Arc::clone(completion), entry.clone())
        }))
    }
    /// py: line 8180
    pub fn materialize(
        &mut self,
        ast: &Ast,
        authority: &std::sync::Arc<
            crate::_project::project_final_outputs::ProjectEffectiveJoinInputAuthority,
        >,
    ) -> std::sync::Arc<
        crate::_project::project_ir_relational_properties::ProjectIROutputRelationalProperties,
    > {
        use crate::_project::project_current_join_inputs::{
            ProjectCurrentInputAuthority, ProjectCurrentMaterializedInput,
        };
        use ProjectConcreteEffectiveOutputEntry as Entry;
        if let Some(historical) = &authority.historical_properties {
            return Arc::clone(historical);
        }
        if let Some((result, properties)) = self.materialized.get(&authority.entry) {
            assert!(
                result.has_properties(properties)
                    && matches!(&result.authority,
                    ProjectCurrentInputAuthority::ProjectEffectiveJoinInputAuthority(item)
                        if Arc::ptr_eq(item, authority)),
                "ValueError: Current materialization cannot replace its exact producer."
            );
            return Arc::clone(properties);
        }
        let (set_inputs, incoming) = match &authority.entry {
            Entry::ProjectCompletedSetOutput(entry) => (
                entry
                    .root
                    .uses
                    .iter()
                    .map(|operand| self.materialize(ast, &operand.authority))
                    .collect(),
                None,
            ),
            Entry::ProjectCompletedEffectiveOutput(entry) => match &entry.root {
                ProjectFinalOutputRoot::ProjectConcreteNoJoinReplay(root) => {
                    let provider = self.provider(&root.upstream_entry);
                    (Vec::new(), Some(self.materialize(ast, &provider)))
                }
                ProjectFinalOutputRoot::ProjectConcreteJoinedQualify(_) => (Vec::new(), None),
            },
            Entry::ProjectCompletedValuesOutput(_) => (Vec::new(), None),
            Entry::ProjectExistingEffectiveOutput(_) => {
                panic!("TypeError: Materialization requires a completed producer.")
            }
        };
        let (result, properties) = ProjectCurrentMaterializedInput::new(
            ast,
            ProjectCurrentInputAuthority::ProjectEffectiveJoinInputAuthority(Arc::clone(authority)),
            Arc::clone(&self.allocation),
            incoming,
            set_inputs,
        );
        self.materialized.insert(
            authority.entry.clone(),
            (Arc::clone(&result), Arc::clone(&properties)),
        );
        self.events.push(
            crate::py::ProjectCurrentMaterializedInputOrProjectCurrentJoinRegion::ProjectCurrentMaterializedInput(
                Arc::clone(&result),
            ),
        );
        self.allocation = Arc::clone(&result.ending_allocation);
        properties
    }
    /// py: line 8224
    pub fn attempt(
        &mut self,
        ast: &mut Ast,
        base_entry: &std::sync::Arc<
            crate::_project::project_completion::ProjectEffectiveOutputTerminal,
        >,
        available: &[crate::_project::project_final_outputs::ProjectEffectiveOutputCompletionEntry],
    ) -> Result<
        Option<crate::_project::project_final_outputs::ProjectEffectiveOutputCompletionEntry>,
        pyvalue::PyError,
    > {
        let _frames = pietto_semantic::semantic::expressions::PythonFrames::enter(1); // py: itself
        use crate::_project::project_current_join_inputs::{
            ProjectCurrentBindingInput, ProjectCurrentInputAuthority, ProjectCurrentInputBlocker,
            ProjectCurrentJoinInputFailure, ProjectCurrentJoinInputScope,
            ProjectCurrentPreMatchInputs,
        };
        use crate::_project::project_joined_row_semantics::ProjectJoinedRowSemanticsResult as Semantics;
        use crate::py::ProjectCompletedEffectiveOutputOrProjectEffectiveOutputCompletionTerminalEtc1461a2 as Finished;
        use crate::py::ProjectResolvedModuleRelationReferenceOrProjectRelationBindingOccurrenceEtc16094c as Evidence;
        use ProjectEffectiveOutputCompletionTerminalReason as Reason;
        use pietto_ast::ast_nodes::AuthoredJoinKind as Kind;
        let base =
            ProjectEffectiveOutputEntry::ProjectEffectiveOutputTerminal(Arc::clone(base_entry));
        let terminal = |terminal: Arc<ProjectEffectiveOutputCompletionTerminal>| {
            Some(
                ProjectEffectiveOutputCompletionEntry::ProjectEffectiveOutputCompletionTerminal(
                    terminal,
                ),
            )
        };
        let ledgers: Vec<_> = self
            .conditions
            .uses
            .ledgers
            .iter()
            .filter(|ledger| Arc::ptr_eq(&ledger.owner, &base_entry.owner))
            .collect();
        let [ledger] = ledgers[..] else {
            return Ok(None);
        };
        let ledger = Arc::clone(ledger);
        let predicates: Vec<_> = self
            .conditions
            .entries
            .iter()
            .filter(|item| Arc::ptr_eq(&item.ledger, &ledger))
            .cloned()
            .collect();
        let by_owner = |owner: &Arc<ProjectDeclarationOccurrence>| {
            available
                .iter()
                .rev()
                .find(|entry| Arc::ptr_eq(&entry.owner(), owner))
        };
        let changed_input = base_entry.dependencies.iter().any(|dependency| {
            let base = &self.completion.find_owner(&dependency.target)[0];
            !by_owner(&dependency.target).is_some_and(|entry| entry.is_base(base))
        });
        if !changed_input
            && !predicates.iter().any(|item| {
                ast.get(item.r#use.clause).on_clause.is_some()
                    || matches!(
                        item.r#use.kind(ast),
                        Kind::Cross | Kind::Right | Kind::Full | Kind::Semi | Kind::Anti
                    )
            })
        {
            return Ok(None);
        }
        let mut bindings = Vec::new();
        for binding in &ledger.bindings {
            let dependencies: Vec<_> = base_entry
                .dependencies
                .iter()
                .filter(|item| {
                    matches!(&item.evidence,
                        Evidence::ProjectRelationBindingOccurrence(evidence) if Arc::ptr_eq(evidence, binding))
                })
                .collect();
            let input = match dependencies[..] {
                [dependency] => {
                    let source = by_owner(&dependency.target).expect(
                        "ValueError: Scheduled current input lost its exact earlier producer.",
                    );
                    match source.concrete() {
                        Some(concrete) => ProjectCurrentBindingInput {
                            binding: Arc::clone(binding),
                            dependency: Some(Arc::clone(dependency)),
                            authority: Some(
                                ProjectCurrentInputAuthority::ProjectEffectiveJoinInputAuthority(
                                    self.provider(&concrete),
                                ),
                            ),
                            blocker: None,
                        },
                        None => ProjectCurrentBindingInput {
                            binding: Arc::clone(binding),
                            dependency: Some(Arc::clone(dependency)),
                            authority: None,
                            blocker: Some(ProjectCurrentInputBlocker::Entry(source.clone())),
                        },
                    }
                }
                _ => ProjectCurrentBindingInput {
                    binding: Arc::clone(binding),
                    dependency: None,
                    authority: None,
                    blocker: Some(ProjectCurrentInputBlocker::Binding(Arc::clone(binding))),
                },
            };
            input.__post_init__();
            bindings.push(Arc::new(input));
        }
        let scope = ProjectCurrentJoinInputScope {
            completion: Arc::clone(&self.completion),
            uses: Arc::clone(&self.conditions.uses),
            ledger: Arc::clone(&ledger),
            available_entries: available.to_vec(),
            bindings: bindings.clone(),
        };
        scope.__post_init__();
        let scope = Arc::new(scope);
        let mut rebuilt: Vec<Arc<crate::_project::project_join_conditions::ProjectJoinCondition>> =
            Vec::new();
        for old in &predicates {
            let inputs = Arc::new(ProjectCurrentPreMatchInputs::new(
                ast,
                Arc::clone(&scope),
                Arc::clone(&old.r#use),
                rebuilt.clone(),
                Vec::new(),
            ));
            let current = crate::_project::project_join_conditions::rebuild_project_join_condition(
                ast, old, &inputs,
            );
            self.operative
                .insert(Arc::as_ptr(&old.r#use) as usize, Arc::clone(&current));
            rebuilt.push(current);
        }
        let changed = rebuilt
            .iter()
            .zip(&predicates)
            .any(|(current, old)| !Arc::ptr_eq(current, old));
        let unavailable = bindings.iter().any(|item| {
            item.authority.is_none()
                || item.binding.state
                    == crate::_project::project_relationship_uses::ProjectJoinUseState::Ambiguous
        });
        let supported = !rebuilt.is_empty()
            && rebuilt.iter().all(|item| {
                let mode = item.mode.as_str();
                let classic = matches!(mode, "M1" | "M2" | "M3" | "M4");
                item.ready
                    && match item.r#use.kind(ast) {
                        Kind::Inner | Kind::Left => classic,
                        Kind::Cross => mode == "M5",
                        Kind::Right | Kind::Full | Kind::Semi | Kind::Anti => classic,
                        #[allow(unreachable_patterns)]
                        _ => false,
                    }
            });
        let failures: Vec<_> = rebuilt.iter().filter(|item| !item.ready).cloned().collect();
        if changed || unavailable || supported || !failures.is_empty() {
            self.scopes.push(Arc::clone(&scope));
        }
        if unavailable {
            return Ok(terminal(_terminal(
                &base,
                Reason::CurrentJoinInputNonConcrete,
                ProjectCompletionBlocker::ProjectCurrentJoinInputFailure(Arc::new(
                    ProjectCurrentJoinInputFailure::new(Arc::clone(&scope)),
                )),
                _semantic_facts(&self.completion, &base_entry.owner)
                    .helper_diagnostics
                    .clone(),
                None,
                None,
                None,
                None,
                Some(&scope),
            )));
        }
        if !failures.is_empty() {
            let facts = _semantic_facts(&self.completion, &base_entry.owner);
            let mut typed_ons: Vec<SourceLocation> = Vec::new();
            for (position, condition) in rebuilt.iter().enumerate() {
                let clause = ast.get(condition.r#use.clause);
                let environment = &condition.environment;
                let Some(on_clause) = clause.on_clause else {
                    continue;
                };
                if !clause.uses_named_input
                    || condition.mode != "M3"
                    || condition.value_type.is_none()
                    || rebuilt[..position].iter().any(|prior| !prior.ready)
                    || !environment.blocked_bindings.is_empty()
                    || !matches!(&environment.source_candidates[..],
                        [candidate] if Arc::ptr_eq(candidate, &ledger.bindings[0]))
                    || condition
                        .references
                        .iter()
                        .any(|reference| reference.target.is_none())
                {
                    continue;
                }
                let predicate = &environment.predicate_expression;
                let prior: Vec<&Arc<Diagnostic>> = predicate
                    .iter()
                    .flat_map(|predicate| &predicate.diagnostics)
                    .chain(
                        environment
                            .existence_values
                            .iter()
                            .flat_map(|value| &value.diagnostics),
                    )
                    .collect();
                // Exact rejected calls own this ON error; no successful admission follows.
                if !predicate
                    .as_ref()
                    .is_some_and(|predicate| !predicate.failed_calls.is_empty())
                    && !condition.diagnostics.iter().any(|diagnostic| {
                        diagnostic.severity == Severity::Error
                            && diagnostic.code != "PIE-S2335"
                            && !prior.iter().any(|item| Arc::ptr_eq(item, diagnostic))
                    })
                {
                    continue;
                }
                let span = &ast.get(on_clause).span;
                let location = SourceLocation::new(
                    span.path.as_deref().cloned(),
                    span.line.into(),
                    span.column.into(),
                    Some(span.end_line.into()),
                    Some(span.end_column.into()),
                );
                if !typed_ons.contains(&location) {
                    typed_ons.push(location);
                }
            }
            // Retire only this owner's canonical ON gates, preserving all causes.
            let definition = match _derived_definition(&facts.owner) {
                _DerivedRelation::TableDef(id) => Definition::TableDef(id),
                _DerivedRelation::QueryDef(id) => Definition::QueryDef(id),
            };
            let retired: Vec<_> = pietto_semantic::_flat_relational_admission::syntax_diagnostics(
                ast, definition, true, false,
            )
            .into_iter()
            .filter(|diagnostic| typed_ons.contains(&diagnostic.location))
            .collect();
            let diagnostics = facts
                .helper_diagnostics
                .iter()
                .filter(|diagnostic| !retired.contains(diagnostic))
                .cloned()
                .collect();
            return Ok(terminal(_terminal(
                &base,
                Reason::CurrentJoinConditionNonConcrete,
                ProjectCompletionBlocker::JoinConditions(failures),
                diagnostics,
                None,
                None,
                None,
                None,
                Some(&scope),
            )));
        }
        if !supported {
            return Ok(Some(
                ProjectEffectiveOutputCompletionEntry::ProjectEffectiveOutputTerminal(Arc::clone(
                    base_entry,
                )),
            ));
        }
        let mut properties = Vec::new();
        let mut completed = false;
        for item in &bindings {
            let Some(ProjectCurrentInputAuthority::ProjectEffectiveJoinInputAuthority(authority)) =
                &item.authority
            else {
                panic!("TypeError: Current input requires its exact effective-output adapter.");
            };
            completed = completed || authority.historical_properties.is_none();
            properties.push(self.materialize(ast, authority));
        }
        let mut rebuilt = rebuilt;
        if completed {
            // An `on` matches a completed input's keys once it is
            // materialized (PL.61 (1)): analyze the conditions again over them.
            let mut materialized: Vec<
                Arc<crate::_project::project_join_conditions::ProjectJoinCondition>,
            > = Vec::new();
            for old in &predicates {
                let inputs = Arc::new(ProjectCurrentPreMatchInputs::new(
                    ast,
                    Arc::clone(&scope),
                    Arc::clone(&old.r#use),
                    materialized.clone(),
                    properties.clone(),
                ));
                let current =
                    crate::_project::project_join_conditions::rebuild_project_join_condition(
                        ast, old, &inputs,
                    );
                materialized.push(Arc::clone(&current));
                self.operative
                    .insert(Arc::as_ptr(&old.r#use) as usize, current);
            }
            rebuilt = materialized;
        }
        let region = crate::_project::project_current_joins::ProjectCurrentJoinRegion::new(
            ast,
            Arc::clone(&self.conditions),
            Arc::clone(&ledger),
            Arc::clone(&self.allocation),
            Some(Arc::clone(&scope)),
            properties,
            rebuilt,
        );
        self.events.push(
            crate::py::ProjectCurrentMaterializedInputOrProjectCurrentJoinRegion::ProjectCurrentJoinRegion(
                Arc::clone(&region),
            ),
        );
        self.regions.push(Arc::clone(&region));
        self.allocation = Arc::clone(&region.ending_allocation);
        let row_source = Arc::new(
            crate::_project::project_query_block::ProjectCurrentJoinedRowSource::new(
                Arc::clone(&self.completion.verification),
                Arc::clone(&region),
            ),
        );
        let block = crate::_project::project_query_block::ProjectConcreteQueryBlock::new(
            crate::_project::module_carrier::ProjectCompilationMode::ExplicitModules,
            Arc::new(crate::_project::project_query_block::ProjectQueryBlockOwnerBridge::new(
                ast,
                Arc::clone(&base_entry.owner),
            )),
            crate::_project::project_query_block::ProjectQueryBlockRowSource::ProjectCurrentJoinedRowSource(row_source),
        );
        let readiness = match crate::_project::project_completion::build_project_joined_completion(
            ast,
            &crate::_project::project_query_block::ProjectQueryBlockConstructionResult::ProjectConcreteQueryBlock(Arc::new(block)),
            &self.completion.plan.attribution,
        )? {
            crate::_project::project_completion::ProjectJoinedCompletionReadiness::ProjectJoinedRowSemanticsResult(result) => result,
            crate::_project::project_completion::ProjectJoinedCompletionReadiness::ProjectNonConcreteQueryBlock(_) => {
                return Err(crate::_project::model::type_error("Current row source lost its exact semantic result."))
            }
        };
        use crate::py::ProjectConcreteJoinedRowSemanticsOrProjectNonConcreteJoinedRowSemanticsEtc7d2e43 as Readiness;
        let readiness = match readiness {
            Semantics::ProjectNonConcreteJoinedRowSemantics(readiness) => {
                self.readiness
                    .push(Readiness::ProjectNonConcreteJoinedRowSemantics(Arc::clone(
                        &readiness,
                    )));
                let twin = _let_twin_output(ast, &self.completion, base_entry, &readiness)?;
                return Ok(terminal(_terminal_twin(
                    &base,
                    Reason::CurrentJoinTailNonConcrete,
                    ProjectCompletionBlocker::ProjectNonConcreteJoinedRowSemantics(readiness),
                    Vec::new(),
                    None,
                    None,
                    None,
                    Some(&region),
                    None,
                    twin,
                )));
            }
            Semantics::ProjectConcreteJoinedRowSemantics(readiness) => {
                self.readiness
                    .push(Readiness::ProjectConcreteJoinedRowSemantics(Arc::clone(
                        &readiness,
                    )));
                readiness
            }
        };
        let row_filter =
            crate::_project::project_joined_row_filter::build_project_joined_row_filter(
                ast,
                &self.completion,
                base_entry,
                Some(&readiness),
            );
        let filters = crate::_project::project_joined_row_filter::ProjectJoinedRowFilterSet::new(
            Arc::clone(&self.completion),
            vec![row_filter],
            Some(readiness),
        );
        let tail =
            crate::_project::project_joined_qualify::build_project_joined_tail(ast, &filters)?;
        self.tails.push(Arc::clone(&tail));
        Ok(Some(
            match _complete_joined_output(ast, &self.completion, base_entry, &tail.results[0])? {
                Finished::ProjectCompletedEffectiveOutput(output) => {
                    ProjectEffectiveOutputCompletionEntry::ProjectCompletedEffectiveOutput(output)
                }
                Finished::ProjectEffectiveOutputCompletionTerminal(output) => {
                    ProjectEffectiveOutputCompletionEntry::ProjectEffectiveOutputCompletionTerminal(
                        output,
                    )
                }
            },
        ))
    }
    /// py: line 8495. Adopt only a completed output; any other attempt leaves no trace.
    pub fn attempt_optional(
        &mut self,
        ast: &mut Ast,
        base_entry: &std::sync::Arc<
            crate::_project::project_completion::ProjectEffectiveOutputTerminal,
        >,
        available: &[crate::_project::project_final_outputs::ProjectEffectiveOutputCompletionEntry],
    ) -> Result<
        Option<
            std::sync::Arc<crate::_project::project_final_outputs::ProjectCompletedEffectiveOutput>,
        >,
        pyvalue::PyError,
    > {
        let _frames = pietto_semantic::semantic::expressions::PythonFrames::enter(1); // py: itself
        // Python restores the mutable maps and truncates the append-only lists: the same state.
        let saved = self.clone();
        if let Some(ProjectEffectiveOutputCompletionEntry::ProjectCompletedEffectiveOutput(
            result,
        )) = self.attempt(ast, base_entry, available)?
        {
            return Ok(Some(result));
        }
        *self = saved;
        Ok(None)
    }
    /// py: line 8534
    pub fn condition_result(
        &self,
    ) -> crate::py::ProjectJoinConditionSetOrProjectJoinConditionCompletion {
        use crate::py::ProjectJoinConditionSetOrProjectJoinConditionCompletion as Result;
        let entries: Vec<_> = self
            .conditions
            .entries
            .iter()
            .map(|item| Arc::clone(&self.operative[&(Arc::as_ptr(&item.r#use) as usize)]))
            .collect();
        if entries
            .iter()
            .zip(&self.conditions.entries)
            .all(|(actual, old)| Arc::ptr_eq(actual, old))
        {
            return Result::ProjectJoinConditionSet(Arc::clone(&self.conditions));
        }
        Result::ProjectJoinConditionCompletion(Arc::new(
            crate::_project::project_join_conditions::ProjectJoinConditionCompletion::new(
                Arc::clone(&self.conditions),
                entries,
            ),
        ))
    }
}

/// `entry` as a member of the completion union.
fn _completion_entry(entry: &ProjectEffectiveOutputEntry) -> ProjectEffectiveOutputCompletionEntry {
    match entry {
        ProjectEffectiveOutputEntry::ProjectExistingEffectiveOutput(item) => {
            ProjectEffectiveOutputCompletionEntry::ProjectExistingEffectiveOutput(Arc::clone(item))
        }
        ProjectEffectiveOutputEntry::ProjectEffectiveOutputTerminal(item) => {
            ProjectEffectiveOutputCompletionEntry::ProjectEffectiveOutputTerminal(Arc::clone(item))
        }
    }
}

/// `definition` when it is a table or query definition.
fn _table_or_query_definition(owner: &ProjectDeclarationOccurrence) -> Option<_DerivedRelation> {
    match &owner.definition {
        DefinitionOrValuesRelationDefEtcab6652::Definition(Definition::TableDef(id)) => {
            Some(_DerivedRelation::TableDef(*id))
        }
        DefinitionOrValuesRelationDefEtcab6652::Definition(Definition::QueryDef(id)) => {
            Some(_DerivedRelation::QueryDef(*id))
        }
        _ => None,
    }
}

/// py: `_project/project_final_outputs.py:8550`
///
/// Complete recoverable outputs once in the exact Slice-7 schedule.
pub fn build_project_effective_output_completion(
    ast: &mut Ast,
    completion: &std::sync::Arc<crate::_project::project_completion::ProjectCompletion>,
    joined_qualifies: &std::sync::Arc<
        crate::_project::project_joined_qualify::ProjectJoinedQualifySet,
    >,
    join_conditions: Option<
        &std::sync::Arc<crate::_project::project_join_conditions::ProjectJoinConditionSet>,
    >,
) -> Result<
    std::sync::Arc<crate::_project::project_final_outputs::ProjectEffectiveOutputCompletion>,
    pyvalue::PyError,
> {
    #[cfg(feature = "forge-counters")]
    pietto_semantic::forge_counters::hit(
        "project_final_outputs.build_project_effective_output_completion",
    );
    let _frames = pietto_semantic::semantic::expressions::PythonFrames::enter(1); // py: itself
    use crate::_project::project_completion::ProjectEffectiveOutputTerminalReason as BaseReason;
    use crate::py::DefinitionOrValuesRelationDefEtcab6652 as Occ;
    use crate::py::ProjectCompletedEffectiveOutputOrProjectEffectiveOutputCompletionTerminalEtc1461a2 as Finished;
    use ProjectEffectiveOutputCompletionEntry as E;
    use pietto_ast::ast_nodes::AuthoredJoinKind as Kind;
    let id = |owner: &Arc<ProjectDeclarationOccurrence>| Arc::as_ptr(owner) as usize;
    let finished = |entry: Finished| match entry {
        Finished::ProjectCompletedEffectiveOutput(item) => E::ProjectCompletedEffectiveOutput(item),
        Finished::ProjectEffectiveOutputCompletionTerminal(item) => {
            E::ProjectEffectiveOutputCompletionTerminal(item)
        }
    };
    assert!(
        Arc::ptr_eq(
            &joined_qualifies
                .window_set
                .aggregation_set
                .filter_set
                .completion,
            completion
        ),
        "ValueError: Effective-output completion roots must share one snapshot."
    );
    let mut qualify_by_owner = IndexMap::new();
    for result in &joined_qualifies.results {
        let owner = _joined_result_owner(result);
        assert!(
            qualify_by_owner
                .insert(id(&owner), result.clone())
                .is_none(),
            "ValueError: One joined owner cannot have multiple Slice-11 results."
        );
    }
    let base_by_owner: IndexMap<usize, ProjectEffectiveOutputEntry> = completion
        .owners
        .iter()
        .zip(&completion.entries)
        .map(|(owner, entry)| (id(owner), entry.clone()))
        .collect();
    let mut built_by_owner: IndexMap<usize, E> = completion
        .topology
        .blocked_owners
        .iter()
        .map(|owner| (id(owner), _completion_entry(&base_by_owner[&id(owner)])))
        .collect();
    let mut replay_roots = Vec::new();
    let mut joined_route_stops = Vec::new();
    let mut current_state = join_conditions
        .map(|conditions| _CurrentJoinBuild::new(Arc::clone(completion), Arc::clone(conditions)));
    let semantic_result = Arc::clone(
        &completion
            .verification
            .root
            .join_regions
            .uses
            .semantic_result,
    );
    // A replay uses the same checked templates and their expansion budget.
    let predicates = join_conditions.map(|set| Arc::clone(&set.predicates)).unwrap_or_else(|| {
        Arc::new(crate::_project::project_relationship_predicates::ProjectRelationshipPredicateCatalog::new(
            ast,
            Arc::clone(&semantic_result),
        ))
    });
    let mut required_current: std::collections::HashSet<usize> = completion
        .owners
        .iter()
        .filter(|owner| match &owner.definition {
            Occ::Definition(Definition::SetRelationDef(_)) => true,
            _ => _table_or_query_definition(owner)
                .is_some_and(|definition| derived!(ast, &definition, distinct_clause).is_some()),
        })
        .map(id)
        .collect();
    let predicate_owners: std::collections::HashSet<usize> = completion
        .owners
        .iter()
        .filter(|owner| {
            _table_or_query_definition(owner).is_some_and(|definition| {
                derived!(ast, &definition, join_clauses).is_empty()
                    && (!crate::_project::existence_values::any_value_origins(&semantic_result, owner)
                        .is_empty()
                        || crate::_project::project_relationship_predicates::project_owner_has_relationship_calls(
                            ast,
                            &semantic_result,
                            owner,
                        ))
            })
        })
        .map(id)
        .collect();
    required_current.extend(predicate_owners.iter().copied());
    let mut optional_current: std::collections::HashSet<usize> = std::collections::HashSet::new();
    if let Some(join_conditions) = join_conditions {
        required_current.extend(
            join_conditions
                .entries
                .iter()
                .filter(|item| {
                    ast.get(item.r#use.clause).on_clause.is_some()
                        || matches!(
                            item.r#use.kind(ast),
                            Kind::Cross | Kind::Right | Kind::Full | Kind::Semi | Kind::Anti
                        )
                })
                .map(|item| id(&item.r#use.owner)),
        );
        // A relationship-only `via` INNER/LEFT has no ON clause: its owners may use the
        // current route but keep their established one when it yields no completed output.
        optional_current = join_conditions
            .entries
            .iter()
            .map(|item| id(&item.r#use.owner))
            .filter(|owner| !required_current.contains(owner))
            .collect();
        for required_owner in completion.schedule.iter().rev() {
            let targets = completion
                .dependencies
                .iter()
                .filter(|dependency| Arc::ptr_eq(&dependency.consumer, required_owner))
                .map(|dependency| id(&dependency.target));
            if required_current.contains(&id(required_owner)) {
                let targets: Vec<_> = targets.collect();
                required_current.extend(targets);
            } else if optional_current.contains(&id(required_owner)) {
                let targets: Vec<_> = targets.collect();
                optional_current.extend(targets);
            }
        }
        optional_current.retain(|owner| !required_current.contains(owner));
    }
    let mut changed_current: std::collections::HashSet<usize> = std::collections::HashSet::new();
    for owner in &completion.schedule {
        let key = id(owner);
        let base_entry = base_by_owner[&key].clone();
        let dependencies = base_entry.dependencies();
        let optional_route = optional_current.contains(&key);
        let current_needed = required_current.contains(&key)
            || optional_route
            || dependencies
                .iter()
                .any(|dependency| changed_current.contains(&id(&dependency.target)));
        let available: Vec<E> = built_by_owner.values().cloned().collect();
        match &owner.definition {
            Occ::Definition(Definition::SetRelationDef(_)) => {
                use crate::py::ProjectCompletedSetOutputOrProjectEffectiveOutputCompletionTerminalEtc170a72 as SetResult;
                let entry = match _complete_set_output(
                    ast,
                    completion,
                    &base_entry,
                    &available,
                    current_state.as_mut(),
                ) {
                    SetResult::ProjectCompletedSetOutput(item) => {
                        E::ProjectCompletedSetOutput(item)
                    }
                    SetResult::ProjectEffectiveOutputCompletionTerminal(item) => {
                        E::ProjectEffectiveOutputCompletionTerminal(item)
                    }
                };
                built_by_owner.insert(key, entry);
                changed_current.insert(key);
                continue;
            }
            Occ::ValuesRelationDef(_)
            | Occ::TableFunctionRelationDef(_)
            | Occ::UnnestRelationDef(_) => {
                use crate::py::ProjectCompletedValuesOutputOrProjectEffectiveOutputEntry as ValuesResult;
                let entry = match _complete_values_output(ast, completion, &base_entry) {
                    ValuesResult::ProjectCompletedValuesOutput(item) => {
                        E::ProjectCompletedValuesOutput(item)
                    }
                    ValuesResult::ProjectEffectiveOutputEntry(item) => _completion_entry(&item),
                };
                if !entry.is_base(&base_entry) {
                    changed_current.insert(key);
                }
                built_by_owner.insert(key, entry);
                continue;
            }
            _ => {}
        }
        let current = match (&base_entry, current_state.as_mut()) {
            (
                ProjectEffectiveOutputEntry::ProjectEffectiveOutputTerminal(terminal),
                Some(state),
            ) if current_needed => {
                if optional_route {
                    state
                        .attempt_optional(ast, terminal, &available)?
                        .map(E::ProjectCompletedEffectiveOutput)
                } else {
                    state.attempt(ast, terminal, &available)?
                }
            }
            _ => None,
        };
        let changed_target = |built: &IndexMap<usize, E>| {
            let target = id(&dependencies[0].target);
            !built[&target].is_base(&base_by_owner[&target])
        };
        // The no-JOIN replay over its one exact upstream, or a terminal on a non-concrete one.
        let replay = |ast: &mut Ast, built: &IndexMap<usize, E>, message: &str| {
            assert!(dependencies.len() == 1, "ValueError: {message}");
            let upstream = &built[&id(&dependencies[0].target)];
            match upstream.concrete() {
                Some(concrete) => finished(_complete_no_join_output(
                    ast,
                    &predicates,
                    completion,
                    &base_entry,
                    &concrete,
                    &available,
                )),
                None => E::ProjectEffectiveOutputCompletionTerminal(_terminal(
                    &base_entry,
                    ProjectEffectiveOutputCompletionTerminalReason::UpstreamEffectiveOutputNonConcrete,
                    match upstream {
                        E::ProjectEffectiveOutputTerminal(item) => {
                            ProjectCompletionBlocker::ProjectEffectiveOutputTerminal(Arc::clone(item))
                        }
                        E::ProjectEffectiveOutputCompletionTerminal(item) => {
                            ProjectCompletionBlocker::ProjectEffectiveOutputCompletionTerminal(
                                Arc::clone(item),
                            )
                        }
                        _ => unreachable!("a non-concrete entry is a terminal"),
                    },
                    Vec::new(),
                    None,
                    None,
                    Some(upstream),
                    None,
                    None,
                )),
            }
        };
        let entry = if let Some(current) = current {
            current
        } else {
            match &base_entry {
                ProjectEffectiveOutputEntry::ProjectExistingEffectiveOutput(existing) => {
                    let changed_upstream = current_needed
                        && dependencies.len() == 1
                        && changed_target(&built_by_owner);
                    let keeps_base = match _table_or_query_definition(owner) {
                        None => true,
                        Some(definition) => {
                            derived!(ast, &definition, qualify_clause).is_none()
                                && !changed_upstream
                                && !predicate_owners.contains(&key)
                                && derived!(ast, &definition, distinct_clause).is_none()
                                // An invalid LIMIT has no IR operator; the replay's LIMIT stage
                                // owns its PIE-S2307.
                                && !matches!(
                                    _relation_limit(ast, owner),
                                    ProjectRelationLimitResult::ProjectNonConcreteRelationLimit(_)
                                )
                                // A Collect output is completed from its read fact (D-S04-4).
                                && existing.fragment.semantic_facts().collect_reads.is_empty()
                        }
                    };
                    if keeps_base {
                        let promoted = if current_needed && dependencies.len() == 1 {
                            let upstream = built_by_owner[&id(&dependencies[0].target)].clone();
                            _promoted_scalar_producer(ast, &predicates, completion, existing, &upstream)
                        } else {
                            None
                        };
                        match promoted {
                            Some(Finished::ProjectEffectiveOutputCompletionTerminal(stop)) => {
                                // The producer keeps its base route; its JOIN readers follow the stop.
                                joined_route_stops.push(stop);
                                _completion_entry(&base_entry)
                            }
                            Some(Finished::ProjectCompletedEffectiveOutput(promoted)) => {
                                E::ProjectCompletedEffectiveOutput(promoted)
                            }
                            None => _completion_entry(&base_entry),
                        }
                    } else {
                        replay(ast, &built_by_owner, "Historical QUALIFY replay requires one upstream.")
                    }
                }
                ProjectEffectiveOutputEntry::ProjectEffectiveOutputTerminal(terminal)
                    if terminal.reason == BaseReason::JoinedTailPending =>
                {
                    let result = qualify_by_owner
                        .get(&key)
                        .expect("ValueError: Joined-tail completion requires one Slice-11 result.");
                    finished(_complete_joined_output(ast, completion, terminal, result)?)
                }
                ProjectEffectiveOutputEntry::ProjectEffectiveOutputTerminal(terminal)
                    if terminal.reason == BaseReason::UpstreamEffectiveOutputPending
                        || (current_needed
                            && _table_or_query_definition(owner).is_some_and(|definition| {
                                derived!(ast, &definition, join_clauses).is_empty()
                                    && dependencies.len() == 1
                                    && terminal.fragment.semantic_facts().resolution.as_ref().is_some_and(|resolution| {
                                        matches!(&dependencies[0].evidence,
                                            crate::py::ProjectResolvedModuleRelationReferenceOrProjectRelationBindingOccurrenceEtc16094c::ProjectResolvedModuleRelationReference(item)
                                                if Arc::ptr_eq(item, resolution))
                                    })
                                    && (derived!(ast, &definition, distinct_clause).is_some()
                                        || predicate_owners.contains(&key)
                                        || changed_target(&built_by_owner))
                            })) =>
                {
                    replay(ast, &built_by_owner, "Pending no-JOIN output requires one exact dependency.")
                }
                _ => _completion_entry(&base_entry),
            }
        };
        if let Some(replay_root) = _entry_replay_root(&entry) {
            replay_roots.push(replay_root);
        }
        if current_needed && !entry.is_base(&base_entry) {
            changed_current.insert(key);
        }
        built_by_owner.insert(key, entry);
    }
    let entries: Vec<E> = completion
        .owners
        .iter()
        .map(|owner| built_by_owner[&id(owner)].clone())
        .collect();
    let pending: std::collections::HashSet<usize> = completion
        .entries
        .iter()
        .filter_map(|entry| match entry {
            ProjectEffectiveOutputEntry::ProjectEffectiveOutputTerminal(terminal)
                if terminal.reason == BaseReason::JoinedTailPending =>
            {
                Some(id(&terminal.owner))
            }
            _ => None,
        })
        .collect();
    assert!(
        qualify_by_owner.len() == pending.len()
            && qualify_by_owner.keys().all(|owner| pending.contains(owner)),
        "ValueError: Slice-11 results must cover the exact joined-tail inventory."
    );
    let state = current_state.as_ref();
    Ok(ProjectEffectiveOutputCompletion::new(
        ast,
        Arc::clone(completion),
        Arc::clone(joined_qualifies),
        replay_roots,
        joined_route_stops,
        entries,
        state.map(|state| state.regions.clone()).unwrap_or_default(),
        state
            .map(|state| state.readiness.clone())
            .unwrap_or_default(),
        state.map(|state| state.tails.clone()).unwrap_or_default(),
        join_conditions.cloned(),
        state.map(_CurrentJoinBuild::condition_result),
        state.map(|state| state.scopes.clone()).unwrap_or_default(),
        state.map(|state| state.events.clone()).unwrap_or_default(),
    ))
}

/// py: `_project/project_final_outputs.py:8863`. Whether a completed root requires the
/// deferred DISTINCT IR consumer (Python reads `completed.effective_outputs.owners`).
pub fn _has_distinct(
    ast: &Ast,
    effective_outputs: &crate::_project::project_final_outputs::ProjectEffectiveOutputCompletion,
) -> bool {
    effective_outputs.owners.iter().any(|owner| {
        _table_or_query_definition(owner)
            .is_some_and(|definition| derived!(ast, &definition, distinct_clause).is_some())
    })
}

/// py: `_project/project_final_outputs.py:8872` (Python reads `completed.effective_outputs.owners`).
pub fn _has_set_outputs(
    effective_outputs: &crate::_project::project_final_outputs::ProjectEffectiveOutputCompletion,
) -> bool {
    effective_outputs.owners.iter().any(|owner| {
        matches!(
            owner.definition,
            DefinitionOrValuesRelationDefEtcab6652::Definition(Definition::SetRelationDef(_))
        )
    })
}

/// py: `_project/project_final_outputs.py:8879`
pub fn completed_set_admission_diagnostics(
    ast: &Ast,
    overlay: &std::sync::Arc<
        crate::_project::project_final_outputs::ProjectEffectiveOutputCompletion,
    >,
) -> Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>> {
    let mut diagnostics = Vec::new();
    for entry in &overlay.entries {
        let ProjectEffectiveOutputCompletionEntry::ProjectCompletedSetOutput(entry) = entry else {
            continue;
        };
        let owner = entry.owner();
        let facts = _semantic_facts(&overlay.base, &owner);
        let DefinitionOrValuesRelationDefEtcab6652::Definition(definition) = &owner.definition
        else {
            panic!("ValueError: Set admission requires its exact owner-held temporary cause.");
        };
        assert!(
            facts.helper_diagnostics
                == pietto_semantic::_flat_relational_admission::syntax_diagnostics(
                    ast,
                    *definition,
                    false,
                    false,
                ),
            "ValueError: Set admission requires its exact owner-held temporary cause."
        );
        diagnostics.extend(facts.helper_diagnostics.iter().cloned());
    }
    diagnostics
}

// Union accessors: the attribute reads Python makes on these unions by duck
// typing (`entry.owner`, `entry.base_entry`, `entry.dependencies`). Enum
// `==` already compares the variant's object by identity (`is`).
/// A set operand field as PIE-S2343 names it: its name and type, a Decimal with its precision and
/// scale or the reason it has none, and a declared type with its `module`.
fn set_field_type_text(
    field: &crate::_project::project_row_equivalence::ProjectRowEquivalenceField,
    module: bool,
) -> String {
    use crate::_project::project_row_equivalence::{
        ProjectRowEquivalenceReason as Reason, selected_field,
    };
    let row = selected_field(&field.selected);
    let kind = match (&field.decimal, field.reason) {
        (Some(decimal), _) => format!("Decimal({}, {})", decimal.precision, decimal.scale),
        (None, Some(Reason::DecimalParametersMissing)) if field.decimal_type_expr.is_none() => {
            "a computed Decimal of unknown digits".to_owned()
        }
        (None, Some(Reason::DecimalParametersMissing)) => {
            "a Decimal without a known precision and scale".to_owned()
        }
        (None, Some(Reason::DecimalParametersInvalid)) => {
            "a Decimal without a valid precision and scale".to_owned()
        }
        (None, Some(Reason::UnknownType | Reason::TypeEvidenceMismatch)) => {
            "of no known type".to_owned()
        }
        _ => {
            let (name, symbol) = (&row.resolved_type.name, &row.resolved_type.symbol);
            match symbol.as_ref().and_then(|symbol| symbol.path.as_str()) {
                Some(path) if module => format!("{name} of {path}"),
                _ => name.clone(),
            }
        }
    };
    format!("`{}` is {kind}", row.name)
}

use crate::_project::module_catalog::ProjectDeclarationOccurrence;
use crate::_project::project_completion::{
    ProjectCompletionDependency, ProjectEffectiveOutputEntry,
};
use crate::_project::project_joined_aggregation::{
    ProjectJoinedAggregationMode, ProjectJoinedAnyGroupKey,
};
use crate::_project::project_row_equivalence::ProjectRowEquivalence;
use crate::_project::row_expression_type_facts::{
    is_nested_relation_field, nested_distinct_diagnostic, nested_reference_diagnostic,
    project_row_field_to_semantic_value_type, scalar_field_reference_leaves,
};
use crate::py::DefinitionOrValuesRelationDefEtcab6652;
use indexmap::IndexMap;
use pietto_ast::ast_nodes::{Ast, Definition, Expr, Id, LimitClause, SelectItem, WindowExpr};
use pietto_diag::errors::{Diagnostic, Severity, SourceLocation};
use pietto_semantic::py::LiteralExprOrParameterRefExpr;
use pietto_semantic::semantic::model::{ValueType, ValueTypeKind};
use pietto_semantic::semantic::premises::Relied;
use pietto_semantic::semantic::relation_limits::{
    _INVALID_LIMIT_MESSAGE, MAX_RELATION_LIMIT, resolved_limit,
};
use pietto_semantic::semantic::set_operations::conversion;
use pietto_semantic::semantic::window_input_analysis::{
    WindowInputBinding, WindowInputOriginKind, WindowInputScope,
};
use std::sync::Arc;

impl ProjectEffectiveOutputEntry {
    /// `entry.owner`.
    #[must_use]
    pub fn owner(&self) -> Arc<ProjectDeclarationOccurrence> {
        match self {
            Self::ProjectExistingEffectiveOutput(item) => Arc::clone(&item.owner),
            Self::ProjectEffectiveOutputTerminal(item) => Arc::clone(&item.owner),
        }
    }
    /// `entry.dependencies`.
    #[must_use]
    pub fn dependencies(&self) -> Vec<Arc<ProjectCompletionDependency>> {
        match self {
            Self::ProjectExistingEffectiveOutput(item) => item.dependencies.clone(),
            Self::ProjectEffectiveOutputTerminal(item) => item.dependencies.clone(),
        }
    }
}

impl ProjectEffectiveOutputCompletionEntry {
    /// `entry.owner`.
    #[must_use]
    pub fn owner(&self) -> Arc<ProjectDeclarationOccurrence> {
        match self {
            Self::ProjectExistingEffectiveOutput(item) => Arc::clone(&item.owner),
            Self::ProjectEffectiveOutputTerminal(item) => Arc::clone(&item.owner),
            Self::ProjectCompletedEffectiveOutput(item) => Arc::clone(&item.owner),
            Self::ProjectCompletedSetOutput(item) => item.owner(),
            Self::ProjectCompletedValuesOutput(item) => item.owner(),
            Self::ProjectEffectiveOutputCompletionTerminal(item) => Arc::clone(&item.owner),
        }
    }
    /// The entry as a concrete producer (`ProjectExistingEffectiveOutput`, a completed SELECT,
    /// set or VALUES output), else `None`.
    #[must_use]
    pub fn concrete(&self) -> Option<ProjectConcreteEffectiveOutputEntry> {
        use ProjectConcreteEffectiveOutputEntry as C;
        match self {
            Self::ProjectExistingEffectiveOutput(item) => {
                Some(C::ProjectExistingEffectiveOutput(Arc::clone(item)))
            }
            Self::ProjectCompletedEffectiveOutput(item) => {
                Some(C::ProjectCompletedEffectiveOutput(Arc::clone(item)))
            }
            Self::ProjectCompletedSetOutput(item) => {
                Some(C::ProjectCompletedSetOutput(Arc::clone(item)))
            }
            Self::ProjectCompletedValuesOutput(item) => {
                Some(C::ProjectCompletedValuesOutput(Arc::clone(item)))
            }
            Self::ProjectEffectiveOutputTerminal(_)
            | Self::ProjectEffectiveOutputCompletionTerminal(_) => None,
        }
    }
    /// `self is base` for a base-ledger entry.
    #[must_use]
    pub fn is_base(&self, base: &ProjectEffectiveOutputEntry) -> bool {
        match (self, base) {
            (
                Self::ProjectExistingEffectiveOutput(a),
                ProjectEffectiveOutputEntry::ProjectExistingEffectiveOutput(b),
            ) => Arc::ptr_eq(a, b),
            (
                Self::ProjectEffectiveOutputTerminal(a),
                ProjectEffectiveOutputEntry::ProjectEffectiveOutputTerminal(b),
            ) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }
    /// The entry itself for a base entry, else its `base_entry`.
    #[must_use]
    pub fn base_entry(&self) -> ProjectEffectiveOutputEntry {
        match self {
            Self::ProjectExistingEffectiveOutput(item) => {
                ProjectEffectiveOutputEntry::ProjectExistingEffectiveOutput(Arc::clone(item))
            }
            Self::ProjectEffectiveOutputTerminal(item) => {
                ProjectEffectiveOutputEntry::ProjectEffectiveOutputTerminal(Arc::clone(item))
            }
            Self::ProjectCompletedEffectiveOutput(item) => item.base_entry.clone(),
            Self::ProjectCompletedSetOutput(item) => item.base_entry(),
            Self::ProjectCompletedValuesOutput(item) => {
                ProjectEffectiveOutputEntry::ProjectEffectiveOutputTerminal(Arc::clone(
                    &item.base_entry,
                ))
            }
            Self::ProjectEffectiveOutputCompletionTerminal(item) => item.base_entry.clone(),
        }
    }
}

impl ProjectConcreteEffectiveOutputEntry {
    /// `entry.owner`.
    #[must_use]
    pub fn owner(&self) -> Arc<ProjectDeclarationOccurrence> {
        match self {
            Self::ProjectExistingEffectiveOutput(item) => Arc::clone(&item.owner),
            Self::ProjectCompletedEffectiveOutput(item) => Arc::clone(&item.owner),
            Self::ProjectCompletedSetOutput(item) => item.owner(),
            Self::ProjectCompletedValuesOutput(item) => item.owner(),
        }
    }
    /// The same entry as a member of the completion union.
    #[must_use]
    pub fn completion_entry(&self) -> ProjectEffectiveOutputCompletionEntry {
        use ProjectEffectiveOutputCompletionEntry as E;
        match self {
            Self::ProjectExistingEffectiveOutput(entry) => {
                E::ProjectExistingEffectiveOutput(Arc::clone(entry))
            }
            Self::ProjectCompletedEffectiveOutput(entry) => {
                E::ProjectCompletedEffectiveOutput(Arc::clone(entry))
            }
            Self::ProjectCompletedSetOutput(entry) => {
                E::ProjectCompletedSetOutput(Arc::clone(entry))
            }
            Self::ProjectCompletedValuesOutput(entry) => {
                E::ProjectCompletedValuesOutput(Arc::clone(entry))
            }
        }
    }
    /// `self is entry` across the two unions.
    #[must_use]
    pub fn is_completion_entry(&self, entry: &ProjectEffectiveOutputCompletionEntry) -> bool {
        use ProjectEffectiveOutputCompletionEntry as E;
        match (self, entry) {
            (Self::ProjectExistingEffectiveOutput(a), E::ProjectExistingEffectiveOutput(b)) => {
                Arc::ptr_eq(a, b)
            }
            (Self::ProjectCompletedEffectiveOutput(a), E::ProjectCompletedEffectiveOutput(b)) => {
                Arc::ptr_eq(a, b)
            }
            (Self::ProjectCompletedSetOutput(a), E::ProjectCompletedSetOutput(b)) => {
                Arc::ptr_eq(a, b)
            }
            (Self::ProjectCompletedValuesOutput(a), E::ProjectCompletedValuesOutput(b)) => {
                Arc::ptr_eq(a, b)
            }
            _ => false,
        }
    }
}
