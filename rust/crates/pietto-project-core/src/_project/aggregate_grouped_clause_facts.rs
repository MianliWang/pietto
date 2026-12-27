//! Mirror of `pietto._project.aggregate_grouped_clause_facts` (`src/pietto/_project/aggregate_grouped_clause_facts.py`, 2130 lines; Pietto 191f0eed).
#![allow(
    clippy::too_many_arguments,
    clippy::type_complexity,
    clippy::new_without_default,
    clippy::too_many_lines
)] // Python signatures kept (RS-6)
#![allow(
    clippy::should_implement_trait,
    clippy::wrong_self_convention,
    clippy::upper_case_acronyms,
    clippy::enum_variant_names
)] // Python names kept (RS-6)

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{
    Ast, CallExpr, Definition, Expr, GroupByItem, Id, ModuleDeclarationKind, NameExpr,
    NameOrDotted, NodeId, NodeKind, Script, SelectItem, Span,
};
use pietto_diag::errors::{Diagnostic, Severity};
use pietto_semantic::_builtin_shadows::ShadowScope;
use pietto_semantic::semantic::aggregates as agg;
use pietto_semantic::semantic::catalog::{BUILTIN_FUNCTIONS, SPECIAL_BUILTIN_FUNCTION_NAMES};
use pietto_semantic::semantic::expressions::{
    _infer, _is_direct_aggregate_projection, Infer, LetValues, Lets, ValueTypes,
    infer_row_expression_in,
};
use pietto_semantic::semantic::group_by as semantic_group_by;
use pietto_semantic::semantic::model::{
    CheckMode, RowSchema, SatisfyingResultPredicateInfo, ValueType,
};

use crate::_project::aggregate_grouped_schema::{
    _AggregateGroupedSchemaFacts, _build_project_group_key_schema_attempt,
    ProjectAggregateGroupedSchemaFinalization, ProjectAnyGroupKeyFact, ProjectComputedGroupKeyFact,
    ProjectGroupKeySchemaFacts, build_project_aggregate_grouped_schema_finalization,
    build_project_group_key_schema_facts,
};
use crate::_project::let_scope_facts::{
    _RelationDefinition, ProjectLetScopeFactsStatus, ProjectRelationLetScopeFacts,
    admitted_let_expressions, build_project_relation_let_scope_facts, checked_let_erroneous,
};
use crate::_project::model::{
    ProjectAnyAggregateResultFact, ProjectRelationRowSchemaReason, ProjectRelationRowSchemaState,
    ProjectRelationRowSchemaStatus, ProjectRowField, ProjectRowResultRole, ProjectRowSchema,
    ProjectSymbol,
};
use crate::_project::project_final_outputs::ProjectNoJoinScalarExpression;
use crate::_project::row_expression_type_facts::{
    admits_nested_key, is_nested_group_key, is_nested_relation_field,
    project_row_schema_to_semantic_row_schema,
};
use crate::py::{
    GroupByItemOrExpressionOrOrderItem as Source, NameExprOrCallExpr, NameExprOrDottedNameExpr,
    ProjectAggregateSchemaFactsOrProjectGroupedSchemaFacts as Candidate,
    ProjectAnyGroupKeyFactOrSelectItem as Target,
};

pub use crate::py::TableDefOrQueryDef as _DerivedRelation;

type Result<T> = std::result::Result<T, pyvalue::PyError>;
type Fact = Arc<ProjectRelationClauseDependencyFact>;
type Readiness = Arc<ProjectAggregateGroupedClauseReadiness>;
type Outputs = IndexMap<String, Arc<_OutputTarget>>;
type Diags = Vec<Arc<Diagnostic>>;
type SpanKey = (Option<pyvalue::PyStr>, i64, i64);
type Construction = (Vec<Fact>, Option<Arc<SatisfyingResultPredicateInfo>>);

/// py: `_project/aggregate_grouped_clause_facts.py:101`: `type(node) in _KNOWN_EXPRESSIONS`.
pub const _KNOWN_EXPRESSIONS: &[NodeKind] = &[
    NodeKind::LiteralExpr,
    NodeKind::ParameterRefExpr,
    NodeKind::NameExpr,
    NodeKind::DottedNameExpr,
    NodeKind::CallExpr,
    NodeKind::UnaryExpr,
    NodeKind::ConditionalExpr,
    NodeKind::MembershipExpr,
    NodeKind::AnyExpr,
    NodeKind::RelationExistsExpr,
    NodeKind::RelationScalarExpr,
    NodeKind::RelationMembershipExpr,
    NodeKind::CastExpr,
    NodeKind::BinaryExpr,
    NodeKind::ComparisonExpr,
    NodeKind::BetweenExpr,
    NodeKind::IsNullExpr,
    NodeKind::WindowExpr,
    NodeKind::GeneratorExpr,
];

fn value_error(message: &str) -> pyvalue::PyError {
    pyvalue::PyError {
        kind: pyvalue::PyErrorKind::ValueError,
        message: message.to_owned(),
    }
}

fn check(condition: bool, message: &str) -> Result<()> {
    if condition {
        Ok(())
    } else {
        Err(value_error(message))
    }
}

/// A dataclass constructor's `ValueError`: an invariant the builders never break.
fn must<T>(result: Result<T>) -> T {
    result.unwrap_or_else(|error| panic!("{error}"))
}

macro_rules! rel {
    ($ast:expr, $definition:expr, $field:ident) => {
        match *$definition {
            _DerivedRelation::TableDef(id) => &$ast.get(id).$field,
            _DerivedRelation::QueryDef(id) => &$ast.get(id).$field,
        }
    };
}

fn kind_of(ast: &Ast, expression: Expr) -> NodeKind {
    ast.kind(expression.raw())
}

fn span_of(ast: &Ast, raw: NodeId) -> Span {
    ast.node(raw).span().expect("a node has a span").clone()
}

/// `definition.from_clause.binding_name or definition.from_clause.source_name`.
fn qualifier(ast: &Ast, definition: &_DerivedRelation) -> String {
    let from = ast.get(*rel!(ast, definition, from_clause));
    from.binding_name
        .clone()
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| from.source_name.clone())
}

fn key_expr(key: NameOrDotted) -> Expr {
    match key {
        NameOrDotted::NameExpr(id) => Expr::NameExpr(id),
        NameOrDotted::DottedNameExpr(id) => Expr::DottedNameExpr(id),
    }
}

fn name_of(ast: &Ast, expression: Expr) -> Option<&str> {
    match expression {
        Expr::NameExpr(id) => Some(&ast.get(id).name),
        _ => None,
    }
}

fn call_arguments(ast: &Ast, expression: Expr) -> &[Expr] {
    match expression {
        Expr::CallExpr(id) => &ast.get(id).arguments,
        _ => &[],
    }
}

fn semantic_name(ast: &Ast, expression: Expr) -> Option<String> {
    agg::semantic_aggregate_call_name(ast, expression)
}

fn script_of(ast: &mut Ast, definition: &_DerivedRelation) -> Id<Script> {
    let (span, definition) = match *definition {
        _DerivedRelation::TableDef(id) => (ast.get(id).span.clone(), Definition::TableDef(id)),
        _DerivedRelation::QueryDef(id) => (ast.get(id).span.clone(), Definition::QueryDef(id)),
    };
    ast.push(Script {
        span,
        definitions: vec![definition],
        relationships: Vec::new(),
        module_statements: Vec::new(),
        constants: Vec::new(),
        models: Vec::new(),
        relationship_templates: Vec::new(),
    })
}

fn semantic_derived(definition: &_DerivedRelation) -> pietto_semantic::py::TableDefOrQueryDef {
    match *definition {
        _DerivedRelation::TableDef(id) => pietto_semantic::py::TableDefOrQueryDef::TableDef(id),
        _DerivedRelation::QueryDef(id) => pietto_semantic::py::TableDefOrQueryDef::QueryDef(id),
    }
}

fn let_derived(
    definition: &_DerivedRelation,
) -> pietto_semantic::semantic::let_bindings::DerivedRelation {
    use pietto_semantic::semantic::let_bindings::DerivedRelation as D;
    match *definition {
        _DerivedRelation::TableDef(id) => D::TableDef(id),
        _DerivedRelation::QueryDef(id) => D::QueryDef(id),
    }
}

fn schemas_derived(
    definition: &_DerivedRelation,
) -> pietto_semantic::semantic::relation_schemas::DerivedRelation {
    use pietto_semantic::semantic::relation_schemas::DerivedRelation as D;
    match *definition {
        _DerivedRelation::TableDef(id) => D::TableDef(id),
        _DerivedRelation::QueryDef(id) => D::QueryDef(id),
    }
}

fn group_by_derived(
    definition: &_DerivedRelation,
) -> pietto_semantic::semantic::group_by::DerivedRelation {
    use pietto_semantic::semantic::group_by::DerivedRelation as D;
    match *definition {
        _DerivedRelation::TableDef(id) => D::TableDef(id),
        _DerivedRelation::QueryDef(id) => D::QueryDef(id),
    }
}

fn key_item(fact: &ProjectAnyGroupKeyFact) -> Id<GroupByItem> {
    match fact {
        ProjectAnyGroupKeyFact::ProjectGroupKeyFact(fact) => fact.item,
        ProjectAnyGroupKeyFact::ProjectComputedGroupKeyFact(fact) => fact.item,
    }
}

fn fact_output_name(fact: &ProjectAnyAggregateResultFact) -> &str {
    match fact {
        ProjectAnyAggregateResultFact::ProjectAggregateResultFact(fact) => &fact.output_name,
        ProjectAnyAggregateResultFact::ProjectAggregateCompositionResultFact(fact) => {
            &fact.output_name
        }
    }
}

/// `left is right` of two optional aggregate result facts.
fn same_aggregate(
    left: Option<&ProjectAnyAggregateResultFact>,
    right: Option<&ProjectAnyAggregateResultFact>,
) -> bool {
    use ProjectAnyAggregateResultFact as F;
    match (left, right) {
        (None, None) => true,
        (Some(F::ProjectAggregateResultFact(a)), Some(F::ProjectAggregateResultFact(b))) => {
            Arc::ptr_eq(a, b)
        }
        (
            Some(F::ProjectAggregateCompositionResultFact(a)),
            Some(F::ProjectAggregateCompositionResultFact(b)),
        ) => Arc::ptr_eq(a, b),
        _ => false,
    }
}

/// `id(source_occurrence)`.
fn source_id(source: &Source) -> NodeId {
    match *source {
        Source::GroupByItem(id) => id.raw(),
        Source::Expression(expression) => expression.raw(),
        Source::OrderItem(id) => id.raw(),
    }
}

/// `id(target_occurrence)`: a fact object by address, a select item by node.
fn target_id(target: &Target) -> (bool, usize) {
    match target {
        Target::SelectItem(id) => (false, id.raw().index()),
        Target::ProjectAnyGroupKeyFact(ProjectAnyGroupKeyFact::ProjectGroupKeyFact(fact)) => {
            (true, Arc::as_ptr(fact) as usize)
        }
        Target::ProjectAnyGroupKeyFact(ProjectAnyGroupKeyFact::ProjectComputedGroupKeyFact(
            fact,
        )) => (true, Arc::as_ptr(fact).cast::<u8>() as usize),
    }
}

fn same_target(left: &Target, right: &Target) -> bool {
    match (left, right) {
        (Target::SelectItem(a), Target::SelectItem(b)) => a == b,
        (Target::ProjectAnyGroupKeyFact(a), Target::ProjectAnyGroupKeyFact(b)) => a.is(b),
        _ => false,
    }
}

fn span_key_of(span: &Span) -> SpanKey {
    (
        span.path.as_deref().cloned(),
        i64::from(span.line),
        i64::from(span.column),
    )
}

fn location_key(diagnostic: &Diagnostic) -> SpanKey {
    let location = &diagnostic.location;
    (location.path.clone(), location.line, location.column)
}

/// py: `_project/aggregate_grouped_clause_facts.py:128`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectRelationClauseDependencyKind {
    /// `GROUP_KEY_INPUT`
    GroupKeyInput,
    /// `SATISFYING_OUTPUT`
    SatisfyingOutput,
    /// `GROUPED_ORDER_OUTPUT`
    GroupedOrderOutput,
}
impl ProjectRelationClauseDependencyKind {
    pub const ALL: &'static [Self] = &[
        Self::GroupKeyInput,
        Self::SatisfyingOutput,
        Self::GroupedOrderOutput,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::GroupKeyInput => "group_key_input",
            Self::SatisfyingOutput => "satisfying_output",
            Self::GroupedOrderOutput => "grouped_order_output",
        }
    }
}
impl PartialOrd for ProjectRelationClauseDependencyKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectRelationClauseDependencyKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/aggregate_grouped_clause_facts.py:136`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectAggregateGroupedClauseReadinessStatus {
    /// `CONCRETE`
    Concrete,
    /// `UNKNOWN`
    Unknown,
    /// `DEFERRED`
    Deferred,
    /// `BLOCKED`
    Blocked,
}
impl ProjectAggregateGroupedClauseReadinessStatus {
    pub const ALL: &'static [Self] =
        &[Self::Concrete, Self::Unknown, Self::Deferred, Self::Blocked];
    pub fn value(self) -> &'static str {
        match self {
            Self::Concrete => "concrete",
            Self::Unknown => "unknown",
            Self::Deferred => "deferred",
            Self::Blocked => "blocked",
        }
    }
}
impl PartialOrd for ProjectAggregateGroupedClauseReadinessStatus {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectAggregateGroupedClauseReadinessStatus {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/aggregate_grouped_clause_facts.py:145`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectAggregateGroupedClauseReadinessReason {
    /// `CLAUSES_READY`
    ClausesReady,
    /// `SCHEMA_FINALIZATION_NON_CONCRETE`
    SchemaFinalizationNonConcrete,
    /// `UNAVAILABLE_CLAUSE_DEPENDENCY`
    UnavailableClauseDependency,
    /// `INVALID_CLAUSE_OUTPUT_REFERENCE`
    InvalidClauseOutputReference,
    /// `INVALID_CLAUSE_EXPRESSION`
    InvalidClauseExpression,
    /// `UNSUPPORTED_CLAUSE_FAMILY`
    UnsupportedClauseFamily,
    /// `MISSING_REQUIRED_CLAUSE_FACT`
    MissingRequiredClauseFact,
    /// `CONFLICTING_CLAUSE_FACTS`
    ConflictingClauseFacts,
}
impl ProjectAggregateGroupedClauseReadinessReason {
    pub const ALL: &'static [Self] = &[
        Self::ClausesReady,
        Self::SchemaFinalizationNonConcrete,
        Self::UnavailableClauseDependency,
        Self::InvalidClauseOutputReference,
        Self::InvalidClauseExpression,
        Self::UnsupportedClauseFamily,
        Self::MissingRequiredClauseFact,
        Self::ConflictingClauseFacts,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::ClausesReady => "clauses_ready",
            Self::SchemaFinalizationNonConcrete => "schema_finalization_non_concrete",
            Self::UnavailableClauseDependency => "unavailable_clause_dependency",
            Self::InvalidClauseOutputReference => "invalid_clause_output_reference",
            Self::InvalidClauseExpression => "invalid_clause_expression",
            Self::UnsupportedClauseFamily => "unsupported_clause_family",
            Self::MissingRequiredClauseFact => "missing_required_clause_fact",
            Self::ConflictingClauseFacts => "conflicting_clause_facts",
        }
    }
}
impl PartialOrd for ProjectAggregateGroupedClauseReadinessReason {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectAggregateGroupedClauseReadinessReason {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/aggregate_grouped_clause_facts.py:159`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectRelationClauseDependencyFact {
    pub kind: crate::_project::aggregate_grouped_clause_facts::ProjectRelationClauseDependencyKind,
    pub source_occurrence: crate::py::GroupByItemOrExpressionOrOrderItem,
    pub target_occurrence: crate::py::ProjectAnyGroupKeyFactOrSelectItem,
    pub target_field: std::sync::Arc<crate::_project::model::ProjectRowField>,
    pub aggregate_result_fact: Option<crate::_project::model::ProjectAnyAggregateResultFact>,
}
impl ProjectRelationClauseDependencyFact {
    /// The dataclass constructor.
    ///
    /// # Errors
    /// Python's `ValueError` from `__post_init__`.
    pub fn new(
        ast: &Ast,
        kind: ProjectRelationClauseDependencyKind,
        source_occurrence: Source,
        target_occurrence: Target,
        target_field: Arc<ProjectRowField>,
        aggregate_result_fact: Option<ProjectAnyAggregateResultFact>,
    ) -> Result<Self> {
        let value = Self {
            kind,
            source_occurrence,
            target_occurrence,
            target_field,
            aggregate_result_fact,
        };
        value.__post_init__(ast)?;
        Ok(value)
    }

    /// py: line 168 (the `isinstance` checks of kind and field are Rust types)
    ///
    /// # Errors
    /// Python's `ValueError` when source, target and field do not fit the kind.
    pub fn __post_init__(&self, ast: &Ast) -> Result<()> {
        use ProjectRelationClauseDependencyKind as K;
        if self.kind == K::GroupKeyInput {
            let Source::GroupByItem(source) = self.source_occurrence else {
                return Err(value_error("Group dependency requires a group-by source"));
            };
            let Target::ProjectAnyGroupKeyFact(target) = &self.target_occurrence else {
                return Err(value_error(
                    "Group dependency requires a group-key fact target",
                ));
            };
            check(
                key_item(target) == source,
                "Group dependency source/fact identity mismatch",
            )?;
            check(
                Arc::ptr_eq(&target.key_field(), &self.target_field),
                "Group dependency input-field identity mismatch",
            )?;
            return check(
                self.aggregate_result_fact.is_none(),
                "Group dependency cannot carry an aggregate fact",
            );
        }
        let Target::SelectItem(target) = self.target_occurrence else {
            return Err(value_error(
                "Output dependency requires a select-item target",
            ));
        };
        if self.kind == K::SatisfyingOutput {
            check(
                matches!(
                    self.source_occurrence,
                    Source::Expression(Expr::NameExpr(_) | Expr::CallExpr(_))
                ),
                "Satisfying dependency requires an expression source",
            )?;
        } else {
            let Source::OrderItem(source) = self.source_occurrence else {
                return Err(value_error(
                    "Grouped-order dependency requires an order-item source",
                ));
            };
            check(
                matches!(ast.get(source).expression, Expr::NameExpr(_)),
                "Grouped-order dependency requires a bare-name source",
            )?;
        }

        let output_name = _projection_output_name(ast, target);
        check(
            output_name.as_deref() == Some(self.target_field.name.as_str()),
            "Output dependency selected/field identity mismatch",
        )?;
        if self.target_field.result_role == ProjectRowResultRole::GroupKey {
            return check(
                self.aggregate_result_fact.is_none(),
                "Group-key output cannot carry an aggregate fact",
            );
        }
        check(
            self.target_field.result_role == ProjectRowResultRole::AggregateResult,
            "Output dependency requires a grouped output role",
        )?;
        let Some(fact) = &self.aggregate_result_fact else {
            return Err(value_error(
                "Aggregate output dependency requires aggregate fact",
            ));
        };
        check(
            fact_output_name(fact) == self.target_field.name,
            "Aggregate output dependency fact identity mismatch",
        )?;
        let selected_expression = ast.get(target).expression;
        match fact {
            ProjectAnyAggregateResultFact::ProjectAggregateCompositionResultFact(fact) => check(
                fact.expression == selected_expression && fact.grouped,
                "Aggregate composition dependency identity mismatch",
            ),
            ProjectAnyAggregateResultFact::ProjectAggregateResultFact(fact) => check(
                matches!(selected_expression, Expr::CallExpr(_))
                    && semantic_name(ast, selected_expression).as_deref()
                        == Some(fact.function.as_str())
                    && i64::try_from(call_arguments(ast, selected_expression).len()).ok()
                        == Some(fact.argument_count)
                    && fact.grouped,
                "Aggregate output dependency selected-call mismatch",
            ),
        }
    }
}

/// py: `_project/aggregate_grouped_clause_facts.py:233`
#[derive(Clone, PartialEq, Eq)]
pub struct ProjectAggregateGroupedClauseReadiness {
    pub definition: crate::py::TableDefOrQueryDef,
    pub finalization: std::sync::Arc<crate::_project::aggregate_grouped_schema::ProjectAggregateGroupedSchemaFinalization>,
    pub status: crate::_project::aggregate_grouped_clause_facts::ProjectAggregateGroupedClauseReadinessStatus,
    pub reason: crate::_project::aggregate_grouped_clause_facts::ProjectAggregateGroupedClauseReadinessReason,
    pub dependency_facts: Vec<std::sync::Arc<crate::_project::aggregate_grouped_clause_facts::ProjectRelationClauseDependencyFact>>,
    pub limit_present: bool,
    pub diagnostics: Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>>,
    pub occurrence_facts: Option<Vec<std::sync::Arc<crate::_project::aggregate_grouped_clause_facts::ProjectRelationClauseDependencyFact>>>,
    pub satisfying: Option<std::sync::Arc<pietto_semantic::semantic::model::SatisfyingResultPredicateInfo>>,
}
impl ProjectAggregateGroupedClauseReadiness {
    /// py: line 233, the dataclass constructor: `occurrence_facts` and `satisfying` come from
    /// `_construction`.
    ///
    /// # Errors
    /// Python's `ValueError` from `__post_init__`.
    pub fn new(
        ast: &Ast,
        definition: _DerivedRelation,
        finalization: Arc<ProjectAggregateGroupedSchemaFinalization>,
        status: ProjectAggregateGroupedClauseReadinessStatus,
        reason: ProjectAggregateGroupedClauseReadinessReason,
        dependency_facts: Vec<Fact>,
        limit_present: bool,
        diagnostics: Diags,
        _construction: Option<Construction>,
    ) -> Result<Self> {
        let mut value = Self {
            definition,
            finalization,
            status,
            reason,
            dependency_facts,
            limit_present,
            diagnostics,
            occurrence_facts: None,
            satisfying: None,
        };
        if let Some((occurrences, satisfying)) = _construction {
            value.occurrence_facts = Some(occurrences);
            value.satisfying = satisfying;
        }
        value.__post_init__(ast, None)?;
        Ok(value)
    }

    /// py: line 259 (after `_construction` is applied: see [`Self::new`]; a given one is
    /// applied here too)
    ///
    /// # Errors
    /// Python's `ValueError` when the facts are not coherent with the finalization.
    pub fn __post_init__(&self, ast: &Ast, _construction: Option<&Construction>) -> Result<()> {
        use ProjectAggregateGroupedClauseReadinessReason as R;
        use ProjectAggregateGroupedClauseReadinessStatus as S;
        let occurrence_facts = _construction
            .map(|(occurrences, _)| occurrences)
            .or(self.occurrence_facts.as_ref());
        let satisfying = match _construction {
            Some((_, satisfying)) => satisfying.as_ref(),
            None => self.satisfying.as_ref(),
        };
        let dependency_facts = &self.dependency_facts;
        let satisfying_clause = *rel!(ast, &self.definition, satisfying_clause);
        if let Some(occurrences) = occurrence_facts {
            check(
                self.status == S::Concrete,
                "Complete clause occurrences require ready authority",
            )?;
            let summary = _dedupe_facts(occurrences);
            check(
                summary.len() == dependency_facts.len()
                    && summary
                        .iter()
                        .zip(dependency_facts)
                        .all(|(a, b)| Arc::ptr_eq(a, b)),
                "Clause occurrence ledger must retain the exact summary",
            )?;
            let expected = match satisfying_clause {
                None => Vec::new(),
                Some(clause) => {
                    _satisfying_dependency_occurrences(ast, ast.get(clause).expression)?
                }
            };
            let actual: Vec<NodeId> = occurrences
                .iter()
                .filter(|fact| fact.kind == ProjectRelationClauseDependencyKind::SatisfyingOutput)
                .map(|fact| source_id(&fact.source_occurrence))
                .collect();
            check(
                actual.len() == expected.len()
                    && actual
                        .iter()
                        .zip(&expected)
                        .all(|(a, b)| *a == name_or_call_raw(b)),
                "Satisfying references must retain every authored occurrence",
            )?;
            check(
                expected.is_empty() || satisfying.is_some(),
                "Satisfying occurrence evidence requires original typing",
            )?;
        }
        if let Some(satisfying) = satisfying {
            check(
                self.status == S::Concrete && Some(satisfying.clause) == satisfying_clause,
                "Satisfying typing requires its exact ready clause",
            )?;
        }
        let nested_status = self.finalization.state.status;
        if nested_status != ProjectRelationRowSchemaStatus::Concrete {
            let expected = _readiness_status(nested_status);
            return check(
                self.status == expected
                    && self.reason == R::SchemaFinalizationNonConcrete
                    && dependency_facts.is_empty()
                    && !self.limit_present,
                "Non-concrete finalization must be mirrored atomically",
            );
        }

        check(
            self.limit_present == rel!(ast, &self.definition, limit_clause).is_some(),
            "Concrete finalization requires exact limit presence",
        )?;

        match self.status {
            S::Concrete => {
                check(
                    self.reason == R::ClausesReady,
                    "Concrete clause readiness requires ready reason",
                )?;
                _validate_complete_dependency_facts(
                    ast,
                    &self.definition,
                    &self.finalization,
                    dependency_facts,
                )
            }
            _ if !dependency_facts.is_empty() => Err(value_error(
                "Non-ready clause readiness cannot carry partial facts",
            )),
            S::Unknown => check(
                matches!(
                    self.reason,
                    R::UnavailableClauseDependency
                        | R::InvalidClauseOutputReference
                        | R::InvalidClauseExpression
                ),
                "Unknown clause readiness reason mismatch",
            ),
            S::Deferred => check(
                self.reason == R::UnsupportedClauseFamily
                    && rel!(ast, &self.definition, group_by_clause).is_none()
                    && rel!(ast, &self.definition, order_by_clause).is_some()
                    && satisfying_clause.is_none(),
                "Deferred clause readiness reason mismatch",
            ),
            S::Blocked => check(
                matches!(
                    self.reason,
                    R::MissingRequiredClauseFact | R::ConflictingClauseFacts
                ),
                "Blocked clause readiness reason mismatch",
            ),
        }
    }
}

fn name_or_call_raw(occurrence: &NameExprOrCallExpr) -> NodeId {
    match *occurrence {
        NameExprOrCallExpr::NameExpr(id) => id.raw(),
        NameExprOrCallExpr::CallExpr(id) => id.raw(),
    }
}

fn name_or_call_expr(occurrence: &NameExprOrCallExpr) -> Expr {
    match *occurrence {
        NameExprOrCallExpr::NameExpr(id) => Expr::NameExpr(id),
        NameExprOrCallExpr::CallExpr(id) => Expr::CallExpr(id),
    }
}

/// py: `_project/aggregate_grouped_clause_facts.py:398`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct _OutputTarget {
    pub item: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SelectItem>,
    pub field: std::sync::Arc<crate::_project::model::ProjectRowField>,
    pub aggregate_fact: Option<crate::_project::model::ProjectAnyAggregateResultFact>,
}

/// py: `_project/aggregate_grouped_clause_facts.py:405`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct _Evidence {
    pub group_keys: Vec<crate::_project::aggregate_grouped_schema::ProjectAnyGroupKeyFact>,
    pub outputs: indexmap::IndexMap<
        String,
        std::sync::Arc<crate::_project::aggregate_grouped_clause_facts::_OutputTarget>,
    >,
    pub missing: bool,
    pub conflicting: bool,
}

/// py: `_project/aggregate_grouped_clause_facts.py:412`: `readiness`, carrying the errors a
/// single file reports of its relation when it is not ready. `resolved` is what resolution made
/// of the relation's row.
pub fn with_single_file_grouping_diagnostics(
    ast: &mut Ast,
    readiness: &Readiness,
    resolved: &ProjectRelationRowSchemaState,
    input_schema: &Arc<ProjectRowSchema>,
    let_scope_facts: Option<&Arc<ProjectRelationLetScopeFacts>>,
) -> Readiness {
    if readiness.status == ProjectAggregateGroupedClauseReadinessStatus::Concrete {
        return Arc::clone(readiness);
    }
    let mut diagnostics = _single_file_grouping_diagnostics(
        ast,
        &readiness.definition,
        input_schema,
        let_scope_facts,
    );
    if diagnostics.is_empty() && !input_schema.is_unknown {
        let schema = project_row_schema_to_semantic_row_schema(input_schema, false);
        diagnostics = selected_let_errors(ast, &readiness.definition, &schema);
    }
    // Resolution names each unknown field that is selected, but only over a row that it knows.
    if resolved.reason == ProjectRelationRowSchemaReason::UpstreamDeferred {
        diagnostics.extend(unknown_selected_fields(
            ast,
            &readiness.definition,
            input_schema,
        ));
        diagnostics.sort_by_key(_order_key);
    }
    if diagnostics.is_empty() {
        return Arc::clone(readiness);
    }
    // `replace`: `occurrence_facts` and `satisfying` (init=False) start over as None, which
    // a non-ready readiness holds anyway.
    let replaced = ProjectAggregateGroupedClauseReadiness {
        diagnostics,
        occurrence_facts: None,
        satisfying: None,
        ..(**readiness).clone()
    };
    must(replaced.__post_init__(ast, None));
    Arc::new(replaced)
}

/// The error of each output that is the name of neither an input field nor a `let`.
fn unknown_selected_fields(
    ast: &Ast,
    definition: &_DerivedRelation,
    input_schema: &Arc<ProjectRowSchema>,
) -> Diags {
    let schema = project_row_schema_to_semantic_row_schema(input_schema, false);
    if schema.is_unknown {
        return Vec::new();
    }
    let bindings =
        rel!(ast, definition, let_clause).map_or(&[][..], |clause| &ast.get(clause).bindings);
    let (mut outputs, mut errors) = (HashSet::new(), Vec::new());
    for item in rel!(ast, definition, select_items) {
        let expression = ast.get(*item).expression;
        let field = match expression {
            Expr::NameExpr(id) => NameExprOrDottedNameExpr::NameExpr(id),
            Expr::DottedNameExpr(id) => NameExprOrDottedNameExpr::DottedNameExpr(id),
            _ => continue,
        };
        let is_let = name_of(ast, expression).is_some_and(|name| {
            bindings
                .iter()
                .any(|binding| ast.get(*binding).name == name)
        });
        // A repeated output name is PIE-S2305 alone.
        if outputs.insert(semantic_group_by::_projection_output_name(ast, *item))
            && !is_let
            && semantic_group_by::_resolve_input_field(
                ast,
                &group_by_derived(definition),
                expression,
                &schema,
            )
            .is_none()
        {
            errors.push(semantic_group_by::unknown_read(ast, &field, "", &schema));
        }
    }
    errors
}

/// The error of each `let` that a grouped projection selects by its name and that is no key.
fn selected_let_errors(ast: &Ast, definition: &_DerivedRelation, schema: &Arc<RowSchema>) -> Diags {
    let mut errors = Vec::new();
    pietto_semantic::semantic::let_bindings::_invalid_binding_names(
        ast,
        &let_derived(definition),
        schema,
        &mut errors,
        false,
        &BTreeSet::new(),
    );
    errors
}

/// The expressions' kinds a single file's root walk refuses to read alone (py 528-536).
fn reads_otherwise(expression: Expr) -> bool {
    matches!(
        expression,
        Expr::CapturedFieldExpr(_)
            | Expr::CollectRelationExpr(_)
            | Expr::RelationExistsExpr(_)
            | Expr::RelationMembershipExpr(_)
            | Expr::RelationScalarExpr(_)
    )
}

/// The calls in `select_items` of a relationship that the file of `definition` declares or imports.
fn relationship_calls(
    ast: &Ast,
    shadows: &ShadowScope,
    definition: &_DerivedRelation,
    select_items: &[Id<SelectItem>],
) -> Vec<Expr> {
    let mut pending: Vec<Expr> = (select_items.iter())
        .map(|item| ast.get(*item).expression)
        .collect();
    let mut calls = Vec::new();
    while let Some(node) = pending.pop() {
        pending.extend(agg::child_expressions(ast, node));
        if let Expr::CallExpr(call) = node {
            let name = agg::callee_name(ast, call);
            if !BUILTIN_FUNCTIONS.contains_key(&name)
                && !SPECIAL_BUILTIN_FUNCTION_NAMES.contains(&name.as_str())
                && !agg::SEMANTIC_AGGREGATE_NAMES.contains(&name.as_str())
                && !agg::GROUP_TEST_AGGREGATE_NAMES.contains(&name.as_str())
            {
                calls.push((name, node));
            }
        }
    }
    if calls.is_empty() {
        return Vec::new();
    }
    let path = &rel!(ast, definition, span).path;
    let imports = shadows.imports(ast);
    calls.retain(|(name, _)| {
        imports.iter().any(|(file, kind, declared)| {
            *kind == ModuleDeclarationKind::Relationship && declared == name && file == path
        })
    });
    calls.into_iter().map(|(_, call)| call).collect()
}

/// py: `_project/aggregate_grouped_clause_facts.py:428`: the errors a single file reports of
/// a relation's aggregate calls and projection, grouping, grouped ORDER BY, `having` and
/// LIMIT, checked over the relation's input row (see the Python docstring).
pub fn _single_file_grouping_diagnostics(
    ast: &mut Ast,
    definition: &_DerivedRelation,
    input_schema: &Arc<ProjectRowSchema>,
    let_scope_facts: Option<&Arc<ProjectRelationLetScopeFacts>>,
) -> Diags {
    if input_schema.is_unknown {
        return Vec::new();
    }
    let schema = project_row_schema_to_semantic_row_schema(input_schema, true);
    let lets = admitted_let_expressions(ast, let_scope_facts, definition, &schema);
    let bound: BTreeSet<String> = match *rel!(ast, definition, let_clause) {
        None => BTreeSet::new(),
        Some(clause) => ast
            .get(clause)
            .bindings
            .iter()
            .map(|binding| ast.get(*binding).name.clone())
            .collect(),
    };
    let nested: HashSet<&str> = input_schema
        .fields
        .iter()
        .filter(|(_, field)| is_nested_relation_field(Some(field)))
        .map(|(name, _)| name.as_str())
        .collect();
    let select_items = rel!(ast, definition, select_items).clone();
    let group_by_clause = *rel!(ast, definition, group_by_clause);
    let mut roots: Vec<(Expr, bool)> = select_items
        .iter()
        .map(|item| (ast.get(*item).expression, false))
        .collect();
    let group_items: Vec<Id<GroupByItem>> = group_by_clause
        .map(|clause| ast.get(clause).items.clone())
        .unwrap_or_default();
    roots.extend(
        group_items
            .iter()
            .map(|item| (key_expr(ast.get(*item).key), false)),
    );
    let keyed = group_by_clause.is_some()
        && group_items
            .iter()
            .any(|item| admits_nested_key(ast, key_expr(ast.get(*item).key), definition, false));
    let admitted: HashSet<NodeId> = roots
        .iter()
        .filter(|(root, _)| {
            keyed
                && match *root {
                    Expr::NameExpr(id) => nested.contains(ast.get(id).name.as_str()),
                    Expr::DottedNameExpr(id) => ast
                        .get(id)
                        .parts
                        .last()
                        .is_some_and(|part| nested.contains(part.as_str())),
                    _ => false,
                }
                && is_nested_group_key(ast, *root, definition)
        })
        .map(|(root, _)| root.raw())
        .collect();
    if let Some(clause) = *rel!(ast, definition, order_by_clause) {
        roots.extend(
            ast.get(clause)
                .items
                .iter()
                .map(|item| (ast.get(*item).expression, false)),
        );
    }
    if let Some(clause) = *rel!(ast, definition, satisfying_clause) {
        roots.push((ast.get(clause).expression, false));
    }
    let mut otherwise = false;
    let mut read: HashSet<String> = HashSet::new();
    while let Some((node, in_fraction)) = roots.pop() {
        let arguments = call_arguments(ast, node).to_vec();
        let name = semantic_name(ast, node);
        if matches!(node, Expr::CallExpr(_))
            && name
                .as_deref()
                .is_some_and(|name| agg::FLOAT_STATISTIC_AGGREGATE_NAMES.contains(&name))
            && arguments
                .first()
                .and_then(|argument| name_of(ast, *argument))
                .is_some_and(|argument| lets.contains_key(argument))
        {
            continue;
        }
        // An `any(...)` is a Bool, whose body has its own check.
        if admitted.contains(&node.raw()) || matches!(node, Expr::AnyExpr(_)) {
            continue;
        }
        if let Some(own) = name_of(ast, node)
            && lets.contains_key(own)
            && !in_fraction
        {
            if read.insert(own.to_owned()) {
                roots.push((lets[own], false));
            }
            continue;
        }
        let refused = match node {
            Expr::NameExpr(id) => nested.contains(ast.get(id).name.as_str()),
            Expr::DottedNameExpr(id) => ast
                .get(id)
                .parts
                .last()
                .is_some_and(|part| nested.contains(part.as_str())),
            other => reads_otherwise(other),
        };
        if refused {
            otherwise = true;
            break;
        }
        let fraction = (matches!(node, Expr::CallExpr(_))
            && name.as_deref() == Some("quantile")
            && arguments.len() == 2)
            .then(|| arguments[1]);
        for child in agg::child_expressions(ast, node) {
            roots.push((child, in_fraction || Some(child) == fraction));
        }
    }
    let qualifier = qualifier(ast, definition);

    let checked_otherwise = |ast: &mut Ast| -> Diags {
        let mut found = _generator_errors(
            ast,
            definition,
            &schema,
            let_scope_facts,
            Some(&qualifier),
            &BTreeSet::new(),
        );
        found.extend(_call_argument_errors(
            ast,
            definition,
            &schema,
            let_scope_facts,
            Some(&qualifier),
        ));
        found.sort_by_key(_order_key);
        found
    };
    if otherwise {
        return checked_otherwise(ast);
    }
    let mut types = ValueTypes::from_items(
        let_scope_facts
            .map(|facts| facts.expression_value_types.clone())
            .unwrap_or_default(),
    );
    // The project writes the predicate of a relationship in the place of its call elsewhere: here
    // the call is a Bool and no unknown function.
    let shadows = ShadowScope::current();
    for call in relationship_calls(ast, &shadows, definition, &select_items) {
        types.insert(call, agg::BOOL_VALUE_TYPE.clone());
    }
    let mut typed: Diags = Vec::new();
    // The errors of these outputs that no other list below holds.
    let mut inner: Diags = Vec::new();
    let mut reported: BTreeSet<Arc<Diagnostic>> = BTreeSet::new();
    for &item in &select_items {
        let expression = ast.get(item).expression;
        let mut found: Diags = Vec::new();
        let cx = Infer {
            field_qualifier: Some(&qualifier),
            bare_value_types: let_scope_facts.map(|facts| &facts.binding_value_types),
            bare_value_expressions: Some(Lets::Plain(&lets)),
            suppressed_unknown_names: Some(&bound),
            allow_aggregate_projection: _is_direct_aggregate_projection(ast, item),
            ..Infer::new(&shadows, &schema, true)
        };
        if !agg::is_semantic_aggregate_call(ast, expression) {
            for leaf in agg::aggregate_composition_leaves(ast, expression).unwrap_or_default() {
                if agg::is_semantic_aggregate_call(ast, leaf) {
                    let leaf_cx = Infer {
                        allow_aggregate_projection: true,
                        ..cx
                    };
                    _infer(ast, leaf, &leaf_cx, &mut types, &mut found, None);
                }
            }
        }
        infer_row_expression_in(ast, expression, &cx, &mut types, &mut found, None, &[]);
        reported.extend(found.iter().cloned());
        if agg::contains_semantic_aggregate(ast, expression) {
            let errors = (found.iter()).filter(|item| {
                item.severity == Severity::Error
                    && item.code != "PIE-S2102"
                    && !_GROUPING_CODES.contains(&item.code.as_str())
            });
            inner.extend(errors.cloned());
            typed.extend(found);
        }
    }
    let lets_by_relation: IndexMap<_, _> =
        IndexMap::from([(schemas_derived(definition), lets.clone())]);
    let (output_schema, projected) = pietto_semantic::semantic::relation_schemas::_project_schema(
        ast,
        &schemas_derived(definition),
        &schema,
        CheckMode::Strict,
        Some(&types.items),
        Some(&lets_by_relation),
        Some(&IndexMap::new()),
        Some(&reported),
        None,
        true,
    );
    let mut plain_lets: HashSet<SpanKey> = HashSet::new();
    let mut pending: Vec<Expr> = select_items
        .iter()
        .map(|item| ast.get(*item).expression)
        .filter(|expression| !agg::contains_semantic_aggregate(ast, *expression))
        .collect();
    while let Some(node) = pending.pop() {
        pending.extend(agg::child_expressions(ast, node));
        if name_of(ast, node).is_some_and(|name| lets.contains_key(name)) {
            plain_lets.insert(_span_key(ast, node));
        }
    }
    if projected
        .iter()
        .any(|item| item.code == "PIE-S2102" && plain_lets.contains(&location_key(item)))
    {
        let mut found = checked_otherwise(ast);
        if found.is_empty() {
            found = selected_let_errors(ast, definition, &schema);
        }
        if !found.is_empty() {
            return found;
        }
        return (projected.into_iter())
            .filter(|item| {
                item.code == "PIE-S2102" && item.message.ends_with(" is not a GROUP BY key")
            })
            .collect();
    }
    let mut having: Diags = Vec::new();
    if rel!(ast, definition, satisfying_clause).is_some() {
        let script = script_of(ast, definition);
        let semantic = semantic_derived(definition);
        let value_types: IndexMap<_, _> = let_scope_facts
            .map(|facts| IndexMap::from([(semantic, facts.value_types.clone())]))
            .unwrap_or_default();
        (_, having) = pietto_semantic::semantic::satisfying::check_satisfying_clauses(
            ast,
            script,
            &IndexMap::new(),
            &IndexMap::new(),
            &IndexMap::from([(semantic, Arc::clone(&output_schema))]),
            Some(&IndexMap::from([(semantic, lets.clone())])),
            Some(&value_types),
            None,
            false,
            Some(&types.items),
            Some(&IndexMap::from([(semantic, Arc::clone(&schema))])),
        );
    }
    let window_outputs: HashSet<String> = select_items
        .iter()
        .filter(|item| matches!(ast.get(**item).expression, Expr::WindowExpr(_)))
        .filter_map(|item| ast.get(*item).alias.clone())
        .collect();
    let window_keys: HashSet<SpanKey> = rel!(ast, definition, order_by_clause)
        .map(|clause| ast.get(clause).items.clone())
        .unwrap_or_default()
        .iter()
        .map(|item| ast.get(*item).expression)
        .filter(|expression| {
            name_of(ast, *expression).is_some_and(|name| window_outputs.contains(name))
        })
        .map(|expression| _span_key(ast, expression))
        .collect();
    let plain: Vec<Span> = select_items
        .iter()
        .filter(|item| !agg::contains_semantic_aggregate(ast, ast.get(**item).expression))
        .map(|item| ast.get(*item).span.clone())
        .collect();
    let script = script_of(ast, definition);
    let limits = pietto_semantic::semantic::relation_limits::check_relation_limits(ast, script);

    let kept = |ast: &Ast, diagnostic: &Arc<Diagnostic>| -> bool {
        diagnostic.severity == Severity::Error
            && (_GROUPING_CODES.contains(&diagnostic.code.as_str())
                || limits.contains(diagnostic)
                || (having.contains(diagnostic)
                    && _HAVING_CODES.contains(&diagnostic.code.as_str()))
                || (projected.contains(diagnostic)
                    && !plain.iter().any(|span| {
                        pietto_semantic::semantic::analyzer::_within(
                            ast,
                            &diagnostic.location,
                            span.clone(),
                        )
                    })))
            && !(diagnostic.code == "PIE-S2321" && window_keys.contains(&location_key(diagnostic)))
    };
    let first: Diags = typed
        .iter()
        .chain(&projected)
        .filter(|item| kept(ast, item))
        .cloned()
        .collect();
    let refused: BTreeSet<SpanKey> = first.iter().map(|item| location_key(item)).collect();
    let tested: Diags = _generator_errors(
        ast,
        definition,
        &schema,
        let_scope_facts,
        Some(&qualifier),
        &refused,
    )
    .into_iter()
    .filter(|item| !first.contains(item))
    .collect();
    let mut retained: Diags = first.clone();
    retained.extend(
        typed
            .iter()
            .filter(|item| item.code == "PIE-S2102" && !tested.contains(item))
            .cloned(),
    );
    retained.extend(tested.iter().cloned());
    inner.retain(|item| !retained.contains(item));
    retained.extend(inner);
    retained.extend(
        having
            .iter()
            .chain(&limits)
            .filter(|item| kept(ast, item))
            .cloned(),
    );
    retained.sort_by_key(_order_key);
    let mut declared: IndexMap<SpanKey, (String, String)> = IndexMap::new();
    let mut nodes: Vec<Expr> = select_items
        .iter()
        .map(|item| ast.get(*item).expression)
        .collect();
    while let Some(node) = nodes.pop() {
        nodes.extend(agg::child_expressions(ast, node));
        // The field is the first argument, also of `quantile(price, 0.5)`.
        let arguments = call_arguments(ast, node);
        if !matches!(node, Expr::CallExpr(_)) || arguments.is_empty() {
            continue;
        }
        // A `let` name reads as its value, so `let x = price` with `median(x)` names the alias
        // of `price`, as a single file does; at most one read per binding, as a binding that
        // reads itself is reported where it is bound.
        let mut argument = arguments[0];
        for _ in 0..lets.len() {
            let Expr::NameExpr(id) = argument else { break };
            let Some(value) = lets.get(&ast.get(id).name) else {
                break;
            };
            argument = *value;
        }
        let name = match argument {
            Expr::NameExpr(id) => Some(ast.get(id).name.clone()),
            Expr::DottedNameExpr(id) if ast.get(id).parts.len() == 2 => {
                ast.get(id).parts.last().cloned()
            }
            _ => None,
        };
        let field = name.and_then(|name| input_schema.fields.get(&name));
        if let Some(field) = field
            && let Some(field_def) = field.field_def
        {
            let written = &ast.get(ast.get(field_def).type_expr).name;
            if *written != field.resolved_type.name {
                declared.insert(
                    _span_key(ast, node),
                    (field.resolved_type.name.clone(), written.clone()),
                );
            }
        }
    }
    retained
        .iter()
        .map(|item| _declared_type_name(ast, item, &declared))
        .collect()
}

/// py: `_project/aggregate_grouped_clause_facts.py:809`
pub fn _declared_type_name(
    ast: &Ast,
    diagnostic: &Arc<Diagnostic>,
    declared: &IndexMap<SpanKey, (String, String)>,
) -> Arc<Diagnostic> {
    if diagnostic.code != "PIE-S2314" {
        return Arc::clone(diagnostic);
    }
    let Some((resolved, written)) = declared.get(&location_key(diagnostic)) else {
        return Arc::clone(diagnostic);
    };
    // A hint is the end of the message.
    let hint = (diagnostic.suggestion.as_ref())
        .and_then(|hint| hint.as_str())
        .map_or_else(String::new, |hint| format!("; {hint}"));
    let suffix = format!("got {resolved}{hint}");
    let Some(head) = diagnostic.message.strip_suffix(suffix.as_str()) else {
        return Arc::clone(diagnostic);
    };
    // The written alias, with the type it stands for as its definition writes it, such as
    // `Decimal(15, 2)`, as a single file names it; the resolved name where that is not one text.
    Arc::new(Diagnostic {
        message: pyvalue::pycat!(
            head,
            "got ",
            written,
            " (",
            alias_base_text(ast, written).unwrap_or_else(|| resolved.clone()),
            ")",
            hint
        ),
        ..(**diagnostic).clone()
    })
}

/// The one base type text of the type aliases named `name` in the project, if they agree.
pub(crate) fn alias_base_text(ast: &Ast, name: &str) -> Option<String> {
    use pietto_ast::ast_nodes::TypeDef;
    let texts: BTreeSet<String> = ast
        .ids()
        .filter_map(|raw| ast.cast::<TypeDef>(raw))
        .filter(|id| ast.get(*id).name == name)
        .map(|id| {
            pietto_semantic::semantic::expressions::_type_expression_text(ast, ast.get(id).base)
        })
        .collect();
    match texts.len() {
        1 => texts.into_iter().next(),
        _ => None,
    }
}

/// py: `_project/aggregate_grouped_clause_facts.py:825`
pub fn _span_key(ast: &Ast, node: Expr) -> SpanKey {
    span_key_of(&span_of(ast, node.raw()))
}

/// py: `_project/aggregate_grouped_clause_facts.py:829`: the errors a single file reports of
/// each generator call in a SELECT item, but a call at a position in `refused`.
pub fn _generator_errors(
    ast: &mut Ast,
    definition: &_DerivedRelation,
    schema: &Arc<RowSchema>,
    let_scope_facts: Option<&Arc<ProjectRelationLetScopeFacts>>,
    qualifier: Option<&str>,
    refused: &BTreeSet<SpanKey>,
) -> Diags {
    let lets: IndexMap<String, Expr> = let_scope_facts
        .map(|facts| facts.binding_expressions.clone())
        .unwrap_or_default();
    let shadows = ShadowScope::current();
    let mut found: Diags = Vec::new();
    for item in rel!(ast, definition, select_items).clone() {
        let root = ast.get(item).expression;
        let mut pending = vec![root];
        while let Some(node) = pending.pop() {
            pending.extend(agg::child_expressions(ast, node));
            let tests: Vec<Expr> = call_arguments(ast, node)
                .iter()
                .filter_map(|argument| match *argument {
                    Expr::GeneratorExpr(id) => ast.get(id).condition,
                    _ => None,
                })
                .collect();
            if tests.is_empty() || refused.contains(&_span_key(ast, node)) {
                continue;
            }
            let mut types = ValueTypes::from_items(
                let_scope_facts
                    .map(|facts| facts.expression_value_types.clone())
                    .unwrap_or_default(),
            );
            let mut typed: Diags = Vec::new();
            let cx = Infer {
                field_qualifier: qualifier,
                bare_value_types: let_scope_facts.map(|facts| &facts.value_types),
                bare_value_expressions: Some(Lets::Plain(&lets)),
                ..Infer::new(&shadows, schema, true)
            };
            infer_row_expression_in(ast, node, &cx, &mut types, &mut typed, None, &[]);
            let own = if node == root {
                let alias = ast.get(item).alias.clone();
                pietto_semantic::semantic::group_by::_aggregate_output_field(
                    ast,
                    item,
                    &group_by_derived(definition),
                    schema,
                    alias.as_deref(),
                    Some(&types.items),
                    Some(&lets),
                    Some(&IndexMap::new()),
                    false,
                    None,
                    None,
                )
                .1
            } else {
                Vec::new()
            };
            if own.is_empty() {
                let spans: Vec<Span> = tests.iter().map(|test| span_of(ast, test.raw())).collect();
                found.extend(typed.into_iter().filter(|diagnostic| {
                    diagnostic.severity == Severity::Error
                        && !_GROUPING_CODES.contains(&diagnostic.code.as_str())
                        && spans.iter().any(|span| {
                            pietto_semantic::semantic::analyzer::_within(
                                ast,
                                &diagnostic.location,
                                span.clone(),
                            )
                        })
                }));
            } else {
                found.extend(own);
            }
        }
    }
    found
}

/// py: `_project/aggregate_grouped_clause_facts.py:906`: the refusal a single file reports of
/// each `count_distinct(a, b, ...)` and `first`/`last` item, each read by itself.
pub fn _call_argument_errors(
    ast: &mut Ast,
    definition: &_DerivedRelation,
    schema: &Arc<RowSchema>,
    let_scope_facts: Option<&Arc<ProjectRelationLetScopeFacts>>,
    qualifier: Option<&str>,
) -> Diags {
    let lets = admitted_let_expressions(ast, let_scope_facts, definition, schema);
    let shadows = ShadowScope::current();
    let mut found: Diags = Vec::new();
    for item in rel!(ast, definition, select_items).clone() {
        let root = ast.get(item).expression;
        let mut pending = vec![root];
        while let Some(node) = pending.pop() {
            pending.extend(agg::child_expressions(ast, node));
            let ordered = node == root
                && semantic_name(ast, node).is_some_and(|name| {
                    agg::ORDERED_VALUE_AGGREGATE_NAMES.contains(&name.as_str())
                });
            if !ordered && !agg::is_count_distinct_tuple(ast, node) {
                continue;
            }
            let Expr::CallExpr(call) = node else {
                panic!("AssertionError: a checked call is a CallExpr");
            };
            let value = if ordered {
                ast.get(call).arguments.first().copied()
            } else {
                None
            };
            let mut types = ValueTypes::from_items(
                let_scope_facts
                    .map(|facts| facts.expression_value_types.clone())
                    .unwrap_or_default(),
            );
            let value_is_let = value
                .and_then(|value| name_of(ast, value))
                .is_some_and(|name| lets.contains_key(name));
            let cx = Infer {
                field_qualifier: qualifier,
                bare_value_types: let_scope_facts.map(|facts| {
                    if value_is_let {
                        &facts.binding_value_types
                    } else {
                        &facts.value_types
                    }
                }),
                bare_value_expressions: Some(Lets::Plain(&lets)),
                ..Infer::new(&shadows, schema, true)
            };
            infer_row_expression_in(ast, node, &cx, &mut types, &mut Vec::new(), None, &[]);
            if ordered {
                let alias = ast.get(item).alias.clone();
                found.extend(
                    pietto_semantic::semantic::group_by::_aggregate_output_field(
                        ast,
                        item,
                        &group_by_derived(definition),
                        schema,
                        alias.as_deref(),
                        Some(&types.items),
                        Some(&lets),
                        Some(&IndexMap::new()),
                        false,
                        None,
                        None,
                    )
                    .1,
                );
            } else {
                found.extend(
                    pietto_semantic::semantic::group_by::count_distinct_tuple_checked(
                        ast,
                        call,
                        Some(&types.items),
                        Some(&IndexMap::new()),
                        Some(&lets),
                        false,
                    )
                    .1,
                );
            }
        }
    }
    found
}

/// py: `_project/aggregate_grouped_clause_facts.py:979`: a single file's order of one
/// relation's diagnostics (a Rust diagnostic always has a location).
pub fn _order_key(diagnostic: &Arc<Diagnostic>) -> (i64, i64, String) {
    let location = &diagnostic.location;
    (location.line, location.column, diagnostic.code.clone())
}

/// py: `_project/aggregate_grouped_clause_facts.py:991`
pub const _GROUPING_CODES: &[&str] = &[
    "PIE-S2104",
    "PIE-S2304",
    "PIE-S2310",
    "PIE-S2311",
    "PIE-S2312",
    "PIE-S2313",
    "PIE-S2314",
    "PIE-S2315",
    "PIE-S2318",
    "PIE-S2319",
    "PIE-S2320",
    "PIE-S2321",
    "PIE-S2323",
    "PIE-S2324",
    "PIE-S2325",
    "PIE-S2326",
    "PIE-S2327",
];

/// py: `_project/aggregate_grouped_clause_facts.py:1013`
pub const _HAVING_CODES: &[&str] = &["PIE-S2105", "PIE-S2202", "PIE-S2308", "PIE-S2395"];

/// py: `_project/aggregate_grouped_clause_facts.py:1016`: atomic private clause facts over
/// exactly one schema finalization.
pub fn build_project_aggregate_grouped_clause_readiness(
    ast: &mut Ast,
    definition: &_DerivedRelation,
    input_schema: &Arc<ProjectRowSchema>,
    upstream_symbol: &Arc<ProjectSymbol>,
    fallback_path: &pyvalue::PyStr,
    let_scope_facts: Option<&Arc<ProjectRelationLetScopeFacts>>,
    let_computed_keys: bool,
    pretyped_arguments: Option<&IndexMap<Expr, Arc<ProjectNoJoinScalarExpression>>>,
) -> Readiness {
    let finalization = build_project_aggregate_grouped_schema_finalization(
        ast,
        definition,
        input_schema,
        upstream_symbol,
        fallback_path,
        let_scope_facts,
        let_computed_keys,
        pretyped_arguments,
    );
    _readiness_of_finalization(
        ast,
        definition,
        input_schema,
        upstream_symbol,
        fallback_path,
        &finalization,
        let_scope_facts,
        let_computed_keys,
    )
}

/// The builder after its one schema finalization (Python's test seam: the finalizer is
/// replaced): a non-concrete finalization is mirrored before any clause is inspected.
pub fn _readiness_of_finalization(
    ast: &mut Ast,
    definition: &_DerivedRelation,
    input_schema: &Arc<ProjectRowSchema>,
    upstream_symbol: &Arc<ProjectSymbol>,
    fallback_path: &pyvalue::PyStr,
    finalization: &Arc<ProjectAggregateGroupedSchemaFinalization>,
    let_scope_facts: Option<&Arc<ProjectRelationLetScopeFacts>>,
    let_computed_keys: bool,
) -> Readiness {
    use ProjectAggregateGroupedClauseReadinessReason as R;
    if finalization.state.status != ProjectRelationRowSchemaStatus::Concrete {
        return Arc::new(must(ProjectAggregateGroupedClauseReadiness::new(
            ast,
            definition.clone(),
            Arc::clone(finalization),
            _readiness_status(finalization.state.status),
            R::SchemaFinalizationNonConcrete,
            Vec::new(),
            false,
            Vec::new(),
            None,
        )));
    }

    let evidence = _retained_evidence(
        ast,
        definition,
        input_schema,
        upstream_symbol,
        fallback_path,
        finalization,
        let_scope_facts,
        let_computed_keys,
    );
    _readiness_of_evidence(
        ast,
        definition,
        input_schema,
        upstream_symbol,
        finalization,
        &evidence,
        let_scope_facts,
    )
}

/// The builder after its retained evidence (Python's test seams: the group-key and output
/// helpers are replaced): missing evidence blocks before conflicting, both before any clause.
pub fn _readiness_of_evidence(
    ast: &mut Ast,
    definition: &_DerivedRelation,
    input_schema: &Arc<ProjectRowSchema>,
    upstream_symbol: &Arc<ProjectSymbol>,
    finalization: &Arc<ProjectAggregateGroupedSchemaFinalization>,
    evidence: &_Evidence,
    let_scope_facts: Option<&Arc<ProjectRelationLetScopeFacts>>,
) -> Readiness {
    use ProjectAggregateGroupedClauseReadinessReason as R;
    use ProjectAggregateGroupedClauseReadinessStatus as S;
    let failed = |ast: &Ast, status, reason| {
        _failed_readiness(ast, definition, finalization, status, reason)
    };
    if evidence.missing {
        return failed(ast, S::Blocked, R::MissingRequiredClauseFact);
    }
    if evidence.conflicting {
        return failed(ast, S::Blocked, R::ConflictingClauseFacts);
    }

    let mut satisfying = None;
    let mut satisfying_facts: Vec<Fact> = Vec::new();
    let mut satisfying_status = None;
    let mut satisfying_reason = None;
    let has_satisfying = rel!(ast, definition, satisfying_clause).is_some();
    if has_satisfying {
        (
            satisfying_facts,
            satisfying_status,
            satisfying_reason,
            satisfying,
        ) = _satisfying_facts(
            ast,
            definition,
            input_schema,
            finalization,
            &evidence.outputs,
            let_scope_facts,
        );
    }

    let mut order_facts: Vec<Fact> = Vec::new();
    let mut order_status = None;
    let mut order_reason = None;
    let grouped = rel!(ast, definition, group_by_clause).is_some();
    if grouped {
        (order_facts, order_status, order_reason) = _grouped_order_facts(
            ast,
            definition,
            input_schema,
            &evidence.group_keys,
            &evidence.outputs,
            let_scope_facts,
        );
    }

    let internal_reasons = [satisfying_reason, order_reason];
    if internal_reasons.contains(&Some(R::MissingRequiredClauseFact)) {
        return failed(ast, S::Blocked, R::MissingRequiredClauseFact);
    }
    if internal_reasons.contains(&Some(R::ConflictingClauseFacts)) {
        return failed(ast, S::Blocked, R::ConflictingClauseFacts);
    }

    let mut facts: Vec<Fact> = evidence
        .group_keys
        .iter()
        .map(|fact| {
            Arc::new(must(ProjectRelationClauseDependencyFact::new(
                ast,
                ProjectRelationClauseDependencyKind::GroupKeyInput,
                Source::GroupByItem(key_item(fact)),
                Target::ProjectAnyGroupKeyFact(fact.clone()),
                fact.key_field(),
                None,
            )))
        })
        .collect();

    if has_satisfying {
        if let Some(reason) = satisfying_reason {
            let status = satisfying_status.expect("a failed satisfying check has a status");
            return failed(ast, status, reason);
        }
        facts.extend(satisfying_facts);
    }

    if grouped {
        if let Some(reason) = order_reason {
            let status = order_status.expect("a failed grouped order has a status");
            return failed(ast, status, reason);
        }
        facts.extend(order_facts);
    } else if let Some(reason) = _no_group_order_reason(
        ast,
        definition,
        input_schema,
        upstream_symbol,
        let_scope_facts,
    ) {
        let status = if reason == R::UnsupportedClauseFamily {
            S::Deferred
        } else {
            S::Unknown
        };
        return failed(ast, status, reason);
    }

    if !_valid_limit(ast, definition) {
        return failed(ast, S::Unknown, R::InvalidClauseExpression);
    }

    let limit_present = rel!(ast, definition, limit_clause).is_some();
    Arc::new(must(ProjectAggregateGroupedClauseReadiness::new(
        ast,
        definition.clone(),
        Arc::clone(finalization),
        S::Concrete,
        R::ClausesReady,
        _dedupe_facts(&facts),
        limit_present,
        Vec::new(),
        Some((facts, satisfying)),
    )))
}

/// py: `_project/aggregate_grouped_clause_facts.py:1195`
pub fn _retained_evidence(
    ast: &Ast,
    definition: &_DerivedRelation,
    input_schema: &Arc<ProjectRowSchema>,
    upstream_symbol: &Arc<ProjectSymbol>,
    fallback_path: &pyvalue::PyStr,
    finalization: &Arc<ProjectAggregateGroupedSchemaFinalization>,
    let_scope_facts: Option<&Arc<ProjectRelationLetScopeFacts>>,
    let_computed_keys: bool,
) -> Arc<_Evidence> {
    let mut missing = false;
    let mut conflicting = false;
    let mut group_keys: Vec<ProjectAnyGroupKeyFact> = Vec::new();
    if let Some(clause) = *rel!(ast, definition, group_by_clause) {
        let group_facts = match let_scope_facts {
            None => build_project_group_key_schema_facts(
                ast,
                definition,
                input_schema,
                upstream_symbol,
                fallback_path,
            ),
            Some(facts) => match &_build_project_group_key_schema_attempt(
                ast,
                definition,
                input_schema,
                upstream_symbol,
                fallback_path,
                Some(facts),
                let_computed_keys,
            )
            .facts
            {
                Some(_AggregateGroupedSchemaFacts::ProjectGroupKeySchemaFacts(facts)) => {
                    Some(Arc::clone(facts))
                }
                _ => None,
            },
        };
        (group_keys, missing, conflicting) = _retained_group_keys(
            &ast.get(clause).items,
            input_schema,
            finalization,
            let_scope_facts,
            group_facts,
        );
    }

    let (outputs, output_missing, output_conflicting) =
        _output_targets(ast, definition, finalization);
    Arc::new(_Evidence {
        group_keys,
        outputs,
        missing: missing || output_missing,
        conflicting: conflicting || output_conflicting,
    })
}

/// `_retained_evidence`'s check of the retained group-key facts (Python's test seam: the
/// group-key helper is replaced): `(group_keys, missing, conflicting)`.
pub fn _retained_group_keys(
    expected_items: &[Id<GroupByItem>],
    input_schema: &Arc<ProjectRowSchema>,
    finalization: &Arc<ProjectAggregateGroupedSchemaFinalization>,
    let_scope_facts: Option<&Arc<ProjectRelationLetScopeFacts>>,
    group_facts: Option<Arc<ProjectGroupKeySchemaFacts>>,
) -> (Vec<ProjectAnyGroupKeyFact>, bool, bool) {
    let mut missing = false;
    let mut conflicting = false;
    let mut group_keys: Vec<ProjectAnyGroupKeyFact> = Vec::new();
    match group_facts {
        None => missing = true,
        Some(group_facts) => {
            group_keys = group_facts
                .group_keys
                .iter()
                .map(|fact| match fact {
                    ProjectAnyGroupKeyFact::ProjectComputedGroupKeyFact(computed) => {
                        _finalized_computed_key(computed, finalization).map_or_else(
                            || fact.clone(),
                            ProjectAnyGroupKeyFact::ProjectComputedGroupKeyFact,
                        )
                    }
                    ProjectAnyGroupKeyFact::ProjectGroupKeyFact(_) => fact.clone(),
                })
                .collect();
            if group_keys.len() < expected_items.len() {
                missing = true;
            } else if group_keys.len() > expected_items.len() {
                conflicting = true;
            }
            for (fact, item) in group_keys.iter().zip(expected_items) {
                if key_item(fact) != *item {
                    conflicting = true;
                }
                match fact {
                    ProjectAnyGroupKeyFact::ProjectComputedGroupKeyFact(computed) => {
                        let facts = let_scope_facts.expect("a computed key has a let scope");
                        let finalized = _finalized_computed_key(computed, finalization);
                        if !finalized.is_some_and(|finalized| Arc::ptr_eq(&finalized, computed))
                            || !facts.bindings.contains(&computed.binding)
                        {
                            conflicting = true;
                        }
                    }
                    ProjectAnyGroupKeyFact::ProjectGroupKeyFact(key) => {
                        match input_schema.fields.get(&key.field_identity) {
                            None => missing = true,
                            Some(retained) if !Arc::ptr_eq(&key.input_field, retained) => {
                                conflicting = true;
                            }
                            Some(_) => {}
                        }
                    }
                }
            }
        }
    }
    (group_keys, missing, conflicting)
}

/// py: `_project/aggregate_grouped_clause_facts.py:1276`: the finalized determinant object an
/// equal re-derivation names, if any.
pub fn _finalized_computed_key(
    fact: &Arc<ProjectComputedGroupKeyFact>,
    finalization: &Arc<ProjectAggregateGroupedSchemaFinalization>,
) -> Option<Arc<ProjectComputedGroupKeyFact>> {
    let Some(Candidate::ProjectGroupedSchemaFacts(candidate)) = &finalization.candidate else {
        return None;
    };
    let matches: Vec<&Arc<ProjectComputedGroupKeyFact>> = candidate
        .group_keys
        .iter()
        .filter_map(|key| match key {
            ProjectAnyGroupKeyFact::ProjectComputedGroupKeyFact(key) if key.item == fact.item => {
                Some(key)
            }
            _ => None,
        })
        .collect();
    (matches.len() == 1 && **matches[0] == **fact).then(|| Arc::clone(matches[0]))
}

/// py: `_project/aggregate_grouped_clause_facts.py:1295`
pub fn _output_targets(
    ast: &Ast,
    definition: &_DerivedRelation,
    finalization: &Arc<ProjectAggregateGroupedSchemaFinalization>,
) -> (Outputs, bool, bool) {
    let Some(schema) = &finalization.state.schema else {
        return (IndexMap::new(), true, false);
    };
    let mut outputs: Outputs = IndexMap::new();
    let mut missing = false;
    let mut conflicting = false;
    let mut expected_names: Vec<String> = Vec::new();
    for &item in rel!(ast, definition, select_items) {
        if matches!(ast.get(item).expression, Expr::WindowExpr(_)) {
            continue;
        }
        let Some(output_name) = _projection_output_name(ast, item) else {
            missing = true;
            continue;
        };
        expected_names.push(output_name.clone());
        if outputs.contains_key(&output_name) {
            conflicting = true;
            continue;
        }
        let Some(field) = schema.fields.get(&output_name) else {
            missing = true;
            continue;
        };
        let aggregate_fact = finalization.aggregate_result_facts.get(&output_name);
        match field.result_role {
            ProjectRowResultRole::GroupKey => {
                if aggregate_fact.is_some() {
                    conflicting = true;
                }
            }
            ProjectRowResultRole::AggregateResult => match aggregate_fact {
                None => missing = true,
                Some(fact) if fact_output_name(fact) != output_name => conflicting = true,
                Some(_) => {}
            },
            _ => conflicting = true,
        }
        outputs.insert(
            output_name,
            Arc::new(_OutputTarget {
                item,
                field: Arc::clone(field),
                aggregate_fact: aggregate_fact.cloned(),
            }),
        );
    }

    let schema_names: Vec<&String> = schema.fields.keys().collect();
    if !schema_names.iter().copied().eq(expected_names.iter()) {
        if expected_names
            .iter()
            .any(|name| !schema.fields.contains_key(name))
        {
            missing = true;
        }
        if schema_names
            .iter()
            .any(|name| !expected_names.contains(name))
            || schema_names.len() != expected_names.len()
        {
            conflicting = true;
        }
        let schema_set: HashSet<&String> = schema_names.iter().copied().collect();
        let expected_set: HashSet<&String> = expected_names.iter().collect();
        if schema_set == expected_set {
            conflicting = true;
        }
    }
    let aggregate_names: Vec<&String> = expected_names
        .iter()
        .filter(|name| {
            outputs.get(*name).is_some_and(|target| {
                target.field.result_role == ProjectRowResultRole::AggregateResult
            })
        })
        .collect();
    let fact_names: Vec<&String> = finalization.aggregate_result_facts.keys().collect();
    if fact_names != aggregate_names {
        if aggregate_names
            .iter()
            .any(|name| !finalization.aggregate_result_facts.contains_key(*name))
        {
            missing = true;
        }
        // Either branch of the Python `if`/`elif` (sets differ, or only the order does)
        // conflicts once the tuples differ.
        conflicting = true;
    }
    (outputs, missing, conflicting)
}

/// py: `_project/aggregate_grouped_clause_facts.py:1367`
pub fn _satisfying_facts(
    ast: &mut Ast,
    definition: &_DerivedRelation,
    input_schema: &Arc<ProjectRowSchema>,
    finalization: &Arc<ProjectAggregateGroupedSchemaFinalization>,
    outputs: &Outputs,
    let_scope_facts: Option<&Arc<ProjectRelationLetScopeFacts>>,
) -> (
    Vec<Fact>,
    Option<ProjectAggregateGroupedClauseReadinessStatus>,
    Option<ProjectAggregateGroupedClauseReadinessReason>,
    Option<Arc<SatisfyingResultPredicateInfo>>,
) {
    use ProjectAggregateGroupedClauseReadinessReason as R;
    use ProjectAggregateGroupedClauseReadinessStatus as S;
    if rel!(ast, definition, group_by_clause).is_none() {
        return (
            Vec::new(),
            Some(S::Unknown),
            Some(R::InvalidClauseExpression),
            None,
        );
    }
    let output_schema = finalization
        .state
        .schema
        .as_ref()
        .expect("a concrete finalization has a schema");
    let semantic_input = project_row_schema_to_semantic_row_schema(input_schema, false);
    let semantic_output = project_row_schema_to_semantic_row_schema(output_schema, false);
    let semantic = semantic_derived(definition);
    let let_expressions = match let_scope_facts {
        Some(facts) => facts.binding_expressions.clone(),
        None => pietto_semantic::semantic::let_bindings::admitted_relation_let_expressions(
            ast,
            &let_derived(definition),
            &semantic_input,
            &BTreeSet::new(),
        ),
    };
    let mut projection_types: IndexMap<Expr, Arc<ValueType>> = IndexMap::new();
    for analysis in &finalization.analyses {
        projection_types.extend(
            analysis
                .argument_value_types
                .iter()
                .map(|(key, value)| (*key, Arc::clone(value))),
        );
        projection_types.insert(
            Expr::CallExpr(analysis.call(ast)),
            Arc::clone(&analysis.result_value_type),
        );
    }
    for fact in finalization.aggregate_result_facts.values() {
        if let ProjectAnyAggregateResultFact::ProjectAggregateCompositionResultFact(fact) = fact {
            projection_types.extend(
                fact.expression_value_types
                    .iter()
                    .map(|(key, value)| (*key, Arc::clone(value))),
            );
        }
    }
    let script = script_of(ast, definition);
    let value_types =
        let_scope_facts.map(|facts| IndexMap::from([(semantic, facts.value_types.clone())]));
    let (result_predicates, diagnostics) =
        pietto_semantic::semantic::satisfying::check_satisfying_clauses(
            ast,
            script,
            &IndexMap::new(),
            &IndexMap::new(),
            &IndexMap::from([(semantic, semantic_output)]),
            Some(&IndexMap::from([(semantic, let_expressions.clone())])),
            value_types.as_ref(),
            None,
            false,
            Some(&projection_types),
            Some(&IndexMap::from([(semantic, semantic_input)])),
        );
    if !diagnostics.is_empty() {
        let codes: HashSet<&str> = diagnostics.iter().map(|item| item.code.as_str()).collect();
        let reason = if codes.contains("PIE-S2324") {
            R::UnavailableClauseDependency
        } else if codes.contains("PIE-S2325") || codes.contains("PIE-S2326") {
            R::InvalidClauseOutputReference
        } else {
            R::InvalidClauseExpression
        };
        return (Vec::new(), Some(S::Unknown), Some(reason), None);
    }
    let Some(result_predicate) = result_predicates.get(&semantic) else {
        return (
            Vec::new(),
            Some(S::Unknown),
            Some(R::InvalidClauseExpression),
            None,
        );
    };

    let clause = rel!(ast, definition, satisfying_clause).expect("a satisfying clause");
    let mut facts: Vec<Fact> = Vec::new();
    let mut missing = false;
    let mut conflicting = false;
    for occurrence in must(_satisfying_dependency_occurrences(
        ast,
        ast.get(clause).expression,
    )) {
        let target = match occurrence {
            NameExprOrCallExpr::NameExpr(id) => outputs.get(&ast.get(id).name).cloned(),
            NameExprOrCallExpr::CallExpr(id) => {
                _matching_aggregate_output(ast, id, outputs, &let_expressions)
            }
        };
        let Some(target) = target else {
            missing = true;
            continue;
        };
        if _exact_select_item(ast, definition, target.item) != Some(target.item) {
            conflicting = true;
            continue;
        }
        facts.push(Arc::new(must(ProjectRelationClauseDependencyFact::new(
            ast,
            ProjectRelationClauseDependencyKind::SatisfyingOutput,
            Source::Expression(name_or_call_expr(&occurrence)),
            Target::SelectItem(target.item),
            Arc::clone(&target.field),
            target.aggregate_fact.clone(),
        ))));
    }
    if missing {
        return (
            Vec::new(),
            Some(S::Blocked),
            Some(R::MissingRequiredClauseFact),
            None,
        );
    }
    if conflicting {
        return (
            Vec::new(),
            Some(S::Blocked),
            Some(R::ConflictingClauseFacts),
            None,
        );
    }
    (facts, None, None, Some(Arc::clone(result_predicate)))
}

/// py: `_project/aggregate_grouped_clause_facts.py:1505`
///
/// # Errors
/// Python's `ValueError` on an expression class it does not know.
pub fn _satisfying_dependency_occurrences(
    ast: &Ast,
    expression: Expr,
) -> Result<Vec<NameExprOrCallExpr>> {
    let kind = kind_of(ast, expression);
    if !_KNOWN_EXPRESSIONS.contains(&kind) {
        return Err(value_error(&format!(
            "Unsupported satisfying expression: {}",
            kind.name()
        )));
    }
    Ok(match expression {
        Expr::NameExpr(id) => vec![NameExprOrCallExpr::NameExpr(id)],
        Expr::CallExpr(id) => vec![NameExprOrCallExpr::CallExpr(id)],
        Expr::ComparisonExpr(id) => {
            let node = ast.get(id);
            let mut found = _satisfying_dependency_occurrences(ast, node.left)?;
            found.extend(_satisfying_dependency_occurrences(ast, node.right)?);
            found
        }
        Expr::BinaryExpr(id) if matches!(ast.get(id).operator.as_str(), "and" | "or") => {
            let node = ast.get(id);
            let mut found = _satisfying_dependency_occurrences(ast, node.left)?;
            found.extend(_satisfying_dependency_occurrences(ast, node.right)?);
            found
        }
        _ => Vec::new(),
    })
}

/// py: `_project/aggregate_grouped_clause_facts.py:1531`
pub fn _matching_aggregate_output(
    ast: &Ast,
    expression: Id<CallExpr>,
    outputs: &Outputs,
    let_expressions: &IndexMap<String, Expr>,
) -> Option<Arc<_OutputTarget>> {
    let function_name = semantic_name(ast, Expr::CallExpr(expression))?;
    let arguments = &ast.get(expression).arguments;
    if arguments.len() != 1 {
        return None;
    }
    let argument = arguments[0];
    if !agg::aggregate_argument_can_use_let_scope(
        ast,
        &function_name,
        argument,
        Some(let_expressions),
    ) {
        return None;
    }
    // Python builds the expanded arguments as new nodes and compares them by value.
    // shortcut: a scratch copy of the arena holds them; thread `&mut Ast` if this shows up.
    let mut scratch = ast.clone();
    let effective_argument = agg::effective_semantic_aggregate_argument_expression(
        &mut scratch,
        &function_name,
        argument,
        Some(let_expressions),
    );
    for target in outputs.values() {
        let selected_expression = scratch.get(target.item).expression;
        let Expr::CallExpr(selected) = selected_expression else {
            continue;
        };
        if semantic_name(&scratch, selected_expression).as_deref() != Some(function_name.as_str()) {
            continue;
        }
        if scratch.get(selected).arguments.len() != 1 {
            continue;
        }
        let first = scratch.get(selected).arguments[0];
        let selected_argument = agg::effective_semantic_aggregate_argument_expression(
            &mut scratch,
            &function_name,
            first,
            Some(let_expressions),
        );
        if same_expression(&scratch, selected_argument, effective_argument) {
            return Some(Arc::clone(target));
        }
    }
    None
}

/// Python's `==` of two expressions: frozen dataclasses compare by value, span included.
fn same_expression(ast: &Ast, left: Expr, right: Expr) -> bool {
    left == right
        || pietto_ast::codec::encode_document(ast, Some(left.raw())).ok()
            == pietto_ast::codec::encode_document(ast, Some(right.raw())).ok()
}

/// `_effective_field_let_expression(selected, ...) if type(selected) is NameExpr else None) or
/// selected`.
fn effective_selected(ast: &Ast, selected: Expr, let_expressions: &IndexMap<String, Expr>) -> Expr {
    match selected {
        Expr::NameExpr(id) => {
            _effective_field_let_expression(ast, id, let_expressions, &BTreeSet::new())
                .map_or(selected, |found| name_or_dotted_expr(&found))
        }
        _ => selected,
    }
}

fn name_or_dotted_expr(expression: &NameExprOrDottedNameExpr) -> Expr {
    match *expression {
        NameExprOrDottedNameExpr::NameExpr(id) => Expr::NameExpr(id),
        NameExprOrDottedNameExpr::DottedNameExpr(id) => Expr::DottedNameExpr(id),
    }
}

/// py: `_project/aggregate_grouped_clause_facts.py:1570`
pub fn _grouped_order_facts(
    ast: &Ast,
    definition: &_DerivedRelation,
    input_schema: &Arc<ProjectRowSchema>,
    group_keys: &[ProjectAnyGroupKeyFact],
    outputs: &Outputs,
    let_scope_facts: Option<&Arc<ProjectRelationLetScopeFacts>>,
) -> (
    Vec<Fact>,
    Option<ProjectAggregateGroupedClauseReadinessStatus>,
    Option<ProjectAggregateGroupedClauseReadinessReason>,
) {
    use ProjectAggregateGroupedClauseReadinessReason as R;
    let Some(order_by_clause) = *rel!(ast, definition, order_by_clause) else {
        return (Vec::new(), None, None);
    };
    let semantic_input = project_row_schema_to_semantic_row_schema(input_schema, false);
    let let_expressions = match let_scope_facts {
        Some(facts) => facts.binding_expressions.clone(),
        None => pietto_semantic::semantic::let_bindings::admitted_relation_let_expressions(
            ast,
            &let_derived(definition),
            &semantic_input,
            &BTreeSet::new(),
        ),
    };
    let group_identities: HashSet<String> = group_keys
        .iter()
        .map(ProjectAnyGroupKeyFact::field_identity)
        .collect();
    let mut selected_group_targets: IndexMap<String, Arc<_OutputTarget>> = IndexMap::new();
    for target in outputs.values() {
        if target.field.result_role != ProjectRowResultRole::GroupKey {
            continue;
        }
        let selected = ast.get(target.item).expression;
        let identity = _direct_field_identity(
            ast,
            definition,
            effective_selected(ast, selected, &let_expressions),
            input_schema,
        );
        if let Some(identity) = identity
            && group_identities.contains(&identity)
        {
            selected_group_targets
                .entry(identity)
                .or_insert_with(|| Arc::clone(target));
        }
    }

    let mut tentative: Vec<Fact> = Vec::new();
    let mut unavailable = false;
    let mut invalid_output = false;
    let mut invalid_expression = false;
    let window_output_names = _unique_window_output_names(ast, definition);
    for &item in &ast.get(order_by_clause).items {
        let expression = ast.get(item).expression;
        let Expr::NameExpr(name_id) = expression else {
            invalid_expression = true;
            continue;
        };
        let name = &ast.get(name_id).name;
        let mut target = outputs.get(name).cloned();
        if target.is_none() && window_output_names.contains(name) {
            continue;
        }
        if target.is_none() && let_expressions.contains_key(name) {
            let Some(effective) =
                _effective_field_let_expression(ast, name_id, &let_expressions, &BTreeSet::new())
            else {
                invalid_expression = true;
                continue;
            };
            let Some(identity) = _direct_field_identity(
                ast,
                definition,
                name_or_dotted_expr(&effective),
                input_schema,
            ) else {
                invalid_expression = true;
                continue;
            };
            match selected_group_targets.get(&identity) {
                Some(selected_target) => target = Some(Arc::clone(selected_target)),
                None => {
                    invalid_output = true;
                    continue;
                }
            }
        }
        let Some(target) = target else {
            if input_schema.fields.contains_key(name) {
                invalid_output = true;
            } else {
                unavailable = true;
            }
            continue;
        };
        tentative.push(Arc::new(must(ProjectRelationClauseDependencyFact::new(
            ast,
            ProjectRelationClauseDependencyKind::GroupedOrderOutput,
            Source::OrderItem(item),
            Target::SelectItem(target.item),
            Arc::clone(&target.field),
            target.aggregate_fact.clone(),
        ))));
    }

    let reason = if unavailable {
        R::UnavailableClauseDependency
    } else if invalid_output {
        R::InvalidClauseOutputReference
    } else if invalid_expression {
        R::InvalidClauseExpression
    } else {
        return (tentative, None, None);
    };
    (
        Vec::new(),
        Some(ProjectAggregateGroupedClauseReadinessStatus::Unknown),
        Some(reason),
    )
}

/// py: `_project/aggregate_grouped_clause_facts.py:1679`
pub fn _no_group_order_reason(
    ast: &mut Ast,
    definition: &_DerivedRelation,
    input_schema: &Arc<ProjectRowSchema>,
    upstream_symbol: &Arc<ProjectSymbol>,
    let_scope_facts: Option<&Arc<ProjectRelationLetScopeFacts>>,
) -> Option<ProjectAggregateGroupedClauseReadinessReason> {
    use ProjectAggregateGroupedClauseReadinessReason as R;
    let order_by_clause = (*rel!(ast, definition, order_by_clause))?;
    let Some(upstream_definition) = _RelationDefinition::of(&upstream_symbol.definition) else {
        return Some(R::UnavailableClauseDependency);
    };
    let let_facts = match let_scope_facts {
        Some(facts) => Arc::clone(facts),
        None => build_project_relation_let_scope_facts(
            ast,
            definition,
            Some(input_schema),
            Some(&upstream_definition),
            None,
            None,
            &[],
        ),
    };
    if !matches!(
        let_facts.status,
        ProjectLetScopeFactsStatus::Absent | ProjectLetScopeFactsStatus::Concrete
    ) {
        return Some(R::UnavailableClauseDependency);
    }

    let semantic_input = project_row_schema_to_semantic_row_schema(input_schema, false);
    let mut unavailable = false;
    let mut invalid = false;
    let mut value_types = ValueTypes::new();
    // `checked_let_values`: a `LetValues` once the let analysis ran, else the plain map.
    let let_values = checked_let_erroneous(ast, &let_facts).map(|erroneous| {
        LetValues::new(
            Some(&let_facts.binding_expressions),
            Some(erroneous),
            None,
            None,
        )
    });
    let lets = match &let_values {
        Some(values) => Lets::Values(values),
        None => Lets::Plain(&let_facts.binding_expressions),
    };
    let qualifier = qualifier(ast, definition);
    let shadows = ShadowScope::current();
    let cx = Infer {
        field_qualifier: Some(&qualifier),
        bare_value_types: Some(&let_facts.value_types),
        bare_value_expressions: Some(lets),
        ..Infer::new(&shadows, &semantic_input, true)
    };
    for item in ast.get(order_by_clause).items.clone() {
        let expression = ast.get(item).expression;
        if agg::contains_semantic_aggregate(ast, expression) {
            invalid = true;
            continue;
        }
        let mut diagnostics: Diags = Vec::new();
        infer_row_expression_in(
            ast,
            expression,
            &cx,
            &mut value_types,
            &mut diagnostics,
            None,
            &[],
        );
        if diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == "PIE-S2102")
        {
            unavailable = true;
        } else if !diagnostics.is_empty() {
            invalid = true;
        }
    }
    Some(if unavailable {
        R::UnavailableClauseDependency
    } else if invalid {
        R::InvalidClauseExpression
    } else {
        R::UnsupportedClauseFamily
    })
}

/// py: `_project/aggregate_grouped_clause_facts.py:1742`
pub fn _valid_limit(ast: &Ast, definition: &_DerivedRelation) -> bool {
    match *rel!(ast, definition, limit_clause) {
        None => true,
        Some(clause) => pietto_semantic::semantic::relation_limits::_is_valid_limit(
            ast,
            ast.get(clause).expression,
        ),
    }
}

/// py: `_project/aggregate_grouped_clause_facts.py:1753`
pub fn _projection_output_name(ast: &Ast, item: Id<SelectItem>) -> Option<String> {
    crate::_project::row_dependency_graph::_projection_output_name(ast, item)
}

/// py: `_project/aggregate_grouped_clause_facts.py:1763`
pub fn _direct_field_identity(
    ast: &Ast,
    definition: &_DerivedRelation,
    expression: Expr,
    input_schema: &Arc<ProjectRowSchema>,
) -> Option<String> {
    match expression {
        Expr::NameExpr(id) => {
            let name = &ast.get(id).name;
            input_schema.fields.contains_key(name).then(|| name.clone())
        }
        Expr::DottedNameExpr(id) => {
            let parts = &ast.get(id).parts;
            (parts.len() == 2
                && parts[0] == qualifier(ast, definition)
                && input_schema.fields.contains_key(&parts[1]))
            .then(|| parts[1].clone())
        }
        _ => None,
    }
}

/// py: `_project/aggregate_grouped_clause_facts.py:1784`
pub fn _effective_field_let_expression(
    ast: &Ast,
    expression: Id<NameExpr>,
    let_expressions: &IndexMap<String, Expr>,
    seen: &BTreeSet<String>,
) -> Option<NameExprOrDottedNameExpr> {
    let name = &ast.get(expression).name;
    let Some(expanded) = let_expressions.get(name) else {
        return Some(NameExprOrDottedNameExpr::NameExpr(expression));
    };
    if seen.contains(name) {
        return None;
    }
    match *expanded {
        Expr::DottedNameExpr(id) => Some(NameExprOrDottedNameExpr::DottedNameExpr(id)),
        Expr::NameExpr(id) => {
            let mut seen = seen.clone();
            seen.insert(name.clone());
            _effective_field_let_expression(ast, id, let_expressions, &seen)
        }
        _ => None,
    }
}

/// py: `_project/aggregate_grouped_clause_facts.py:1809`: an `Int` literal's value, a
/// negative one (`-1`, a unary minus) too.
pub fn _int_literal(ast: &Ast, expression: Expr) -> Option<pyvalue::PyInt> {
    match expression {
        Expr::UnaryExpr(id) if ast.get(id).operator == "-" => {
            let value = _int_literal(ast, ast.get(id).operand)?.decimal_unlimited();
            let digits = value.trim_start_matches('-');
            pyvalue::PyInt::from_decimal(digits.len() == value.len(), digits)
        }
        Expr::LiteralExpr(id) => match &ast.get(id).value {
            pietto_ast::ast_nodes::LiteralValue::Int(value) => Some(value.clone()),
            _ => None,
        },
        _ => None,
    }
}

fn _is_zero(value: &pyvalue::PyInt) -> bool {
    value.decimal_unlimited() == "0"
}

/// py: `_project/aggregate_grouped_clause_facts.py:1819`: the one name a closed `Int`
/// form maps one to one: the name itself, `-x`, or `x + c`, `c + x`, `x - c`, `c - x`,
/// `x * c`, `c * x` with `c` an `Int` literal, not 0 for `*`, through `let` names.
pub fn _injective_int_operand(
    ast: &Ast,
    expression: Expr,
    let_expressions: &IndexMap<String, Expr>,
    seen: &BTreeSet<String>,
) -> Option<Expr> {
    match expression {
        Expr::NameExpr(id) if let_expressions.contains_key(&ast.get(id).name) => {
            let name = &ast.get(id).name;
            if seen.contains(name) {
                return None;
            }
            let mut seen = seen.clone();
            seen.insert(name.clone());
            _injective_int_operand(ast, let_expressions[name], let_expressions, &seen)
        }
        Expr::NameExpr(_) | Expr::DottedNameExpr(_) => Some(expression),
        Expr::UnaryExpr(id) if ast.get(id).operator == "-" => {
            _injective_int_operand(ast, ast.get(id).operand, let_expressions, seen)
        }
        Expr::BinaryExpr(id) if matches!(ast.get(id).operator.as_str(), "+" | "-" | "*") => {
            let node = ast.get(id);
            for (value, constant) in [(node.left, node.right), (node.right, node.left)] {
                if let Some(literal) = _int_literal(ast, constant)
                    && (node.operator != "*" || !_is_zero(&literal))
                {
                    return _injective_int_operand(ast, value, let_expressions, seen);
                }
            }
            None
        }
        _ => None,
    }
}

/// py: `_equality`: `a == b`, or the `a != b` of `not (a != b)`, which keeps the same rows
/// under WHERE and HAVING: both are NULL where `a` or `b` is. Its `(left, right)`.
pub fn _equality(ast: &Ast, conjunct: Expr) -> Option<(Expr, Expr)> {
    let (comparison, operator) = match conjunct {
        Expr::UnaryExpr(id) if ast.get(id).operator == "not" => (ast.get(id).operand, "!="),
        other => (other, "=="),
    };
    match comparison {
        Expr::ComparisonExpr(id) if ast.get(id).operator == operator => {
            Some((ast.get(id).left, ast.get(id).right))
        }
        _ => None,
    }
}

/// py: `_fixing_literal`: whether `x == expression`, `x` a value of type `tag`, holds for one
/// value of `x` at most: an `Int` literal for `Int`; a `Text` literal for `Text` (every target
/// compares it under a binary collation); for `Float(x)` of an `Int` (tag "Float"), an `Int`
/// or `Float` literal below 2**53 in magnitude.
pub fn _fixing_literal(ast: &Ast, tag: Option<&str>, expression: Expr) -> bool {
    use pietto_ast::ast_nodes::LiteralValue;
    match tag {
        Some("Text") => matches!(expression, Expr::LiteralExpr(id)
            if matches!(ast.get(id).value, LiteralValue::Str(_))),
        Some("Float") => {
            let mut expression = expression;
            while let Expr::UnaryExpr(id) = expression
                && ast.get(id).operator == "-"
            {
                expression = ast.get(id).operand;
            }
            let Expr::LiteralExpr(id) = expression else {
                return false;
            };
            match &ast.get(id).value {
                LiteralValue::Int(value) => below_2_53(value),
                value => value
                    .binary64()
                    .is_some_and(|value| value.abs() < 9_007_199_254_740_992.0),
            }
        }
        Some("Int") => _int_literal(ast, expression).is_some(),
        _ => false,
    }
}

/// `abs(value) < 2**53` of a Python `int`.
pub fn below_2_53(value: &pyvalue::PyInt) -> bool {
    value
        .decimal_unlimited()
        .trim_start_matches('-')
        .parse::<u64>()
        .is_ok_and(|value| value < 1 << 53)
}

/// py: `where_fixed_fields`: the input fields that a top-level `and` conjunct of the WHERE
/// of `owner`'s body without JOIN fixes: to one value, true (`x == c` or `Float(x) == c` as
/// `_fixing_literal` reads them, also as `not (x != c)`), or only to NULL, false
/// (`x is None`). A name reads the field that it, or a `let` alias of it, names; a dotted
/// name only the FROM input's. A capturing let's WHERE fixes nothing.
pub fn where_fixed_fields(
    ast: &Ast,
    owner: &crate::_project::module_catalog::ProjectDeclarationOccurrence,
    let_scope: Option<&ProjectRelationLetScopeFacts>,
) -> Vec<(Arc<ProjectRowField>, bool)> {
    let Some(let_scope) = let_scope else {
        return Vec::new();
    };
    let capturing = matches!(&owner.authored_block,
        Some(crate::py::BlockRelationDefOrLetRelationDef::LetRelationDef(id))
            if !ast.get(*id).captures.is_empty());
    let (Some(definition), Some(schema)) = (&let_scope.definition, &let_scope.input_schema) else {
        return Vec::new();
    };
    let Some(clause) = *rel!(ast, definition, where_clause) else {
        return Vec::new();
    };
    if capturing
        || !rel!(ast, definition, join_clauses).is_empty()
        || !rel!(ast, definition, join_filters).is_empty()
    {
        return Vec::new();
    }
    let lets = &let_scope.binding_expressions;
    let qualifier = qualifier(ast, definition);
    let field = |expression: Expr| -> Option<Arc<ProjectRowField>> {
        let resolved = match expression {
            Expr::NameExpr(id) => {
                match _effective_field_let_expression(ast, id, lets, &BTreeSet::new())? {
                    NameExprOrDottedNameExpr::NameExpr(id) => Expr::NameExpr(id),
                    NameExprOrDottedNameExpr::DottedNameExpr(id) => Expr::DottedNameExpr(id),
                }
            }
            other => other,
        };
        match resolved {
            Expr::NameExpr(id) if !let_scope.value_types.contains_key(&ast.get(id).name) => {
                schema.fields.get(&ast.get(id).name).cloned()
            }
            Expr::DottedNameExpr(id) => {
                let parts = &ast.get(id).parts;
                (parts.len() == 2 && parts[0] == qualifier)
                    .then(|| schema.fields.get(&parts[1]).cloned())
                    .flatten()
            }
            _ => None,
        }
    };
    let tag = |value: Option<&Arc<ProjectRowField>>| -> Option<String> {
        value
            .filter(|value| {
                value.resolved_type.kind == crate::_project::model::ProjectResolvedTypeKind::Builtin
            })
            .map(|value| value.resolved_type.name.clone())
    };
    let mut fixed: IndexMap<String, (Arc<ProjectRowField>, bool)> = IndexMap::new();
    let mut pending = vec![ast.get(clause).expression];
    while let Some(conjunct) = pending.pop() {
        match conjunct {
            Expr::BinaryExpr(id) if ast.get(id).operator == "and" => {
                pending.extend([ast.get(id).right, ast.get(id).left]);
            }
            Expr::IsNullExpr(id) if !ast.get(id).negated => {
                if let Some(found) = field(ast.get(id).value) {
                    fixed.entry(found.name.clone()).or_insert((found, false));
                }
            }
            _ => {
                let Some((left, right)) = _equality(ast, conjunct) else {
                    continue;
                };
                for (side, other) in [(left, right), (right, left)] {
                    let mut found = field(side);
                    let mut kind =
                        tag(found.as_ref()).filter(|kind| kind == "Int" || kind == "Text");
                    if let Expr::CastExpr(id) = side
                        && ast.get(ast.get(id).target).name == "Float"
                    {
                        found = field(ast.get(id).value);
                        kind = (tag(found.as_ref()).as_deref() == Some("Int"))
                            .then(|| "Float".to_owned());
                    }
                    if let Some(found) = found
                        && _fixing_literal(ast, kind.as_deref(), other)
                    {
                        fixed.insert(found.name.clone(), (found, true));
                    }
                }
            }
        }
    }
    fixed.into_values().collect()
}

/// py: `_project/aggregate_grouped_clause_facts.py:1849`
pub fn _is_int(field: &ProjectRowField) -> bool {
    field.resolved_type.kind == crate::_project::model::ProjectResolvedTypeKind::Builtin
        && field.resolved_type.name == "Int"
}

/// `group_key_links`' result: each key's source field, its first equal key and
/// whether it is fixed.
pub type GroupKeyLinks = (Vec<Option<Arc<ProjectRowField>>>, Vec<usize>, Vec<bool>);

/// py: `_project/aggregate_grouped_clause_facts.py:1854`
///
/// For each GROUP BY key of a body without JOIN, in GROUP BY order: the input
/// field it is a one-to-one image of (its own field, or the `Int` field of a
/// closed `Int` form, `_injective_int_operand`), the first key that WHERE or
/// HAVING makes it equal to (itself when none), and whether they fix its
/// value. A conjunct of `and` gives these facts when it is `a == b` of two
/// `Int` keys, `a == c` of a key and a literal that holds for one value of it at most
/// (`_fixing_literal`: `Int`, `Text`, and `Float(a)` of an `Int` key), either also as
/// `not (a != b)`, or `a is None`;
/// a HAVING name reads the output it names, a WHERE name the key it names
/// through `let` aliases. A computed key that no fact makes equal to another,
/// that is no image of a field, and whose value reads, of the input, only
/// `Int` fields of keys no expression computes (`let g = key % 3`) is fixed by
/// those keys: it leaves the key.
pub fn group_key_links(
    ast: &Ast,
    readiness: &ProjectAggregateGroupedClauseReadiness,
    let_scope: Option<&ProjectRelationLetScopeFacts>,
) -> GroupKeyLinks {
    let keys: Vec<ProjectAnyGroupKeyFact> = readiness
        .dependency_facts
        .iter()
        .filter(|fact| fact.kind == ProjectRelationClauseDependencyKind::GroupKeyInput)
        .filter_map(|fact| match &fact.target_occurrence {
            Target::ProjectAnyGroupKeyFact(key) => Some(key.clone()),
            Target::SelectItem(_) => None,
        })
        .collect();
    let empty = IndexMap::new();
    let lets = let_scope.map_or(&empty, |scope| &scope.binding_expressions);
    let fields = let_scope.and_then(|scope| scope.input_schema.as_ref());
    let definition = &readiness.definition;
    let qualifier = qualifier(ast, definition);
    let computed = |key: &ProjectAnyGroupKeyFact| match key {
        ProjectAnyGroupKeyFact::ProjectComputedGroupKeyFact(fact) => Some(fact.clone()),
        ProjectAnyGroupKeyFact::ProjectGroupKeyFact(_) => None,
    };
    let field_name = |expression: Option<Expr>| -> Option<String> {
        let expression = match expression? {
            Expr::NameExpr(id) => {
                match _effective_field_let_expression(ast, id, lets, &BTreeSet::new())? {
                    NameExprOrDottedNameExpr::NameExpr(id) => Expr::NameExpr(id),
                    NameExprOrDottedNameExpr::DottedNameExpr(id) => Expr::DottedNameExpr(id),
                }
            }
            other => other,
        };
        match expression {
            Expr::NameExpr(id) => Some(ast.get(id).name.clone()),
            Expr::DottedNameExpr(id) => {
                let parts = &ast.get(id).parts;
                (parts.len() == 2 && parts[0] == qualifier).then(|| parts[1].clone())
            }
            _ => None,
        }
    };
    let source = |key: &ProjectAnyGroupKeyFact| -> Option<Arc<ProjectRowField>> {
        let Some(fact) = computed(key) else {
            let ProjectAnyGroupKeyFact::ProjectGroupKeyFact(fact) = key else {
                unreachable!()
            };
            return Some(fact.input_field.clone());
        };
        let binding = ast.get(fact.binding);
        let operand = _injective_int_operand(
            ast,
            binding.expression,
            lets,
            &BTreeSet::from([binding.name.clone()]),
        );
        let field = fields?
            .fields
            .get(&field_name(operand).unwrap_or_default())?;
        _is_int(field).then(|| field.clone())
    };
    let let_root = |name: &str| -> String {
        // The name a chain of `let` aliases (`let j = k`) ends at.
        let mut name = name.to_owned();
        let mut seen = HashSet::new();
        while let Some(Expr::NameExpr(alias)) = lets.get(&name) {
            if !seen.insert(name.clone()) {
                break;
            }
            name = ast.get(*alias).name.clone();
        }
        name
    };
    let single = |found: Vec<usize>| (found.len() == 1).then(|| found[0]);
    let where_index = |expression: Expr| -> Option<usize> {
        if let Expr::NameExpr(id) = expression {
            let target = let_root(&ast.get(id).name);
            let named: Vec<usize> = keys
                .iter()
                .enumerate()
                .filter(|(_, key)| {
                    computed(key)
                        .is_some_and(|fact| let_root(&ast.get(fact.binding).name) == target)
                })
                .map(|(i, _)| i)
                .collect();
            if !named.is_empty() {
                return single(named);
            }
        }
        let name = field_name(Some(expression));
        single(
            keys.iter()
                .enumerate()
                .filter(|(_, key)| computed(key).is_none() && Some(key.field_identity()) == name)
                .map(|(i, _)| i)
                .collect(),
        )
    };
    let having_index = |expression: Expr| -> Option<usize> {
        let items: Vec<&Target> = readiness
            .dependency_facts
            .iter()
            .filter(|fact| {
                fact.kind == ProjectRelationClauseDependencyKind::SatisfyingOutput
                    && source_id(&fact.source_occurrence) == expression.raw()
            })
            .map(|fact| &fact.target_occurrence)
            .collect();
        let projected: Vec<&ProjectAnyGroupKeyFact> = readiness
            .finalization
            .group_projections
            .iter()
            .filter(|(item, _)| {
                items.len() == 1 && matches!(items[0], Target::SelectItem(target) if target == item)
            })
            .map(|(_, key)| key)
            .collect();
        single(
            keys.iter()
                .enumerate()
                .filter(|(_, key)| {
                    projected.len() == 1
                        && key_item(key) == key_item(projected[0])
                        && Arc::ptr_eq(&key.key_field(), &projected[0].key_field())
                })
                .map(|(i, _)| i)
                .collect(),
        )
    };
    // The builtin type of a key, or None.
    let tag = |index: Option<usize>| -> Option<&str> {
        match &keys[index?] {
            ProjectAnyGroupKeyFact::ProjectComputedGroupKeyFact(fact) => {
                let resolved = &fact.value_type.resolved_type;
                (resolved.kind == pietto_semantic::semantic::model::TypeKind::Builtin)
                    .then_some(resolved.name.as_str())
            }
            ProjectAnyGroupKeyFact::ProjectGroupKeyFact(fact) => {
                let resolved = &fact.input_field.resolved_type;
                (resolved.kind == crate::_project::model::ProjectResolvedTypeKind::Builtin)
                    .then_some(resolved.name.as_str())
            }
        }
    };
    let mut parent: Vec<usize> = (0..keys.len()).collect();
    let mut fixed = vec![false; keys.len()];
    let root = |parent: &[usize], mut index: usize| {
        while parent[index] != index {
            index = parent[index];
        }
        index
    };
    let clauses: [(Option<Expr>, &dyn Fn(Expr) -> Option<usize>); 2] = [
        (
            rel!(ast, definition, where_clause).map(|clause| ast.get(clause).expression),
            &where_index,
        ),
        (
            rel!(ast, definition, satisfying_clause).map(|clause| ast.get(clause).expression),
            &having_index,
        ),
    ];
    for (clause, index) in clauses {
        let mut pending: Vec<Expr> = clause.into_iter().collect();
        while let Some(conjunct) = pending.pop() {
            match conjunct {
                Expr::BinaryExpr(id) if ast.get(id).operator == "and" => {
                    pending.extend([ast.get(id).right, ast.get(id).left]);
                }
                Expr::IsNullExpr(id) if !ast.get(id).negated => {
                    if let Some(found) = index(ast.get(id).value) {
                        fixed[found] = true;
                    }
                }
                _ => {
                    let Some((left_side, right_side)) = _equality(ast, conjunct) else {
                        continue;
                    };
                    let (left, right) = (index(left_side), index(right_side));
                    if let (Some(left), Some(right)) = (left, right) {
                        if tag(Some(left)) == Some("Int") && tag(Some(right)) == Some("Int") {
                            let (low, high) = {
                                let (a, b) = (root(&parent, left), root(&parent, right));
                                (a.min(b), a.max(b))
                            };
                            parent[high] = low;
                        }
                        continue;
                    }
                    for (found, side, other) in [
                        (left, left_side, right_side),
                        (right, right_side, left_side),
                    ] {
                        // A `Float` key is no such key: `f == 0.0` keeps 0.0 and -0.0.
                        let mut found = found;
                        let mut kind = tag(found).filter(|kind| matches!(*kind, "Int" | "Text"));
                        if let Expr::CastExpr(id) = side
                            && ast.get(ast.get(id).target).name == "Float"
                        {
                            found = index(ast.get(id).value);
                            kind = (tag(found) == Some("Int")).then_some("Float");
                        }
                        if let Some(found) = found
                            && _fixing_literal(ast, kind, other)
                        {
                            fixed[found] = true;
                        }
                    }
                }
            }
        }
    }
    let equal: Vec<usize> = (0..keys.len()).map(|i| root(&parent, i)).collect();
    let plain: HashSet<String> = keys
        .iter()
        .filter_map(|key| match key {
            ProjectAnyGroupKeyFact::ProjectGroupKeyFact(fact) if _is_int(&fact.input_field) => {
                Some(fact.field_identity.clone())
            }
            _ => None,
        })
        .collect();
    // `known` holds the answer of each `let`, false while the walk is in it: a chain of them that
    // each read the last twice has a path to the first for each of 2^n readings.
    fn reads_plain(
        ast: &Ast,
        expression: Expr,
        known: &mut HashMap<String, bool>,
        lets: &IndexMap<String, Expr>,
        plain: &dyn Fn(Expr) -> bool,
    ) -> bool {
        let mut all = |items: &[Expr]| {
            items
                .iter()
                .all(|item| reads_plain(ast, *item, known, lets, plain))
        };
        match expression {
            Expr::NameExpr(id) if lets.contains_key(&ast.get(id).name) => {
                let name = &ast.get(id).name;
                if let Some(&answer) = known.get(name) {
                    return answer;
                }
                known.insert(name.clone(), false);
                let answer = reads_plain(ast, lets[name], known, lets, plain);
                known.insert(name.clone(), answer);
                answer
            }
            Expr::NameExpr(_) | Expr::DottedNameExpr(_) => plain(expression),
            Expr::CallExpr(id) => {
                matches!(ast.get(id).callee, NameOrDotted::NameExpr(_))
                    && all(&ast.get(id).arguments)
            }
            Expr::LiteralExpr(_) | Expr::ParameterRefExpr(_) => true,
            Expr::UnaryExpr(id) => all(&[ast.get(id).operand]),
            Expr::BinaryExpr(id) => all(&[ast.get(id).left, ast.get(id).right]),
            Expr::ComparisonExpr(id) => all(&[ast.get(id).left, ast.get(id).right]),
            Expr::ConditionalExpr(id) => {
                let node = ast.get(id);
                all(&[node.when_true, node.condition, node.when_false])
            }
            Expr::CastExpr(id) => all(&[ast.get(id).value]),
            Expr::IsNullExpr(id) => all(&[ast.get(id).value]),
            Expr::BetweenExpr(id) => {
                let node = ast.get(id);
                all(&[node.value, node.lower, node.upper])
            }
            Expr::MembershipExpr(id) => all(&[ast.get(id).value]) && all(&ast.get(id).options),
            _ => false,
        }
    }
    let is_plain =
        |expression: Expr| field_name(Some(expression)).is_some_and(|name| plain.contains(&name));
    let sources: Vec<Option<Arc<ProjectRowField>>> = keys.iter().map(source).collect();
    for (i, key) in keys.iter().enumerate() {
        if let Some(fact) = computed(key) {
            let binding = ast.get(fact.binding);
            if sources[i].is_none()
                && equal.iter().filter(|item| **item == equal[i]).count() == 1
                && reads_plain(
                    ast,
                    binding.expression,
                    &mut HashMap::from([(binding.name.clone(), false)]),
                    lets,
                    &is_plain,
                )
            {
                fixed[i] = true;
            }
        }
    }
    let constant = (0..keys.len())
        .map(|i| (0..keys.len()).any(|j| fixed[j] && equal[j] == equal[i]))
        .collect();
    (sources, equal, constant)
}

/// py: `_project/aggregate_grouped_clause_facts.py:1806`: the first fact per kind and target.
pub fn _dedupe_facts(facts: &[Fact]) -> Vec<Fact> {
    let mut seen: HashSet<(ProjectRelationClauseDependencyKind, (bool, usize))> = HashSet::new();
    facts
        .iter()
        .filter(|fact| seen.insert((fact.kind, target_id(&fact.target_occurrence))))
        .cloned()
        .collect()
}

/// py: `_project/aggregate_grouped_clause_facts.py:1820`
pub fn _failed_readiness(
    ast: &Ast,
    definition: &_DerivedRelation,
    finalization: &Arc<ProjectAggregateGroupedSchemaFinalization>,
    status: ProjectAggregateGroupedClauseReadinessStatus,
    reason: ProjectAggregateGroupedClauseReadinessReason,
) -> Readiness {
    Arc::new(must(ProjectAggregateGroupedClauseReadiness::new(
        ast,
        definition.clone(),
        Arc::clone(finalization),
        status,
        reason,
        Vec::new(),
        rel!(ast, definition, limit_clause).is_some(),
        Vec::new(),
        None,
    )))
}

/// py: `_project/aggregate_grouped_clause_facts.py:1836`
pub fn _readiness_status(
    status: ProjectRelationRowSchemaStatus,
) -> ProjectAggregateGroupedClauseReadinessStatus {
    use ProjectAggregateGroupedClauseReadinessStatus as S;
    match status {
        ProjectRelationRowSchemaStatus::Concrete => S::Concrete,
        ProjectRelationRowSchemaStatus::Unknown => S::Unknown,
        ProjectRelationRowSchemaStatus::Deferred => S::Deferred,
        ProjectRelationRowSchemaStatus::Blocked => S::Blocked,
    }
}

/// py: `_project/aggregate_grouped_clause_facts.py:1850`
pub fn _exact_select_item(
    ast: &Ast,
    definition: &_DerivedRelation,
    target: Id<SelectItem>,
) -> Option<Id<SelectItem>> {
    rel!(ast, definition, select_items)
        .iter()
        .find(|item| **item == target)
        .copied()
}

/// py: `_project/aggregate_grouped_clause_facts.py:1857`
///
/// # Errors
/// Python's `ValueError` when the facts are not exactly the ones the clauses name.
pub fn _validate_complete_dependency_facts(
    ast: &Ast,
    definition: &_DerivedRelation,
    finalization: &Arc<ProjectAggregateGroupedSchemaFinalization>,
    facts: &[Fact],
) -> Result<()> {
    use ProjectRelationClauseDependencyKind as K;
    check(
        _valid_limit(ast, definition),
        "Concrete clause readiness requires a valid static limit",
    )?;
    let group_by_clause = *rel!(ast, definition, group_by_clause);
    let satisfying_clause = *rel!(ast, definition, satisfying_clause);
    let order_by_clause = *rel!(ast, definition, order_by_clause);
    check(
        group_by_clause.is_some() || (satisfying_clause.is_none() && order_by_clause.is_none()),
        "Concrete no-group readiness has unsupported clauses",
    )?;

    let stage = |kind: K| match kind {
        K::GroupKeyInput => 0,
        K::SatisfyingOutput => 1,
        K::GroupedOrderOutput => 2,
    };
    let mut seen: HashSet<(K, (bool, usize))> = HashSet::new();
    let mut prior_stage = 0;
    let mut group_source_ids: Vec<NodeId> = Vec::new();
    let satisfying_ids: HashSet<NodeId> = match satisfying_clause {
        None => HashSet::new(),
        Some(clause) => _walk_expression(ast, ast.get(clause).expression)?
            .iter()
            .map(|expression| expression.raw())
            .collect(),
    };
    let order_ids: HashSet<NodeId> = order_by_clause
        .map(|clause| {
            ast.get(clause)
                .items
                .iter()
                .map(|item| item.raw())
                .collect()
        })
        .unwrap_or_default();
    let schema = finalization
        .state
        .schema
        .as_ref()
        .expect("a concrete finalization has a schema");

    for fact in facts {
        let current = stage(fact.kind);
        check(
            current >= prior_stage,
            "Clause dependency fact order mismatch",
        )?;
        prior_stage = current;
        check(
            seen.insert((fact.kind, target_id(&fact.target_occurrence))),
            "Clause dependency facts require first-target dedupe",
        )?;
        if fact.kind == K::GroupKeyInput {
            let Source::GroupByItem(source) = fact.source_occurrence else {
                panic!("AssertionError: a group dependency's source is a GroupByItem");
            };
            group_source_ids.push(source.raw());
            continue;
        }
        let Target::SelectItem(target) = fact.target_occurrence else {
            panic!("AssertionError: an output dependency's target is a SelectItem");
        };
        check(
            _exact_select_item(ast, definition, target).is_some(),
            "Clause output target is outside the definition",
        )?;
        let output_name = _projection_output_name(ast, target);
        check(
            output_name
                .as_ref()
                .and_then(|name| schema.fields.get(name))
                .is_some_and(|field| Arc::ptr_eq(field, &fact.target_field)),
            "Clause output target field is not finalized field",
        )?;
        let expected_aggregate = output_name
            .as_ref()
            .and_then(|name| finalization.aggregate_result_facts.get(name));
        check(
            same_aggregate(expected_aggregate, fact.aggregate_result_fact.as_ref()),
            "Clause output aggregate fact is not finalized fact",
        )?;
        if fact.kind == K::SatisfyingOutput {
            check(
                satisfying_ids.contains(&source_id(&fact.source_occurrence)),
                "Satisfying source is outside the definition",
            )?;
        } else {
            check(
                order_ids.contains(&source_id(&fact.source_occurrence)),
                "Grouped-order source is outside the definition",
            )?;
        }
    }

    let expected_group_ids: Vec<NodeId> = group_by_clause
        .map(|clause| {
            ast.get(clause)
                .items
                .iter()
                .map(|item| item.raw())
                .collect()
        })
        .unwrap_or_default();
    check(
        group_source_ids == expected_group_ids,
        "Concrete grouped readiness requires every group occurrence",
    )?;

    let (outputs, missing, conflicting) = _output_targets(ast, definition, finalization);
    check(
        !missing && !conflicting,
        "Concrete clause readiness requires exact output evidence",
    )?;
    // The expected facts as (kind, source, target, field, aggregate) without re-validation:
    // each is compared by identity only.
    let mut expected_facts: Vec<Fact> = facts
        .iter()
        .filter(|fact| fact.kind == K::GroupKeyInput)
        .cloned()
        .collect();
    let let_expressions = _definition_let_expressions(ast, definition);
    if let Some(clause) = satisfying_clause {
        let expression = ast.get(clause).expression;
        check(
            _satisfying_traversal_is_supported(ast, expression)?,
            "Concrete readiness has invalid satisfying expression",
        )?;
        for occurrence in _satisfying_dependency_occurrences(ast, expression)? {
            let target = match occurrence {
                NameExprOrCallExpr::NameExpr(id) => outputs.get(&ast.get(id).name).cloned(),
                NameExprOrCallExpr::CallExpr(id) => {
                    _matching_aggregate_output(ast, id, &outputs, &let_expressions)
                }
            };
            let Some(target) = target else {
                return Err(value_error(
                    "Concrete readiness has missing satisfying target",
                ));
            };
            expected_facts.push(Arc::new(ProjectRelationClauseDependencyFact::new(
                ast,
                K::SatisfyingOutput,
                Source::Expression(name_or_call_expr(&occurrence)),
                Target::SelectItem(target.item),
                Arc::clone(&target.field),
                target.aggregate_fact.clone(),
            )?));
        }
    }

    if let Some(clause) = order_by_clause {
        let window_output_names = _unique_window_output_names(ast, definition);
        let mut selected_group_targets: IndexMap<String, Arc<_OutputTarget>> = IndexMap::new();
        for target in outputs.values() {
            if target.field.result_role != ProjectRowResultRole::GroupKey {
                continue;
            }
            let selected = ast.get(target.item).expression;
            if let Some(identity) = _source_field_identity(
                ast,
                definition,
                effective_selected(ast, selected, &let_expressions),
            ) {
                selected_group_targets
                    .entry(identity)
                    .or_insert_with(|| Arc::clone(target));
            }
        }
        for &item in &ast.get(clause).items {
            let Expr::NameExpr(name_id) = ast.get(item).expression else {
                return Err(value_error("Concrete readiness has invalid grouped order"));
            };
            let name = &ast.get(name_id).name;
            let mut target = outputs.get(name).cloned();
            if target.is_none() && window_output_names.contains(name) {
                continue;
            }
            if target.is_none() {
                check(
                    let_expressions.contains_key(name),
                    "Concrete readiness has missing grouped order target",
                )?;
                let Some(effective) = _effective_field_let_expression(
                    ast,
                    name_id,
                    &let_expressions,
                    &BTreeSet::new(),
                ) else {
                    return Err(value_error(
                        "Concrete readiness has invalid grouped order let",
                    ));
                };
                target = _source_field_identity(ast, definition, name_or_dotted_expr(&effective))
                    .and_then(|identity| selected_group_targets.get(&identity).cloned());
            }
            let Some(target) = target else {
                return Err(value_error(
                    "Concrete readiness has missing grouped order target",
                ));
            };
            expected_facts.push(Arc::new(ProjectRelationClauseDependencyFact::new(
                ast,
                K::GroupedOrderOutput,
                Source::OrderItem(item),
                Target::SelectItem(target.item),
                Arc::clone(&target.field),
                target.aggregate_fact.clone(),
            )?));
        }
    }

    let expected = _dedupe_facts(&expected_facts);
    check(
        facts.len() == expected.len(),
        "Concrete clause readiness requires a complete atomic tuple",
    )?;
    for (supplied, required) in facts.iter().zip(&expected) {
        check(
            supplied.kind == required.kind
                && source_id(&supplied.source_occurrence) == source_id(&required.source_occurrence)
                && same_target(&supplied.target_occurrence, &required.target_occurrence)
                && Arc::ptr_eq(&supplied.target_field, &required.target_field)
                && same_aggregate(
                    supplied.aggregate_result_fact.as_ref(),
                    required.aggregate_result_fact.as_ref(),
                ),
            "Concrete clause readiness dependency identity mismatch",
        )?;
    }
    Ok(())
}

/// py: `_project/aggregate_grouped_clause_facts.py:2039`: unique exact window aliases owned
/// by the later WINDOW stage.
pub fn _unique_window_output_names(ast: &Ast, definition: &_DerivedRelation) -> BTreeSet<String> {
    let select_items = rel!(ast, definition, select_items);
    let mut counts: HashMap<String, usize> = HashMap::new();
    for item in select_items {
        if let Some(name) = _projection_output_name(ast, *item) {
            *counts.entry(name).or_default() += 1;
        }
    }
    select_items
        .iter()
        .filter(|item| matches!(ast.get(**item).expression, Expr::WindowExpr(_)))
        .filter_map(|item| ast.get(*item).alias.clone())
        .filter(|alias| counts.get(alias) == Some(&1))
        .collect()
}

/// py: `_project/aggregate_grouped_clause_facts.py:2055`
pub fn _definition_let_expressions(
    ast: &Ast,
    definition: &_DerivedRelation,
) -> IndexMap<String, Expr> {
    let mut expressions = IndexMap::new();
    if let Some(clause) = *rel!(ast, definition, let_clause) {
        for binding in &ast.get(clause).bindings {
            let binding = ast.get(*binding);
            expressions
                .entry(binding.name.clone())
                .or_insert(binding.expression);
        }
    }
    expressions
}

/// py: `_project/aggregate_grouped_clause_facts.py:2067`
///
/// # Errors
/// Python's `ValueError` on an expression class it does not know.
pub fn _satisfying_traversal_is_supported(ast: &Ast, expression: Expr) -> Result<bool> {
    let kind = kind_of(ast, expression);
    if !_KNOWN_EXPRESSIONS.contains(&kind) {
        return Err(value_error(&format!(
            "Unsupported satisfying expression: {}",
            kind.name()
        )));
    }
    let simple = |expression: Expr| {
        matches!(
            expression,
            Expr::NameExpr(_)
                | Expr::LiteralExpr(_)
                | Expr::ParameterRefExpr(_)
                | Expr::CallExpr(_)
        )
    };
    Ok(match expression {
        _ if simple(expression) => true,
        Expr::ComparisonExpr(id) => simple(ast.get(id).left) && simple(ast.get(id).right),
        Expr::BinaryExpr(id) if matches!(ast.get(id).operator.as_str(), "and" | "or") => {
            _satisfying_traversal_is_supported(ast, ast.get(id).left)?
                && _satisfying_traversal_is_supported(ast, ast.get(id).right)?
        }
        _ => false,
    })
}

/// py: `_project/aggregate_grouped_clause_facts.py:2091`
pub fn _source_field_identity(
    ast: &Ast,
    definition: &_DerivedRelation,
    expression: Expr,
) -> Option<String> {
    match expression {
        Expr::NameExpr(id) => Some(ast.get(id).name.clone()),
        Expr::DottedNameExpr(id) => {
            let parts = &ast.get(id).parts;
            (parts.len() == 2 && parts[0] == qualifier(ast, definition)).then(|| parts[1].clone())
        }
        _ => None,
    }
}

/// py: `_project/aggregate_grouped_clause_facts.py:2107`
///
/// # Errors
/// Python's `ValueError` on an expression class it does not know.
pub fn _walk_expression(ast: &Ast, expression: Expr) -> Result<Vec<Expr>> {
    let kind = kind_of(ast, expression);
    if !_KNOWN_EXPRESSIONS.contains(&kind) {
        return Err(value_error(&format!(
            "Unsupported expression: {}",
            kind.name()
        )));
    }
    let children: Vec<Expr> = match expression {
        Expr::CallExpr(id) => ast.get(id).arguments.clone(),
        Expr::UnaryExpr(id) => vec![ast.get(id).operand],
        Expr::BinaryExpr(id) => vec![ast.get(id).left, ast.get(id).right],
        Expr::ComparisonExpr(id) => vec![ast.get(id).left, ast.get(id).right],
        Expr::BetweenExpr(id) => {
            let node = ast.get(id);
            vec![node.value, node.lower, node.upper]
        }
        Expr::IsNullExpr(id) => vec![ast.get(id).value],
        Expr::GeneratorExpr(_) => agg::child_expressions(ast, expression),
        _ => Vec::new(),
    };
    let mut walked = vec![expression];
    for child in children {
        walked.extend(_walk_expression(ast, child)?);
    }
    Ok(walked)
}
