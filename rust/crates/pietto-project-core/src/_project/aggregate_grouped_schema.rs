//! Mirror of `pietto._project.aggregate_grouped_schema` (`src/pietto/_project/aggregate_grouped_schema.py`, 2810 lines; Pietto 191f0eed).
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

/// py: `_project/aggregate_grouped_schema.py:102`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectGroupKeyFact {
    pub item: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::GroupByItem>,
    pub effective_expression: crate::py::NameExprOrDottedNameExpr,
    pub field_identity: String,
    pub input_field: std::sync::Arc<crate::_project::model::ProjectRowField>,
}

/// py: `_project/aggregate_grouped_schema.py:132`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectComputedGroupKeyFact {
    pub item: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::GroupByItem>,
    pub binding: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::LetBinding>,
    pub value_type: std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
    pub key_field: std::sync::Arc<crate::_project::model::ProjectRowField>,
}

/// py: `_project/aggregate_grouped_schema.py:184`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ProjectAnyGroupKeyFact {
    ProjectGroupKeyFact(
        std::sync::Arc<crate::_project::aggregate_grouped_schema::ProjectGroupKeyFact>,
    ),
    ProjectComputedGroupKeyFact(
        std::sync::Arc<crate::_project::aggregate_grouped_schema::ProjectComputedGroupKeyFact>,
    ),
}

/// py: `_project/aggregate_grouped_schema.py:188`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectGroupKeySchemaFacts {
    pub group_keys: Vec<crate::_project::aggregate_grouped_schema::ProjectAnyGroupKeyFact>,
    pub selected_fields: indexmap::IndexMap<
        pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SelectItem>,
        std::sync::Arc<crate::_project::model::ProjectRowField>,
    >,
    pub selected_key_identities:
        indexmap::IndexMap<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SelectItem>, String>,
}

/// py: `_project/aggregate_grouped_schema.py:245`
#[derive(Clone, PartialEq, Eq)]
pub struct ProjectAggregateExpressionAnalysis {
    pub definition: crate::py::TableDefOrQueryDef,
    pub item: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SelectItem>,
    pub input_schema: std::sync::Arc<crate::_project::model::ProjectRowSchema>,
    pub let_scope: std::sync::Arc<crate::_project::let_scope_facts::ProjectRelationLetScopeFacts>,
    pub upstream_symbol: std::sync::Arc<crate::_project::model::ProjectSymbol>,
    pub field: std::sync::Arc<crate::_project::model::ProjectRowField>,
    pub fact: crate::py::ProjectAggregateResultFactOrProjectAggregateLeafFact,
    pub effective_argument: Option<pietto_ast::ast_nodes::Expr>,
    pub argument_value_types: indexmap::IndexMap<pietto_ast::ast_nodes::Expr, std::sync::Arc<pietto_semantic::semantic::model::ValueType>>,
    pub result_value_type: std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
    pub predicate_expression: Option<std::sync::Arc<crate::_project::project_relationship_predicates::ProjectRelationshipPredicateExpression>>,
}

/// py: `_project/aggregate_grouped_schema.py:319`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectAggregateSelectedResult {
    pub field: std::sync::Arc<crate::_project::model::ProjectRowField>,
    pub fact: crate::_project::model::ProjectAnyAggregateResultFact,
}

/// py: `_project/aggregate_grouped_schema.py:377`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectAggregateSchemaFacts {
    pub selected_results: indexmap::IndexMap<
        pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SelectItem>,
        std::sync::Arc<crate::_project::aggregate_grouped_schema::ProjectAggregateSelectedResult>,
    >,
}

/// py: `_project/aggregate_grouped_schema.py:436`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectGroupedSelectedResult {
    pub field: std::sync::Arc<crate::_project::model::ProjectRowField>,
    pub aggregate_fact: Option<crate::_project::model::ProjectAnyAggregateResultFact>,
}

/// py: `_project/aggregate_grouped_schema.py:514`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectGroupedSchemaFacts {
    pub group_keys: Vec<crate::_project::aggregate_grouped_schema::ProjectAnyGroupKeyFact>,
    pub selected_results: indexmap::IndexMap<
        pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SelectItem>,
        std::sync::Arc<crate::_project::aggregate_grouped_schema::ProjectGroupedSelectedResult>,
    >,
    pub selected_key_identities:
        indexmap::IndexMap<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SelectItem>, String>,
}

/// py: `_project/aggregate_grouped_schema.py:613`
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum _AggregateGroupedSchemaFacts {
    ProjectGroupKeySchemaFacts(
        std::sync::Arc<crate::_project::aggregate_grouped_schema::ProjectGroupKeySchemaFacts>,
    ),
    ProjectAggregateSchemaFacts(
        std::sync::Arc<crate::_project::aggregate_grouped_schema::ProjectAggregateSchemaFacts>,
    ),
    ProjectGroupedSchemaFacts(
        std::sync::Arc<crate::_project::aggregate_grouped_schema::ProjectGroupedSchemaFacts>,
    ),
}

/// py: `_project/aggregate_grouped_schema.py:632`
#[derive(Clone, PartialEq, Eq)]
pub struct ProjectAggregateGroupedCandidateAttempt {
    pub facts: Option<crate::_project::aggregate_grouped_schema::_AggregateGroupedSchemaFacts>,
    pub failure_reason: Option<crate::_project::model::ProjectRelationRowSchemaReason>,
    pub analyses: Vec<
        std::sync::Arc<
            crate::_project::aggregate_grouped_schema::ProjectAggregateExpressionAnalysis,
        >,
    >,
    pub group_projections: Vec<(
        pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SelectItem>,
        crate::_project::aggregate_grouped_schema::ProjectAnyGroupKeyFact,
    )>,
}

/// py: `_project/aggregate_grouped_schema.py:679`
#[derive(Clone, PartialEq, Eq)]
pub struct ProjectAggregateGroupedSchemaFinalization {
    pub state: std::sync::Arc<crate::_project::model::ProjectRelationRowSchemaState>,
    pub aggregate_result_facts:
        indexmap::IndexMap<String, crate::_project::model::ProjectAnyAggregateResultFact>,
    pub candidate: Option<crate::py::ProjectAggregateSchemaFactsOrProjectGroupedSchemaFacts>,
    pub analyses: Vec<
        std::sync::Arc<
            crate::_project::aggregate_grouped_schema::ProjectAggregateExpressionAnalysis,
        >,
    >,
    pub group_projections: Vec<(
        pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SelectItem>,
        crate::_project::aggregate_grouped_schema::ProjectAnyGroupKeyFact,
    )>,
}

/// py: `_project/aggregate_grouped_schema.py:929`
#[derive(Clone, PartialEq, Eq)]
pub struct _ProjectAggregateSelectedResultAttempt {
    pub result: Option<
        std::sync::Arc<crate::_project::aggregate_grouped_schema::ProjectAggregateSelectedResult>,
    >,
    pub failure_reason: Option<crate::_project::model::ProjectRelationRowSchemaReason>,
    pub analysis: Option<
        std::sync::Arc<
            crate::_project::aggregate_grouped_schema::ProjectAggregateExpressionAnalysis,
        >,
    >,
    pub leaf_analyses: Vec<
        std::sync::Arc<
            crate::_project::aggregate_grouped_schema::ProjectAggregateExpressionAnalysis,
        >,
    >,
}

/// py: `_project/aggregate_grouped_schema.py:951`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct _ProjectAggregateArgumentTypeAttempt {
    pub value_type: Option<std::sync::Arc<pietto_semantic::semantic::model::ValueType>>,
    pub failure_reason: Option<crate::_project::model::ProjectRelationRowSchemaReason>,
    pub effective_expression: Option<pietto_ast::ast_nodes::Expr>,
    pub value_types: Option<
        indexmap::IndexMap<
            pietto_ast::ast_nodes::Expr,
            std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
        >,
    >,
}

use std::collections::BTreeSet;
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{
    Ast, CallExpr, Definition, Expr, GroupByItem, Id, NameOrDotted, SelectItem,
};
use pietto_diag::errors::{Diagnostic, SourceLocation};
use pietto_semantic::semantic::aggregates as agg;
use pietto_semantic::semantic::expressions::{_reads_only_null, type_quantile_fraction};
use pietto_semantic::semantic::grouping_sets;
use pietto_semantic::semantic::model::{
    EffectiveNullability, RowSchema, TypeKind, ValueType, ValueTypeKind,
};
use pietto_semantic::semantic::typed_places::keep_typed;

use crate::_project::let_scope_facts::{
    _RelationDefinition, ProjectLetScopeFactsReason, ProjectLetScopeFactsStatus,
    ProjectRelationLetScopeFacts, build_project_relation_let_scope_facts,
};
use crate::_project::model::{
    ProjectAggregateCompositionResultFact, ProjectAggregateLeafFact, ProjectAggregateResultFact,
    ProjectAnyAggregateResultFact, ProjectRelationRowSchemaReason as Reason,
    ProjectRelationRowSchemaState, ProjectRelationRowSchemaStatus as Status, ProjectResolvedType,
    ProjectResolvedTypeKind, ProjectRowField, ProjectRowFieldNullability,
    ProjectRowFieldProvenance, ProjectRowFieldProvenanceKind, ProjectRowResultRole,
    ProjectRowSchema, ProjectSymbol, ProjectSymbolKind, ProjectSymbolNamespace,
    SCALAR_RESOLVED_TYPE_KINDS,
};
use crate::_project::project_final_outputs::{
    ProjectNoJoinScalarExpression, ProjectNoJoinScalarStatus,
};
use crate::_project::row_expression_type_facts::{
    admits_nested_key, build_project_row_expression_value_types,
    project_row_field_to_semantic_value_type, project_row_schema_to_semantic_row_schema,
    type_unread_none,
};
use crate::py::{
    DefinitionOrValuesRelationDefEtcab6652 as OccDef, NameExprOrDottedNameExpr,
    ProjectAggregateResultFactOrProjectAggregateLeafFact as AnalysisFact,
    ProjectAggregateSchemaFactsOrProjectGroupedSchemaFacts as Candidate, TableDefOrQueryDef,
};

type Result<T> = std::result::Result<T, pyvalue::PyError>;
type TypeMap = IndexMap<Expr, Arc<ValueType>>;
type Pretyped = IndexMap<Expr, Arc<ProjectNoJoinScalarExpression>>;

fn value_error(message: &str) -> pyvalue::PyError {
    pyvalue::PyError {
        kind: pyvalue::PyErrorKind::ValueError,
        message: message.to_owned(),
    }
}

/// A dataclass constructor's `ValueError`: an invariant the builders never break.
fn must(result: Result<()>) {
    if let Err(error) = result {
        panic!("{error}");
    }
}

fn check(condition: bool, message: &str) -> Result<()> {
    if condition {
        Ok(())
    } else {
        Err(value_error(message))
    }
}

macro_rules! rel {
    ($ast:expr, $definition:expr, $field:ident) => {
        match *$definition {
            TableDefOrQueryDef::TableDef(id) => &$ast.get(id).$field,
            TableDefOrQueryDef::QueryDef(id) => &$ast.get(id).$field,
        }
    };
}

/// `definition.from_clause.binding_name or definition.from_clause.source_name`.
fn qualifier(ast: &Ast, definition: &TableDefOrQueryDef) -> String {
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

fn name_or_dotted(expression: Expr) -> NameExprOrDottedNameExpr {
    match expression {
        Expr::NameExpr(id) => NameExprOrDottedNameExpr::NameExpr(id),
        Expr::DottedNameExpr(id) => NameExprOrDottedNameExpr::DottedNameExpr(id),
        other => panic!("a group key is a name or a dotted name: {other:?}"),
    }
}

fn from_name_or_dotted(expression: &NameExprOrDottedNameExpr) -> Expr {
    match *expression {
        NameExprOrDottedNameExpr::NameExpr(id) => Expr::NameExpr(id),
        NameExprOrDottedNameExpr::DottedNameExpr(id) => Expr::DottedNameExpr(id),
    }
}

fn name_of(ast: &Ast, expression: Expr) -> Option<&str> {
    match expression {
        Expr::NameExpr(id) => Some(&ast.get(id).name),
        _ => None,
    }
}

fn arguments(ast: &Ast, call: Id<CallExpr>) -> &[Expr] {
    &ast.get(call).arguments
}

fn opt_arc_eq<T>(left: Option<&Arc<T>>, right: Option<&Arc<T>>) -> bool {
    match (left, right) {
        (Some(left), Some(right)) => Arc::ptr_eq(left, right),
        (None, None) => true,
        _ => false,
    }
}

fn nullability_of(value: EffectiveNullability) -> ProjectRowFieldNullability {
    *ProjectRowFieldNullability::ALL
        .iter()
        .find(|item| item.value() == value.value())
        .expect("a project nullability of the same value")
}

fn builtin(value_type: &ValueType) -> Arc<ProjectResolvedType> {
    Arc::new(ProjectResolvedType {
        name: value_type.resolved_type.name.clone(),
        kind: ProjectResolvedTypeKind::Builtin,
        symbol: None,
        nested: None,
        digits: value_type.column_digits(),
    })
}

/// The type of a value that a grouped query computes: an `enum` is the one of the input fields that
/// have its name, and None where they are two of one name.
fn computed_type(
    value_type: &ValueType,
    input_schema: &ProjectRowSchema,
) -> Option<Arc<ProjectResolvedType>> {
    let resolved = &value_type.resolved_type;
    match resolved.kind {
        TypeKind::Builtin => Some(builtin(value_type)),
        TypeKind::Enum => {
            let mut types = (input_schema
                .fields
                .values()
                .map(|field| &field.resolved_type))
            .filter(|of| of.kind == ProjectResolvedTypeKind::Enum && of.name == resolved.name);
            let first = types.next()?;
            types.all(|of| of == first).then(|| Arc::clone(first))
        }
        _ => None,
    }
}

fn provenance(
    kind: ProjectRowFieldProvenanceKind,
    symbol: &Arc<ProjectSymbol>,
    location: Arc<SourceLocation>,
) -> Option<Arc<ProjectRowFieldProvenance>> {
    Some(Arc::new(ProjectRowFieldProvenance {
        kind,
        symbol: Some(Arc::clone(symbol)),
        location: Some(location),
        untyped_null: false,
    }))
}

fn is_composition(fact: Option<&ProjectAnyAggregateResultFact>) -> bool {
    matches!(
        fact,
        Some(ProjectAnyAggregateResultFact::ProjectAggregateCompositionResultFact(_))
    )
}

fn fact_output_name(fact: &ProjectAnyAggregateResultFact) -> &str {
    match fact {
        ProjectAnyAggregateResultFact::ProjectAggregateResultFact(fact) => &fact.output_name,
        ProjectAnyAggregateResultFact::ProjectAggregateCompositionResultFact(fact) => {
            &fact.output_name
        }
    }
}

fn fact_grouped(fact: &ProjectAnyAggregateResultFact) -> bool {
    match fact {
        ProjectAnyAggregateResultFact::ProjectAggregateResultFact(fact) => fact.grouped,
        ProjectAnyAggregateResultFact::ProjectAggregateCompositionResultFact(fact) => fact.grouped,
    }
}

fn fact_location(fact: &ProjectAnyAggregateResultFact) -> &Arc<SourceLocation> {
    match fact {
        ProjectAnyAggregateResultFact::ProjectAggregateResultFact(fact) => &fact.location,
        ProjectAnyAggregateResultFact::ProjectAggregateCompositionResultFact(fact) => {
            &fact.location
        }
    }
}

fn location_is(field: &ProjectRowField, location: &SourceLocation) -> bool {
    field
        .provenance
        .as_ref()
        .is_some_and(|provenance| provenance.location.as_deref() == Some(location))
}

/// `occurrence.definition is definition`.
fn owns(occurrence: &OccDef, definition: &TableDefOrQueryDef) -> bool {
    match (occurrence, definition) {
        (OccDef::Definition(Definition::TableDef(id)), TableDefOrQueryDef::TableDef(mine)) => {
            id == mine
        }
        (OccDef::Definition(Definition::QueryDef(id)), TableDefOrQueryDef::QueryDef(mine)) => {
            id == mine
        }
        _ => false,
    }
}

/// `result.fact is analysis_fact`: the same aggregate result fact object.
fn same_result_fact(result: Option<&ProjectAnyAggregateResultFact>, fact: &AnalysisFact) -> bool {
    match (result, fact) {
        (
            Some(ProjectAnyAggregateResultFact::ProjectAggregateResultFact(left)),
            AnalysisFact::ProjectAggregateResultFact(right),
        ) => Arc::ptr_eq(left, right),
        _ => false,
    }
}

impl ProjectGroupKeyFact {
    /// py: line 110
    ///
    /// # Errors
    /// Python's `ValueError` on an empty or mismatched field identity.
    pub fn __post_init__(&self) -> Result<()> {
        check(
            !self.field_identity.is_empty(),
            "Project group-key fact requires field identity",
        )?;
        check(
            self.field_identity == self.input_field.name,
            "Project group-key fact field identity mismatch",
        )
    }
    /// py: line 125
    pub fn key_field(&self) -> Arc<ProjectRowField> {
        Arc::clone(&self.input_field)
    }
}

impl ProjectComputedGroupKeyFact {
    /// py: line 144
    ///
    /// # Errors
    /// Python's `ValueError` when the key, binding, value or field disagree.
    pub fn __post_init__(&self, ast: &Ast) -> Result<()> {
        let binding = ast.get(self.binding);
        let exact = match ast.get(self.item).key {
            NameOrDotted::NameExpr(key) => {
                ast.get(key).name == binding.name
                    && !matches!(
                        binding.expression,
                        Expr::NameExpr(_) | Expr::DottedNameExpr(_)
                    )
            }
            NameOrDotted::DottedNameExpr(_) => false,
        };
        check(exact, "Computed group key requires its exact LET binding")?;
        check(
            self.value_type.kind == ValueTypeKind::Known
                && self.value_type.resolved_type.kind == TypeKind::Builtin,
            "Computed group key requires a known builtin value",
        )?;
        let field = &self.key_field;
        check(
            field.name == binding.name
                && field.field_def.is_none()
                && *field.resolved_type == *builtin(&self.value_type)
                && field.nullability.value() == self.value_type.nullability.value()
                && field.provenance.as_ref().is_some_and(|provenance| {
                    provenance.kind == ProjectRowFieldProvenanceKind::LetDerived
                }),
            "Computed group key requires its LET_DERIVED field",
        )
    }
    /// py: line 178 (the binding's name, which `__post_init__` holds equal to the field's).
    pub fn field_identity(&self) -> String {
        self.key_field.name.clone()
    }
}

impl ProjectAnyGroupKeyFact {
    /// `fact.field_identity`.
    pub fn field_identity(&self) -> String {
        match self {
            Self::ProjectGroupKeyFact(fact) => fact.field_identity.clone(),
            Self::ProjectComputedGroupKeyFact(fact) => fact.field_identity(),
        }
    }
    /// `fact.key_field`.
    pub fn key_field(&self) -> Arc<ProjectRowField> {
        match self {
            Self::ProjectGroupKeyFact(fact) => fact.key_field(),
            Self::ProjectComputedGroupKeyFact(fact) => Arc::clone(&fact.key_field),
        }
    }
    /// `left is right`.
    pub fn is(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::ProjectGroupKeyFact(left), Self::ProjectGroupKeyFact(right)) => {
                Arc::ptr_eq(left, right)
            }
            (Self::ProjectComputedGroupKeyFact(left), Self::ProjectComputedGroupKeyFact(right)) => {
                Arc::ptr_eq(left, right)
            }
            _ => false,
        }
    }
}

fn key_item(key: &ProjectAnyGroupKeyFact) -> Id<GroupByItem> {
    match key {
        ProjectAnyGroupKeyFact::ProjectGroupKeyFact(fact) => fact.item,
        ProjectAnyGroupKeyFact::ProjectComputedGroupKeyFact(fact) => fact.item,
    }
}

/// Each key by identity; `duplicate` is the error a repeated identity raises.
fn keys_by_identity(
    keys: &[ProjectAnyGroupKeyFact],
    duplicate: &str,
) -> Result<IndexMap<String, ProjectAnyGroupKeyFact>> {
    let mut by_identity = IndexMap::new();
    for key in keys {
        if by_identity
            .insert(key.field_identity(), key.clone())
            .is_some()
        {
            return Err(value_error(duplicate));
        }
    }
    Ok(by_identity)
}

impl ProjectGroupKeySchemaFacts {
    /// py: line 201
    ///
    /// # Errors
    /// Python's `ValueError` on a repeated key or a selection no key resolves.
    pub fn __post_init__(&self, ast: &Ast) -> Result<()> {
        let keys = keys_by_identity(
            &self.group_keys,
            "Project group-key facts require unique identities",
        )?;
        let identities: BTreeSet<String> = keys.keys().cloned().collect();
        let selected: Vec<Id<SelectItem>> = self.selected_fields.keys().copied().collect();
        let renamed =
            _selected_key_identities(ast, &self.selected_key_identities, &selected, &identities)?;
        for (&item, field) in &self.selected_fields {
            check(
                field.result_role == ProjectRowResultRole::GroupKey,
                "Selected group-key fields require GROUP_KEY role",
            )?;
            let identity = _direct_expression_identity(ast, ast.get(item).expression, None);
            let resolved = identity.is_some_and(|identity| {
                identities.contains(&identity)
                    || renamed
                        .get(&item)
                        .is_some_and(|key| _selects_key_field(field, &keys[key]))
            });
            check(
                resolved,
                "Selected group-key fields require a resolved group-key identity",
            )?;
        }
        Ok(())
    }
}

impl ProjectAggregateExpressionAnalysis {
    /// py: line 260
    ///
    /// # Errors
    /// Python's `ValueError` when the analysis lost its exact original context.
    pub fn __post_init__(&self, ast: &Ast) -> Result<()> {
        let call = self.call(ast);
        let call_arguments = arguments(ast, call);
        let context = rel!(ast, &self.definition, select_items).contains(&self.item)
            && self.let_scope.definition.as_ref() == Some(&self.definition)
            && opt_arc_eq(
                self.let_scope.input_schema.as_ref(),
                Some(&self.input_schema),
            )
            && self.field.provenance.as_ref().is_some_and(|provenance| {
                opt_arc_eq(provenance.symbol.as_ref(), Some(&self.upstream_symbol))
            })
            && !matches!(&self.fact, AnalysisFact::ProjectAggregateResultFact(fact)
                if usize::try_from(fact.argument_count).ok() != Some(call_arguments.len()))
            && self.effective_argument.is_none() != !call_arguments.is_empty()
            && self.result_value_type.kind == ValueTypeKind::Known;
        check(
            context,
            "Aggregate analysis requires its exact original context",
        )?;
        if let Some(predicate) = &self.predicate_expression {
            check(
                owns(&predicate.owner.definition, &self.definition)
                    && call_arguments.first() == Some(&predicate.authored)
                    && Some(predicate.expression) == self.effective_argument,
                "Aggregate predicate requires exact authored/normalized argument roots.",
            )?;
        }
        if call_arguments.is_empty() {
            check(
                self.argument_value_types.is_empty(),
                "Row count cannot retain scalar argument types",
            )?;
        } else {
            let authored = call_arguments
                .iter()
                .copied()
                .chain(agg::aggregate_order_expressions(ast, call));
            for expression in authored {
                check(
                    self.argument_value_types.contains_key(&expression),
                    "Aggregate analysis lost its authored argument type",
                )?;
            }
        }
        if let AnalysisFact::ProjectAggregateLeafFact(fact) = &self.fact {
            check(
                Arc::ptr_eq(&self.result_value_type, &fact.result_value_type)
                    && self.argument_value_types.len() == fact.argument_value_types.len()
                    && self
                        .argument_value_types
                        .iter()
                        .zip(&fact.argument_value_types)
                        .all(|((expression, value), (original, original_type))| {
                            expression == original && Arc::ptr_eq(value, original_type)
                        }),
                "Aggregate leaf analysis requires its exact retained argument and result types",
            )?;
        }
        Ok(())
    }
    /// py: line 311
    pub fn call(&self, ast: &Ast) -> Id<CallExpr> {
        match &self.fact {
            AnalysisFact::ProjectAggregateLeafFact(fact) => fact.call,
            AnalysisFact::ProjectAggregateResultFact(_) => match ast.get(self.item).expression {
                Expr::CallExpr(call) => call,
                other => panic!("an aggregate result selects a call: {other:?}"),
            },
        }
    }
}

impl ProjectAggregateSelectedResult {
    /// py: line 325
    ///
    /// # Errors
    /// Python's `ValueError` on a field or fact that is no aggregate result.
    pub fn __post_init__(&self) -> Result<()> {
        let field = &self.field;
        check(
            field.result_role == ProjectRowResultRole::AggregateResult,
            "Aggregate selected result requires AGGREGATE_RESULT role",
        )?;
        check(
            field.field_def.is_none(),
            "Aggregate selected result cannot carry a field definition",
        )?;
        let provenance = field
            .provenance
            .as_ref()
            .filter(|provenance| provenance.kind == ProjectRowFieldProvenanceKind::Aggregate)
            .ok_or_else(|| {
                value_error("Aggregate selected result requires AGGREGATE provenance")
            })?;
        check(
            field.name == fact_output_name(&self.fact),
            "Aggregate selected result output name mismatch",
        )?;
        if let ProjectAnyAggregateResultFact::ProjectAggregateCompositionResultFact(fact) =
            &self.fact
        {
            let value = &fact.expression_value_types[&fact.expression];
            check(
                (field.is_untyped_none()
                    || field.resolved_type.name == value.resolved_type.name
                        && field.nullability.value() == value.nullability.value())
                    && provenance.location.as_deref() == Some(&*fact.location),
                "Composition selected field must retain its final scalar type",
            )?;
        }
        check(
            SCALAR_RESOLVED_TYPE_KINDS.contains(&field.resolved_type.kind)
                || field.is_untyped_none(),
            "Aggregate selected result requires a concrete type",
        )?;
        check(
            field.nullability != ProjectRowFieldNullability::Unknown
                || is_composition(Some(&self.fact)),
            "Aggregate selected result requires concrete nullability",
        )
    }
}

impl ProjectAggregateSchemaFacts {
    /// py: line 382
    ///
    /// # Errors
    /// Python's `ValueError` on an empty or mismatched selection.
    pub fn __post_init__(&self, ast: &Ast) -> Result<()> {
        check(
            !self.selected_results.is_empty(),
            "Aggregate schema facts require non-empty selected results",
        )?;
        for (&item, selected) in &self.selected_results {
            let item_node = ast.get(item);
            let call = item_node.expression;
            let alias = item_node.alias.as_deref();
            match &selected.fact {
                ProjectAnyAggregateResultFact::ProjectAggregateCompositionResultFact(fact) => {
                    check(
                        fact.expression == call && !fact.grouped,
                        "Aggregate composition selected identity mismatch",
                    )?;
                    check(
                        alias == Some(selected.field.name.as_str()),
                        "Aggregate composition output identity mismatch",
                    )?;
                }
                ProjectAnyAggregateResultFact::ProjectAggregateResultFact(fact) => {
                    let Expr::CallExpr(call_id) = call else {
                        return Err(value_error(
                            "Aggregate schema facts require direct aggregate calls",
                        ));
                    };
                    check(
                        alias == Some(selected.field.name.as_str())
                            && alias == Some(fact.output_name.as_str()),
                        "Aggregate schema facts output identity mismatch",
                    )?;
                    check(
                        agg::semantic_aggregate_call_name(ast, call).as_deref()
                            == Some(fact.function.as_str()),
                        "Aggregate schema facts canonical function mismatch",
                    )?;
                    check(
                        !fact.grouped,
                        "Aggregate schema facts require ungrouped facts",
                    )?;
                    check(
                        usize::try_from(fact.argument_count).ok()
                            == Some(arguments(ast, call_id).len()),
                        "Aggregate schema facts argument count mismatch",
                    )?;
                    check(
                        location_is(&selected.field, &fact.location),
                        "Aggregate schema facts location mismatch",
                    )?;
                }
            }
        }
        Ok(())
    }
}

impl ProjectGroupedSelectedResult {
    /// py: line 442
    ///
    /// # Errors
    /// Python's `ValueError` on a field that is no grouped key or aggregate result.
    pub fn __post_init__(&self) -> Result<()> {
        let field = &self.field;
        let role = field.result_role;
        check(
            matches!(
                role,
                ProjectRowResultRole::GroupKey | ProjectRowResultRole::AggregateResult
            ),
            "Grouped selected result requires GROUP_KEY or AGGREGATE_RESULT role",
        )?;
        let kinds = if role == ProjectRowResultRole::GroupKey {
            _GROUP_KEY_TYPE_KINDS
        } else {
            SCALAR_RESOLVED_TYPE_KINDS
        };
        check(
            kinds.contains(&field.resolved_type.kind) || field.is_untyped_none(),
            "Grouped selected result requires a concrete type",
        )?;
        let kind = field.provenance.as_ref().map(|provenance| provenance.kind);
        if role == ProjectRowResultRole::GroupKey {
            check(
                self.aggregate_fact.is_none(),
                "Grouped key result cannot carry an aggregate fact",
            )?;
            return check(
                kind == Some(ProjectRowFieldProvenanceKind::DirectProjection),
                "Grouped key result requires DIRECT_PROJECTION provenance",
            );
        }
        let fact = self
            .aggregate_fact
            .as_ref()
            .ok_or_else(|| value_error("Grouped aggregate result requires an aggregate fact"))?;
        check(
            field.nullability != ProjectRowFieldNullability::Unknown || is_composition(Some(fact)),
            "Grouped aggregate result requires concrete nullability",
        )?;
        check(
            field.field_def.is_none(),
            "Grouped aggregate result cannot carry a field definition",
        )?;
        check(
            kind == Some(ProjectRowFieldProvenanceKind::Aggregate),
            "Grouped aggregate result requires AGGREGATE provenance",
        )?;
        check(
            field.name == fact_output_name(fact),
            "Grouped aggregate result output name mismatch",
        )?;
        check(
            fact_grouped(fact),
            "Grouped aggregate result requires a grouped fact",
        )?;
        if is_composition(Some(fact)) {
            ProjectAggregateSelectedResult {
                field: Arc::clone(field),
                fact: fact.clone(),
            }
            .__post_init__()?;
        }
        Ok(())
    }
}

impl ProjectGroupedSchemaFacts {
    /// py: line 526
    ///
    /// # Errors
    /// Python's `ValueError` on missing keys, results or a mismatched selection.
    pub fn __post_init__(&self, ast: &Ast) -> Result<()> {
        check(
            !self.group_keys.is_empty(),
            "Grouped schema facts require non-empty tuple keys",
        )?;
        let keys = keys_by_identity(
            &self.group_keys,
            "Grouped schema facts require unique key identities",
        )?;
        check(
            !self.selected_results.is_empty(),
            "Grouped schema facts require non-empty selected results",
        )?;
        let identities: BTreeSet<String> = keys.keys().cloned().collect();
        let selected: Vec<Id<SelectItem>> = self.selected_results.keys().copied().collect();
        let renamed =
            _selected_key_identities(ast, &self.selected_key_identities, &selected, &identities)?;
        let mut aggregate_count = 0;
        for (&item, selected) in &self.selected_results {
            let item_node = ast.get(item);
            let alias = item_node.alias.as_deref();
            let Some(fact) = &selected.aggregate_fact else {
                let identity = _direct_expression_identity(ast, item_node.expression, None);
                let key = identity
                    .as_ref()
                    .and_then(|identity| keys.get(identity))
                    .or_else(|| renamed.get(&item).map(|identity| &keys[identity]))
                    .ok_or_else(|| {
                        value_error("Grouped key result requires a resolved group-key identity")
                    })?;
                check(
                    Some(selected.field.name.as_str())
                        == alias
                            .filter(|alias| !alias.is_empty())
                            .or(identity.as_deref()),
                    "Grouped key result output identity mismatch",
                )?;
                check(
                    _selects_key_field(&selected.field, key),
                    "Grouped key result input field mismatch",
                )?;
                continue;
            };
            aggregate_count += 1;
            match fact {
                ProjectAnyAggregateResultFact::ProjectAggregateCompositionResultFact(fact) => {
                    check(
                        fact.expression == item_node.expression,
                        "Grouped composition selected identity mismatch",
                    )?;
                    check(
                        alias == Some(selected.field.name.as_str()),
                        "Grouped composition output identity mismatch",
                    )?;
                }
                ProjectAnyAggregateResultFact::ProjectAggregateResultFact(fact) => {
                    let Expr::CallExpr(call) = item_node.expression else {
                        return Err(value_error(
                            "Grouped aggregate result requires a direct aggregate call",
                        ));
                    };
                    check(
                        alias == Some(selected.field.name.as_str())
                            && alias == Some(fact.output_name.as_str()),
                        "Grouped aggregate result output identity mismatch",
                    )?;
                    check(
                        agg::semantic_aggregate_call_name(ast, item_node.expression).as_deref()
                            == Some(fact.function.as_str()),
                        "Grouped aggregate result canonical function mismatch",
                    )?;
                    check(
                        fact.grouped,
                        "Grouped aggregate result requires grouped facts",
                    )?;
                    check(
                        usize::try_from(fact.argument_count).ok()
                            == Some(arguments(ast, call).len()),
                        "Grouped aggregate result argument count mismatch",
                    )?;
                    check(
                        location_is(&selected.field, &fact.location),
                        "Grouped aggregate result location mismatch",
                    )?;
                }
            }
        }
        check(
            aggregate_count > 0,
            "Grouped schema facts require an aggregate result",
        )
    }
}

/// py: `_project/aggregate_grouped_schema.py:617`
pub const _AGGREGATE_GROUPED_ATTEMPT_FAILURE_REASONS: &[Reason] = &[
    Reason::DuplicateGroupKey,
    Reason::UnavailableAggregateOrGroupedFact,
    Reason::InvalidAggregateOrGroupedOutput,
    Reason::AggregateOrGroupedDeferred,
    Reason::ConflictingAggregateOrGroupedFacts,
    Reason::UpstreamUnknown,
    Reason::UpstreamDeferred,
    Reason::UpstreamBlocked,
];

impl ProjectAggregateGroupedCandidateAttempt {
    /// py: line 640
    ///
    /// # Errors
    /// Python's `ValueError` unless exactly one well-formed outcome is set.
    pub fn __post_init__(&self) -> Result<()> {
        check(
            self.facts.is_some() || (self.analyses.is_empty() && self.group_projections.is_empty()),
            "Candidate evidence must be immutable and success-only",
        )?;
        check(
            self.facts.is_none() != self.failure_reason.is_none(),
            "Aggregate/grouped candidate attempt requires exactly one outcome",
        )?;
        if let Some(reason) = self.failure_reason {
            check(
                _AGGREGATE_GROUPED_ATTEMPT_FAILURE_REASONS.contains(&reason),
                "Aggregate/grouped candidate attempt has invalid failure reason",
            )?;
        }
        Ok(())
    }
}

/// The selected `(field, fact)` of one candidate selection.
fn selected_of(
    candidate: &Candidate,
    item: Id<SelectItem>,
) -> Option<(Arc<ProjectRowField>, Option<ProjectAnyAggregateResultFact>)> {
    match candidate {
        Candidate::ProjectAggregateSchemaFacts(facts) => facts
            .selected_results
            .get(&item)
            .map(|result| (Arc::clone(&result.field), Some(result.fact.clone()))),
        Candidate::ProjectGroupedSchemaFacts(facts) => facts
            .selected_results
            .get(&item)
            .map(|result| (Arc::clone(&result.field), result.aggregate_fact.clone())),
    }
}

fn candidate_fields(candidate: &Candidate) -> Vec<Arc<ProjectRowField>> {
    match candidate {
        Candidate::ProjectAggregateSchemaFacts(facts) => facts
            .selected_results
            .values()
            .map(|result| Arc::clone(&result.field))
            .collect(),
        Candidate::ProjectGroupedSchemaFacts(facts) => facts
            .selected_results
            .values()
            .map(|result| Arc::clone(&result.field))
            .collect(),
    }
}

impl ProjectAggregateGroupedSchemaFinalization {
    /// py: line 679, the dataclass constructor: `candidate`, `analyses` and
    /// `group_projections` come from `_construction`, an original successful candidate.
    ///
    /// # Errors
    /// Python's `ValueError` from `__post_init__`.
    pub fn new(
        state: Arc<ProjectRelationRowSchemaState>,
        aggregate_result_facts: IndexMap<String, ProjectAnyAggregateResultFact>,
        _construction: Option<&ProjectAggregateGroupedCandidateAttempt>,
    ) -> Result<Self> {
        let mut value = Self {
            state,
            aggregate_result_facts,
            candidate: None,
            analyses: Vec::new(),
            group_projections: Vec::new(),
        };
        if let Some(construction) = _construction {
            value.candidate = match &construction.facts {
                Some(_AggregateGroupedSchemaFacts::ProjectAggregateSchemaFacts(facts))
                    if construction.failure_reason.is_none() =>
                {
                    Some(Candidate::ProjectAggregateSchemaFacts(Arc::clone(facts)))
                }
                Some(_AggregateGroupedSchemaFacts::ProjectGroupedSchemaFacts(facts))
                    if construction.failure_reason.is_none() =>
                {
                    Some(Candidate::ProjectGroupedSchemaFacts(Arc::clone(facts)))
                }
                _ => {
                    return Err(value_error(
                        "Finalization construction requires an original successful candidate",
                    ));
                }
            };
            value.analyses = construction.analyses.clone();
            value.group_projections = construction.group_projections.clone();
        }
        value.__post_init__()?;
        Ok(value)
    }

    /// py: line 695 (after `_construction` is applied: see [`Self::new`])
    ///
    /// # Errors
    /// Python's `ValueError` when state, schema and facts are not atomic.
    pub fn __post_init__(&self) -> Result<()> {
        let status = self.state.status;
        let reason = self.state.reason;
        let facts = &self.aggregate_result_facts;
        check(
            status == Status::Concrete
                || (self.analyses.is_empty() && self.group_projections.is_empty()),
            "Finalization evidence must be immutable and success-only",
        )?;
        for analysis in &self.analyses {
            let candidate = self
                .candidate
                .as_ref()
                .ok_or_else(|| value_error("Aggregate analysis requires its retained candidate"))?;
            let (field, fact) = selected_of(candidate, analysis.item)
                .ok_or_else(|| value_error("Aggregate analysis requires its exact selection"))?;
            if let Some(ProjectAnyAggregateResultFact::ProjectAggregateCompositionResultFact(
                fact,
            )) = &fact
            {
                let leaf_is = |leaf: &Arc<ProjectAggregateLeafFact>| {
                    matches!(&analysis.fact, AnalysisFact::ProjectAggregateLeafFact(mine)
                        if Arc::ptr_eq(leaf, mine))
                };
                check(
                    Arc::ptr_eq(&field, &analysis.field) && fact.leaves.iter().any(leaf_is),
                    "Composition analysis requires its exact leaf",
                )?;
            } else {
                check(
                    Arc::ptr_eq(&field, &analysis.field)
                        && same_result_fact(fact.as_ref(), &analysis.fact),
                    "Finalization must bind each original aggregate analysis",
                )?;
            }
        }
        for (item, key) in &self.group_projections {
            let exact = match &self.candidate {
                Some(Candidate::ProjectGroupedSchemaFacts(candidate)) => {
                    candidate.group_keys.iter().any(|retained| key.is(retained))
                        && candidate
                            .selected_results
                            .get(item)
                            .is_some_and(|result| _selects_key_field(&result.field, key))
                        && candidate
                            .selected_key_identities
                            .get(item)
                            .is_none_or(|identity| *identity == key.field_identity())
                }
                _ => false,
            };
            check(
                exact,
                "Group projection requires its exact candidate key and selection",
            )?;
        }
        if let Some(Candidate::ProjectGroupedSchemaFacts(candidate)) = &self.candidate {
            check(
                candidate.selected_results.iter().all(|(item, result)| {
                    result.aggregate_fact.is_some()
                        || self
                            .group_projections
                            .iter()
                            .filter(|(projected, _)| projected == item)
                            .count()
                            == 1
                }),
                "Each selected group key requires one group projection",
            )?;
        }
        if let Some(candidate) = &self.candidate {
            check(
                status == Status::Concrete,
                "Only concrete finalization can retain a candidate",
            )?;
            let retained = self.state.schema.as_ref().is_some_and(|schema| {
                candidate_fields(candidate).iter().all(|field| {
                    schema
                        .fields
                        .get(&field.name)
                        .is_some_and(|kept| Arc::ptr_eq(kept, field))
                })
            });
            check(
                retained,
                "Finalization must retain its exact candidate fields",
            )?;
        }
        match status {
            Status::Unknown => {
                check(
                    matches!(
                        reason,
                        Reason::DuplicateOutputName
                            | Reason::DuplicateGroupKey
                            | Reason::UnavailableAggregateOrGroupedFact
                            | Reason::InvalidAggregateOrGroupedOutput
                            | Reason::UpstreamUnknown
                    ),
                    "Unknown aggregate/grouped finalization reason mismatch",
                )?;
                check(
                    self.state
                        .schema
                        .as_ref()
                        .is_some_and(|schema| schema.fields.is_empty() && schema.is_unknown),
                    "Unknown aggregate/grouped finalization requires empty unknown schema",
                )?;
                return check(
                    facts.is_empty(),
                    "Unknown aggregate/grouped finalization cannot carry facts",
                );
            }
            Status::Deferred => {
                check(
                    matches!(
                        reason,
                        Reason::AggregateOrGroupedDeferred | Reason::UpstreamDeferred
                    ),
                    "Deferred aggregate/grouped finalization reason mismatch",
                )?;
                return check(
                    facts.is_empty(),
                    "Deferred aggregate/grouped finalization cannot carry facts",
                );
            }
            Status::Blocked => {
                check(
                    matches!(
                        reason,
                        Reason::ConflictingAggregateOrGroupedFacts | Reason::UpstreamBlocked
                    ),
                    "Blocked aggregate/grouped finalization reason mismatch",
                )?;
                return check(
                    facts.is_empty(),
                    "Blocked aggregate/grouped finalization cannot carry facts",
                );
            }
            Status::Concrete => {}
        }
        check(
            matches!(
                reason,
                Reason::DirectSourceConcrete | Reason::RelationUpstreamConcrete
            ),
            "Concrete aggregate/grouped finalization reason mismatch",
        )?;
        let schema = self
            .state
            .schema
            .as_ref()
            .filter(|schema| !schema.is_unknown && !schema.fields.is_empty())
            .ok_or_else(|| {
                value_error("Concrete aggregate/grouped finalization requires non-empty schema")
            })?;
        let mut expected_fact_names: Vec<&String> = Vec::new();
        let mut has_group_key = false;
        let mut provenance_symbol: Option<&Arc<ProjectSymbol>> = None;
        for (output_name, field) in &schema.fields {
            check(
                *output_name == field.name,
                "Aggregate/grouped finalization schema identity mismatch",
            )?;
            let symbol = field
                .provenance
                .as_ref()
                .and_then(|provenance| provenance.symbol.as_ref())
                .ok_or_else(|| {
                    value_error("Aggregate/grouped finalization requires provenance symbol")
                })?;
            match provenance_symbol {
                None => provenance_symbol = Some(symbol),
                Some(first) => check(
                    Arc::ptr_eq(first, symbol),
                    "Aggregate/grouped finalization has conflicting provenance symbols",
                )?,
            }
            if field.result_role == ProjectRowResultRole::GroupKey {
                has_group_key = true;
                check(
                    !facts.contains_key(output_name),
                    "Aggregate/grouped finalization group key cannot carry fact",
                )?;
                check(
                    _group_key_field_is_concrete_ready(field),
                    "Aggregate/grouped finalization has invalid group key",
                )?;
                continue;
            }
            check(
                field.result_role == ProjectRowResultRole::AggregateResult,
                "Aggregate/grouped finalization has unsupported field role",
            )?;
            let fact = facts
                .get(output_name)
                .filter(|fact| fact_output_name(fact) == output_name)
                .ok_or_else(|| {
                    value_error("Aggregate/grouped finalization aggregate fact mismatch")
                })?;
            check(
                _aggregate_field_fact_is_concrete_ready(field, fact),
                "Aggregate/grouped finalization has invalid aggregate field",
            )?;
            expected_fact_names.push(output_name);
        }
        check(
            !expected_fact_names.is_empty(),
            "Concrete aggregate/grouped finalization requires aggregate facts",
        )?;
        check(
            facts.keys().eq(expected_fact_names.iter().copied()),
            "Aggregate/grouped finalization requires exact aggregate facts",
        )?;
        let grouped: BTreeSet<bool> = facts.values().map(fact_grouped).collect();
        check(
            grouped.len() == 1 && (!has_group_key || grouped.contains(&true)),
            "Aggregate/grouped finalization has conflicting grouped facts",
        )?;
        let symbol = provenance_symbol.expect("a concrete schema has a provenance symbol");
        check(
            _project_relation_topology_reason(symbol) == Some(reason),
            "Aggregate/grouped finalization provenance topology mismatch",
        )
    }
}

impl _ProjectAggregateSelectedResultAttempt {
    /// py: line 935
    ///
    /// # Errors
    /// Python's `ValueError` unless exactly one outcome, with its own analysis.
    pub fn __post_init__(&self) -> Result<()> {
        if let Some(analysis) = &self.analysis {
            check(
                self.result.as_ref().is_some_and(|result| {
                    Arc::ptr_eq(&analysis.field, &result.field)
                        && same_result_fact(Some(&result.fact), &analysis.fact)
                }),
                "Aggregate attempt requires the original field/fact analysis",
            )?;
        }
        check(
            self.result.is_none() != self.failure_reason.is_none(),
            "Aggregate selected-result attempt requires exactly one outcome",
        )
    }
}

impl _ProjectAggregateArgumentTypeAttempt {
    /// py: line 957
    ///
    /// # Errors
    /// Python's `ValueError` unless exactly one outcome.
    pub fn __post_init__(&self) -> Result<()> {
        check(
            self.value_type.is_none() != self.failure_reason.is_none(),
            "Aggregate argument-type attempt requires exactly one outcome",
        )
    }
}

/// py: `_project/aggregate_grouped_schema.py:967`: a group key may also be a nested relation
/// field that `admits_nested_key` admits (D73.05).
pub const _GROUP_KEY_TYPE_KINDS: &[ProjectResolvedTypeKind] = &[
    ProjectResolvedTypeKind::Builtin,
    ProjectResolvedTypeKind::TypeAlias,
    ProjectResolvedTypeKind::Enum,
    ProjectResolvedTypeKind::Shape,
    ProjectResolvedTypeKind::NestedRelation,
];

fn candidate_attempt(
    facts: Option<_AggregateGroupedSchemaFacts>,
    failure_reason: Option<Reason>,
    analyses: Vec<Arc<ProjectAggregateExpressionAnalysis>>,
    group_projections: Vec<(Id<SelectItem>, ProjectAnyGroupKeyFact)>,
) -> Arc<ProjectAggregateGroupedCandidateAttempt> {
    let attempt = ProjectAggregateGroupedCandidateAttempt {
        facts,
        failure_reason,
        analyses,
        group_projections,
    };
    must(attempt.__post_init__());
    Arc::new(attempt)
}

/// `len(set(items)) != len(items)`.
///
/// shortcut: compares select items by node identity; Python's frozen dataclasses compare by
/// value, which differs only for two distinct nodes with one span. Upgrade if such copies appear.
fn has_repeated(items: &[Id<SelectItem>]) -> bool {
    items.iter().collect::<std::collections::HashSet<_>>().len() != items.len()
}

/// py: `_project/aggregate_grouped_schema.py:972`
pub fn build_project_group_key_schema_facts(
    ast: &Ast,
    definition: &TableDefOrQueryDef,
    input_schema: &Arc<ProjectRowSchema>,
    upstream_symbol: &Arc<ProjectSymbol>,
    fallback_path: &pyvalue::PyStr,
) -> Option<Arc<ProjectGroupKeySchemaFacts>> {
    let attempt = _build_project_group_key_schema_attempt(
        ast,
        definition,
        input_schema,
        upstream_symbol,
        fallback_path,
        None,
        false,
    );
    match &attempt.facts {
        Some(_AggregateGroupedSchemaFacts::ProjectGroupKeySchemaFacts(facts)) => {
            Some(Arc::clone(facts))
        }
        _ => None,
    }
}

/// py: `_project/aggregate_grouped_schema.py:992`
///
/// # Panics
/// Python's `ValueError` for a definition without GROUP BY.
pub fn _build_project_group_key_schema_attempt(
    ast: &Ast,
    definition: &TableDefOrQueryDef,
    input_schema: &Arc<ProjectRowSchema>,
    upstream_symbol: &Arc<ProjectSymbol>,
    fallback_path: &pyvalue::PyStr,
    let_scope_facts: Option<&Arc<ProjectRelationLetScopeFacts>>,
    let_computed_keys: bool,
) -> Arc<ProjectAggregateGroupedCandidateAttempt> {
    let Some(group_by_clause) = *rel!(ast, definition, group_by_clause) else {
        panic!("ValueError: Project group-key schema facts require GROUP BY");
    };
    if input_schema.is_unknown {
        return _failed_candidate_attempt(Reason::UpstreamUnknown);
    }
    let select_items = rel!(ast, definition, select_items).clone();
    if has_repeated(&select_items) {
        return _failed_candidate_attempt(Reason::ConflictingAggregateOrGroupedFacts);
    }
    let let_expressions = _let_expressions(ast, definition, input_schema, let_scope_facts);
    let relation_qualifier = qualifier(ast, definition);
    let mut group_keys: Vec<ProjectAnyGroupKeyFact> = Vec::new();
    let mut declared_group_identities: BTreeSet<String> = BTreeSet::new();
    let mut group_key_identities: BTreeSet<String> = BTreeSet::new();
    let mut failure_reasons: Vec<Reason> = Vec::new();
    for &item in &ast.get(group_by_clause).items {
        let key = key_expr(ast.get(item).key);
        let effective_expression =
            _effective_group_key_expression(ast, key, &let_expressions, &BTreeSet::new());
        if let Some(declared) =
            _direct_expression_identity(ast, effective_expression, Some(&relation_qualifier))
        {
            if declared_group_identities.contains(&declared) {
                failure_reasons.push(Reason::DuplicateGroupKey);
            }
            declared_group_identities.insert(declared);
        }
        let computed = if let_computed_keys {
            _computed_group_key(ast, item, let_scope_facts, upstream_symbol, fallback_path)
        } else {
            None
        };
        if let Some(computed) = computed {
            if group_key_identities.insert(computed.field_identity()) {
                group_keys.push(ProjectAnyGroupKeyFact::ProjectComputedGroupKeyFact(
                    computed,
                ));
            }
            continue;
        }
        let Some((field_identity, input_field)) =
            _resolve_input_field(ast, definition, effective_expression, input_schema)
        else {
            failure_reasons.push(Reason::UnavailableAggregateOrGroupedFact);
            continue;
        };
        let kind = input_field.resolved_type.kind;
        if input_field.name != field_identity
            || (!SCALAR_RESOLVED_TYPE_KINDS.contains(&kind)
                && !(kind == ProjectResolvedTypeKind::NestedRelation
                    && admits_nested_key(ast, key, definition, false)))
        {
            failure_reasons.push(Reason::UnavailableAggregateOrGroupedFact);
            continue;
        }
        if !group_key_identities.insert(field_identity.clone()) {
            continue;
        }
        let fact = ProjectGroupKeyFact {
            item,
            effective_expression: name_or_dotted(effective_expression),
            field_identity,
            input_field,
        };
        must(fact.__post_init__());
        group_keys.push(ProjectAnyGroupKeyFact::ProjectGroupKeyFact(Arc::new(fact)));
    }

    let mut selected_fields: IndexMap<Id<SelectItem>, Arc<ProjectRowField>> = IndexMap::new();
    let keys_by_input: std::collections::HashMap<*const ProjectRowField, ProjectAnyGroupKeyFact> =
        group_keys
            .iter()
            .filter_map(|key| match key {
                ProjectAnyGroupKeyFact::ProjectGroupKeyFact(fact) => {
                    Some((Arc::as_ptr(&fact.input_field), key.clone()))
                }
                ProjectAnyGroupKeyFact::ProjectComputedGroupKeyFact(_) => None,
            })
            .collect();
    let computed_keys: IndexMap<String, Arc<ProjectComputedGroupKeyFact>> = group_keys
        .iter()
        .filter_map(|key| match key {
            ProjectAnyGroupKeyFact::ProjectComputedGroupKeyFact(fact) => {
                Some((fact.field_identity(), Arc::clone(fact)))
            }
            ProjectAnyGroupKeyFact::ProjectGroupKeyFact(_) => None,
        })
        .collect();
    let mut selected_key_targets: IndexMap<Id<SelectItem>, ProjectAnyGroupKeyFact> =
        IndexMap::new();
    let mut selected_key_identities: IndexMap<Id<SelectItem>, String> = IndexMap::new();
    let mut seen_items: std::collections::HashSet<Id<SelectItem>> = Default::default();
    for &item in &select_items {
        if !seen_items.insert(item) {
            failure_reasons.push(Reason::ConflictingAggregateOrGroupedFacts);
            continue;
        }
        let item_node = ast.get(item);
        let selected_expression = item_node.expression;
        if matches!(selected_expression, Expr::WindowExpr(_))
            || agg::contains_semantic_aggregate(ast, selected_expression)
        {
            continue;
        }
        if !matches!(
            selected_expression,
            Expr::NameExpr(_) | Expr::DottedNameExpr(_)
        ) {
            if agg::aggregate_composition_leaves(ast, selected_expression).is_some() {
                continue;
            }
            failure_reasons.push(Reason::InvalidAggregateOrGroupedOutput);
            continue;
        }
        let alias = item_node.alias.clone().filter(|alias| !alias.is_empty());
        let location = || _expression_location(ast, selected_expression, fallback_path);
        let computed_key =
            name_of(ast, selected_expression).and_then(|name| computed_keys.get(name));
        if let Some(computed_key) = computed_key {
            if _passes_unfit_key(ast, selected_expression, &computed_key.value_type) {
                failure_reasons.push(Reason::InvalidAggregateOrGroupedOutput);
                continue;
            }
            selected_key_targets.insert(
                item,
                ProjectAnyGroupKeyFact::ProjectComputedGroupKeyFact(Arc::clone(computed_key)),
            );
            selected_fields.insert(
                item,
                Arc::new(ProjectRowField {
                    name: alias.unwrap_or_else(|| computed_key.field_identity()),
                    resolved_type: Arc::clone(&computed_key.key_field.resolved_type),
                    nullability: if grouping_sets::totalled(ast, group_by_clause, computed_key.item)
                    {
                        ProjectRowFieldNullability::Nullable
                    } else {
                        computed_key.key_field.nullability
                    },
                    field_def: None,
                    provenance: provenance(
                        ProjectRowFieldProvenanceKind::DirectProjection,
                        upstream_symbol,
                        location(),
                    ),
                    result_role: ProjectRowResultRole::GroupKey,
                }),
            );
            continue;
        }
        // A `let` name that renames a field selects that field, as a key does.
        let Some((field_identity, input_field)) = _resolve_input_field(
            ast,
            definition,
            _effective_group_key_expression(
                ast,
                selected_expression,
                &let_expressions,
                &BTreeSet::new(),
            ),
            input_schema,
        ) else {
            failure_reasons.push(Reason::UnavailableAggregateOrGroupedFact);
            continue;
        };
        // A nested field is selected only as an admitted nested key.
        let key = keys_by_input.get(&Arc::as_ptr(&input_field));
        if !SCALAR_RESOLVED_TYPE_KINDS.contains(&input_field.resolved_type.kind) && key.is_none() {
            failure_reasons.push(Reason::UnavailableAggregateOrGroupedFact);
            continue;
        }
        if !declared_group_identities.contains(&field_identity)
            || (!ast.inlined_arguments(selected_expression).is_empty()
                && _passes_unfit_key(
                    ast,
                    selected_expression,
                    &project_row_field_to_semantic_value_type(
                        &input_field,
                        input_field.nullability,
                        false,
                    ),
                ))
        {
            failure_reasons.push(Reason::InvalidAggregateOrGroupedOutput);
            continue;
        }
        // Python's `keys_by_input[id(input_field)]`: a declared scalar key of this field.
        let key = key.unwrap_or_else(|| panic!("KeyError: a declared key's input field"));
        selected_key_targets.insert(item, key.clone());
        let selected_name = name_of(ast, selected_expression).map(str::to_owned);
        if let Some(name) = &selected_name
            && *name != field_identity
        {
            selected_key_identities.insert(item, field_identity.clone());
        }
        selected_fields.insert(
            item,
            Arc::new(ProjectRowField {
                name: alias
                    .or(selected_name)
                    .unwrap_or_else(|| field_identity.clone()),
                resolved_type: Arc::clone(&input_field.resolved_type),
                nullability: if grouping_sets::totalled(ast, group_by_clause, key_item(key)) {
                    ProjectRowFieldNullability::Nullable
                } else {
                    input_field.nullability
                },
                field_def: input_field.field_def,
                provenance: provenance(
                    ProjectRowFieldProvenanceKind::DirectProjection,
                    upstream_symbol,
                    location(),
                ),
                result_role: ProjectRowResultRole::GroupKey,
            }),
        );
    }

    if let Some(reason) = _candidate_failure_reason(&failure_reasons) {
        return _failed_candidate_attempt(reason);
    }
    let facts = ProjectGroupKeySchemaFacts {
        group_keys,
        selected_fields,
        selected_key_identities,
    };
    must(facts.__post_init__(ast));
    candidate_attempt(
        Some(_AggregateGroupedSchemaFacts::ProjectGroupKeySchemaFacts(
            Arc::new(facts),
        )),
        None,
        Vec::new(),
        selected_key_targets.into_iter().collect(),
    )
}

/// The `let:` expressions a grouped body reads: ``let_scope_facts``'s, else the ones a
/// single file admits over the input row.
fn _let_expressions(
    ast: &Ast,
    definition: &TableDefOrQueryDef,
    input_schema: &Arc<ProjectRowSchema>,
    let_scope_facts: Option<&Arc<ProjectRelationLetScopeFacts>>,
) -> IndexMap<String, Expr> {
    match let_scope_facts {
        Some(facts) => facts.binding_expressions.clone(),
        None => pietto_semantic::semantic::let_bindings::admitted_relation_let_expressions(
            ast,
            &match *definition {
                TableDefOrQueryDef::TableDef(id) => {
                    pietto_semantic::semantic::let_bindings::DerivedRelation::TableDef(id)
                }
                TableDefOrQueryDef::QueryDef(id) => {
                    pietto_semantic::semantic::let_bindings::DerivedRelation::QueryDef(id)
                }
            },
            &project_row_schema_to_semantic_row_schema(input_schema, false),
            &BTreeSet::new(),
        ),
    }
}

/// py: `_project/aggregate_grouped_schema.py:1239`
pub fn build_project_aggregate_schema_facts(
    ast: &mut Ast,
    definition: &TableDefOrQueryDef,
    input_schema: &Arc<ProjectRowSchema>,
    upstream_symbol: &Arc<ProjectSymbol>,
    fallback_path: &pyvalue::PyStr,
) -> Option<Arc<ProjectAggregateSchemaFacts>> {
    let attempt = _build_project_aggregate_schema_attempt(
        ast,
        definition,
        input_schema,
        upstream_symbol,
        fallback_path,
        None,
        false,
        None,
    );
    match &attempt.facts {
        Some(_AggregateGroupedSchemaFacts::ProjectAggregateSchemaFacts(facts)) => {
            Some(Arc::clone(facts))
        }
        _ => None,
    }
}

/// py: `_project/aggregate_grouped_schema.py:1260`
pub fn _build_project_aggregate_schema_attempt(
    ast: &mut Ast,
    definition: &TableDefOrQueryDef,
    input_schema: &Arc<ProjectRowSchema>,
    upstream_symbol: &Arc<ProjectSymbol>,
    fallback_path: &pyvalue::PyStr,
    let_scope_facts: Option<&Arc<ProjectRelationLetScopeFacts>>,
    let_computed_keys: bool,
    pretyped_arguments: Option<&Pretyped>,
) -> Arc<ProjectAggregateGroupedCandidateAttempt> {
    let select_items = rel!(ast, definition, select_items).clone();
    let expression_of = |ast: &Ast, item: Id<SelectItem>| ast.get(item).expression;
    if rel!(ast, definition, group_by_clause).is_some()
        || select_items.is_empty()
        || !select_items
            .iter()
            .any(|&item| agg::contains_semantic_aggregate(ast, expression_of(ast, item)))
    {
        return _failed_candidate_attempt(Reason::InvalidAggregateOrGroupedOutput);
    }
    if select_items
        .iter()
        .any(|&item| matches!(expression_of(ast, item), Expr::WindowExpr(_)))
    {
        return _failed_candidate_attempt(Reason::InvalidAggregateOrGroupedOutput);
    }
    if input_schema.is_unknown {
        return _failed_candidate_attempt(Reason::UpstreamUnknown);
    }
    if has_repeated(&select_items) {
        return _failed_candidate_attempt(Reason::ConflictingAggregateOrGroupedFacts);
    }
    let structural_failure_reasons: Vec<Reason> = select_items
        .iter()
        .filter(|&&item| !matches!(expression_of(ast, item), Expr::WindowExpr(_)))
        .filter_map(|&item| _aggregate_selected_structure_failure_reason(ast, item))
        .collect();
    let (let_scope_facts, let_failure_reason) = _build_project_aggregate_let_scope_attempt(
        ast,
        definition,
        input_schema,
        upstream_symbol,
        let_scope_facts,
    );
    let Some(let_scope_facts) = let_scope_facts else {
        let mut reasons = structural_failure_reasons;
        reasons.push(let_failure_reason.expect("a failed LET scope has its reason"));
        return _failed_candidate_attempt(
            _candidate_failure_reason(&reasons).expect("a failure reason"),
        );
    };
    let mut analyses: Vec<Arc<ProjectAggregateExpressionAnalysis>> = Vec::new();
    let mut selected_occurrences: IndexMap<Id<SelectItem>, Arc<ProjectAggregateSelectedResult>> =
        IndexMap::new();
    let mut failure_reasons = structural_failure_reasons;
    failure_reasons.extend(let_failure_reason);
    for &item in &select_items {
        if matches!(expression_of(ast, item), Expr::WindowExpr(_)) {
            continue;
        }
        let attempt = _build_project_aggregate_selected_result_attempt(
            ast,
            definition,
            item,
            input_schema,
            upstream_symbol,
            &let_scope_facts,
            fallback_path,
            let_computed_keys,
            pretyped_arguments,
        );
        let Some(result) = &attempt.result else {
            failure_reasons.push(
                attempt
                    .failure_reason
                    .expect("a failed attempt has its reason"),
            );
            continue;
        };
        selected_occurrences.insert(item, Arc::clone(result));
        analyses.extend(attempt.analysis.iter().cloned());
        analyses.extend(attempt.leaf_analyses.iter().cloned());
    }
    if let Some(reason) = _candidate_failure_reason(&failure_reasons) {
        return _failed_candidate_attempt(reason);
    }
    let facts = ProjectAggregateSchemaFacts {
        selected_results: selected_occurrences,
    };
    must(facts.__post_init__(ast));
    candidate_attempt(
        Some(_AggregateGroupedSchemaFacts::ProjectAggregateSchemaFacts(
            Arc::new(facts),
        )),
        None,
        analyses,
        Vec::new(),
    )
}

/// py: `_project/aggregate_grouped_schema.py:1356`
pub fn build_project_grouped_schema_facts(
    ast: &mut Ast,
    definition: &TableDefOrQueryDef,
    input_schema: &Arc<ProjectRowSchema>,
    upstream_symbol: &Arc<ProjectSymbol>,
    fallback_path: &pyvalue::PyStr,
) -> Option<Arc<ProjectGroupedSchemaFacts>> {
    let attempt = _build_project_grouped_schema_attempt(
        ast,
        definition,
        input_schema,
        upstream_symbol,
        fallback_path,
        None,
        false,
        None,
    );
    match &attempt.facts {
        Some(_AggregateGroupedSchemaFacts::ProjectGroupedSchemaFacts(facts)) => {
            Some(Arc::clone(facts))
        }
        _ => None,
    }
}

/// py: `_project/aggregate_grouped_schema.py:1377`: ``let_computed_keys`` admits
/// explicit-module computed LET group keys and MIN/MAX over row LET values.
pub fn build_project_aggregate_grouped_schema_finalization(
    ast: &mut Ast,
    definition: &TableDefOrQueryDef,
    input_schema: &Arc<ProjectRowSchema>,
    upstream_symbol: &Arc<ProjectSymbol>,
    fallback_path: &pyvalue::PyStr,
    let_scope_facts: Option<&Arc<ProjectRelationLetScopeFacts>>,
    let_computed_keys: bool,
    pretyped_arguments: Option<&Pretyped>,
) -> Arc<ProjectAggregateGroupedSchemaFinalization> {
    let attempt = if rel!(ast, definition, group_by_clause).is_none() {
        _build_project_aggregate_schema_attempt(
            ast,
            definition,
            input_schema,
            upstream_symbol,
            fallback_path,
            let_scope_facts,
            let_computed_keys,
            pretyped_arguments,
        )
    } else {
        _build_project_grouped_schema_attempt(
            ast,
            definition,
            input_schema,
            upstream_symbol,
            fallback_path,
            let_scope_facts,
            let_computed_keys,
            pretyped_arguments,
        )
    };
    _finalize_project_aggregate_grouped_candidate(ast, definition, upstream_symbol, &attempt)
}

/// py: `_project/aggregate_grouped_schema.py:1421`
///
/// # Panics
/// Python's `ValueError` for a definition without GROUP BY.
pub fn _build_project_grouped_schema_attempt(
    ast: &mut Ast,
    definition: &TableDefOrQueryDef,
    input_schema: &Arc<ProjectRowSchema>,
    upstream_symbol: &Arc<ProjectSymbol>,
    fallback_path: &pyvalue::PyStr,
    let_scope_facts: Option<&Arc<ProjectRelationLetScopeFacts>>,
    let_computed_keys: bool,
    pretyped_arguments: Option<&Pretyped>,
) -> Arc<ProjectAggregateGroupedCandidateAttempt> {
    if rel!(ast, definition, group_by_clause).is_none() {
        panic!("ValueError: Project grouped schema facts require GROUP BY");
    }
    if input_schema.is_unknown {
        return _failed_candidate_attempt(Reason::UpstreamUnknown);
    }
    let select_items = rel!(ast, definition, select_items).clone();
    if select_items.is_empty() {
        return _failed_candidate_attempt(Reason::InvalidAggregateOrGroupedOutput);
    }
    if has_repeated(&select_items) {
        return _failed_candidate_attempt(Reason::ConflictingAggregateOrGroupedFacts);
    }
    let group_key_attempt = _build_project_group_key_schema_attempt(
        ast,
        definition,
        input_schema,
        upstream_symbol,
        fallback_path,
        let_scope_facts,
        let_computed_keys,
    );
    let group_key_facts = match &group_key_attempt.facts {
        Some(_AggregateGroupedSchemaFacts::ProjectGroupKeySchemaFacts(facts)) => Some(facts),
        _ => None,
    };
    let mut failure_reasons: Vec<Reason> = Vec::new();
    match group_key_facts {
        None => failure_reasons.push(
            group_key_attempt
                .failure_reason
                .expect("a failed group-key attempt has its reason"),
        ),
        Some(facts) if facts.group_keys.is_empty() => {
            failure_reasons.push(Reason::InvalidAggregateOrGroupedOutput);
        }
        Some(_) => {}
    }
    let declared_group_identities =
        _declared_group_key_identities(ast, definition, input_schema, let_scope_facts);
    let relation_qualifier = qualifier(ast, definition);
    let is_window =
        |ast: &Ast, item: Id<SelectItem>| matches!(ast.get(item).expression, Expr::WindowExpr(_));
    // Python: a selection no key resolves whose identity a key declares.
    let declared_only = |ast: &Ast, item: Id<SelectItem>| {
        group_key_facts.is_none()
            && _direct_expression_identity(ast, ast.get(item).expression, Some(&relation_qualifier))
                .is_some_and(|identity| declared_group_identities.contains(&identity))
    };
    for &item in &select_items {
        if is_window(ast, item) {
            continue;
        }
        let is_group_key = group_key_facts
            .is_some_and(|facts| facts.selected_fields.contains_key(&item))
            || declared_only(ast, item);
        if is_group_key {
            continue;
        }
        failure_reasons.extend(_aggregate_selected_structure_failure_reason(ast, item));
    }
    let (let_scope_facts, let_failure_reason) = _build_project_aggregate_let_scope_attempt(
        ast,
        definition,
        input_schema,
        upstream_symbol,
        let_scope_facts,
    );
    let Some(let_scope_facts) = let_scope_facts else {
        failure_reasons.push(let_failure_reason.expect("a failed LET scope has its reason"));
        return _failed_candidate_attempt(
            _candidate_failure_reason(&failure_reasons).expect("a failure reason"),
        );
    };
    failure_reasons.extend(let_failure_reason);

    let mut analyses: Vec<Arc<ProjectAggregateExpressionAnalysis>> = Vec::new();
    let mut selected_occurrences: IndexMap<Id<SelectItem>, Arc<ProjectGroupedSelectedResult>> =
        IndexMap::new();
    let mut aggregate_selection_count = 0;
    for &item in &select_items {
        if is_window(ast, item) {
            continue;
        }
        if let Some(field) = group_key_facts.and_then(|facts| facts.selected_fields.get(&item)) {
            let result = ProjectGroupedSelectedResult {
                field: Arc::clone(field),
                aggregate_fact: None,
            };
            must(result.__post_init__());
            selected_occurrences.insert(item, Arc::new(result));
            continue;
        }
        if declared_only(ast, item) {
            continue;
        }
        if agg::contains_semantic_aggregate(ast, ast.get(item).expression) {
            aggregate_selection_count += 1;
        }
        let attempt = _build_project_aggregate_selected_result_attempt(
            ast,
            definition,
            item,
            input_schema,
            upstream_symbol,
            &let_scope_facts,
            fallback_path,
            let_computed_keys,
            pretyped_arguments,
        );
        let Some(aggregate_result) = &attempt.result else {
            failure_reasons.push(
                attempt
                    .failure_reason
                    .expect("a failed attempt has its reason"),
            );
            continue;
        };
        analyses.extend(attempt.analysis.iter().cloned());
        analyses.extend(attempt.leaf_analyses.iter().cloned());
        let result = ProjectGroupedSelectedResult {
            field: Arc::clone(&aggregate_result.field),
            aggregate_fact: Some(aggregate_result.fact.clone()),
        };
        must(result.__post_init__());
        selected_occurrences.insert(item, Arc::new(result));
    }
    let base_count = _base_selected_items(ast, definition).len();
    if aggregate_selection_count == 0
        && failure_reasons.is_empty()
        && group_key_facts.is_some()
        && selected_occurrences.len() == base_count
    {
        failure_reasons.push(Reason::AggregateOrGroupedDeferred);
    }
    if group_key_facts.is_some()
        && failure_reasons.is_empty()
        && selected_occurrences.len() != base_count
    {
        failure_reasons.push(Reason::ConflictingAggregateOrGroupedFacts);
    }
    if let Some(reason) = _candidate_failure_reason(&failure_reasons) {
        return _failed_candidate_attempt(reason);
    }
    let group_key_facts = group_key_facts.expect("a grouped candidate has its keys");
    let facts = ProjectGroupedSchemaFacts {
        group_keys: group_key_facts.group_keys.clone(),
        selected_results: selected_occurrences,
        selected_key_identities: group_key_facts.selected_key_identities.clone(),
    };
    must(facts.__post_init__(ast));
    candidate_attempt(
        Some(_AggregateGroupedSchemaFacts::ProjectGroupedSchemaFacts(
            Arc::new(facts),
        )),
        None,
        analyses,
        group_key_attempt.group_projections.clone(),
    )
}

/// py: `_project/aggregate_grouped_schema.py:1608`
pub fn _project_relation_topology_reason(upstream_symbol: &Arc<ProjectSymbol>) -> Option<Reason> {
    if upstream_symbol.namespace != ProjectSymbolNamespace::Relation {
        return None;
    }
    match (upstream_symbol.kind, &upstream_symbol.definition) {
        (ProjectSymbolKind::Source, OccDef::Definition(Definition::SourceDef(_))) => {
            Some(Reason::DirectSourceConcrete)
        }
        (ProjectSymbolKind::Table, OccDef::Definition(Definition::TableDef(_)))
        | (ProjectSymbolKind::Query, OccDef::Definition(Definition::QueryDef(_)))
        | (
            ProjectSymbolKind::Table | ProjectSymbolKind::Query,
            OccDef::Definition(Definition::SetRelationDef(_))
            | OccDef::ValuesRelationDef(_)
            | OccDef::TableFunctionRelationDef(_),
        ) => Some(Reason::RelationUpstreamConcrete),
        _ => None,
    }
}

/// py: `_project/aggregate_grouped_schema.py:1631`
pub fn _finalize_project_aggregate_grouped_candidate(
    ast: &Ast,
    definition: &TableDefOrQueryDef,
    upstream_symbol: &Arc<ProjectSymbol>,
    attempt: &Arc<ProjectAggregateGroupedCandidateAttempt>,
) -> Arc<ProjectAggregateGroupedSchemaFinalization> {
    let Some(concrete_reason) = _project_relation_topology_reason(upstream_symbol) else {
        return _failed_schema_finalization(Reason::ConflictingAggregateOrGroupedFacts);
    };
    if let Some(reason) = attempt.failure_reason {
        return _failed_schema_finalization(reason);
    }
    let facts = match &attempt.facts {
        Some(_AggregateGroupedSchemaFacts::ProjectGroupKeySchemaFacts(_)) => {
            return _failed_schema_finalization(Reason::AggregateOrGroupedDeferred);
        }
        Some(_AggregateGroupedSchemaFacts::ProjectAggregateSchemaFacts(facts)) => {
            Candidate::ProjectAggregateSchemaFacts(Arc::clone(facts))
        }
        Some(_AggregateGroupedSchemaFacts::ProjectGroupedSchemaFacts(facts)) => {
            Candidate::ProjectGroupedSchemaFacts(Arc::clone(facts))
        }
        None => return _failed_schema_finalization(Reason::ConflictingAggregateOrGroupedFacts),
    };
    let (occurrences, failure_reason) =
        _aggregate_grouped_selected_occurrences(ast, definition, &facts, upstream_symbol);
    if let Some(reason) = failure_reason {
        return _failed_schema_finalization(reason);
    }
    let mut output_names: BTreeSet<&str> = BTreeSet::new();
    let mut duplicate_output = false;
    for (field, _) in &occurrences {
        duplicate_output |= !output_names.insert(&field.name);
    }
    if duplicate_output {
        return _failed_schema_finalization(Reason::DuplicateOutputName);
    }
    let mut schema_fields: IndexMap<String, Arc<ProjectRowField>> = IndexMap::new();
    let mut aggregate_result_facts: IndexMap<String, ProjectAnyAggregateResultFact> =
        IndexMap::new();
    for (field, fact) in &occurrences {
        schema_fields.insert(field.name.clone(), Arc::clone(field));
        if let Some(fact) = fact {
            aggregate_result_facts.insert(field.name.clone(), fact.clone());
        }
    }
    let state = ProjectRelationRowSchemaState {
        status: Status::Concrete,
        schema: Some(Arc::new(ProjectRowSchema {
            fields: schema_fields,
            is_unknown: false,
        })),
        reason: concrete_reason,
    };
    must(state.__post_init__());
    let finalization = ProjectAggregateGroupedSchemaFinalization::new(
        Arc::new(state),
        aggregate_result_facts,
        Some(attempt),
    );
    Arc::new(finalization.unwrap_or_else(|error| panic!("{error}")))
}

/// py: `_project/aggregate_grouped_schema.py:1694`
pub fn _aggregate_grouped_selected_occurrences(
    ast: &Ast,
    definition: &TableDefOrQueryDef,
    facts: &Candidate,
    upstream_symbol: &Arc<ProjectSymbol>,
) -> (
    Vec<(Arc<ProjectRowField>, Option<ProjectAnyAggregateResultFact>)>,
    Option<Reason>,
) {
    let conflicting = || (Vec::new(), Some(Reason::ConflictingAggregateOrGroupedFacts));
    let base_selected_items = _base_selected_items(ast, definition);
    let selected: Vec<Id<SelectItem>> = match facts {
        Candidate::ProjectAggregateSchemaFacts(facts) => {
            facts.selected_results.keys().copied().collect()
        }
        Candidate::ProjectGroupedSchemaFacts(facts) => {
            facts.selected_results.keys().copied().collect()
        }
    };
    if selected != base_selected_items {
        return conflicting();
    }
    let grouped_clause = rel!(ast, definition, group_by_clause).is_some();
    let mut occurrences = Vec::new();
    let mut grouped_flags: BTreeSet<bool> = BTreeSet::new();
    for &item in &base_selected_items {
        let Some((field, fact)) = selected_of(facts, item) else {
            return conflicting();
        };
        let from_upstream = field.provenance.as_ref().is_some_and(|provenance| {
            opt_arc_eq(provenance.symbol.as_ref(), Some(upstream_symbol))
        });
        if !from_upstream {
            return conflicting();
        }
        if field.result_role == ProjectRowResultRole::GroupKey {
            if fact.is_some() || !_group_key_field_is_concrete_ready(&field) {
                return conflicting();
            }
            occurrences.push((field, None));
            continue;
        }
        let Some(fact) = fact.filter(|fact| {
            (SCALAR_RESOLVED_TYPE_KINDS.contains(&field.resolved_type.kind)
                || field.is_untyped_none())
                && (field.nullability != ProjectRowFieldNullability::Unknown
                    || is_composition(Some(fact)))
        }) else {
            return (Vec::new(), Some(Reason::UnavailableAggregateOrGroupedFact));
        };
        if !_aggregate_field_fact_is_concrete_ready(&field, &fact)
            || fact_grouped(&fact) != grouped_clause
        {
            return conflicting();
        }
        grouped_flags.insert(fact_grouped(&fact));
        occurrences.push((field, Some(fact)));
    }
    if grouped_flags.len() != 1 {
        return conflicting();
    }
    if occurrences
        .iter()
        .any(|(field, _)| field.result_role == ProjectRowResultRole::GroupKey)
        && !grouped_flags.contains(&true)
    {
        return conflicting();
    }
    (occurrences, None)
}

/// py: `_project/aggregate_grouped_schema.py:1790`
pub fn _base_selected_items(ast: &Ast, definition: &TableDefOrQueryDef) -> Vec<Id<SelectItem>> {
    rel!(ast, definition, select_items)
        .iter()
        .copied()
        .filter(|&item| !matches!(ast.get(item).expression, Expr::WindowExpr(_)))
        .collect()
}

/// py: `_project/aggregate_grouped_schema.py:1802`
pub fn _aggregate_selected_structure_failure_reason(
    ast: &Ast,
    item: Id<SelectItem>,
) -> Option<Reason> {
    let item = ast.get(item);
    if item.alias.as_deref().is_none_or(str::is_empty) {
        return Some(Reason::InvalidAggregateOrGroupedOutput);
    }
    let Some(parts) = agg::aggregate_composition_leaves(ast, item.expression) else {
        return Some(Reason::InvalidAggregateOrGroupedOutput);
    };
    for call in parts {
        if !agg::is_semantic_aggregate_call(ast, call) {
            continue;
        }
        let Expr::CallExpr(call_id) = call else {
            unreachable!("a semantic aggregate is a call")
        };
        let function_name =
            agg::semantic_aggregate_call_name(ast, call).expect("an aggregate has its name");
        let arity = i64::try_from(arguments(ast, call_id).len()).expect("an arity fits i64");
        if agg::nested_semantic_aggregate(ast, call).is_some()
            || !agg::is_supported_semantic_aggregate_arity(&function_name, arity)
            || agg::internal_order_diagnostic(ast, call_id).is_some()
            || agg::quantile_fraction_diagnostic(ast, call_id).is_some()
        {
            return Some(Reason::InvalidAggregateOrGroupedOutput);
        }
    }
    None
}

/// py: `_project/aggregate_grouped_schema.py:1830`
pub fn _build_project_aggregate_selected_result(
    ast: &mut Ast,
    definition: &TableDefOrQueryDef,
    item: Id<SelectItem>,
    input_schema: &Arc<ProjectRowSchema>,
    upstream_symbol: &Arc<ProjectSymbol>,
    let_scope_facts: &Arc<ProjectRelationLetScopeFacts>,
    fallback_path: &pyvalue::PyStr,
) -> Option<Arc<ProjectAggregateSelectedResult>> {
    _build_project_aggregate_selected_result_attempt(
        ast,
        definition,
        item,
        input_schema,
        upstream_symbol,
        let_scope_facts,
        fallback_path,
        false,
        None,
    )
    .result
    .clone()
}

fn selected_attempt(
    result: Option<Arc<ProjectAggregateSelectedResult>>,
    failure_reason: Option<Reason>,
    analysis: Option<Arc<ProjectAggregateExpressionAnalysis>>,
    leaf_analyses: Vec<Arc<ProjectAggregateExpressionAnalysis>>,
) -> Arc<_ProjectAggregateSelectedResultAttempt> {
    let attempt = _ProjectAggregateSelectedResultAttempt {
        result,
        failure_reason,
        analysis,
        leaf_analyses,
    };
    must(attempt.__post_init__());
    Arc::new(attempt)
}

/// py: `_project/aggregate_grouped_schema.py:1852`
pub fn _build_project_aggregate_selected_result_attempt(
    ast: &mut Ast,
    definition: &TableDefOrQueryDef,
    item: Id<SelectItem>,
    input_schema: &Arc<ProjectRowSchema>,
    upstream_symbol: &Arc<ProjectSymbol>,
    let_scope_facts: &Arc<ProjectRelationLetScopeFacts>,
    fallback_path: &pyvalue::PyStr,
    let_extrema: bool,
    pretyped_arguments: Option<&Pretyped>,
) -> Arc<_ProjectAggregateSelectedResultAttempt> {
    if let Some(reason) = _aggregate_selected_structure_failure_reason(ast, item) {
        return _failed_selected_result_attempt(reason);
    }
    let expression = ast.get(item).expression;
    let parts = agg::aggregate_composition_leaves(ast, expression).expect("admitted leaves");
    let grouped = rel!(ast, definition, group_by_clause).is_some();
    if !grouped
        && !parts
            .iter()
            .any(|&part| agg::is_semantic_aggregate_call(ast, part))
        && !agg::is_constant_output(ast, expression)
    {
        return _failed_selected_result_attempt(Reason::InvalidAggregateOrGroupedOutput);
    }
    let mut analyses: Vec<Arc<ProjectAggregateExpressionAnalysis>> = Vec::new();
    for &call in &parts {
        if !agg::is_semantic_aggregate_call(ast, call) {
            continue;
        }
        let Expr::CallExpr(call) = call else {
            unreachable!("a semantic aggregate is a call")
        };
        let (analysis, reason) = _build_project_aggregate_call_analysis(
            ast,
            definition,
            item,
            call,
            input_schema,
            upstream_symbol,
            let_scope_facts,
            fallback_path,
            let_extrema,
            pretyped_arguments,
        );
        match analysis {
            Some(analysis) => analyses.push(analysis),
            None => {
                return _failed_selected_result_attempt(
                    reason.expect("a failed analysis has its reason"),
                );
            }
        }
    }
    if agg::is_semantic_aggregate_call(ast, expression) {
        let analysis = Arc::clone(&analyses[0]);
        let AnalysisFact::ProjectAggregateResultFact(fact) = &analysis.fact else {
            unreachable!("a selected call is a result fact")
        };
        let result = ProjectAggregateSelectedResult {
            field: Arc::clone(&analysis.field),
            fact: ProjectAnyAggregateResultFact::ProjectAggregateResultFact(Arc::clone(fact)),
        };
        must(result.__post_init__());
        return selected_attempt(Some(Arc::new(result)), None, Some(analysis), Vec::new());
    }
    let groups: Vec<ProjectAnyGroupKeyFact> = if grouped {
        let attempt = _build_project_group_key_schema_attempt(
            ast,
            definition,
            input_schema,
            upstream_symbol,
            fallback_path,
            Some(let_scope_facts),
            let_extrema,
        );
        match &attempt.facts {
            Some(_AggregateGroupedSchemaFacts::ProjectGroupKeySchemaFacts(facts)) => {
                facts.group_keys.clone()
            }
            _ => Vec::new(),
        }
    } else {
        Vec::new()
    };
    let mut values: TypeMap = analyses
        .iter()
        .map(|analysis| {
            (
                Expr::CallExpr(analysis.call(ast)),
                Arc::clone(&analysis.result_value_type),
            )
        })
        .collect();
    for &part in &parts {
        if !matches!(part, Expr::NameExpr(_) | Expr::DottedNameExpr(_)) {
            continue;
        }
        let Some(key) = _resolve_composition_group_key(
            ast,
            definition,
            &name_or_dotted(part),
            input_schema,
            let_scope_facts,
            &groups,
        ) else {
            return _failed_selected_result_attempt(Reason::InvalidAggregateOrGroupedOutput);
        };
        let mut value_type = match &key {
            ProjectAnyGroupKeyFact::ProjectComputedGroupKeyFact(key) => Arc::clone(&key.value_type),
            ProjectAnyGroupKeyFact::ProjectGroupKeyFact(key) => {
                project_row_field_to_semantic_value_type(
                    &key.input_field,
                    key.input_field.nullability,
                    false,
                )
            }
        };
        let totalled = rel!(ast, definition, group_by_clause)
            .is_some_and(|clause| grouping_sets::totalled(ast, clause, key_item(&key)));
        if totalled {
            Arc::make_mut(&mut value_type).nullability = EffectiveNullability::Nullable;
        }
        values.insert(part, value_type);
    }
    let mut diagnostics = Vec::new();
    let relation_qualifier = qualifier(ast, definition);
    let arguments = (analyses.iter())
        .flat_map(|analysis| analysis.argument_value_types.clone())
        .collect();
    let result_type = infer_composition(
        ast,
        expression,
        Some(&relation_qualifier),
        &arguments,
        &mut values,
        &mut diagnostics,
    );
    let untyped = result_type.kind == ValueTypeKind::Unknown
        && _reads_only_null(ast, expression, &IndexMap::new());
    let resolved_type = match untyped {
        true => Some(builtin(&result_type)),
        false => (result_type.kind == ValueTypeKind::Known)
            .then(|| computed_type(&result_type, input_schema))
            .flatten(),
    };
    let Some(mut resolved_type) = resolved_type.filter(|_| diagnostics.is_empty()) else {
        return _failed_selected_result_attempt(Reason::InvalidAggregateOrGroupedOutput);
    };
    let location = _expression_location(ast, expression, fallback_path);
    let alias = ast
        .get(item)
        .alias
        .clone()
        .expect("an aggregate selection has its alias");
    if untyped {
        Arc::make_mut(&mut resolved_type).kind = ProjectResolvedTypeKind::Unknown;
    }
    let field = Arc::new(ProjectRowField {
        name: alias.clone(),
        resolved_type,
        nullability: if untyped {
            ProjectRowFieldNullability::Nullable
        } else {
            nullability_of(result_type.nullability)
        },
        field_def: None,
        provenance: Some(Arc::new(ProjectRowFieldProvenance {
            kind: ProjectRowFieldProvenanceKind::Aggregate,
            symbol: Some(Arc::clone(upstream_symbol)),
            location: Some(Arc::clone(&location)),
            untyped_null: untyped,
        })),
        result_role: ProjectRowResultRole::AggregateResult,
    });
    let analyses: Vec<Arc<ProjectAggregateExpressionAnalysis>> = analyses
        .iter()
        .map(|analysis| {
            let replaced = ProjectAggregateExpressionAnalysis {
                field: Arc::clone(&field),
                ..(**analysis).clone()
            };
            must(replaced.__post_init__(ast));
            Arc::new(replaced)
        })
        .collect();
    let leaves = analyses
        .iter()
        .map(|analysis| match &analysis.fact {
            AnalysisFact::ProjectAggregateLeafFact(leaf) => Arc::clone(leaf),
            AnalysisFact::ProjectAggregateResultFact(_) => {
                unreachable!("a composition's analyses are leaves")
            }
        })
        .collect();
    let fact = ProjectAggregateCompositionResultFact {
        expression,
        output_name: alias,
        grouped,
        location,
        leaves,
        expression_value_types: values,
    };
    must(fact.__post_init__(ast));
    let result = ProjectAggregateSelectedResult {
        field,
        fact: ProjectAnyAggregateResultFact::ProjectAggregateCompositionResultFact(Arc::new(fact)),
    };
    must(result.__post_init__());
    selected_attempt(Some(Arc::new(result)), None, None, analyses)
}

/// The type of a composition over aggregates; `values` has the types of its aggregates and keys
/// and gets those of its parts. A `round` of an `avg` rounds the exact mean, whose digits follow
/// from the type of what is averaged, one of `arguments`. Of an output that is only None the answer is
/// unknown, and `values` has the types of `type_unread_none`.
pub fn infer_composition(
    ast: &Ast,
    expression: Expr,
    relation_qualifier: Option<&str>,
    arguments: &TypeMap,
    values: &mut TypeMap,
    diagnostics: &mut Vec<Arc<Diagnostic>>,
) -> Arc<ValueType> {
    values.extend(arguments.clone());
    let result_type = pietto_semantic::semantic::expressions::infer_row_expression(
        ast,
        expression,
        &RowSchema::default(),
        values,
        diagnostics,
        true,
        relation_qualifier,
        None,
        None,
        None,
        None,
        None,
        None,
        &[],
    );
    values.retain(|part, _| !arguments.contains_key(part));
    if result_type.kind == ValueTypeKind::Unknown
        && diagnostics.is_empty()
        && _reads_only_null(ast, expression, &IndexMap::new())
    {
        type_unread_none(values);
    }
    result_type
}

/// py: `_project/aggregate_grouped_schema.py:1997`
pub fn _build_project_aggregate_call_analysis(
    ast: &mut Ast,
    definition: &TableDefOrQueryDef,
    item: Id<SelectItem>,
    call: Id<CallExpr>,
    input_schema: &Arc<ProjectRowSchema>,
    upstream_symbol: &Arc<ProjectSymbol>,
    let_scope_facts: &Arc<ProjectRelationLetScopeFacts>,
    fallback_path: &pyvalue::PyStr,
    let_extrema: bool,
    pretyped_arguments: Option<&Pretyped>,
) -> (
    Option<Arc<ProjectAggregateExpressionAnalysis>>,
    Option<Reason>,
) {
    if let Some(reason) = _aggregate_selected_structure_failure_reason(ast, item) {
        return (None, Some(reason));
    }
    let call_expression = Expr::CallExpr(call);
    let call_arguments = arguments(ast, call).to_vec();
    if agg::is_count_distinct_tuple(ast, call_expression)
        && agg::count_distinct_tuple_diagnostic(
            ast,
            call,
            &vec![None; call_arguments.len()],
            Some(&let_scope_facts.binding_expressions),
        )
        .is_some()
    {
        // Two or more different direct fields, as in a single file, whose
        // check reports the refusal (with a `let:` name read, `_call_argument_errors`).
        return (None, Some(Reason::InvalidAggregateOrGroupedOutput));
    }
    let function_name =
        agg::semantic_aggregate_call_name(ast, call_expression).expect("an aggregate has its name");
    let output_name = ast
        .get(item)
        .alias
        .clone()
        .expect("an aggregate selection has its alias");
    let relation_qualifier = qualifier(ast, definition);
    let order_expressions = agg::aggregate_order_expressions(ast, call);
    let mut argument_type: Option<Arc<ValueType>> = None;
    let mut argument_attempt: Option<Arc<_ProjectAggregateArgumentTypeAttempt>> = None;
    let mut argument_values: TypeMap = IndexMap::new();
    for (position, &argument) in call_arguments.iter().enumerate() {
        if position == 1 && function_name == agg::QUANTILE_AGGREGATE_NAME {
            // Its fraction is a literal or a parameter (`quantile_fraction_diagnostic`).
            argument_values.extend(build_project_row_expression_value_types(
                ast,
                &[argument],
                input_schema,
                Some(&relation_qualifier),
                None,
                None,
                None,
                None,
            ));
            if let Some(argument_type) = &argument_type {
                type_quantile_fraction(ast, argument, argument_type, &mut argument_values);
            }
            continue;
        }
        let attempt = _project_aggregate_argument_type_attempt(
            ast,
            definition,
            &function_name,
            argument,
            input_schema,
            let_scope_facts,
            let_extrema,
            if position == 0 {
                pretyped_arguments
            } else {
                None
            },
        );
        let Some(value_type) = &attempt.value_type else {
            return (
                None,
                Some(
                    attempt
                        .failure_reason
                        .expect("a failed attempt has its reason"),
                ),
            );
        };
        if position == 0 {
            argument_type = Some(Arc::clone(value_type));
        }
        argument_values.extend(
            attempt
                .value_types
                .as_ref()
                .expect("a typed argument has its types")
                .iter()
                .map(|(expression, value_type)| (*expression, Arc::clone(value_type))),
        );
        argument_attempt = Some(attempt);
    }
    if !order_expressions.is_empty() {
        // A key reads a `let:` name as its value, as in a single file.
        let lets = (let_scope_facts.status == ProjectLetScopeFactsStatus::Concrete)
            .then_some(let_scope_facts);
        let key_types = build_project_row_expression_value_types(
            ast,
            &order_expressions,
            input_schema,
            Some(&relation_qualifier),
            lets.map(|facts| &facts.value_types),
            lets.map(|facts| &facts.binding_expressions),
            None,
            None,
        );
        if order_expressions.iter().any(|expression| {
            key_types
                .get(expression)
                .is_none_or(|value| value.kind != ValueTypeKind::Known)
        }) {
            return (None, Some(Reason::UnavailableAggregateOrGroupedFact));
        }
        argument_values.extend(key_types);
    }
    // The conditional count and sum of a group are an Int, 0 for no match.
    let generator =
        call_arguments.len() == 1 && matches!(call_arguments[0], Expr::GeneratorExpr(_));
    let mut result_type = match &argument_type {
        Some(argument_type) if generator => {
            agg::generator_aggregate_result_value_type(&function_name, argument_type)
        }
        _ => agg::semantic_projection_aggregate_result_value_type(
            &function_name,
            argument_type.as_deref(),
        ),
    };
    let clause = *rel!(ast, definition, group_by_clause);
    let grouped = clause.is_some();
    // The set of no key has its row also without a row of the input.
    let sets = grouping_sets::sets_of(ast, clause);
    let rows = grouped && sets.iter().all(|set| !set.is_empty());
    if let Some(value) = &result_type
        && agg::ORDERED_VALUE_AGGREGATE_NAMES.contains(&function_name.as_str())
    {
        result_type = Some(agg::ordered_value_result(value, rows));
    }
    let Some(result_type) = result_type.filter(|value| {
        value.kind == ValueTypeKind::Known && value.resolved_type.kind == TypeKind::Builtin
    }) else {
        return (None, Some(Reason::UnavailableAggregateOrGroupedFact));
    };
    if (argument_type.as_deref())
        .is_some_and(|value| agg::unknown_places_diagnostic(ast, call, value).is_some())
    {
        return (None, Some(Reason::InvalidAggregateOrGroupedOutput));
    }
    let result_type = agg::with_quantile_digits(ast, call, argument_type.as_deref(), result_type);
    let project_nullability = match result_type.nullability {
        EffectiveNullability::NonNull => ProjectRowFieldNullability::NonNull,
        EffectiveNullability::Nullable => ProjectRowFieldNullability::Nullable,
        _ => return (None, Some(Reason::UnavailableAggregateOrGroupedFact)),
    };
    keep_typed(ast, call_expression, argument_type.as_ref(), &result_type);
    let location = _expression_location(ast, call_expression, fallback_path);
    let field = Arc::new(ProjectRowField {
        name: output_name.clone(),
        resolved_type: builtin(&result_type),
        nullability: project_nullability,
        field_def: None,
        provenance: provenance(
            ProjectRowFieldProvenanceKind::Aggregate,
            upstream_symbol,
            Arc::clone(&location),
        ),
        result_role: ProjectRowResultRole::AggregateResult,
    });
    let fact = if call_expression == ast.get(item).expression {
        let fact = ProjectAggregateResultFact {
            function: function_name,
            output_name,
            grouped,
            argument_count: i64::try_from(call_arguments.len()).expect("a count fits i64"),
            location,
        };
        must(fact.__post_init__());
        AnalysisFact::ProjectAggregateResultFact(Arc::new(fact))
    } else {
        let fact = ProjectAggregateLeafFact {
            call,
            function: function_name,
            argument_value_types: argument_values.clone(),
            result_value_type: Arc::clone(&result_type),
        };
        must(fact.__post_init__(ast));
        AnalysisFact::ProjectAggregateLeafFact(Arc::new(fact))
    };
    let predicate_expression = call_arguments.first().and_then(|first| {
        pretyped_arguments
            .and_then(|pretyped| pretyped.get(first))
            .and_then(|analysis| analysis.predicate_expression.clone())
    });
    let analysis = ProjectAggregateExpressionAnalysis {
        definition: definition.clone(),
        item,
        input_schema: Arc::clone(input_schema),
        let_scope: Arc::clone(let_scope_facts),
        upstream_symbol: Arc::clone(upstream_symbol),
        field,
        fact,
        effective_argument: argument_attempt.and_then(|attempt| attempt.effective_expression),
        argument_value_types: argument_values,
        result_value_type: result_type,
        predicate_expression,
    };
    must(analysis.__post_init__(ast));
    (Some(Arc::new(analysis)), None)
}

/// py: `_project/aggregate_grouped_schema.py:2172`
pub fn _build_project_aggregate_let_scope_facts(
    ast: &Ast,
    definition: &TableDefOrQueryDef,
    input_schema: &Arc<ProjectRowSchema>,
    upstream_symbol: &Arc<ProjectSymbol>,
) -> Option<Arc<ProjectRelationLetScopeFacts>> {
    match _build_project_aggregate_let_scope_attempt(
        ast,
        definition,
        input_schema,
        upstream_symbol,
        None,
    ) {
        (facts, None) => facts,
        (_, Some(_)) => None,
    }
}

/// py: `_project/aggregate_grouped_schema.py:2192`
pub fn _build_project_aggregate_let_scope_attempt(
    ast: &Ast,
    definition: &TableDefOrQueryDef,
    input_schema: &Arc<ProjectRowSchema>,
    upstream_symbol: &Arc<ProjectSymbol>,
    let_scope_facts: Option<&Arc<ProjectRelationLetScopeFacts>>,
) -> (Option<Arc<ProjectRelationLetScopeFacts>>, Option<Reason>) {
    let Some(upstream_definition) = _RelationDefinition::of(&upstream_symbol.definition) else {
        return (None, Some(Reason::ConflictingAggregateOrGroupedFacts));
    };
    let let_clause = *rel!(ast, definition, let_clause);
    let facts = match let_scope_facts {
        None => build_project_relation_let_scope_facts(
            ast,
            definition,
            Some(input_schema),
            Some(&upstream_definition),
            None,
            None,
            &[],
        ),
        Some(facts) => {
            let conflicting = match let_clause {
                None => {
                    facts.status != ProjectLetScopeFactsStatus::Absent || facts.clause.is_some()
                }
                Some(clause) => facts.clause != Some(clause),
            };
            if conflicting {
                return (
                    Some(Arc::clone(facts)),
                    Some(Reason::ConflictingAggregateOrGroupedFacts),
                );
            }
            Arc::clone(facts)
        }
    };
    let reason = match facts.status {
        ProjectLetScopeFactsStatus::Absent | ProjectLetScopeFactsStatus::Concrete => None,
        ProjectLetScopeFactsStatus::Deferred => Some(Reason::UpstreamDeferred),
        ProjectLetScopeFactsStatus::Blocked => Some(Reason::UpstreamBlocked),
        ProjectLetScopeFactsStatus::Unknown => Some(match facts.reason {
            ProjectLetScopeFactsReason::UpstreamUnknown => Reason::UpstreamUnknown,
            ProjectLetScopeFactsReason::LetDiagnosticsSuppressed => {
                Reason::InvalidAggregateOrGroupedOutput
            }
            _ => Reason::UnavailableAggregateOrGroupedFact,
        }),
    };
    (Some(facts), reason)
}

/// py: `_project/aggregate_grouped_schema.py:2249`
pub fn _project_aggregate_argument_type(
    ast: &mut Ast,
    definition: &TableDefOrQueryDef,
    function_name: &str,
    argument: Expr,
    input_schema: &Arc<ProjectRowSchema>,
    let_scope_facts: &Arc<ProjectRelationLetScopeFacts>,
) -> Option<Arc<ValueType>> {
    _project_aggregate_argument_type_attempt(
        ast,
        definition,
        function_name,
        argument,
        input_schema,
        let_scope_facts,
        false,
        None,
    )
    .value_type
    .clone()
}

/// A shared value can still type a sibling when one call fails. A
/// concrete aggregate argument requires every use to have passed.
fn checked_aggregate_argument(
    ast: &Ast,
    expression: Expr,
    value_type: &Arc<ValueType>,
) -> Arc<ValueType> {
    use pietto_semantic::semantic::expressions::{_UNKNOWN_VALUE_TYPE, _check_inlined_argument};
    let mut errors = Vec::new();
    let checked = _check_inlined_argument(
        ast,
        expression,
        Arc::clone(value_type),
        &mut errors,
        None,
        None,
    );
    if errors.is_empty() {
        checked
    } else {
        _UNKNOWN_VALUE_TYPE.clone()
    }
}

/// py: `_project/aggregate_grouped_schema.py:2272`
///
/// # Panics
/// Python's `ValueError` when a pretyped argument is not the checked predicate it claims.
pub fn _project_aggregate_argument_type_attempt(
    ast: &mut Ast,
    definition: &TableDefOrQueryDef,
    function_name: &str,
    argument: Expr,
    input_schema: &Arc<ProjectRowSchema>,
    let_scope_facts: &Arc<ProjectRelationLetScopeFacts>,
    let_extrema: bool,
    pretyped_arguments: Option<&Pretyped>,
) -> Arc<_ProjectAggregateArgumentTypeAttempt> {
    let let_expansions = (let_scope_facts.status == ProjectLetScopeFactsStatus::Concrete)
        .then_some(&let_scope_facts.binding_expressions);
    let is_deferred_min_max =
        function_name == agg::MIN_AGGREGATE_NAME || function_name == agg::MAX_AGGREGATE_NAME;
    let is_let_extremum = is_deferred_min_max
        && let_expansions.is_some_and(|expansions| {
            name_of(ast, argument).is_some_and(|name| expansions.contains_key(name))
        });
    if is_let_extremum && !let_extrema {
        return _failed_argument_type_attempt(Reason::AggregateOrGroupedDeferred);
    }
    let mut effective_argument = agg::effective_semantic_aggregate_argument_expression(
        ast,
        function_name,
        argument,
        let_expansions,
    );
    let is_direct_row_let = is_let_extremum
        || agg::aggregate_argument_can_use_let_scope(ast, function_name, argument, let_expansions);
    // An argument whose predicate reads no known relation has no checked predicate to pretype:
    // it is typed as written, which reports the unknown relation (0.2.3 raised ValueError).
    let analysis = pretyped_arguments
        .and_then(|pretyped| pretyped.get(&argument))
        .filter(|analysis| analysis.predicate_expression.is_some());
    let argument_type: Option<Arc<ValueType>>;
    let effective_value_types: TypeMap;
    if let Some(analysis) = analysis {
        if !owns(&analysis.owner.definition, definition)
            || !Arc::ptr_eq(&analysis.input_schema, input_schema)
            || analysis.expression != argument
            || analysis.status != ProjectNoJoinScalarStatus::Concrete
            || !analysis.diagnostics.is_empty()
            || analysis.value_type.is_none()
        {
            panic!(
                "ValueError: Aggregate pretyping requires exact checked predicate argument authority."
            );
        }
        effective_argument = analysis.normalized_expression(ast);
        argument_type = analysis.value_type.clone();
        effective_value_types = analysis.value_types.clone();
    } else if is_direct_row_let {
        let Some(name) = name_of(ast, argument)
            .filter(|_| let_scope_facts.status == ProjectLetScopeFactsStatus::Concrete)
        else {
            return _failed_argument_type_attempt(Reason::InvalidAggregateOrGroupedOutput);
        };
        // The name must fit each `def` parameter it is the argument of, as
        // its value written out must; one that does not is unknown here.
        argument_type = let_scope_facts
            .value_types
            .get(name)
            .map(|value_type| checked_aggregate_argument(ast, argument, value_type));
        effective_value_types = argument_type
            .iter()
            .map(|value_type| (argument, Arc::clone(value_type)))
            .collect();
    } else {
        let relation_qualifier = qualifier(ast, definition);
        let mut value_types = build_project_row_expression_value_types(
            ast,
            &[effective_argument],
            input_schema,
            Some(&relation_qualifier),
            None,
            None,
            None,
            None,
        );
        argument_type = value_types.get(&effective_argument).cloned();
        if effective_argument != argument {
            // An argument that reads a `let:` name by value (`sum(d + 1)`) is
            // typed as that value written in, and each name it reads has its
            // binding's type, as the whole argument `sum(d)` has.
            let Some(authored) = _authored_value_types(
                ast,
                argument,
                effective_argument,
                &value_types,
                let_scope_facts,
            ) else {
                return _failed_argument_type_attempt(Reason::UnavailableAggregateOrGroupedFact);
            };
            value_types.extend(authored);
        }
        effective_value_types = value_types;
    }
    let Some(argument_type) = argument_type.filter(|value| value.kind == ValueTypeKind::Known)
    else {
        return _failed_argument_type_attempt(Reason::UnavailableAggregateOrGroupedFact);
    };
    if let Expr::GeneratorExpr(generator) = argument
        && let Some(condition) = ast.get(generator).condition
        && !_is_bool_test(effective_value_types.get(&condition))
    {
        // A generator's test is a Bool (PIE-S2202 at the test).
        return _failed_argument_type_attempt(Reason::InvalidAggregateOrGroupedOutput);
    }
    if !agg::is_supported_semantic_aggregate_argument(function_name, &argument_type) {
        return _failed_argument_type_attempt(Reason::UnavailableAggregateOrGroupedFact);
    }
    let checked = if analysis.is_some() {
        effective_argument
    } else {
        argument
    };
    if !agg::accepts_projection_argument(
        ast,
        function_name,
        checked,
        &argument_type,
        let_expansions,
        !input_schema.is_unknown,
    ) {
        return _failed_argument_type_attempt(if is_deferred_min_max {
            Reason::AggregateOrGroupedDeferred
        } else {
            Reason::InvalidAggregateOrGroupedOutput
        });
    }
    let attempt = _ProjectAggregateArgumentTypeAttempt {
        value_type: Some(argument_type),
        failure_reason: None,
        effective_expression: Some(effective_argument),
        value_types: Some(effective_value_types),
    };
    must(attempt.__post_init__());
    Arc::new(attempt)
}

/// py: `_project/aggregate_grouped_schema.py:2415`
pub fn _authored_value_types(
    ast: &Ast,
    authored: Expr,
    effective: Expr,
    effective_value_types: &TypeMap,
    let_scope_facts: &Arc<ProjectRelationLetScopeFacts>,
) -> Option<TypeMap> {
    let mut types: TypeMap = IndexMap::new();
    let mut pending = vec![(authored, effective)];
    while let Some((node, value)) = pending.pop() {
        let value_type = match name_of(ast, node) {
            Some(name) if let_scope_facts.binding_expressions.contains_key(name) => {
                let_scope_facts.value_types.get(name).cloned()
            }
            _ => {
                let children = agg::child_expressions(ast, node);
                let value_children = agg::child_expressions(ast, value);
                assert_eq!(children.len(), value_children.len(), "zip(strict=True)");
                pending.extend(children.into_iter().zip(value_children));
                effective_value_types.get(&value).cloned()
            }
        };
        let Some(value_type) = value_type else {
            continue;
        };
        if checked_aggregate_argument(ast, node, &value_type).kind != value_type.kind {
            return None;
        }
        types.insert(node, value_type);
    }
    Some(types)
}

/// py: `_project/aggregate_grouped_schema.py:2450`
pub fn _is_bool_test(value_type: Option<&Arc<ValueType>>) -> bool {
    value_type.is_some_and(|value| {
        value.kind == ValueTypeKind::Known
            && value.resolved_type.kind == TypeKind::Builtin
            && value.resolved_type.name == "Bool"
    })
}

/// py: `_project/aggregate_grouped_schema.py:2459`
pub fn _failed_candidate_attempt(reason: Reason) -> Arc<ProjectAggregateGroupedCandidateAttempt> {
    candidate_attempt(None, Some(reason), Vec::new(), Vec::new())
}

/// py: `_project/aggregate_grouped_schema.py:2468`
pub fn _failed_selected_result_attempt(
    reason: Reason,
) -> Arc<_ProjectAggregateSelectedResultAttempt> {
    selected_attempt(None, Some(reason), None, Vec::new())
}

/// py: `_project/aggregate_grouped_schema.py:2477`
pub fn _failed_argument_type_attempt(reason: Reason) -> Arc<_ProjectAggregateArgumentTypeAttempt> {
    let attempt = _ProjectAggregateArgumentTypeAttempt {
        value_type: None,
        failure_reason: Some(reason),
        effective_expression: None,
        value_types: None,
    };
    must(attempt.__post_init__());
    Arc::new(attempt)
}

/// py: `_project/aggregate_grouped_schema.py:2486`: one deterministic reason independent of
/// occurrence order.
///
/// # Panics
/// Python's `ValueError` on a reason outside the candidate set.
pub fn _candidate_failure_reason(reasons: &[Reason]) -> Option<Reason> {
    const ORDER: &[Reason] = &[
        Reason::UpstreamBlocked,
        Reason::UpstreamDeferred,
        Reason::UpstreamUnknown,
        Reason::ConflictingAggregateOrGroupedFacts,
        Reason::AggregateOrGroupedDeferred,
        Reason::InvalidAggregateOrGroupedOutput,
        Reason::UnavailableAggregateOrGroupedFact,
        Reason::DuplicateGroupKey,
    ];
    if let Some(reason) = ORDER.iter().find(|reason| reasons.contains(reason)) {
        return Some(*reason);
    }
    assert!(
        reasons.is_empty(),
        "ValueError: Unsupported aggregate/grouped candidate failure reason"
    );
    None
}

/// py: `_project/aggregate_grouped_schema.py:2509`
///
/// # Panics
/// Python's `ValueError` on a reason no failed finalization has.
pub fn _failed_schema_finalization(
    reason: Reason,
) -> Arc<ProjectAggregateGroupedSchemaFinalization> {
    let (status, schema) = match reason {
        Reason::DuplicateOutputName
        | Reason::DuplicateGroupKey
        | Reason::UnavailableAggregateOrGroupedFact
        | Reason::InvalidAggregateOrGroupedOutput
        | Reason::UpstreamUnknown => (
            Status::Unknown,
            Some(Arc::new(ProjectRowSchema {
                fields: IndexMap::new(),
                is_unknown: true,
            })),
        ),
        Reason::AggregateOrGroupedDeferred | Reason::UpstreamDeferred => (Status::Deferred, None),
        Reason::ConflictingAggregateOrGroupedFacts | Reason::UpstreamBlocked => {
            (Status::Blocked, None)
        }
        _ => panic!("ValueError: Unsupported aggregate/grouped finalization failure reason"),
    };
    let state = ProjectRelationRowSchemaState {
        status,
        schema,
        reason,
    };
    must(state.__post_init__());
    let finalization =
        ProjectAggregateGroupedSchemaFinalization::new(Arc::new(state), IndexMap::new(), None);
    Arc::new(finalization.unwrap_or_else(|error| panic!("{error}")))
}

/// py: `_project/aggregate_grouped_schema.py:2546`
pub fn _declared_group_key_identities(
    ast: &Ast,
    definition: &TableDefOrQueryDef,
    input_schema: &Arc<ProjectRowSchema>,
    let_scope_facts: Option<&Arc<ProjectRelationLetScopeFacts>>,
) -> BTreeSet<String> {
    let Some(group_by_clause) = *rel!(ast, definition, group_by_clause) else {
        return BTreeSet::new();
    };
    let let_expressions = _let_expressions(ast, definition, input_schema, let_scope_facts);
    let relation_qualifier = qualifier(ast, definition);
    ast.get(group_by_clause)
        .items
        .iter()
        .filter_map(|&item| {
            let effective = _effective_group_key_expression(
                ast,
                key_expr(ast.get(item).key),
                &let_expressions,
                &BTreeSet::new(),
            );
            _direct_expression_identity(ast, effective, Some(&relation_qualifier))
        })
        .collect()
}

/// py: `_project/aggregate_grouped_schema.py:2580`: ``identities``, each a selected bare
/// name's key identity.
///
/// # Errors
/// Python's `ValueError` on an identity of no selected bare name or no key.
pub fn _selected_key_identities(
    ast: &Ast,
    identities: &IndexMap<Id<SelectItem>, String>,
    selected: &[Id<SelectItem>],
    keys: &BTreeSet<String>,
) -> Result<IndexMap<Id<SelectItem>, String>> {
    check(
        identities.iter().all(|(item, key)| {
            selected.contains(item)
                && matches!(ast.get(*item).expression, Expr::NameExpr(_))
                && keys.contains(key)
        }),
        "Selected let keys require a selected name and its key",
    )?;
    Ok(identities.clone())
}

/// py: `_project/aggregate_grouped_schema.py:2596`
pub fn _selects_key_field(field: &Arc<ProjectRowField>, key: &ProjectAnyGroupKeyFact) -> bool {
    let key_field = key.key_field();
    field.resolved_type == key_field.resolved_type
        // A key that a grouping set totals may be None where the groups show it.
        && (field.nullability == key_field.nullability
            || field.nullability == ProjectRowFieldNullability::Nullable)
        && field.field_def == key_field.field_def
}

/// py: `_project/aggregate_grouped_schema.py:2606`
pub fn _group_key_field_is_concrete_ready(field: &Arc<ProjectRowField>) -> bool {
    field.result_role == ProjectRowResultRole::GroupKey
        && _GROUP_KEY_TYPE_KINDS.contains(&field.resolved_type.kind)
        && field.provenance.as_ref().is_some_and(|provenance| {
            provenance.kind == ProjectRowFieldProvenanceKind::DirectProjection
        })
}

/// py: `_project/aggregate_grouped_schema.py:2619`
pub fn _aggregate_field_fact_is_concrete_ready(
    field: &Arc<ProjectRowField>,
    fact: &ProjectAnyAggregateResultFact,
) -> bool {
    field.result_role == ProjectRowResultRole::AggregateResult
        && (matches!(
            field.resolved_type.kind,
            ProjectResolvedTypeKind::Builtin | ProjectResolvedTypeKind::Enum
        ) || field.is_untyped_none())
        && (field.nullability != ProjectRowFieldNullability::Unknown || is_composition(Some(fact)))
        && field.field_def.is_none()
        && field.provenance.as_ref().is_some_and(|provenance| {
            provenance.kind == ProjectRowFieldProvenanceKind::Aggregate
                && provenance.location.as_deref() == Some(&**fact_location(fact))
        })
        && field.name == fact_output_name(fact)
}

/// py: `_project/aggregate_grouped_schema.py:2642`: admit one key naming exactly one concrete
/// computed row LET binding.
pub fn _computed_group_key(
    ast: &Ast,
    item: Id<GroupByItem>,
    let_scope_facts: Option<&Arc<ProjectRelationLetScopeFacts>>,
    upstream_symbol: &Arc<ProjectSymbol>,
    fallback_path: &pyvalue::PyStr,
) -> Option<Arc<ProjectComputedGroupKeyFact>> {
    let let_scope_facts =
        let_scope_facts.filter(|facts| facts.status == ProjectLetScopeFactsStatus::Concrete)?;
    let NameOrDotted::NameExpr(key) = ast.get(item).key else {
        return None;
    };
    let key_name = &ast.get(key).name;
    let bindings: Vec<_> = let_scope_facts
        .bindings
        .iter()
        .copied()
        .filter(|&binding| ast.get(binding).name == *key_name)
        .collect();
    let value_type = let_scope_facts.value_types.get(key_name)?;
    let [binding] = bindings[..] else {
        return None;
    };
    let binding_expression = ast.get(binding).expression;
    if matches!(
        binding_expression,
        Expr::NameExpr(_) | Expr::DottedNameExpr(_)
    ) || value_type.kind != ValueTypeKind::Known
        || value_type.resolved_type.kind != TypeKind::Builtin
    {
        return None;
    }
    let fact = ProjectComputedGroupKeyFact {
        item,
        binding,
        value_type: Arc::clone(value_type),
        key_field: Arc::new(ProjectRowField {
            name: ast.get(binding).name.clone(),
            resolved_type: builtin(value_type),
            nullability: nullability_of(value_type.nullability),
            field_def: None,
            provenance: provenance(
                ProjectRowFieldProvenanceKind::LetDerived,
                upstream_symbol,
                _expression_location(ast, binding_expression, fallback_path),
            ),
            result_role: ProjectRowResultRole::OrdinaryRowValue,
        }),
    };
    must(fact.__post_init__(ast));
    Some(Arc::new(fact))
}

/// py: `_project/aggregate_grouped_schema.py:2695`: whether ``expression``, a group key of
/// ``value_type`` selected as passed to a ``def``, does not fit it (PIE-S2395).
pub fn _passes_unfit_key(ast: &Ast, expression: Expr, value_type: &Arc<ValueType>) -> bool {
    // A group key is also the input to independent windows. Keep its type
    // when any use fits so each call can be checked in the grouped scope.
    if value_type.kind == ValueTypeKind::Unknown {
        return false;
    }
    let checked = pietto_semantic::semantic::expressions::_check_inlined_argument(
        ast,
        expression,
        Arc::clone(value_type),
        &mut Vec::new(),
        None,
        None,
    );
    checked.kind == ValueTypeKind::Unknown
}

/// py: `_project/aggregate_grouped_schema.py:2709` (any expression: one that is no bare name
/// is its own effective key).
pub fn _effective_group_key_expression(
    ast: &Ast,
    expression: Expr,
    let_expressions: &IndexMap<String, Expr>,
    let_stack: &BTreeSet<String>,
) -> Expr {
    let Some(name) = name_of(ast, expression) else {
        return expression;
    };
    if let_stack.contains(name) {
        return expression;
    }
    let Some(&expanded) = let_expressions.get(name) else {
        return expression;
    };
    match expanded {
        Expr::DottedNameExpr(_) => expanded,
        Expr::NameExpr(_) => {
            let mut stack = let_stack.clone();
            stack.insert(name.to_owned());
            _effective_group_key_expression(ast, expanded, let_expressions, &stack)
        }
        _ => expression,
    }
}

/// py: `_project/aggregate_grouped_schema.py:2732`
pub fn _resolve_composition_group_key(
    ast: &Ast,
    definition: &TableDefOrQueryDef,
    expression: &NameExprOrDottedNameExpr,
    input_schema: &Arc<ProjectRowSchema>,
    let_scope_facts: &Arc<ProjectRelationLetScopeFacts>,
    group_keys: &[ProjectAnyGroupKeyFact],
) -> Option<ProjectAnyGroupKeyFact> {
    let expression = from_name_or_dotted(expression);
    let effective = _effective_group_key_expression(
        ast,
        expression,
        &let_scope_facts.binding_expressions,
        &BTreeSet::new(),
    );
    let resolved = _resolve_input_field(ast, definition, effective, input_schema);
    let matches: Vec<&ProjectAnyGroupKeyFact> = group_keys
        .iter()
        .filter(|key| match key {
            ProjectAnyGroupKeyFact::ProjectComputedGroupKeyFact(key) => {
                matches!(expression, Expr::NameExpr(_))
                    && name_of(ast, effective)
                        .is_some_and(|name| *name == ast.get(key.binding).name)
            }
            ProjectAnyGroupKeyFact::ProjectGroupKeyFact(key) => resolved
                .as_ref()
                .is_some_and(|(_, field)| Arc::ptr_eq(&key.input_field, field)),
        })
        .collect();
    match matches[..] {
        [key] => Some(key.clone()),
        _ => None,
    }
}

/// py: `_project/aggregate_grouped_schema.py:2764`
pub fn _resolve_input_field(
    ast: &Ast,
    definition: &TableDefOrQueryDef,
    expression: Expr,
    input_schema: &Arc<ProjectRowSchema>,
) -> Option<(String, Arc<ProjectRowField>)> {
    let identity = _direct_expression_identity(ast, expression, Some(&qualifier(ast, definition)))?;
    let input_field = input_schema.fields.get(&identity)?;
    Some((identity, Arc::clone(input_field)))
}

/// py: `_project/aggregate_grouped_schema.py:2782`
pub fn _direct_expression_identity(
    ast: &Ast,
    expression: Expr,
    relation_qualifier: Option<&str>,
) -> Option<String> {
    match expression {
        Expr::NameExpr(id) => Some(ast.get(id).name.clone()),
        Expr::DottedNameExpr(id) => match &ast.get(id).parts[..] {
            [head, field] if relation_qualifier.is_none_or(|qualifier| qualifier == head) => {
                Some(field.clone())
            }
            _ => None,
        },
        _ => None,
    }
}

/// py: `_project/aggregate_grouped_schema.py:2798`
pub fn _expression_location(
    ast: &Ast,
    expression: Expr,
    fallback_path: &pyvalue::PyStr,
) -> Arc<SourceLocation> {
    crate::_project::row_dependency_graph::_expression_location(ast, expression, fallback_path)
}
