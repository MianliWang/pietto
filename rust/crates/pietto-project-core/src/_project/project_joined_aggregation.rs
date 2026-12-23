//! Mirror of `pietto._project.project_joined_aggregation` (`src/pietto/_project/project_joined_aggregation.py`, 5926 lines; Pietto 191f0eed).
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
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

use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::{Arc, LazyLock};

use indexmap::{IndexMap, IndexSet};
use pietto_ast::ast_nodes::{
    Ast, CallExpr, Definition, Expr, GroupByClause, GroupByItem, Id, LiteralValue, NameExpr,
    NameOrDotted, NodeId, SatisfyingClause, SelectItem,
};
use pietto_ast::codec::encode_document;
use pietto_diag::errors::{Diagnostic, Severity};
use pietto_project_base::_project::project_compiled_schema::{
    Address, CompiledError, MAX_RECORDS, Record, Records, ScalarValue, Value, predicate_equalities,
};
use pietto_project_base::moved::_project::project_compiled_verification::need;
use pietto_semantic::semantic::aggregates as semantic_aggregates;
use pietto_semantic::semantic::expressions::{
    _call_diagnostic, _check_inlined_argument, _reads_only_null, comparison_literals,
    infer_row_expression, query_parameter_value_type, resolved_comparison_value_type,
};
use pietto_semantic::semantic::group_by as semantic_group_by;
use pietto_semantic::semantic::model::{RowSchema, TypeKind, ValueType, ValueTypeKind};
use pietto_semantic::semantic::satisfying as semantic_satisfying;

use crate::_project::existence_values::{ProjectAnyReference, ProjectAnyValue};
use crate::moved::_project::project_query_block_ir::CompiledIRReference;
use crate::ports::{CompiledIrBlock, CompiledIrOperator};

use crate::_project::model::{
    ProjectAggregateCompositionResultFact, ProjectAggregateLeafFact, ProjectRowFieldNullability,
};
use crate::_project::project_current_join_inputs::ProjectCurrentSourceField;
use crate::_project::project_current_joins::{
    ProjectCurrentBinaryJoin, ProjectCurrentJoinRegion, compiled_forward_at_most_one,
    compiled_grouped_input, compiled_grouped_key_match, current_forward_at_most_one,
    current_grouped_key_match,
};
use crate::_project::project_grain::{
    _compile_grain_dependency_index, CompiledGrainFactorIdentity, ProjectGrainBasisState,
    ProjectGrainDependencyFact, ProjectGrainDependencyIndex, ProjectGrainFactorIdentity,
    ProjectGrainFactorSet, grain_dependency_closure,
};
use crate::_project::project_ir::ProjectIRJoinInputUseOccurrence;
use crate::_project::project_ir_joins::{_introduction_use, _is_join_factor, JoinUseRef};
use crate::_project::project_ir_relational_properties::{
    ProjectIRGrainComparisonStatus, ProjectIROutputCandidateKey,
    ProjectIROutputDeterminationResult, ProjectIROutputDeterminationStatus,
    ProjectIROutputValueClassSet, ProjectIRProvidedIntrinsicGrain, strict_output_fd_closure,
    strictly_determines_output,
};
use crate::_project::project_ir_relational_properties::{
    ProjectIROutputFieldOccurrence, ProjectIROutputRelationalProperties, ProjectIROutputValueClass,
};
use crate::_project::project_join_conditions::resolved_matching_keys;
use crate::_project::project_join_conditions::{ProjectJoinCondition, ProjectJoinConditionField};
use crate::_project::project_joined_row_filter::{
    ProjectConcreteJoinedRowFilter, ProjectJoinedRowFilterResult, ProjectJoinedRowFilterSet,
    ProjectJoinedRowRetentionEffect, ProjectSQLPredicateTruth,
};
use crate::_project::project_joined_row_semantics::ProjectJoinedRowFieldSemantics;
use crate::_project::project_multifact::{
    _common_grain, _compare_grains, _factor_set, _localized_input_factors, _same_arcs,
    CompiledGrainUse, CompiledMultiFactRegion, CompiledMultiplicityExposure,
    ProjectCommonGrainCandidateEvidence, ProjectCommonGrainResult, ProjectCommonGrainStatus,
    ProjectCurrentMultiFactRegion, ProjectCurrentMultiplicityExposure, ProjectFactContextualGrain,
    ProjectFactGrainComparison, ProjectMultiFactMultiplicityRisk, ProjectMultiFactRequirement,
    ProjectMultiFactStructuralAlignment, build_compiled_region, verify_compiled_grain_comparison,
    verify_compiled_region,
};
use crate::_project::project_relationship_uses::ProjectRelationBindingOccurrence;
use crate::_project::project_row_keys::ProjectRowUniquenessStrength;
use crate::_project::project_scalar_namespaces::{
    _shape_value_types, ProjectConcreteJoinedNamespaceExpression,
    ProjectJoinedLetReferenceResolution, ProjectJoinedLetValue,
    ProjectJoinedNamespaceExpressionResult, ProjectJoinedNamespaceReferenceResolution,
    ProjectJoinedScalarNamespace, ProjectNonConcreteJoinedNamespaceExpression,
    analyze_project_joined_namespace_expression, joined_read_diagnostic, refused_read,
    resolve_project_joined_namespace_reference,
};
use crate::_project::project_scalar_references::{
    _name_expr, ProjectScalarEnvironmentField, ProjectScalarReferenceOccurrence,
    ProjectScalarReferenceResolution,
};
use crate::_project::row_dependency_graph::_expression_location;
use crate::_project::row_expression_type_facts::{
    is_nested_relation_field, nested_reference_diagnostic, scalar_field_reference_leaves,
};
use crate::py::ProjectIRJoinInputUseOccurrenceOrCompiledGrainUse as IntroductionUse;
use crate::py::{
    DefinitionOrValuesRelationDefEtcab6652 as OccDef, NameExprOrDottedNameExpr,
    ProjectAnyFieldOrProjectAnyLetValue, ProjectJoinedLetValueOrProjectRelationLetScopeFacts,
    ProjectRowFieldOrProjectJoinConditionFieldEtc1f7dc7, TableDefOrQueryDef,
};
use pietto_ast::ast_nodes::AuthoredJoinKind;

/// py: `_project/project_joined_aggregation.py:125`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectJoinedAggregationMode {
    /// `ABSENT`
    Absent,
    /// `GROUPED`
    Grouped,
    /// `GLOBAL`
    Global,
}
impl ProjectJoinedAggregationMode {
    pub const ALL: &'static [Self] = &[Self::Absent, Self::Grouped, Self::Global];
    pub fn value(self) -> &'static str {
        match self {
            Self::Absent => "absent",
            Self::Grouped => "grouped",
            Self::Global => "global",
        }
    }
}
impl PartialOrd for ProjectJoinedAggregationMode {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectJoinedAggregationMode {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_joined_aggregation.py:133`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectJoinedGroupKeyIssueKind {
    /// `REFERENCE_NON_CONCRETE`
    ReferenceNonConcrete,
    /// `COMPUTED_LET_EXPRESSION`
    ComputedLetExpression,
    /// `DUPLICATE_EFFECTIVE_FIELD`
    DuplicateEffectiveField,
}
impl ProjectJoinedGroupKeyIssueKind {
    pub const ALL: &'static [Self] = &[
        Self::ReferenceNonConcrete,
        Self::ComputedLetExpression,
        Self::DuplicateEffectiveField,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::ReferenceNonConcrete => "reference_non_concrete",
            Self::ComputedLetExpression => "computed_let_expression",
            Self::DuplicateEffectiveField => "duplicate_effective_field",
        }
    }
}
impl PartialOrd for ProjectJoinedGroupKeyIssueKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectJoinedGroupKeyIssueKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_joined_aggregation.py:141`
pub fn _definition(
    input_filter: &Arc<ProjectConcreteJoinedRowFilter>,
) -> Checked<TableDefOrQueryDef> {
    Ok(match &input_filter.entry.owner.definition {
        OccDef::Definition(Definition::TableDef(id)) => TableDefOrQueryDef::TableDef(*id),
        OccDef::Definition(Definition::QueryDef(id)) => TableDefOrQueryDef::QueryDef(*id),
        _ => {
            return Err(type_error(
                "Joined aggregation requires a table or query owner.",
            ));
        }
    })
}

/// py: `_project/project_joined_aggregation.py:150`
pub fn _field_semantics(
    input_filter: &Arc<ProjectConcreteJoinedRowFilter>,
    scalar_field: &Arc<ProjectScalarEnvironmentField>,
) -> Checked<Arc<ProjectJoinedRowFieldSemantics>> {
    let matches: Vec<_> = input_filter
        .fields
        .iter()
        .filter(|field| Arc::ptr_eq(&field.scalar_field, scalar_field))
        .collect();
    if matches.len() != 1 {
        return Err(value_error(
            "Joined scalar field requires one exact Slice-6 occurrence.",
        ));
    }
    Ok(matches[0].clone())
}

fn _key(key: NameOrDotted) -> NameExprOrDottedNameExpr {
    match key {
        NameOrDotted::NameExpr(id) => NameExprOrDottedNameExpr::NameExpr(id),
        NameOrDotted::DottedNameExpr(id) => NameExprOrDottedNameExpr::DottedNameExpr(id),
    }
}

fn _semantic_name(
    name: &NameExprOrDottedNameExpr,
) -> pietto_semantic::py::NameExprOrDottedNameExpr {
    match *name {
        NameExprOrDottedNameExpr::NameExpr(id) => {
            pietto_semantic::py::NameExprOrDottedNameExpr::NameExpr(id)
        }
        NameExprOrDottedNameExpr::DottedNameExpr(id) => {
            pietto_semantic::py::NameExprOrDottedNameExpr::DottedNameExpr(id)
        }
    }
}

/// `definition.group_by_clause`.
fn _group_by_clause(ast: &Ast, definition: &TableDefOrQueryDef) -> Option<Id<GroupByClause>> {
    match definition {
        TableDefOrQueryDef::TableDef(id) => ast.get(*id).group_by_clause,
        TableDefOrQueryDef::QueryDef(id) => ast.get(*id).group_by_clause,
    }
}

/// `definition.select_items`.
fn _select_items<'a>(ast: &'a Ast, definition: &TableDefOrQueryDef) -> &'a [Id<SelectItem>] {
    match definition {
        TableDefOrQueryDef::TableDef(id) => &ast.get(*id).select_items,
        TableDefOrQueryDef::QueryDef(id) => &ast.get(*id).select_items,
    }
}

/// `clause.items[ordinal] is item` with `0 <= ordinal < len(clause.items)` on the owner's GROUP BY.
fn _is_group_item(
    ast: &Ast,
    input_filter: &Arc<ProjectConcreteJoinedRowFilter>,
    ordinal: i64,
    item: Id<GroupByItem>,
) -> Checked<bool> {
    let definition = _definition(input_filter)?;
    Ok(_group_by_clause(ast, &definition).is_some_and(|clause| {
        usize::try_from(ordinal)
            .ok()
            .and_then(|ordinal| ast.get(clause).items.get(ordinal))
            .is_some_and(|found| *found == item)
    }))
}

/// `definition.select_items[ordinal] is item` with `0 <= ordinal < len(select_items)`.
fn _is_select_item(
    ast: &Ast,
    input_filter: &Arc<ProjectConcreteJoinedRowFilter>,
    ordinal: i64,
    item: Id<SelectItem>,
) -> Checked<bool> {
    let definition = _definition(input_filter)?;
    Ok(usize::try_from(ordinal)
        .ok()
        .and_then(|ordinal| _select_items(ast, &definition).get(ordinal).copied())
        .is_some_and(|found| found == item))
}

/// `resolve_project_joined_namespace_reference(namespace, ProjectScalarReferenceOccurrence(..))`.
fn _resolve(
    ast: &Ast,
    namespace: &Arc<ProjectJoinedScalarNamespace>,
    expression: &NameExprOrDottedNameExpr,
) -> ProjectJoinedNamespaceReferenceResolution {
    resolve_project_joined_namespace_reference(
        ast,
        namespace,
        &Arc::new(ProjectScalarReferenceOccurrence::new(
            namespace.binding_environment.scalar_environment.clone(),
            expression.clone(),
        )),
    )
}

/// py: `_project/project_joined_aggregation.py:162`
pub fn _direct_field_resolution(
    ast: &Ast,
    input_filter: &Arc<ProjectConcreteJoinedRowFilter>,
    expression: &NameExprOrDottedNameExpr,
    expand_let: bool,
) -> Checked<(
    Vec<ProjectJoinedNamespaceReferenceResolution>,
    Option<Arc<ProjectJoinedRowFieldSemantics>>,
    bool,
)> {
    let mut namespace = input_filter.namespace.clone();
    let mut current = expression.clone();
    let mut resolutions = Vec::new();
    let mut seen_lets: HashSet<*const ProjectJoinedLetValue> = HashSet::new();
    loop {
        let resolution = _resolve(ast, &namespace, &current);
        resolutions.push(resolution.clone());
        let target = match resolution {
            ProjectJoinedNamespaceReferenceResolution::ProjectScalarReferenceResolution(item) => {
                let field = item
                    .target
                    .as_ref()
                    .map(|target| _field_semantics(input_filter, target))
                    .transpose()?;
                return Ok((resolutions, field, false));
            }
            ProjectJoinedNamespaceReferenceResolution::ProjectJoinedLetReferenceResolution(
                item,
            ) => item.target.clone(),
        };
        if !expand_let {
            return Ok((resolutions, None, true));
        }
        if !seen_lets.insert(Arc::as_ptr(&target)) {
            return Err(value_error(
                "Exact LET prefixes cannot contain a dependency cycle.",
            ));
        }
        current = match target.occurrence.expression {
            Expr::NameExpr(id) => NameExprOrDottedNameExpr::NameExpr(id),
            Expr::DottedNameExpr(id) => NameExprOrDottedNameExpr::DottedNameExpr(id),
            _ => return Ok((resolutions, None, true)),
        };
        namespace = target.namespace.clone();
    }
}

/// py: `_project/project_joined_aggregation.py:208`
///
/// The error of a field read that resolves to no one field: its own lookup's
/// when it reads no `let:` value, else an unknown field; a read of a refused
/// binding whose value is computed, as a single file reads it, with
/// `computed_hint`.
pub fn _direct_read_diagnostic(
    ast: &Ast,
    input_filter: &Arc<ProjectConcreteJoinedRowFilter>,
    expression: &NameExprOrDottedNameExpr,
    resolutions: &[ProjectJoinedNamespaceReferenceResolution],
    computed_hint: &str,
) -> Arc<Diagnostic> {
    if !computed_hint.is_empty()
        && let NameExprOrDottedNameExpr::NameExpr(id) = expression
        && input_filter
            .namespace
            .refused_computed_names(ast)
            .contains(&ast.get(*id).name)
    {
        return semantic_group_by::_unknown_field_diagnostic(
            ast,
            &_semantic_name(expression),
            computed_hint,
        );
    }
    if let [
        ProjectJoinedNamespaceReferenceResolution::ProjectScalarReferenceResolution(resolution),
    ] = resolutions
    {
        return joined_read_diagnostic(ast, &input_filter.namespace, resolution);
    }
    semantic_group_by::_unknown_field_diagnostic(ast, &_semantic_name(expression), "")
}

/// py: `_project/project_joined_aggregation.py:222`
///
/// PIE-S2805 for each field read of `expression` that resolves to a nested
/// relation field, in source order.
pub fn _nested_field_reads(
    ast: &Ast,
    input_filter: &Arc<ProjectConcreteJoinedRowFilter>,
    expression: Expr,
) -> Checked<Vec<Arc<Diagnostic>>> {
    let namespace = &input_filter.namespace;
    let definition = _definition(input_filter)?;
    Ok(scalar_field_reference_leaves(ast, expression)
        .into_iter()
        .filter(|leaf| match _resolve(ast, namespace, leaf) {
            ProjectJoinedNamespaceReferenceResolution::ProjectScalarReferenceResolution(item) => {
                item.target
                    .as_ref()
                    .is_some_and(|target| is_nested_relation_field(Some(&target.evidence)))
            }
            ProjectJoinedNamespaceReferenceResolution::ProjectJoinedLetReferenceResolution(_) => {
                false
            }
        })
        .map(|leaf| {
            nested_reference_diagnostic(
                ast,
                _name_expr(&leaf),
                &definition,
                Some(expression),
                false,
            )
        })
        .collect())
}

/// py: `_project/project_joined_aggregation.py:252` (`eq=False`: identity)
///
/// One exact authored group key resolved to one final joined occurrence.
pub struct ProjectJoinedGroupKeyOccurrence {
    pub input_filter: Arc<ProjectConcreteJoinedRowFilter>,
    pub source_ordinal: i64,
    pub item: Id<GroupByItem>,
    pub effective_expression: NameExprOrDottedNameExpr,
    pub resolutions: Vec<ProjectJoinedNamespaceReferenceResolution>,
    pub field_semantics: Arc<ProjectJoinedRowFieldSemantics>,
    pub value_type: Arc<ValueType>,
}
impl PartialEq for ProjectJoinedGroupKeyOccurrence {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectJoinedGroupKeyOccurrence {}
impl std::hash::Hash for ProjectJoinedGroupKeyOccurrence {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectJoinedGroupKeyOccurrence {
    /// py: line 275
    pub fn __post_init__(&self, ast: &Ast) -> Result<(), pyvalue::PyError> {
        let exact_target = match self.resolutions.last() {
            Some(ProjectJoinedNamespaceReferenceResolution::ProjectScalarReferenceResolution(
                last,
            )) => {
                last.reference.expression == self.effective_expression
                    && last.target.as_ref().is_some_and(|target| {
                        Arc::ptr_eq(target, &self.field_semantics.scalar_field)
                    })
            }
            _ => false,
        };
        if !_is_group_item(ast, &self.input_filter, self.source_ordinal, self.item)?
            || _key(ast.get(self.item).key) != self.resolutions[0].reference().expression
            || !exact_target
            || !Arc::ptr_eq(
                &self.value_type,
                &self.field_semantics.scalar_field.value_type,
            )
        {
            return Err(value_error(
                "Group key must retain exact authored and field authority.",
            ));
        }
        Ok(())
    }
}

/// py: `_project/project_joined_aggregation.py:299` (`eq=False`: identity)
///
/// One authored group key naming one computed row LET value over JOIN inputs.
/// The determinant compares that established LET value, never an input field,
/// so it is not assumed injective: it seeds no protection class and supplies no
/// grain. `field_dependencies` records every JOIN-side field occurrence the
/// value reads, in the existing occurrence-safe dependency order.
pub struct ProjectJoinedComputedGroupKeyOccurrence {
    pub input_filter: Arc<ProjectConcreteJoinedRowFilter>,
    pub source_ordinal: i64,
    pub item: Id<GroupByItem>,
    pub resolutions: (Arc<ProjectJoinedLetReferenceResolution>,),
    pub field_dependencies: Vec<Arc<ProjectJoinedRowFieldSemantics>>,
    pub value_type: Arc<ValueType>,
}
impl PartialEq for ProjectJoinedComputedGroupKeyOccurrence {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectJoinedComputedGroupKeyOccurrence {}
impl std::hash::Hash for ProjectJoinedComputedGroupKeyOccurrence {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectJoinedComputedGroupKeyOccurrence {
    /// py: line 327
    pub fn __post_init__(&self, ast: &Ast) -> Result<(), pyvalue::PyError> {
        let value = self.let_value();
        if !_is_group_item(ast, &self.input_filter, self.source_ordinal, self.item)?
            || _key(ast.get(self.item).key) != self.resolutions.0.reference.expression
            || matches!(
                value.occurrence.expression,
                Expr::NameExpr(_) | Expr::DottedNameExpr(_)
            )
            || !Arc::ptr_eq(&self.value_type, &value.value_type)
            || self.value_type.resolved_type.kind != TypeKind::Builtin
            || !_same_objects(
                &self.field_dependencies,
                &_let_field_dependencies(ast, &self.input_filter, &value)?,
            )
        {
            return Err(value_error(
                "Computed group key must retain its exact LET authority.",
            ));
        }
        Ok(())
    }
    /// py: line 352
    ///
    /// The one admitted LET value this determinant compares.
    pub fn let_value(&self) -> Arc<ProjectJoinedLetValue> {
        self.resolutions.0.target.clone()
    }
}

/// py: `_project/project_joined_aggregation.py:358`
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectJoinedAnyGroupKey {
    ProjectJoinedGroupKeyOccurrence(Arc<ProjectJoinedGroupKeyOccurrence>),
    ProjectJoinedComputedGroupKeyOccurrence(Arc<ProjectJoinedComputedGroupKeyOccurrence>),
}

/// py: `_project/project_joined_aggregation.py:363`
pub fn _same_objects<T>(left: &[Arc<T>], right: &[Arc<T>]) -> bool {
    _same_arcs(left, right)
}

/// py: `_project/project_joined_aggregation.py:371`
pub fn _let_field_dependencies(
    ast: &Ast,
    input_filter: &Arc<ProjectConcreteJoinedRowFilter>,
    value: &Arc<ProjectJoinedLetValue>,
) -> Checked<Vec<Arc<ProjectJoinedRowFieldSemantics>>> {
    Ok(_resolved_field_dependencies(
        ast,
        input_filter,
        &value.namespace,
        value.normalized_expression(),
        &value.existence_values,
    )?
    .into_iter()
    .map(|(_, _, _, field_semantics)| field_semantics)
    .collect())
}

/// py: `_project/project_joined_aggregation.py:387` (`eq=False`: identity)
///
/// One authored group-key blocker retaining exact resolution evidence.
pub struct ProjectJoinedGroupKeyIssue {
    pub input_filter: Arc<ProjectConcreteJoinedRowFilter>,
    pub source_ordinal: i64,
    pub item: Id<GroupByItem>,
    pub kind: ProjectJoinedGroupKeyIssueKind,
    pub resolutions: Vec<ProjectJoinedNamespaceReferenceResolution>,
    pub duplicate_of: Option<ProjectJoinedAnyGroupKey>,
    pub diagnostics: Vec<Arc<Diagnostic>>,
}
impl PartialEq for ProjectJoinedGroupKeyIssue {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectJoinedGroupKeyIssue {}
impl std::hash::Hash for ProjectJoinedGroupKeyIssue {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectJoinedGroupKeyIssue {
    /// py: line 412
    pub fn __post_init__(&self, ast: &Ast) -> Result<(), pyvalue::PyError> {
        if !_is_group_item(ast, &self.input_filter, self.source_ordinal, self.item)?
            || self.diagnostics.is_empty()
        {
            return Err(value_error(
                "Group-key issue requires exact authored evidence.",
            ));
        }
        if self.kind == ProjectJoinedGroupKeyIssueKind::DuplicateEffectiveField {
            if self.duplicate_of.is_none() {
                return Err(value_error(
                    "Duplicate group key requires its earlier occurrence.",
                ));
            }
        } else if self.duplicate_of.is_some() {
            return Err(value_error(
                "Non-duplicate group-key issue cannot retain a winner.",
            ));
        }
        Ok(())
    }
}

/// py: `_project/project_joined_aggregation.py:436`
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectJoinedGroupKeyResult {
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
    ProjectJoinedGroupKeyIssue(
        std::sync::Arc<crate::_project::project_joined_aggregation::ProjectJoinedGroupKeyIssue>,
    ),
}

/// py: `_project/project_joined_aggregation.py:443`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectJoinedAggregateIssueKind {
    /// `NESTED`
    Nested,
    /// `COMPOSED`
    Composed,
    /// `ALIAS_REQUIRED`
    AliasRequired,
    /// `WRONG_ARITY`
    WrongArity,
    /// `ARGUMENT_NON_CONCRETE`
    ArgumentNonConcrete,
    /// `WRONG_ARGUMENT_TYPE`
    WrongArgumentType,
    /// `ARGUMENT_EXPRESSION_UNSUPPORTED`
    ArgumentExpressionUnsupported,
    /// `DEF_ARGUMENT_MISMATCH`
    DefArgumentMismatch,
}
impl ProjectJoinedAggregateIssueKind {
    pub const ALL: &'static [Self] = &[
        Self::Nested,
        Self::Composed,
        Self::AliasRequired,
        Self::WrongArity,
        Self::ArgumentNonConcrete,
        Self::WrongArgumentType,
        Self::ArgumentExpressionUnsupported,
        Self::DefArgumentMismatch,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::Nested => "nested",
            Self::Composed => "composed",
            Self::AliasRequired => "alias_required",
            Self::WrongArity => "wrong_arity",
            Self::ArgumentNonConcrete => "argument_non_concrete",
            Self::WrongArgumentType => "wrong_argument_type",
            Self::ArgumentExpressionUnsupported => "argument_expression_unsupported",
            Self::DefArgumentMismatch => "def_argument_mismatch",
        }
    }
}
impl PartialOrd for ProjectJoinedAggregateIssueKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectJoinedAggregateIssueKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_joined_aggregation.py:457` (`eq=False`: identity)
///
/// One exact underlying joined field read by an aggregate argument.
pub struct ProjectJoinedAggregateFieldDependency {
    pub input_filter: Arc<ProjectConcreteJoinedRowFilter>,
    pub selected_output_ordinal: i64,
    pub item: Id<SelectItem>,
    pub reference: Arc<ProjectScalarReferenceOccurrence>,
    pub resolution: Arc<ProjectScalarReferenceResolution>,
    pub let_path: Vec<Arc<ProjectJoinedLetValue>>,
    pub field_semantics: Arc<ProjectJoinedRowFieldSemantics>,
}
impl PartialEq for ProjectJoinedAggregateFieldDependency {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectJoinedAggregateFieldDependency {}
impl std::hash::Hash for ProjectJoinedAggregateFieldDependency {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectJoinedAggregateFieldDependency {
    /// py: line 485
    pub fn __post_init__(&self, ast: &Ast) -> Result<(), pyvalue::PyError> {
        if !_is_select_item(
            ast,
            &self.input_filter,
            self.selected_output_ordinal,
            self.item,
        )? || !Arc::ptr_eq(&self.resolution.reference, &self.reference)
            || !self
                .resolution
                .target
                .as_ref()
                .is_some_and(|target| Arc::ptr_eq(target, &self.field_semantics.scalar_field))
        {
            return Err(value_error(
                "Aggregate dependency requires exact joined-field evidence.",
            ));
        }
        Ok(())
    }
}

/// py: `_project/project_joined_aggregation.py:501` (`eq=False`: identity)
///
/// One valid direct selected aggregate without final-output identity.
pub struct ProjectJoinedAggregateOccurrence {
    pub input_filter: Arc<ProjectConcreteJoinedRowFilter>,
    pub selected_output_ordinal: i64,
    pub item: Id<SelectItem>,
    pub call: Id<CallExpr>,
    pub function_name: String,
    pub argument_analysis: Option<Arc<ProjectConcreteJoinedNamespaceExpression>>,
    pub field_dependencies: Vec<Arc<ProjectJoinedAggregateFieldDependency>>,
    /// Remaining tuple fields or the string delimiter and every order key.
    /// A key like None has no concrete type but still owns a position.
    pub extra_argument_analyses: Vec<ProjectJoinedNamespaceExpressionResult>,
    pub result_value_type: Arc<ValueType>,
}
impl PartialEq for ProjectJoinedAggregateOccurrence {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectJoinedAggregateOccurrence {}
impl std::hash::Hash for ProjectJoinedAggregateOccurrence {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
use crate::_project::model::{type_error, value_error};

type Checked<T> = Result<T, pyvalue::PyError>;

fn extra_types(
    analysis: &ProjectJoinedNamespaceExpressionResult,
) -> &IndexMap<Expr, Arc<ValueType>> {
    use ProjectJoinedNamespaceExpressionResult as Analysis;
    match analysis {
        Analysis::ProjectConcreteJoinedNamespaceExpression(value) => &value.value_types,
        Analysis::ProjectNonConcreteJoinedNamespaceExpression(value) => &value.value_types,
    }
}

#[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
impl ProjectJoinedAggregateOccurrence {
    /// # Errors
    /// Reject a call detached from its selected item or its typed arguments.
    pub fn __post_init__(&self, ast: &Ast) -> Result<(), pyvalue::PyError> {
        let item = ast.get(self.item);
        let call = ast.get(self.call);
        if !_is_select_item(
            ast,
            &self.input_filter,
            self.selected_output_ordinal,
            self.item,
        )? || !semantic_aggregates::aggregate_composition_leaves(ast, item.expression)
            .is_some_and(|parts| parts.contains(&Expr::CallExpr(self.call)))
            || item.alias.is_none()
            || semantic_aggregates::semantic_aggregate_call_name(ast, Expr::CallExpr(self.call))
                .as_deref()
                != Some(self.function_name.as_str())
        {
            return Err(value_error(
                "Aggregate occurrence requires one exact selected call.",
            ));
        }
        let string = self.function_name == semantic_aggregates::STRING_AGGREGATE_NAME;
        let valid_type = |value: &ValueType| {
            !string
                || semantic_aggregates::is_supported_semantic_aggregate_argument(
                    &self.function_name,
                    value,
                )
        };
        if let Some(&first) = call.arguments.first() {
            let exact = self.argument_analysis.as_ref().is_some_and(|analysis| {
                analysis.expression == first
                    && valid_type(&analysis.value_type)
                    && Arc::ptr_eq(&analysis.namespace, &self.input_filter.namespace)
            });
            if !exact
                || (self.field_dependencies.is_empty()
                    && !_is_let_extremum(
                        ast,
                        &self.function_name,
                        first,
                        &_let_expansions(ast, &self.input_filter),
                    ))
            {
                return Err(value_error(
                    "Aggregate argument requires exact namespace typing.",
                ));
            }
        } else if self.argument_analysis.is_some() || !self.field_dependencies.is_empty() {
            return Err(value_error(
                "Zero-argument aggregate has no argument dependency.",
            ));
        }
        use ProjectJoinedNamespaceExpressionResult as Analysis;
        let tuple = semantic_aggregates::is_count_distinct_tuple(ast, Expr::CallExpr(self.call));
        let extra = call
            .arguments
            .iter()
            .skip(1)
            .copied()
            .filter(|_| tuple || string);
        let keys = string.then(|| semantic_aggregates::aggregate_order_expressions(ast, self.call));
        let mut expected = extra.chain(keys.into_iter().flatten());
        for (index, analysis) in self.extra_argument_analyses.iter().enumerate() {
            let expression = match analysis {
                Analysis::ProjectConcreteJoinedNamespaceExpression(value)
                    if index > 0 || valid_type(&value.value_type) =>
                {
                    value.expression
                }
                Analysis::ProjectNonConcreteJoinedNamespaceExpression(value)
                    if string
                        && index > 0
                        && _reference_blocker_diagnostics(ast, value).is_empty() =>
                {
                    value.expression
                }
                _ => return Err(value_error("Aggregate input requires a typed argument.")),
            };
            if expected.next() != Some(expression)
                || !Arc::ptr_eq(analysis.namespace(), &self.input_filter.namespace)
                || self.argument_analysis.as_ref().is_none_or(|first| {
                    extra_types(analysis).iter().any(|(node, ty)| {
                        first
                            .value_types
                            .get(node)
                            .is_none_or(|actual| !Arc::ptr_eq(actual, ty))
                    })
                })
            {
                return Err(value_error(
                    "Aggregate inputs require exact namespace typing.",
                ));
            }
        }
        if expected.next().is_some() {
            return Err(value_error("Aggregate input is incomplete."));
        }
        if self.field_dependencies.iter().any(|dependency| {
            !Arc::ptr_eq(&dependency.input_filter, &self.input_filter)
                || dependency.selected_output_ordinal != self.selected_output_ordinal
                || dependency.item != self.item
        }) {
            return Err(value_error(
                "Aggregate dependencies must retain source order.",
            ));
        }
        let expected = semantic_aggregates::semantic_projection_aggregate_result_value_type(
            &self.function_name,
            self.argument_analysis
                .as_ref()
                .map(|analysis| analysis.value_type.as_ref()),
        );
        if expected.is_none_or(|expected| *self.result_value_type != *expected) {
            return Err(value_error(
                "Aggregate result type must come from the existing kernel.",
            ));
        }
        Ok(())
    }

    fn checked(self, ast: &Ast) -> Checked<ProjectJoinedAggregateResult> {
        if self.__post_init__(ast).is_err() {
            return _aggregate_issue(
                ast,
                &self.input_filter,
                self.selected_output_ordinal,
                self.item,
                ProjectJoinedAggregateIssueKind::Composed,
                None,
                vec![semantic_aggregates::deferred_composition_diagnostic(
                    ast,
                    Expr::CallExpr(self.call),
                )],
            );
        }
        Ok(ProjectJoinedAggregateResult::ProjectJoinedAggregateOccurrence(Arc::new(self)))
    }
}

/// py: `_project/project_joined_aggregation.py:600`
pub fn _aggregate_argument_value_types(
    aggregate: &Arc<ProjectJoinedAggregateOccurrence>,
) -> IndexMap<Expr, Arc<ValueType>> {
    aggregate
        .argument_analysis
        .as_ref()
        .map_or_else(IndexMap::new, |analysis| analysis.value_types.clone())
}

/// py: `_project/project_joined_aggregation.py:615` (`eq=False`: identity)
///
/// One invalid selected aggregate attempt with existing diagnostics.
pub struct ProjectJoinedAggregateIssue {
    pub input_filter: Arc<ProjectConcreteJoinedRowFilter>,
    pub selected_output_ordinal: i64,
    pub item: Id<SelectItem>,
    pub kind: ProjectJoinedAggregateIssueKind,
    pub argument_analysis: Option<ProjectJoinedNamespaceExpressionResult>,
    pub diagnostics: Vec<Arc<Diagnostic>>,
}
impl PartialEq for ProjectJoinedAggregateIssue {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectJoinedAggregateIssue {}
impl std::hash::Hash for ProjectJoinedAggregateIssue {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectJoinedAggregateIssue {
    /// py: line 634
    pub fn __post_init__(&self, ast: &Ast) -> Result<(), pyvalue::PyError> {
        if !_is_select_item(
            ast,
            &self.input_filter,
            self.selected_output_ordinal,
            self.item,
        )? || (self.diagnostics.is_empty()
            && !_reads_refused(ast, self.argument_analysis.as_ref()))
        {
            return Err(value_error(
                "Aggregate issue requires exact selected evidence.",
            ));
        }
        Ok(())
    }
}

/// py: `_reads_refused`: whether `analysis` reads a refused binding, which
/// reports nothing.
fn _reads_refused(ast: &Ast, analysis: Option<&ProjectJoinedNamespaceExpressionResult>) -> bool {
    analysis.is_some_and(|analysis| {
        let refused = analysis.namespace().refused_names(ast);
        analysis.resolutions().iter().any(|resolution| {
            matches!(resolution,
                ProjectJoinedNamespaceReferenceResolution::ProjectScalarReferenceResolution(item)
                    if refused_read(ast, item, &refused))
        })
    })
}

/// py: `_project/project_joined_aggregation.py:647`
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectJoinedAggregateResult {
    ProjectJoinedAggregateOccurrence(Arc<ProjectJoinedAggregateOccurrence>),
    ProjectJoinedAggregateIssue(Arc<ProjectJoinedAggregateIssue>),
}

fn _group_key_issue(
    ast: &Ast,
    input_filter: &Arc<ProjectConcreteJoinedRowFilter>,
    source_ordinal: i64,
    item: Id<GroupByItem>,
    kind: ProjectJoinedGroupKeyIssueKind,
    resolutions: Vec<ProjectJoinedNamespaceReferenceResolution>,
    duplicate_of: Option<ProjectJoinedAnyGroupKey>,
    diagnostic: Arc<Diagnostic>,
) -> Checked<ProjectJoinedGroupKeyResult> {
    let issue = ProjectJoinedGroupKeyIssue {
        input_filter: input_filter.clone(),
        source_ordinal,
        item,
        kind,
        resolutions,
        duplicate_of,
        diagnostics: vec![diagnostic],
    };
    issue.__post_init__(ast)?;
    Ok(ProjectJoinedGroupKeyResult::ProjectJoinedGroupKeyIssue(
        Arc::new(issue),
    ))
}

/// py: `_project/project_joined_aggregation.py:652`
pub fn _build_group_keys(
    ast: &Ast,
    input_filter: &Arc<ProjectConcreteJoinedRowFilter>,
) -> Checked<Vec<ProjectJoinedGroupKeyResult>> {
    let definition = _definition(input_filter)?;
    let Some(clause) = _group_by_clause(ast, &definition) else {
        return Ok(Vec::new());
    };
    let mut built = Vec::new();
    // `id(let value)` or `id(field semantics)`: both are Arc identities.
    let mut retained_by_field: HashMap<*const (), ProjectJoinedAnyGroupKey> = HashMap::new();
    for (source_ordinal, &item) in ast.get(clause).items.iter().enumerate() {
        let source_ordinal = source_ordinal as i64;
        let key = _key(ast.get(item).key);
        let (resolutions, field_semantics, computed) =
            _direct_field_resolution(ast, input_filter, &key, true)?;
        let computed_key = if computed {
            _computed_group_key(ast, input_filter, source_ordinal, item, &resolutions)?
        } else {
            None
        };
        if let Some(computed_key) = computed_key {
            // One LET value is one determinant identity, like one field occurrence.
            let identity = Arc::as_ptr(&computed_key.let_value()) as *const ();
            if let Some(duplicate) = retained_by_field.get(&identity) {
                built.push(_group_key_issue(
                    ast,
                    input_filter,
                    source_ordinal,
                    item,
                    ProjectJoinedGroupKeyIssueKind::DuplicateEffectiveField,
                    resolutions,
                    Some(duplicate.clone()),
                    semantic_group_by::_duplicate_group_key_diagnostic(ast, &_semantic_name(&key)),
                )?);
                continue;
            }
            retained_by_field.insert(
                identity,
                ProjectJoinedAnyGroupKey::ProjectJoinedComputedGroupKeyOccurrence(
                    computed_key.clone(),
                ),
            );
            built.push(
                ProjectJoinedGroupKeyResult::ProjectJoinedComputedGroupKeyOccurrence(computed_key),
            );
            continue;
        }
        let Some(field_semantics) = field_semantics else {
            let (kind, diagnostic) = if computed {
                (
                    ProjectJoinedGroupKeyIssueKind::ComputedLetExpression,
                    semantic_group_by::_unknown_field_diagnostic(ast, &_semantic_name(&key), ""),
                )
            } else {
                (
                    ProjectJoinedGroupKeyIssueKind::ReferenceNonConcrete,
                    _direct_read_diagnostic(
                        ast,
                        input_filter,
                        &key,
                        &resolutions,
                        &semantic_group_by::computed_key_hint(ast, &_semantic_name(&key)),
                    ),
                )
            };
            built.push(_group_key_issue(
                ast,
                input_filter,
                source_ordinal,
                item,
                kind,
                resolutions,
                None,
                diagnostic,
            )?);
            continue;
        };
        if is_nested_relation_field(Some(&field_semantics.scalar_field.evidence)) {
            // A collected relation has no equality to group by.
            let diagnostic =
                nested_reference_diagnostic(ast, _name_expr(&key), &definition, None, false);
            built.push(_group_key_issue(
                ast,
                input_filter,
                source_ordinal,
                item,
                ProjectJoinedGroupKeyIssueKind::ReferenceNonConcrete,
                resolutions,
                None,
                diagnostic,
            )?);
            continue;
        }
        let identity = Arc::as_ptr(&field_semantics) as *const ();
        if let Some(duplicate) = retained_by_field.get(&identity) {
            built.push(_group_key_issue(
                ast,
                input_filter,
                source_ordinal,
                item,
                ProjectJoinedGroupKeyIssueKind::DuplicateEffectiveField,
                resolutions,
                Some(duplicate.clone()),
                semantic_group_by::_duplicate_group_key_diagnostic(ast, &_semantic_name(&key)),
            )?);
            continue;
        }
        let occurrence = ProjectJoinedGroupKeyOccurrence {
            input_filter: input_filter.clone(),
            source_ordinal,
            item,
            effective_expression: resolutions
                .last()
                .ok_or_else(|| value_error("Missing group key resolution."))?
                .reference()
                .expression
                .clone(),
            resolutions,
            value_type: field_semantics.scalar_field.value_type.clone(),
            field_semantics,
        };
        occurrence.__post_init__(ast)?;
        let occurrence = Arc::new(occurrence);
        retained_by_field.insert(
            identity,
            ProjectJoinedAnyGroupKey::ProjectJoinedGroupKeyOccurrence(occurrence.clone()),
        );
        built.push(ProjectJoinedGroupKeyResult::ProjectJoinedGroupKeyOccurrence(occurrence));
    }
    Ok(built)
}

/// py: `_project/project_joined_aggregation.py:758`
///
/// Admit a key naming one computed LET value directly; an alias stays refused.
pub fn _computed_group_key(
    ast: &Ast,
    input_filter: &Arc<ProjectConcreteJoinedRowFilter>,
    source_ordinal: i64,
    item: Id<GroupByItem>,
    resolutions: &[ProjectJoinedNamespaceReferenceResolution],
) -> Checked<Option<Arc<ProjectJoinedComputedGroupKeyOccurrence>>> {
    let [
        ProjectJoinedNamespaceReferenceResolution::ProjectJoinedLetReferenceResolution(resolution),
    ] = resolutions
    else {
        return Ok(None);
    };
    let value = &resolution.target;
    if value.value_type.resolved_type.kind != TypeKind::Builtin {
        return Ok(None);
    }
    let key = ProjectJoinedComputedGroupKeyOccurrence {
        input_filter: input_filter.clone(),
        source_ordinal,
        item,
        resolutions: (resolution.clone(),),
        field_dependencies: _let_field_dependencies(ast, input_filter, value)?,
        value_type: value.value_type.clone(),
    };
    key.__post_init__(ast)?;
    Ok(Some(Arc::new(key)))
}

/// py: `_project/project_joined_aggregation.py:784`
pub fn _let_expansions(
    ast: &Ast,
    input_filter: &Arc<ProjectConcreteJoinedRowFilter>,
) -> IndexMap<String, Expr> {
    input_filter
        .namespace
        .let_values
        .iter()
        .map(|value| {
            (
                ast.get(value.occurrence.binding).name.clone(),
                value.normalized_expression(),
            )
        })
        .collect()
}

/// py: `_project/project_joined_aggregation.py:793`
pub fn _aggregate_dependencies(
    ast: &Ast,
    input_filter: &Arc<ProjectConcreteJoinedRowFilter>,
    selected_output_ordinal: i64,
    item: Id<SelectItem>,
    expression: Expr,
    existence_values: &[Arc<ProjectAnyValue>],
) -> Checked<Vec<Arc<ProjectJoinedAggregateFieldDependency>>> {
    _resolved_field_dependencies(
        ast,
        input_filter,
        &input_filter.namespace,
        expression,
        existence_values,
    )?
    .into_iter()
    .map(|(reference, resolution, let_path, field_semantics)| {
        let dependency = ProjectJoinedAggregateFieldDependency {
            input_filter: input_filter.clone(),
            selected_output_ordinal,
            item,
            reference,
            resolution,
            let_path,
            field_semantics,
        };
        dependency.__post_init__(ast)?;
        Ok(Arc::new(dependency))
    })
    .collect()
}

/// py: `_project/project_joined_aggregation.py:822`
pub type _ResolvedFieldDependency = (
    Arc<ProjectScalarReferenceOccurrence>,
    Arc<ProjectScalarReferenceResolution>,
    Vec<Arc<ProjectJoinedLetValue>>,
    Arc<ProjectJoinedRowFieldSemantics>,
);

/// The walk of `_resolved_field_dependencies` (its nested `add_field`, `visit_any` and `visit`).
struct _FieldDependencies<'a> {
    ast: &'a Ast,
    input_filter: &'a Arc<ProjectConcreteJoinedRowFilter>,
    dependencies: Vec<_ResolvedFieldDependency>,
}

impl _FieldDependencies<'_> {
    fn add_field(
        &mut self,
        namespace: &Arc<ProjectJoinedScalarNamespace>,
        leaf: &NameExprOrDottedNameExpr,
        let_path: &[Arc<ProjectJoinedLetValue>],
        expected: Option<&Arc<ProjectScalarEnvironmentField>>,
    ) -> Checked<()> {
        match _resolve(self.ast, namespace, leaf) {
            ProjectJoinedNamespaceReferenceResolution::ProjectJoinedLetReferenceResolution(
                resolution,
            ) => {
                let target = &resolution.target;
                if expected.is_some() || let_path.iter().any(|value| Arc::ptr_eq(value, target)) {
                    return Err(value_error(
                        "Exact LET prefixes cannot change capture identity or contain a cycle.",
                    ));
                }
                let mut path = let_path.to_vec();
                path.push(target.clone());
                self.visit(
                    &target.namespace,
                    target.normalized_expression(),
                    &path,
                    &target.existence_values,
                )?;
            }
            ProjectJoinedNamespaceReferenceResolution::ProjectScalarReferenceResolution(
                resolution,
            ) => {
                let Some(target) = resolution
                    .target
                    .as_ref()
                    .filter(|target| expected.is_none_or(|expected| Arc::ptr_eq(target, expected)))
                else {
                    return Err(value_error(
                        "Valid aggregate lost a concrete field dependency.",
                    ));
                };
                self.dependencies.push((
                    resolution.reference.clone(),
                    resolution.clone(),
                    let_path.to_vec(),
                    _field_semantics(self.input_filter, target)?,
                ));
            }
        }
        Ok(())
    }

    fn visit_any(
        &mut self,
        value: &Arc<ProjectAnyValue>,
        namespace: &Arc<ProjectJoinedScalarNamespace>,
        let_path: &[Arc<ProjectJoinedLetValue>],
    ) -> Checked<()> {
        let ast = self.ast;
        let references: HashMap<NodeId, &Arc<ProjectAnyReference>> = value
            .references
            .iter()
            .map(|reference| (_name_expr(&reference.expression).raw(), reference))
            .collect();
        let nested: HashMap<NodeId, &Arc<ProjectAnyValue>> = value
            .nested
            .iter()
            .map(|child| (child.expression.raw(), child))
            .collect();
        let mut pending = vec![value.predicate(ast)];
        while let Some(node) = pending.pop() {
            match node {
                Expr::AnyExpr(_) => {
                    let Some(child) = nested.get(&node.raw()) else {
                        return Err(value_error(
                            "ANY dependency lost its checked nested occurrence.",
                        ));
                    };
                    self.visit_any(child, namespace, let_path)?;
                }
                Expr::NameExpr(_) | Expr::DottedNameExpr(_) => {
                    let leaf = _name_of(node)
                        .ok_or_else(|| value_error("A field dependency requires a name read."))?;
                    match references.get(&node.raw()).and_then(|item| item.target()) {
                        Some(ProjectAnyFieldOrProjectAnyLetValue::ProjectAnyField(target)) => {
                            if let ProjectRowFieldOrProjectJoinConditionFieldEtc1f7dc7::ProjectScalarEnvironmentField(source) =
                                &target.source_field
                            {
                                self.add_field(namespace, &leaf, let_path, Some(source))?;
                            }
                        }
                        Some(ProjectAnyFieldOrProjectAnyLetValue::ProjectAnyLetValue(target)) => {
                            let ProjectJoinedLetValueOrProjectRelationLetScopeFacts::ProjectJoinedLetValue(authority) =
                                &target.authority
                            else {
                                return Err(value_error("ANY LET dependency requires its exact joined prefix."));
                            };
                            if let_path.iter().any(|item| Arc::ptr_eq(item, authority)) {
                                return Err(value_error("ANY LET dependency requires its exact joined prefix."));
                            }
                            let mut path = let_path.to_vec();
                            path.push(authority.clone());
                            self.visit(
                                &authority.namespace,
                                target.expression,
                                &path,
                                &target.existence_values(),
                            )?;
                        }
                        None => return Err(value_error("ANY dependency requires a checked field or LET capture.")),
                    }
                }
                _ => pending.extend(
                    semantic_aggregates::child_expressions(ast, node)
                        .into_iter()
                        .rev(),
                ),
            }
        }
        Ok(())
    }

    fn visit(
        &mut self,
        namespace: &Arc<ProjectJoinedScalarNamespace>,
        root: Expr,
        let_path: &[Arc<ProjectJoinedLetValue>],
        values: &[Arc<ProjectAnyValue>],
    ) -> Checked<()> {
        let by_expression: HashMap<NodeId, &Arc<ProjectAnyValue>> = values
            .iter()
            .map(|value| (value.expression.raw(), value))
            .collect();
        let mut pending = vec![root];
        while let Some(node) = pending.pop() {
            match node {
                Expr::AnyExpr(_) => {
                    let Some(value) = by_expression.get(&node.raw()) else {
                        return Err(value_error(
                            "ANY dependency requires its exact checked value.",
                        ));
                    };
                    self.visit_any(value, namespace, let_path)?;
                }
                Expr::NameExpr(_) | Expr::DottedNameExpr(_) => {
                    let leaf = _name_of(node)
                        .ok_or_else(|| value_error("A field dependency requires a name read."))?;
                    self.add_field(namespace, &leaf, let_path, None)?;
                }
                _ => pending.extend(
                    semantic_aggregates::child_expressions(self.ast, node)
                        .into_iter()
                        .rev(),
                ),
            }
        }
        Ok(())
    }
}

/// py: `_project/project_joined_aggregation.py:830`
pub fn _resolved_field_dependencies(
    ast: &Ast,
    input_filter: &Arc<ProjectConcreteJoinedRowFilter>,
    namespace: &Arc<ProjectJoinedScalarNamespace>,
    expression: Expr,
    existence_values: &[Arc<ProjectAnyValue>],
) -> Checked<Vec<_ResolvedFieldDependency>> {
    let mut walk = _FieldDependencies {
        ast,
        input_filter,
        dependencies: Vec::new(),
    };
    walk.visit(namespace, expression, &[], existence_values)?;
    Ok(walk.dependencies)
}

/// py: `_project/project_joined_aggregation.py:951`
pub fn _reference_blocker_diagnostics(
    ast: &Ast,
    analysis: &Arc<ProjectNonConcreteJoinedNamespaceExpression>,
) -> Vec<Arc<Diagnostic>> {
    if analysis.blocking_resolutions.is_empty() {
        return analysis.diagnostics.clone();
    }
    let refused = analysis.namespace.refused_names(ast);
    analysis
        .blocking_resolutions
        .iter()
        .filter(|resolution| !refused_read(ast, resolution, &refused))
        .map(|resolution| joined_read_diagnostic(ast, &analysis.namespace, resolution))
        .collect()
}

/// `replace(analysis, value_types=...)`: the same analysis typing more nodes.
fn _with_value_types(
    ast: &Ast,
    analysis: &Arc<ProjectConcreteJoinedNamespaceExpression>,
    value_types: IndexMap<Expr, Arc<ValueType>>,
) -> Arc<ProjectConcreteJoinedNamespaceExpression> {
    let replaced = ProjectConcreteJoinedNamespaceExpression {
        namespace: analysis.namespace.clone(),
        expression: analysis.expression,
        resolutions: analysis.resolutions.clone(),
        value_type: analysis.value_type.clone(),
        value_types,
        diagnostics: analysis.diagnostics.clone(),
        existence_values: analysis.existence_values.clone(),
        predicate_expression: analysis.predicate_expression.clone(),
    };
    replaced.__post_init__(ast);
    Arc::new(replaced)
}

fn _aggregate_issue(
    ast: &Ast,
    input_filter: &Arc<ProjectConcreteJoinedRowFilter>,
    selected_output_ordinal: i64,
    item: Id<SelectItem>,
    kind: ProjectJoinedAggregateIssueKind,
    argument_analysis: Option<ProjectJoinedNamespaceExpressionResult>,
    diagnostics: Vec<Arc<Diagnostic>>,
) -> Checked<ProjectJoinedAggregateResult> {
    let issue = ProjectJoinedAggregateIssue {
        input_filter: input_filter.clone(),
        selected_output_ordinal,
        item,
        kind,
        argument_analysis,
        diagnostics,
    };
    issue.__post_init__(ast)?;
    Ok(ProjectJoinedAggregateResult::ProjectJoinedAggregateIssue(
        Arc::new(issue),
    ))
}

fn _is_extremum_name(function_name: &str) -> bool {
    function_name == semantic_aggregates::MIN_AGGREGATE_NAME
        || function_name == semantic_aggregates::MAX_AGGREGATE_NAME
}

#[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
fn string_input_issue(
    ast: &Ast,
    input_filter: &Arc<ProjectConcreteJoinedRowFilter>,
    ordinal: i64,
    item: Id<SelectItem>,
    call: Id<CallExpr>,
    first: &ProjectJoinedNamespaceExpressionResult,
    rest: &[ProjectJoinedNamespaceExpressionResult],
) -> Checked<Option<ProjectJoinedAggregateResult>> {
    use ProjectJoinedAggregateIssueKind as Kind;
    use ProjectJoinedNamespaceExpressionResult as Analysis;
    // Diagnose both Text arguments once without hiding any independent
    // lookup errors in the value, delimiter or internal ORDER BY.
    let mut diagnostics = Vec::new();
    let mut bad_type = false;
    let mut blocker = None;
    for (index, analysis) in std::iter::once(first).chain(rest).enumerate() {
        let text = index < ast.get(call).arguments.len();
        match analysis {
            Analysis::ProjectConcreteJoinedNamespaceExpression(value) => {
                if text
                    && !semantic_aggregates::is_supported_semantic_aggregate_argument(
                        semantic_aggregates::STRING_AGGREGATE_NAME,
                        &value.value_type,
                    )
                {
                    bad_type = true;
                    blocker.get_or_insert(analysis);
                }
            }
            Analysis::ProjectNonConcreteJoinedNamespaceExpression(value) => {
                let errors = _reference_blocker_diagnostics(ast, value);
                if text
                    && errors.is_empty()
                    && (!_reads_refused(ast, Some(analysis))
                        || _reads_only_null(
                            ast,
                            value.expression,
                            &value.namespace.written_let_expressions(ast),
                        ))
                {
                    bad_type = true;
                }
                if text || !errors.is_empty() {
                    blocker.get_or_insert(analysis);
                }
                diagnostics.extend(errors);
            }
        }
    }
    if let Some(blocker) = blocker {
        if bad_type {
            diagnostics.push(_call_diagnostic(
                ast,
                call,
                "PIE-S2104",
                "Invalid arguments for aggregate string_agg: expected two Text arguments",
            ));
        }
        diagnostics.sort_by_key(pietto_semantic::semantic::analyzer::_diagnostic_order);
        let kind = if bad_type {
            Kind::WrongArgumentType
        } else {
            Kind::ArgumentNonConcrete
        };
        return Ok(Some(_aggregate_issue(
            ast,
            input_filter,
            ordinal,
            item,
            kind,
            Some(blocker.clone()),
            diagnostics,
        )?));
    }
    Ok(None)
}

/// py: `_project/project_joined_aggregation.py:962`
#[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
pub fn _aggregate_attempt(
    ast: &mut Ast,
    input_filter: &Arc<ProjectConcreteJoinedRowFilter>,
    selected_output_ordinal: i64,
    item: Id<SelectItem>,
    expression: Option<Expr>,
) -> Checked<ProjectJoinedAggregateResult> {
    use ProjectJoinedAggregateIssueKind as Kind;
    use ProjectJoinedNamespaceExpressionResult as Analysis;
    let expression = expression.unwrap_or(ast.get(item).expression);
    let issue = |ast: &Ast, kind, analysis, diagnostics| {
        _aggregate_issue(
            ast,
            input_filter,
            selected_output_ordinal,
            item,
            kind,
            analysis,
            diagnostics,
        )
    };
    if let Some(nested) = semantic_aggregates::nested_semantic_aggregate(ast, expression) {
        let diagnostic = semantic_aggregates::nested_aggregate_diagnostic(ast, nested);
        return issue(ast, Kind::Nested, None, vec![diagnostic]);
    }
    let (Expr::CallExpr(call), Some(function_name)) = (
        expression,
        semantic_aggregates::semantic_aggregate_call_name(ast, expression),
    ) else {
        let diagnostic = semantic_aggregates::deferred_composition_diagnostic(ast, expression);
        return issue(ast, Kind::Composed, None, vec![diagnostic]);
    };
    if ast.get(item).alias.is_none() {
        let diagnostic = semantic_aggregates::aggregate_alias_required_diagnostic(ast, call);
        return issue(ast, Kind::AliasRequired, None, vec![diagnostic]);
    }
    let arguments = ast.get(call).arguments.clone();
    if !semantic_aggregates::is_supported_semantic_aggregate_arity(
        &function_name,
        arguments.len() as i64,
    ) {
        let diagnostic = semantic_aggregates::wrong_arity_diagnostic(ast, call);
        return issue(ast, Kind::WrongArity, None, vec![diagnostic]);
    }
    let order_diagnostic = semantic_aggregates::internal_order_diagnostic(ast, call)
        .or_else(|| semantic_aggregates::quantile_fraction_diagnostic(ast, call));
    if let Some(order_diagnostic) = order_diagnostic {
        return issue(ast, Kind::WrongArity, None, vec![order_diagnostic]);
    }

    if semantic_aggregates::is_count_distinct_tuple(ast, expression) {
        return _tuple_aggregate_attempt(ast, input_filter, selected_output_ordinal, item, call);
    }

    let mut extra_argument_analyses = Vec::new();
    let mut argument_analysis: Option<Arc<ProjectConcreteJoinedNamespaceExpression>> = None;
    let mut dependencies = Vec::new();
    let mut argument_type: Option<Arc<ValueType>> = None;
    let mut order_keys = semantic_aggregates::aggregate_order_expressions(ast, call).into_iter();
    if let Some(&argument) = arguments.first() {
        let first = analyze_project_joined_namespace_expression(
            ast,
            &input_filter.namespace,
            argument,
            None,
        );
        if function_name == semantic_aggregates::STRING_AGGREGATE_NAME {
            // The delimiter and keys keep their own resolutions, in source order.
            // Only the value argument supplies JOIN fan-out dependencies.
            for part in arguments.iter().skip(1).copied().chain(&mut order_keys) {
                extra_argument_analyses.push(analyze_project_joined_namespace_expression(
                    ast,
                    &input_filter.namespace,
                    part,
                    None,
                ));
            }
            if let Some(blocker) = string_input_issue(
                ast,
                input_filter,
                selected_output_ordinal,
                item,
                call,
                &first,
                &extra_argument_analyses,
            )? {
                return Ok(blocker);
            }
        }
        let mut analysis = match first {
            Analysis::ProjectNonConcreteJoinedNamespaceExpression(analysis) => {
                let mut diagnostics = _reference_blocker_diagnostics(ast, &analysis);
                let let_expansions = _let_expansions(ast, input_filter);
                // A read of a binding without an error of its own (`k = None`)
                // is typed as written, as in a single file.
                let written: BTreeSet<String> = analysis
                    .namespace
                    .unadmitted_types
                    .keys()
                    .cloned()
                    .collect();
                if analysis
                    .blocking_resolutions
                    .iter()
                    .all(|resolution| refused_read(ast, resolution, &written))
                    && !_unfit_argument_alone(
                        ast,
                        &function_name,
                        argument,
                        &analysis,
                        &let_expansions,
                    )
                {
                    diagnostics.push(
                        semantic_aggregates::deferred_argument_expression_diagnostic(
                            ast,
                            call,
                            true,
                            semantic_aggregates::RefusedArgument::Untyped(
                                Some(&analysis.value_types),
                                None,
                            ),
                            Some(&let_expansions),
                        ),
                    );
                }
                return issue(
                    ast,
                    Kind::ArgumentNonConcrete,
                    Some(Analysis::ProjectNonConcreteJoinedNamespaceExpression(
                        analysis,
                    )),
                    diagnostics,
                );
            }
            Analysis::ProjectConcreteJoinedNamespaceExpression(analysis) => analysis,
        };
        if function_name == semantic_aggregates::QUANTILE_AGGREGATE_NAME
            && let [_, fraction] = arguments.as_slice()
            && let Analysis::ProjectConcreteJoinedNamespaceExpression(fraction) =
                analyze_project_joined_namespace_expression(
                    ast,
                    &input_filter.namespace,
                    *fraction,
                    None,
                )
        {
            // Its fraction, a Float literal that reads no row, is typed beside
            // the argument, as a single-input aggregate types every argument.
            let mut value_types = analysis.value_types.clone();
            value_types.extend(
                fraction
                    .value_types
                    .iter()
                    .map(|(node, value)| (*node, value.clone())),
            );
            analysis = _with_value_types(ast, &analysis, value_types);
        }
        argument_analysis = Some(analysis.clone());
        let value_type = analysis.value_type.clone();
        argument_type = Some(value_type.clone());
        let reads_let = analysis.resolutions.iter().any(|resolution| {
            matches!(
                resolution,
                ProjectJoinedNamespaceReferenceResolution::ProjectJoinedLetReferenceResolution(_)
            )
        });
        let let_expansions = _let_expansions(ast, input_filter);
        let concrete = || {
            Some(Analysis::ProjectConcreteJoinedNamespaceExpression(
                analysis.clone(),
            ))
        };
        if reads_let
            && !semantic_aggregates::aggregate_reads_let_values(
                ast,
                &function_name,
                argument,
                Some(&let_expansions),
            )
            && !_is_let_extremum(ast, &function_name, argument, &let_expansions)
        {
            let diagnostic = semantic_aggregates::deferred_argument_expression_diagnostic(
                ast,
                call,
                true,
                semantic_aggregates::RefusedArgument::Typed(&value_type),
                Some(&let_expansions),
            );
            return issue(
                ast,
                Kind::ArgumentExpressionUnsupported,
                concrete(),
                vec![diagnostic],
            );
        }
        if !semantic_aggregates::is_supported_semantic_aggregate_argument(
            &function_name,
            &value_type,
        ) {
            let shown = _shown_argument_type(ast, input_filter, argument, &value_type)?;
            let diagnostic =
                semantic_aggregates::wrong_argument_type_diagnostic(ast, call, &shown, true);
            return issue(ast, Kind::WrongArgumentType, concrete(), vec![diagnostic]);
        }
        let argument_form = if _is_extremum_name(&function_name) {
            argument
        } else {
            analysis.normalized_expression()
        };
        if !semantic_aggregates::is_supported_semantic_aggregate_argument_expression(
            ast,
            &function_name,
            argument_form,
            &value_type,
            Some(&let_expansions),
            false,
        ) {
            let diagnostic = semantic_aggregates::deferred_argument_expression_diagnostic(
                ast,
                call,
                true,
                semantic_aggregates::RefusedArgument::Typed(&value_type),
                Some(&let_expansions),
            );
            return issue(
                ast,
                Kind::ArgumentExpressionUnsupported,
                concrete(),
                vec![diagnostic],
            );
        }
        dependencies = _aggregate_dependencies(
            ast,
            input_filter,
            selected_output_ordinal,
            item,
            analysis.normalized_expression(),
            &analysis.existence_values,
        )?;
    }
    for key in order_keys {
        // An internal order key reads the joined row as the argument does, and
        // a key that names no field reports it, as in a single file.
        let analysis =
            analyze_project_joined_namespace_expression(ast, &input_filter.namespace, key, None);
        if let Analysis::ProjectNonConcreteJoinedNamespaceExpression(key_analysis) = &analysis {
            let key_diagnostics = _reference_blocker_diagnostics(ast, key_analysis);
            if !key_diagnostics.is_empty() {
                return issue(
                    ast,
                    Kind::ArgumentNonConcrete,
                    Some(analysis),
                    key_diagnostics,
                );
            }
        }
    }
    if !extra_argument_analyses.is_empty()
        && let Some(first) = &argument_analysis
    {
        let mut types = first.value_types.clone();
        for analysis in &extra_argument_analyses {
            types.extend(
                extra_types(analysis)
                    .iter()
                    .map(|(node, value)| (*node, value.clone())),
            );
        }
        argument_analysis = Some(_with_value_types(ast, first, types));
    }

    let Some(result_type) = semantic_aggregates::semantic_projection_aggregate_result_value_type(
        &function_name,
        argument_type.as_deref(),
    ) else {
        let diagnostic = semantic_aggregates::deferred_argument_expression_diagnostic(
            ast,
            call,
            true,
            argument_type.as_deref().map_or(
                semantic_aggregates::RefusedArgument::Untyped(
                    argument_analysis
                        .as_ref()
                        .map(|analysis| &analysis.value_types),
                    None,
                ),
                semantic_aggregates::RefusedArgument::Typed,
            ),
            Some(&_let_expansions(ast, input_filter)),
        );
        return issue(
            ast,
            Kind::ArgumentExpressionUnsupported,
            argument_analysis.map(Analysis::ProjectConcreteJoinedNamespaceExpression),
            vec![diagnostic],
        );
    };
    // An aggregate passed to a def is its result, which must fit the parameter
    // (PIE-S2395) as in a single file.
    let mut unfit = Vec::new();
    _check_inlined_argument(ast, expression, result_type.clone(), &mut unfit, None, None);
    if !unfit.is_empty() {
        return issue(
            ast,
            Kind::DefArgumentMismatch,
            argument_analysis.map(Analysis::ProjectConcreteJoinedNamespaceExpression),
            unfit,
        );
    }
    if let Some(&first) = arguments.first()
        && dependencies.is_empty()
        && !_is_let_extremum(
            ast,
            &function_name,
            first,
            &_let_expansions(ast, input_filter),
        )
    {
        // An argument that reads no JOIN field, such as `string_agg("x",
        // ...)`, links the aggregate to no JOIN side; only MIN and MAX of a
        // `let:` name need none (A12), as the occurrence requires. It is the
        // last check, so the checks above keep their diagnostics.
        let diagnostic = semantic_aggregates::deferred_argument_expression_diagnostic(
            ast,
            call,
            true,
            argument_type.as_deref().map_or(
                semantic_aggregates::RefusedArgument::Untyped(
                    argument_analysis
                        .as_ref()
                        .map(|analysis| &analysis.value_types),
                    None,
                ),
                semantic_aggregates::RefusedArgument::Typed,
            ),
            Some(&_let_expansions(ast, input_filter)),
        );
        return issue(
            ast,
            Kind::ArgumentExpressionUnsupported,
            argument_analysis.map(Analysis::ProjectConcreteJoinedNamespaceExpression),
            vec![diagnostic],
        );
    }
    let occurrence = ProjectJoinedAggregateOccurrence {
        input_filter: input_filter.clone(),
        selected_output_ordinal,
        item,
        call,
        function_name,
        argument_analysis,
        field_dependencies: dependencies,
        extra_argument_analyses,
        result_value_type: result_type,
    };
    occurrence.checked(ast)
}

/// py: `_project/project_joined_aggregation.py:1211`
///
/// `count_distinct(a, b, ...)` over JOIN rows: each argument is a direct
/// field of one input, typed in the joined namespace; its evidence is the
/// first field's, typing every field, and the other fields keep their own
/// analyses.
#[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
pub fn _tuple_aggregate_attempt(
    ast: &mut Ast,
    input_filter: &Arc<ProjectConcreteJoinedRowFilter>,
    selected_output_ordinal: i64,
    item: Id<SelectItem>,
    expression: Id<CallExpr>,
) -> Checked<ProjectJoinedAggregateResult> {
    use ProjectJoinedNamespaceExpressionResult as Analysis;
    let issue = |ast: &Ast, kind, analysis, diagnostics| {
        _aggregate_issue(
            ast,
            input_filter,
            selected_output_ordinal,
            item,
            kind,
            analysis,
            diagnostics,
        )
    };
    let arguments = ast.get(expression).arguments.clone();
    let analyses: Vec<Analysis> = arguments
        .iter()
        .map(|&argument| {
            analyze_project_joined_namespace_expression(
                ast,
                &input_filter.namespace,
                argument,
                None,
            )
        })
        .collect();
    let mut argument_types: Vec<Option<Arc<ValueType>>> = Vec::new();
    let mut concrete = Vec::with_capacity(analyses.len());
    for (argument, analysis) in arguments.iter().zip(&analyses) {
        match analysis {
            Analysis::ProjectNonConcreteJoinedNamespaceExpression(non_concrete) => {
                let diagnostics = _reference_blocker_diagnostics(ast, non_concrete);
                if !diagnostics.is_empty() || _reads_refused(ast, Some(analysis)) {
                    return issue(
                        ast,
                        ProjectJoinedAggregateIssueKind::ArgumentNonConcrete,
                        Some(analysis.clone()),
                        diagnostics,
                    );
                }
                // Unknown with no error of its own, such as a read of a shape-typed
                // field, it is typed as written (its shape) and refused below, as in a
                // single file; 0.2.3 raised ValueError.
                argument_types.push(
                    _shape_value_types(analysis.resolutions())
                        .get(argument)
                        .cloned(),
                );
            }
            Analysis::ProjectConcreteJoinedNamespaceExpression(analysis) => {
                concrete.push(analysis.clone());
                argument_types.push(Some(analysis.value_type.clone()));
            }
        }
    }
    let let_expansions = _let_expansions(ast, input_filter);
    // An unknown argument that the tuple rule lets through is refused as the
    // one-argument form refuses it, so that the issue keeps a diagnostic.
    if let Some(refusal) = semantic_aggregates::count_distinct_tuple_diagnostic(
        ast,
        expression,
        &argument_types,
        Some(&let_expansions),
    )
    .or_else(|| {
        (concrete.len() != analyses.len()).then(|| {
            semantic_aggregates::deferred_argument_expression_diagnostic(
                ast,
                expression,
                true,
                semantic_aggregates::RefusedArgument::Untyped(None, None),
                Some(&let_expansions),
            )
        })
    }) {
        let kind = if refusal.code == "PIE-S2314" {
            ProjectJoinedAggregateIssueKind::WrongArgumentType
        } else {
            ProjectJoinedAggregateIssueKind::ArgumentExpressionUnsupported
        };
        return issue(ast, kind, analyses.first().cloned(), vec![refusal]);
    }
    let Some((first, rest)) = concrete.split_first() else {
        return issue(
            ast,
            ProjectJoinedAggregateIssueKind::WrongArity,
            None,
            vec![semantic_aggregates::wrong_arity_diagnostic(ast, expression)],
        );
    };
    let value_types: IndexMap<Expr, Arc<ValueType>> = concrete
        .iter()
        .flat_map(|analysis| {
            analysis
                .value_types
                .iter()
                .map(|(node, value)| (*node, value.clone()))
        })
        .collect();
    let mut field_dependencies = Vec::new();
    for analysis in &concrete {
        field_dependencies.extend(_aggregate_dependencies(
            ast,
            input_filter,
            selected_output_ordinal,
            item,
            analysis.normalized_expression(),
            &analysis.existence_values,
        )?);
    }
    let occurrence = ProjectJoinedAggregateOccurrence {
        input_filter: input_filter.clone(),
        selected_output_ordinal,
        item,
        call: expression,
        function_name: semantic_aggregates::COUNT_DISTINCT_AGGREGATE_NAME.to_string(),
        argument_analysis: Some(_with_value_types(ast, first, value_types)),
        field_dependencies,
        extra_argument_analyses: rest
            .iter()
            .cloned()
            .map(Analysis::ProjectConcreteJoinedNamespaceExpression)
            .collect(),
        result_value_type: semantic_aggregates::COUNT_VALUE_TYPE.clone(),
    };
    occurrence.checked(ast)
}

/// py: `_project/project_joined_aggregation.py:1287`
///
/// Whether `argument` is unknown here only because a `def` argument in it,
/// at any depth, does not fit its parameter (PIE-S2395), as in a single file,
/// or because it reads a nested relation field (PIE-S2805), in a form the
/// aggregate accepts for some argument type: that is then its one error. A
/// form it accepts for no type, or one that reads a `let:` name that the
/// aggregate does not read by value (`aggregate_reads_let_values`), such as
/// `min(d + 1)`, other than as the whole argument of `min` or `max`, is also
/// PIE-S2315, which no argument type would avoid.
pub fn _unfit_argument_alone(
    ast: &mut Ast,
    function_name: &str,
    argument: Expr,
    analysis: &Arc<ProjectNonConcreteJoinedNamespaceExpression>,
    let_expansions: &IndexMap<String, Expr>,
) -> bool {
    let codes: BTreeSet<&str> = analysis
        .diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.severity == Severity::Error)
        .map(|diagnostic| diagnostic.code.as_str())
        .collect();
    !codes.is_empty()
        && codes
            .iter()
            .all(|code| matches!(*code, "PIE-S2395" | "PIE-S2805"))
        && (analysis.resolutions.iter().all(|resolution| {
            !matches!(
                resolution,
                ProjectJoinedNamespaceReferenceResolution::ProjectJoinedLetReferenceResolution(_)
            )
        }) || semantic_aggregates::aggregate_reads_let_values(
            ast,
            function_name,
            argument,
            Some(let_expansions),
        ) || _is_let_extremum(ast, function_name, argument, let_expansions))
        && semantic_aggregates::accepts_argument_form(
            ast,
            function_name,
            if _is_extremum_name(function_name) {
                argument
            } else {
                analysis.normalized_expression()
            },
            Some(let_expansions),
        )
}

/// py: `_project/project_joined_aggregation.py:1334`
///
/// MIN/MAX over one row LET name, as in explicit modules without JOIN.
pub fn _is_let_extremum(
    ast: &Ast,
    function_name: &str,
    argument: Expr,
    let_expansions: &IndexMap<String, Expr>,
) -> bool {
    _is_extremum_name(function_name)
        && matches!(argument, Expr::NameExpr(id) if let_expansions.contains_key(&ast.get(id).name))
}

/// py: `_project/project_joined_aggregation.py:1352`
pub fn _build_aggregate_results(
    ast: &mut Ast,
    input_filter: &Arc<ProjectConcreteJoinedRowFilter>,
) -> Checked<Vec<ProjectJoinedAggregateResult>> {
    let definition = _definition(input_filter)?;
    let mut results = Vec::new();
    for (ordinal, item) in _select_items(ast, &definition)
        .to_vec()
        .into_iter()
        .enumerate()
    {
        let expression = ast.get(item).expression;
        if matches!(expression, Expr::WindowExpr(_))
            || !semantic_aggregates::contains_semantic_aggregate(ast, expression)
        {
            continue;
        }
        let calls: Vec<Expr> =
            match semantic_aggregates::aggregate_composition_leaves(ast, expression) {
                Some(parts) => parts
                    .into_iter()
                    .filter(|part| semantic_aggregates::is_semantic_aggregate_call(ast, *part))
                    .collect(),
                None => vec![expression],
            };
        for call in calls {
            results.push(_aggregate_attempt(
                ast,
                input_filter,
                ordinal as i64,
                item,
                Some(call),
            )?);
        }
    }
    Ok(results)
}

/// py: `_project/project_joined_aggregation.py:1386`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectJoinedStageOutputRole {
    /// `GROUP_KEY`
    GroupKey,
    /// `AGGREGATE_RESULT`
    AggregateResult,
}
impl ProjectJoinedStageOutputRole {
    pub const ALL: &'static [Self] = &[Self::GroupKey, Self::AggregateResult];
    pub fn value(self) -> &'static str {
        match self {
            Self::GroupKey => "group_key",
            Self::AggregateResult => "aggregate_result",
        }
    }
}
impl PartialOrd for ProjectJoinedStageOutputRole {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectJoinedStageOutputRole {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_joined_aggregation.py:1394` (`eq=False`: identity)
///
/// One selected grouped-stage value without final field identity.
pub struct ProjectJoinedStageOutputOccurrence {
    pub input_filter: Arc<ProjectConcreteJoinedRowFilter>,
    pub selected_output_ordinal: i64,
    pub item: Id<SelectItem>,
    pub output_name: String,
    pub role: ProjectJoinedStageOutputRole,
    pub value_type: Arc<ValueType>,
    pub group_key: Option<ProjectJoinedAnyGroupKey>,
    pub aggregate: Option<Arc<ProjectJoinedAggregateOccurrence>>,
    pub composition: Option<Arc<ProjectAggregateCompositionResultFact>>,
    pub composition_aggregates: Vec<Arc<ProjectJoinedAggregateOccurrence>>,
    pub composition_group_keys: IndexMap<Expr, ProjectJoinedAnyGroupKey>,
}
impl PartialEq for ProjectJoinedStageOutputOccurrence {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectJoinedStageOutputOccurrence {}
impl std::hash::Hash for ProjectJoinedStageOutputOccurrence {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
#[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
impl ProjectJoinedStageOutputOccurrence {
    /// # Errors
    /// Reject an output whose selected item, leaves or types do not match.
    pub fn __post_init__(&self, ast: &Ast) -> Result<(), pyvalue::PyError> {
        let definition = _definition(&self.input_filter)?;
        if !_is_select_item(
            ast,
            &self.input_filter,
            self.selected_output_ordinal,
            self.item,
        )? || self.output_name.is_empty()
            || Some(&self.output_name) != _projection_output_name(ast, self.item).as_ref()
        {
            return Err(value_error(
                "Stage output requires exact selected occurrence evidence.",
            ));
        }
        let expression = ast.get(self.item).expression;
        let belongs = |aggregate: &ProjectJoinedAggregateOccurrence| {
            Arc::ptr_eq(&aggregate.input_filter, &self.input_filter)
                && aggregate.item == self.item
                && aggregate.selected_output_ordinal == self.selected_output_ordinal
        };
        if let Some(composition) = &self.composition {
            composition.__post_init__(ast)?;
            for leaf in &composition.leaves {
                leaf.__post_init__(ast)?;
            }
            let parts = semantic_aggregates::aggregate_composition_leaves(ast, expression);
            let leaves_exact = composition.leaves.len() == self.composition_aggregates.len()
                && composition
                    .leaves
                    .iter()
                    .zip(&self.composition_aggregates)
                    .all(|(leaf, occurrence)| {
                        let arguments = _aggregate_argument_value_types(occurrence);
                        leaf.call == occurrence.call
                            && leaf.argument_value_types.keys().eq(arguments.keys())
                            && arguments.iter().all(|(expression, value)| {
                                leaf.argument_value_types
                                    .get(expression)
                                    .is_some_and(|found| Arc::ptr_eq(found, value))
                            })
                            && Arc::ptr_eq(&leaf.result_value_type, &occurrence.result_value_type)
                            && belongs(occurrence)
                    });
            let mut keys_exact = parts.as_ref().is_some_and(|parts| {
                self.composition_group_keys.keys().eq(parts
                    .iter()
                    .filter(|part| matches!(part, Expr::NameExpr(_) | Expr::DottedNameExpr(_))))
            });
            if keys_exact {
                for (part, key) in &self.composition_group_keys {
                    let (input_filter, value_type) = _any_key_parts(key);
                    if !Arc::ptr_eq(input_filter, &self.input_filter)
                        || _group_key_expression(
                            ast,
                            &self.input_filter,
                            *part,
                            std::slice::from_ref(key),
                        )?
                        .as_ref()
                            != Some(key)
                        || !composition
                            .expression_value_types
                            .get(part)
                            .is_some_and(|found| Arc::ptr_eq(found, value_type))
                    {
                        keys_exact = false;
                        break;
                    }
                }
            }
            if self.role != ProjectJoinedStageOutputRole::AggregateResult
                || self.aggregate.is_some()
                || self.group_key.is_some()
                || composition.expression != expression
                || composition.output_name != self.output_name
                || composition.grouped != _group_by_clause(ast, &definition).is_some()
                || !composition
                    .expression_value_types
                    .get(&expression)
                    .is_some_and(|found| Arc::ptr_eq(found, &self.value_type))
                || !leaves_exact
                || !keys_exact
            {
                return Err(value_error(
                    "Composition output requires complete exact leaf and group-key evidence.",
                ));
            }
            let mut values: IndexMap<Expr, Arc<ValueType>> = self
                .composition_aggregates
                .iter()
                .map(|occurrence| {
                    (
                        Expr::CallExpr(occurrence.call),
                        occurrence.result_value_type.clone(),
                    )
                })
                .collect();
            values.extend(
                self.composition_group_keys
                    .iter()
                    .map(|(part, key)| (*part, _any_key_parts(key).1.clone())),
            );
            let mut diagnostics = Vec::new();
            let expected = _infer_composition(ast, expression, &mut values, &mut diagnostics);
            if !diagnostics.is_empty()
                || *expected != *self.value_type
                || !values.keys().eq(composition.expression_value_types.keys())
                || values.iter().any(|(part, value)| {
                    composition
                        .expression_value_types
                        .get(part)
                        .is_none_or(|found| **found != **value)
                })
            {
                return Err(value_error(
                    "Composition output requires independently inferred complete scalar types.",
                ));
            }
            return Ok(());
        }
        if !self.composition_aggregates.is_empty() || !self.composition_group_keys.is_empty() {
            return Err(value_error(
                "Direct stage outputs cannot retain composition evidence.",
            ));
        }
        if self.role == ProjectJoinedStageOutputRole::GroupKey {
            let exact = if let Some(key) = &self.group_key {
                let (input, ty) = _any_key_parts(key);
                Arc::ptr_eq(input, &self.input_filter)
                    && Arc::ptr_eq(ty, &self.value_type)
                    && _group_key_expression(ast, input, expression, std::slice::from_ref(key))?
                        .as_ref()
                        == Some(key)
            } else {
                false
            };
            if !exact || self.aggregate.is_some() {
                return Err(value_error(
                    "Group output requires one exact group-key occurrence.",
                ));
            }
        } else if self.group_key.is_some()
            || !self.aggregate.as_ref().is_some_and(|aggregate| {
                belongs(aggregate)
                    && Expr::CallExpr(aggregate.call) == expression
                    && Arc::ptr_eq(&aggregate.result_value_type, &self.value_type)
            })
        {
            return Err(value_error(
                "Aggregate output requires one exact aggregate occurrence.",
            ));
        }
        Ok(())
    }
}

/// `key.input_filter` and `key.value_type` of either group-key variant.
fn _any_key_parts(
    key: &ProjectJoinedAnyGroupKey,
) -> (&Arc<ProjectConcreteJoinedRowFilter>, &Arc<ValueType>) {
    match key {
        ProjectJoinedAnyGroupKey::ProjectJoinedGroupKeyOccurrence(key) => {
            (&key.input_filter, &key.value_type)
        }
        ProjectJoinedAnyGroupKey::ProjectJoinedComputedGroupKeyOccurrence(key) => {
            (&key.input_filter, &key.value_type)
        }
    }
}

/// `infer_row_expression(expression, RowSchema(), values, diagnostics, report_unknown_name=True)`.
fn _infer_composition(
    ast: &Ast,
    expression: Expr,
    values: &mut IndexMap<Expr, Arc<ValueType>>,
    diagnostics: &mut Vec<Arc<Diagnostic>>,
) -> Arc<ValueType> {
    infer_row_expression(
        ast,
        expression,
        &RowSchema::default(),
        values,
        diagnostics,
        true,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        &[],
    )
}

/// py: `_project/project_joined_aggregation.py:1553`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectJoinedSelectedOutputIssueKind {
    /// `DUPLICATE_OUTPUT_NAME`
    DuplicateOutputName,
    /// `UNKNOWN_GROUP_KEY_PROJECTION`
    UnknownGroupKeyProjection,
    /// `NON_GROUPED_FIELD_PROJECTION`
    NonGroupedFieldProjection,
    /// `GROUPED_SCALAR_PROJECTION`
    GroupedScalarProjection,
    /// `MIXED_GLOBAL_ROW_PROJECTION`
    MixedGlobalRowProjection,
    /// `PURE_GROUPING`
    PureGrouping,
    /// `DEF_ARGUMENT_MISMATCH`
    DefArgumentMismatch,
    /// `LET_READ_PROJECTION`
    LetReadProjection,
    /// `COLLECT_READ_PROJECTION`
    CollectReadProjection,
    /// `NESTED_FIELD_PROJECTION`
    NestedFieldProjection,
}
impl ProjectJoinedSelectedOutputIssueKind {
    pub const ALL: &'static [Self] = &[
        Self::DuplicateOutputName,
        Self::UnknownGroupKeyProjection,
        Self::NonGroupedFieldProjection,
        Self::GroupedScalarProjection,
        Self::MixedGlobalRowProjection,
        Self::PureGrouping,
        Self::DefArgumentMismatch,
        Self::LetReadProjection,
        Self::CollectReadProjection,
        Self::NestedFieldProjection,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::DuplicateOutputName => "duplicate_output_name",
            Self::UnknownGroupKeyProjection => "unknown_group_key_projection",
            Self::NonGroupedFieldProjection => "non_grouped_field_projection",
            Self::GroupedScalarProjection => "grouped_scalar_projection",
            Self::MixedGlobalRowProjection => "mixed_global_row_projection",
            Self::PureGrouping => "pure_grouping",
            Self::DefArgumentMismatch => "def_argument_mismatch",
            Self::LetReadProjection => "let_read_projection",
            Self::CollectReadProjection => "collect_read_projection",
            Self::NestedFieldProjection => "nested_field_projection",
        }
    }
}
impl PartialOrd for ProjectJoinedSelectedOutputIssueKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectJoinedSelectedOutputIssueKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_joined_aggregation.py:1575` (`eq=False`: identity)
///
/// One selected-output blocker with an existing diagnostic.
pub struct ProjectJoinedSelectedOutputIssue {
    pub input_filter: Arc<ProjectConcreteJoinedRowFilter>,
    pub selected_output_ordinal: Option<i64>,
    pub item: Option<Id<SelectItem>>,
    pub kind: ProjectJoinedSelectedOutputIssueKind,
    pub diagnostics: Vec<Arc<Diagnostic>>,
}
impl PartialEq for ProjectJoinedSelectedOutputIssue {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectJoinedSelectedOutputIssue {}
impl std::hash::Hash for ProjectJoinedSelectedOutputIssue {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectJoinedSelectedOutputIssue {
    /// py: line 1588
    pub fn __post_init__(&self, ast: &Ast) -> Result<(), pyvalue::PyError> {
        use ProjectJoinedSelectedOutputIssueKind as Kind;
        // Only a `let:` read leaves its PIE-S2333 to the relation, and a
        // Collect read its own PIE-S2803.
        if self.diagnostics.is_empty()
            != matches!(
                self.kind,
                Kind::LetReadProjection | Kind::CollectReadProjection
            )
        {
            return Err(value_error(
                "Selected-output issue requires an exact diagnostic.",
            ));
        }
        if self.kind == Kind::PureGrouping {
            if self.selected_output_ordinal.is_some() || self.item.is_some() {
                return Err(value_error(
                    "Pure grouping issue belongs to the GROUP BY clause.",
                ));
            }
        } else if !matches!(self.selected_output_ordinal.zip(self.item), Some((ordinal, item)) if _is_select_item(ast, &self.input_filter, ordinal, item)?)
        {
            return Err(value_error(
                "Selected-output issue lost its exact source ordinal.",
            ));
        }
        Ok(())
    }
}

/// py: `_project/project_joined_aggregation.py:1616`
pub fn _projection_output_name(ast: &Ast, item: Id<SelectItem>) -> Option<String> {
    semantic_group_by::_projection_output_name(ast, item)
}

/// py: `_project/project_joined_aggregation.py:1620`
pub fn _group_key_projection(
    ast: &Ast,
    input_filter: &Arc<ProjectConcreteJoinedRowFilter>,
    item: Id<SelectItem>,
    group_keys: &[ProjectJoinedAnyGroupKey],
) -> Checked<Option<ProjectJoinedAnyGroupKey>> {
    _group_key_expression(ast, input_filter, ast.get(item).expression, group_keys)
}

/// py: `_project/project_joined_aggregation.py:1628`
pub fn _group_key_expression(
    ast: &Ast,
    input_filter: &Arc<ProjectConcreteJoinedRowFilter>,
    expression: Expr,
    group_keys: &[ProjectJoinedAnyGroupKey],
) -> Checked<Option<ProjectJoinedAnyGroupKey>> {
    let Some(reference) = _name_of(expression) else {
        return Ok(None);
    };
    let (resolutions, mut field_semantics, _) =
        _direct_field_resolution(ast, input_filter, &reference, false)?;
    if field_semantics.is_none() {
        // Only the exact LET value of a computed determinant selects that key.
        if let Some(
            ProjectJoinedNamespaceReferenceResolution::ProjectJoinedLetReferenceResolution(
                resolution,
            ),
        ) = resolutions.first()
        {
            let mut computed = group_keys.iter().filter(|key| {
                matches!(
                    key,
                    ProjectJoinedAnyGroupKey::ProjectJoinedComputedGroupKeyOccurrence(key)
                        if Arc::ptr_eq(&key.let_value(), &resolution.target)
                )
            });
            if let Some(first) = computed.next() {
                return Ok(computed.next().is_none().then(|| first.clone()));
            }
        }
        // A `let:` name that only renames a field selects that field's key, as
        // the field does.
        field_semantics = _direct_field_resolution(ast, input_filter, &reference, true)?.1;
    }
    let Some(field_semantics) = field_semantics else {
        return Ok(None);
    };
    let mut matches = group_keys.iter().filter(|key| {
        matches!(
            key,
            ProjectJoinedAnyGroupKey::ProjectJoinedGroupKeyOccurrence(key)
                if Arc::ptr_eq(&key.field_semantics, &field_semantics)
        )
    });
    let Some(first) = matches.next() else {
        return Ok(None);
    };
    Ok(matches.next().is_none().then(|| first.clone()))
}

/// py: `_project/project_joined_aggregation.py:1671`
#[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
pub fn _composition_output(
    ast: &Ast,
    input_filter: &Arc<ProjectConcreteJoinedRowFilter>,
    ordinal: i64,
    item: Id<SelectItem>,
    group_keys: &[ProjectJoinedAnyGroupKey],
    aggregates: &[Arc<ProjectJoinedAggregateOccurrence>],
) -> Checked<crate::py::ProjectJoinedStageOutputOccurrenceOrList> {
    use crate::py::ProjectJoinedStageOutputOccurrenceOrList as Composed;
    let expression = ast.get(item).expression;
    let invalid = || {
        Composed::List(vec![semantic_aggregates::deferred_composition_diagnostic(
            ast, expression,
        )])
    };
    let (Some(parts), Some(alias)) = (
        semantic_aggregates::aggregate_composition_leaves(ast, expression),
        ast.get(item).alias.as_ref(),
    ) else {
        return Ok(invalid());
    };
    let calls: Vec<Expr> = parts
        .iter()
        .copied()
        .filter(|part| semantic_aggregates::is_semantic_aggregate_call(ast, *part))
        .collect();
    if !calls.iter().copied().eq(aggregates
        .iter()
        .map(|aggregate| Expr::CallExpr(aggregate.call)))
    {
        return Ok(Composed::List(Vec::new()));
    }
    let definition = _definition(input_filter)?;
    let grouped = _group_by_clause(ast, &definition).is_some();
    // Without GROUP BY an output with no aggregate is a row projection
    // (PIE-S2312), as in a single file.
    if calls.is_empty() && !grouped {
        return Ok(Composed::List(Vec::new()));
    }
    let mut keys: IndexMap<Expr, ProjectJoinedAnyGroupKey> = IndexMap::new();
    let mut diagnostics: Vec<Arc<Diagnostic>> = Vec::new();
    let mut values: IndexMap<Expr, Arc<ValueType>> = aggregates
        .iter()
        .map(|aggregate| {
            (
                Expr::CallExpr(aggregate.call),
                aggregate.result_value_type.clone(),
            )
        })
        .collect();
    for &part in &parts {
        match part {
            Expr::NameExpr(_) | Expr::DottedNameExpr(_) => {
                match _group_key_expression(ast, input_filter, part, group_keys)? {
                    None => {
                        let Some(reference) = _name_of(part) else {
                            return Ok(invalid());
                        };
                        let (resolutions, input_field, reads_let) =
                            _direct_field_resolution(ast, input_filter, &reference, false)?;
                        diagnostics.push(if input_field.is_none() && !reads_let {
                            _direct_read_diagnostic(ast, input_filter, &reference, &resolutions, "")
                        } else {
                            semantic_group_by::_non_grouped_projection_diagnostic(
                                ast,
                                &_semantic_name(&reference),
                                input_field.is_some_and(|field| {
                                    semantic_aggregates::is_supported_extrema_argument(
                                        &field.scalar_field.value_type,
                                    )
                                }),
                            )
                        });
                    }
                    Some(key) => {
                        values.insert(part, _any_key_parts(&key).1.clone());
                        keys.insert(part, key);
                    }
                }
            }
            // SELECT parameters remain owned by the existing PIE-S2355 gate.
            Expr::ParameterRefExpr(_) => {
                return Ok(invalid());
            }
            _ => {}
        }
    }
    if !diagnostics.is_empty() {
        return Ok(Composed::List(diagnostics));
    }
    let result_type = _infer_composition(ast, expression, &mut values, &mut diagnostics);
    if !diagnostics.is_empty() {
        return Ok(Composed::List(diagnostics));
    }
    if result_type.kind != ValueTypeKind::Known
        || result_type.resolved_type.kind != TypeKind::Builtin
    {
        return Ok(invalid());
    }
    let leaves = aggregates
        .iter()
        .map(|aggregate| {
            Arc::new(ProjectAggregateLeafFact {
                call: aggregate.call,
                function: aggregate.function_name.clone(),
                argument_value_types: _aggregate_argument_value_types(aggregate),
                result_value_type: aggregate.result_value_type.clone(),
            })
        })
        .collect();
    let fact = ProjectAggregateCompositionResultFact {
        expression,
        output_name: alias.clone(),
        grouped,
        location: _expression_location(
            ast,
            expression,
            &input_filter.entry.owner.identity.module_path,
        ),
        leaves,
        expression_value_types: values,
    };
    let occurrence = ProjectJoinedStageOutputOccurrence {
        input_filter: input_filter.clone(),
        selected_output_ordinal: ordinal,
        item,
        output_name: alias.clone(),
        role: ProjectJoinedStageOutputRole::AggregateResult,
        value_type: result_type,
        group_key: None,
        aggregate: None,
        composition: Some(Arc::new(fact)),
        composition_aggregates: aggregates.to_vec(),
        composition_group_keys: keys,
    };
    if occurrence.__post_init__(ast).is_err() {
        return Ok(invalid());
    }
    Ok(Composed::ProjectJoinedStageOutputOccurrence(Arc::new(
        occurrence,
    )))
}

/// py: `_project/project_joined_aggregation.py:1764`
pub fn _build_stage_outputs(
    ast: &mut Ast,
    input_filter: &Arc<ProjectConcreteJoinedRowFilter>,
    mode: ProjectJoinedAggregationMode,
    group_keys: &[ProjectJoinedAnyGroupKey],
    aggregate_results: &[ProjectJoinedAggregateResult],
    aggregates: &[Arc<ProjectJoinedAggregateOccurrence>],
) -> Checked<(
    Vec<Arc<ProjectJoinedStageOutputOccurrence>>,
    Vec<Arc<ProjectJoinedSelectedOutputIssue>>,
)> {
    let mut scalar = Vec::new();
    let (outputs, mut issues) = _stage_outputs(
        ast,
        input_filter,
        mode,
        group_keys,
        aggregate_results,
        aggregates,
        &mut scalar,
    )?;
    // A grouped scalar item's PIE-S2319 stands beside the item's own errors,
    // in single-file order (its analysis needs the arena mutably).
    let facts = input_filter
        .completion
        .plan
        .semantic_facts
        .find_owner(&input_filter.entry.owner);
    for (index, item) in scalar {
        let found = &issues[index];
        let expression = ast.get(item).expression;
        let read_types = (facts.len() == 1).then(|| facts[0].scalar_read_types(ast));
        let analysis = analyze_project_joined_namespace_expression(
            ast,
            &input_filter.namespace,
            expression,
            read_types.as_ref(),
        );
        let mut diagnostics = analysis.diagnostics().to_vec();
        diagnostics.extend(found.diagnostics.iter().cloned());
        diagnostics.sort_by_key(pietto_semantic::semantic::analyzer::_diagnostic_order);
        let issue = ProjectJoinedSelectedOutputIssue {
            input_filter: input_filter.clone(),
            selected_output_ordinal: found.selected_output_ordinal,
            item: found.item,
            kind: found.kind,
            diagnostics,
        };
        issue.__post_init__(ast)?;
        issues[index] = Arc::new(issue);
    }
    Ok((outputs, issues))
}

/// `_build_stage_outputs` before its grouped scalar items' own errors, whose
/// issue indexes it adds to `scalar`.
fn _stage_outputs(
    ast: &Ast,
    input_filter: &Arc<ProjectConcreteJoinedRowFilter>,
    mode: ProjectJoinedAggregationMode,
    group_keys: &[ProjectJoinedAnyGroupKey],
    aggregate_results: &[ProjectJoinedAggregateResult],
    aggregates: &[Arc<ProjectJoinedAggregateOccurrence>],
    scalar: &mut Vec<(usize, Id<SelectItem>)>,
) -> Checked<(
    Vec<Arc<ProjectJoinedStageOutputOccurrence>>,
    Vec<Arc<ProjectJoinedSelectedOutputIssue>>,
)> {
    use ProjectJoinedSelectedOutputIssueKind as Kind;
    let definition = _definition(input_filter)?;
    if mode == ProjectJoinedAggregationMode::Absent {
        return Ok((Vec::new(), Vec::new()));
    }
    let mut outputs: Vec<Arc<ProjectJoinedStageOutputOccurrence>> = Vec::new();
    let mut issues: Vec<Arc<ProjectJoinedSelectedOutputIssue>> = Vec::new();
    let issue = |ordinal: Option<i64>, item: Option<Id<SelectItem>>, kind, diagnostics| {
        let issue = ProjectJoinedSelectedOutputIssue {
            input_filter: input_filter.clone(),
            selected_output_ordinal: ordinal,
            item,
            kind,
            diagnostics,
        };
        issue.__post_init__(ast)?;
        Ok(Arc::new(issue))
    };
    let output = |ordinal: i64,
                  item: Id<SelectItem>,
                  output_name: String,
                  role,
                  value_type,
                  group_key,
                  aggregate| {
        let output = ProjectJoinedStageOutputOccurrence {
            input_filter: input_filter.clone(),
            selected_output_ordinal: ordinal,
            item,
            output_name,
            role,
            value_type,
            group_key,
            aggregate,
            composition: None,
            composition_aggregates: Vec::new(),
            composition_group_keys: IndexMap::new(),
        };
        output
            .__post_init__(ast)
            .map(|()| Arc::new(output))
            .map_err(|_| {
                issue(
                    Some(ordinal),
                    Some(item),
                    Kind::GroupedScalarProjection,
                    vec![semantic_aggregates::deferred_composition_diagnostic(
                        ast,
                        ast.get(item).expression,
                    )],
                )
            })
    };
    let mut seen_names: HashSet<String> = HashSet::new();
    let mut non_aggregate_items: Vec<(i64, Id<SelectItem>)> = Vec::new();
    for (ordinal, &item) in _select_items(ast, &definition).iter().enumerate() {
        let ordinal = ordinal as i64;
        let expression = ast.get(item).expression;
        let output_name = _projection_output_name(ast, item);
        if let Some(output_name) = &output_name {
            if seen_names.contains(output_name) {
                issues.push(issue(
                    Some(ordinal),
                    Some(item),
                    Kind::DuplicateOutputName,
                    vec![semantic_group_by::_duplicate_projection_diagnostic(
                        ast,
                        item,
                        output_name,
                    )],
                )?);
                continue;
            }
            seen_names.insert(output_name.clone());
        }
        if matches!(expression, Expr::WindowExpr(_)) {
            // Beside an aggregate without GROUP BY a window is a row
            // projection, as a single file counts it (PIE-S2312); the list is
            // read only by that GLOBAL-mode check below.
            non_aggregate_items.push((ordinal, item));
            continue;
        }
        let item_aggregates: Vec<Arc<ProjectJoinedAggregateOccurrence>> = aggregates
            .iter()
            .filter(|aggregate| aggregate.item == item)
            .cloned()
            .collect();
        if semantic_aggregates::is_semantic_aggregate_call(ast, expression) {
            if let ([aggregate], Some(output_name)) = (item_aggregates.as_slice(), &output_name) {
                match output(
                    ordinal,
                    item,
                    output_name.clone(),
                    ProjectJoinedStageOutputRole::AggregateResult,
                    aggregate.result_value_type.clone(),
                    None,
                    Some(aggregate.clone()),
                ) {
                    Ok(value) => outputs.push(value),
                    Err(blocker) => issues.push(blocker?),
                }
            }
            continue;
        }
        let key = _group_key_projection(ast, input_filter, item, group_keys)?;
        if output_name.is_some()
            && key.is_none()
            && semantic_aggregates::aggregate_composition_leaves(ast, expression).is_some()
        {
            match _composition_output(ast, input_filter, ordinal, item, group_keys, &item_aggregates)?
            {
                crate::py::ProjectJoinedStageOutputOccurrenceOrList::ProjectJoinedStageOutputOccurrence(composed) => {
                    outputs.push(composed);
                    continue;
                }
                crate::py::ProjectJoinedStageOutputOccurrenceOrList::List(composed) => {
                    if semantic_aggregates::contains_semantic_aggregate(ast, expression) {
                        if !composed.is_empty() {
                            issues.push(issue(
                                Some(ordinal),
                                Some(item),
                                Kind::GroupedScalarProjection,
                                composed,
                            )?);
                        }
                        continue;
                    }
                }
            }
        }
        if semantic_aggregates::contains_semantic_aggregate(ast, expression) {
            continue;
        }
        if matches!(expression, Expr::CollectRelationExpr(_)) {
            issues.push(issue(
                Some(ordinal),
                Some(item),
                Kind::CollectReadProjection,
                Vec::new(),
            )?);
            continue;
        }
        let nested = _nested_field_reads(ast, input_filter, expression)?;
        if !nested.is_empty() {
            issues.push(issue(
                Some(ordinal),
                Some(item),
                Kind::NestedFieldProjection,
                nested,
            )?);
            continue;
        }
        non_aggregate_items.push((ordinal, item));
        if mode == ProjectJoinedAggregationMode::Global {
            continue;
        }
        if let (Some(key), Some(output_name)) = (key, output_name) {
            // A key passed to a def must fit the parameter (PIE-S2395).
            let value_type = _any_key_parts(&key).1.clone();
            let mut unfit = Vec::new();
            _check_inlined_argument(ast, expression, value_type.clone(), &mut unfit, None, None);
            if !unfit.is_empty() {
                issues.push(issue(
                    Some(ordinal),
                    Some(item),
                    Kind::DefArgumentMismatch,
                    unfit,
                )?);
                continue;
            }
            match output(
                ordinal,
                item,
                output_name,
                ProjectJoinedStageOutputRole::GroupKey,
                value_type,
                Some(key),
                None,
            ) {
                Ok(value) => outputs.push(value),
                Err(blocker) => issues.push(blocker?),
            }
            continue;
        }
        let (issue_kind, diagnostic) = match _name_of(expression) {
            Some(reference) => {
                let (resolutions, field_semantics, reads_let) =
                    _direct_field_resolution(ast, input_filter, &reference, false)?;
                if reads_let {
                    (Kind::LetReadProjection, None)
                } else if field_semantics.is_none() {
                    let name = semantic_group_by::_field_text(ast, &_semantic_name(&reference));
                    // As a single file's `grouped_let_select_hint`: a key that
                    // names it reports it instead.
                    let keyed = _group_by_clause(ast, &definition).is_some_and(|clause| {
                        ast.get(clause).items.iter().any(|key| {
                            semantic_group_by::_field_text(
                                ast,
                                &_semantic_name(&_key(ast.get(*key).key)),
                            ) == name
                        })
                    });
                    (
                        Kind::UnknownGroupKeyProjection,
                        Some(_direct_read_diagnostic(
                            ast,
                            input_filter,
                            &reference,
                            &resolutions,
                            &if keyed {
                                String::new()
                            } else {
                                semantic_group_by::no_key_hint(&name)
                            },
                        )),
                    )
                } else {
                    (
                        Kind::NonGroupedFieldProjection,
                        Some(semantic_group_by::_non_grouped_projection_diagnostic(
                            ast,
                            &_semantic_name(&reference),
                            field_semantics.as_ref().is_some_and(|field| {
                                semantic_aggregates::is_supported_extrema_argument(
                                    &field.scalar_field.value_type,
                                )
                            }),
                        )),
                    )
                }
            }
            None => {
                scalar.push((issues.len(), item));
                (
                    Kind::GroupedScalarProjection,
                    Some(semantic_group_by::_scalar_grouped_projection_diagnostic(
                        ast, expression,
                    )),
                )
            }
        };
        issues.push(issue(
            Some(ordinal),
            Some(item),
            issue_kind,
            diagnostic.into_iter().collect(),
        )?);
    }

    if mode == ProjectJoinedAggregationMode::Global
        && !aggregates.is_empty()
        && !non_aggregate_items.is_empty()
    {
        let first = &aggregates[0];
        issues.push(issue(
            Some(first.selected_output_ordinal),
            Some(first.item),
            Kind::MixedGlobalRowProjection,
            vec![semantic_aggregates::mixed_projection_diagnostic(
                ast,
                Expr::CallExpr(first.call),
            )],
        )?);
    }
    if mode == ProjectJoinedAggregationMode::Grouped
        && aggregate_results.is_empty()
        && issues.is_empty()
    {
        let relation = _derived_relation(&definition);
        issues.push(issue(
            None,
            None,
            Kind::PureGrouping,
            vec![semantic_group_by::_pure_grouped_output_deferred_diagnostic(
                ast, &relation,
            )],
        )?);
    }
    Ok((outputs, issues))
}

/// py: `_project/project_joined_aggregation.py:1991`
pub fn _value_class_for_input_field(
    properties: &Arc<ProjectIROutputRelationalProperties>,
    field_semantics: &Arc<ProjectJoinedRowFieldSemantics>,
) -> Checked<Arc<ProjectIROutputValueClass>> {
    let matches: Vec<_> = properties
        .value_classes
        .iter()
        .filter(|value_class| {
            value_class
                .members
                .iter()
                .any(|member| Arc::ptr_eq(member, &field_semantics.input_field))
        })
        .collect();
    if matches.len() != 1 {
        return Err(value_error(
            "Group field requires one exact input value class.",
        ));
    }
    Ok(matches[0].clone())
}

/// py: `_project/project_joined_aggregation.py:2005`
pub fn _value_class_set(
    properties: &Arc<ProjectIROutputRelationalProperties>,
    classes: &[Arc<ProjectIROutputValueClass>],
) -> Arc<ProjectIROutputValueClassSet> {
    ProjectIROutputValueClassSet::new(
        &properties.fd_index,
        properties
            .fd_index
            .universe
            .iter()
            .filter(|value_class| classes.iter().any(|item| Arc::ptr_eq(item, value_class)))
            .cloned()
            .collect(),
    )
}

/// py: `_project/project_joined_aggregation.py:2021` (`eq=False`: identity)
///
/// Complete STRICT-FD protection evidence for one exact JOIN input use.
pub struct ProjectJoinedGroupProtection {
    pub input_filter: Arc<ProjectConcreteJoinedRowFilter>,
    pub input_properties: Arc<ProjectIROutputRelationalProperties>,
    pub introduction_use: Arc<ProjectIRJoinInputUseOccurrence>,
    pub group_keys: Vec<Arc<ProjectJoinedGroupKeyOccurrence>>,
    pub computed_keys: Vec<Arc<ProjectJoinedComputedGroupKeyOccurrence>>,
    pub seed: Arc<ProjectIROutputValueClassSet>,
    pub strict_keys: Vec<Arc<ProjectIROutputCandidateKey>>,
    pub determinations: Vec<Arc<ProjectIROutputDeterminationResult>>,
    pub protected_factors: Vec<ProjectGrainFactorIdentity>,
}
impl PartialEq for ProjectJoinedGroupProtection {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectJoinedGroupProtection {}
impl std::hash::Hash for ProjectJoinedGroupProtection {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectJoinedGroupProtection {
    /// py: line 2042
    pub fn __post_init__(&self) -> Result<(), pyvalue::PyError> {
        let reads_root = |read: &Arc<ProjectJoinedRowFieldSemantics>| {
            Arc::ptr_eq(&read.input_properties, &self.input_properties)
                && Arc::ptr_eq(&read.introduction_use(), &self.introduction_use)
        };
        let strict: Vec<_> = self
            .input_properties
            .keys
            .iter()
            .filter(|key| key.strength == ProjectRowUniquenessStrength::Strict)
            .cloned()
            .collect();
        if (self.group_keys.is_empty() && self.computed_keys.is_empty())
            || self.group_keys.iter().any(|key| {
                !Arc::ptr_eq(&key.input_filter, &self.input_filter)
                    || !reads_root(&key.field_semantics)
            })
            // A computed key is recorded on every JOIN side it reads; it never contributes
            // a seed class, so it can never prove a STRICT key.
            || self.computed_keys.iter().any(|key| {
                !Arc::ptr_eq(&key.input_filter, &self.input_filter)
                    || !key.field_dependencies.iter().any(reads_root)
            })
            || !Arc::ptr_eq(&self.seed.index, &self.input_properties.fd_index)
            || !_same_arcs(&self.strict_keys, &strict)
            || self.determinations.len() != self.strict_keys.len()
            || self
                .determinations
                .iter()
                .zip(&self.strict_keys)
                .any(|(determination, key)| {
                    // A key's classes are a set (`set(...) != set(...)`).
                    let (requested, determinants) =
                        (&determination.requested.classes, &key.determinants);
                    !requested.iter().all(|c| determinants.iter().any(|d| Arc::ptr_eq(c, d)))
                        || !determinants.iter().all(|d| requested.iter().any(|c| Arc::ptr_eq(c, d)))
                })
        {
            return Err(value_error(
                "Group protection requires complete exact key evidence.",
            ));
        }
        let proven = self.determinations.iter().any(|determination| {
            determination.status == ProjectIROutputDeterminationStatus::Proven
        });
        let expected_protected = if proven {
            _localized_input_factors(
                &self.input_properties.grain,
                &IntroductionUse::ProjectIRJoinInputUseOccurrence(self.introduction_use.clone()),
                &self
                    .input_filter
                    .joined_semantics
                    .multifact_region()
                    .final_properties
                    .relational
                    .grain,
            )?
        } else {
            Vec::new()
        };
        if self.determinations.iter().any(|determination| {
            !Arc::ptr_eq(&determination.seed.index, &self.input_properties.fd_index)
                || !Arc::ptr_eq(&determination.seed, &self.seed)
        }) || self.protected_factors != expected_protected
        {
            return Err(value_error(
                "Protected factors require a proven STRICT key.",
            ));
        }
        Ok(())
    }
}

/// One JOIN-side root of `_protection_members`: its properties and use, the direct keys of
/// that root and the computed keys reading it.
pub type ProjectJoinedProtectionMember = (
    Arc<ProjectIROutputRelationalProperties>,
    Arc<ProjectIRJoinInputUseOccurrence>,
    Vec<Arc<ProjectJoinedGroupKeyOccurrence>>,
    Vec<Arc<ProjectJoinedComputedGroupKeyOccurrence>>,
);

/// py: `_project/project_joined_aggregation.py:2110`
///
/// Every JOIN-side root the keys read, in key/dependency order, with the direct keys of
/// that root and the computed keys reading it.
pub fn _protection_members(
    group_keys: &[ProjectJoinedAnyGroupKey],
) -> Vec<ProjectJoinedProtectionMember> {
    let reads = |key: &ProjectJoinedAnyGroupKey| match key {
        ProjectJoinedAnyGroupKey::ProjectJoinedGroupKeyOccurrence(key) => {
            vec![key.field_semantics.clone()]
        }
        ProjectJoinedAnyGroupKey::ProjectJoinedComputedGroupKeyOccurrence(key) => {
            key.field_dependencies.clone()
        }
    };
    let mut roots: Vec<(
        Arc<ProjectIROutputRelationalProperties>,
        Arc<ProjectIRJoinInputUseOccurrence>,
    )> = Vec::new();
    for key in group_keys {
        for read in reads(key) {
            let root = (read.input_properties.clone(), read.introduction_use());
            if !roots.iter().any(|retained| {
                Arc::ptr_eq(&retained.0, &root.0) && Arc::ptr_eq(&retained.1, &root.1)
            }) {
                roots.push(root);
            }
        }
    }
    roots
        .into_iter()
        .map(|(properties, introduction_use)| {
            let reads_root = |read: &Arc<ProjectJoinedRowFieldSemantics>| {
                Arc::ptr_eq(&read.input_properties, &properties)
                    && Arc::ptr_eq(&read.introduction_use(), &introduction_use)
            };
            let direct = group_keys
                .iter()
                .filter_map(|key| match key {
                    ProjectJoinedAnyGroupKey::ProjectJoinedGroupKeyOccurrence(key)
                        if reads_root(&key.field_semantics) =>
                    {
                        Some(key.clone())
                    }
                    _ => None,
                })
                .collect();
            let computed = group_keys
                .iter()
                .filter_map(|key| match key {
                    ProjectJoinedAnyGroupKey::ProjectJoinedComputedGroupKeyOccurrence(key)
                        if key.field_dependencies.iter().any(reads_root) =>
                    {
                        Some(key.clone())
                    }
                    _ => None,
                })
                .collect();
            (properties, introduction_use, direct, computed)
        })
        .collect()
}

/// py: `_project/project_joined_aggregation.py:2164`
pub fn _build_group_protections(
    input_filter: &Arc<ProjectConcreteJoinedRowFilter>,
    group_keys: &[ProjectJoinedAnyGroupKey],
) -> Checked<Vec<Arc<ProjectJoinedGroupProtection>>> {
    let region = input_filter.joined_semantics.multifact_region();
    let final_grain = &region.final_properties.relational.grain;
    _protection_members(group_keys)
        .into_iter()
        .map(
            |(properties, introduction_use, local_keys, computed_keys)| {
                let classes: Vec<_> = local_keys
                    .iter()
                    .map(|key| _value_class_for_input_field(&properties, &key.field_semantics))
                    .collect::<Checked<_>>()?;
                let (seed, strict_keys, determinations, protected) = resolved_group_protection(
                    &properties,
                    &IntroductionUse::ProjectIRJoinInputUseOccurrence(introduction_use.clone()),
                    final_grain,
                    &classes,
                )?;
                let protection = ProjectJoinedGroupProtection {
                    input_filter: input_filter.clone(),
                    input_properties: properties,
                    introduction_use,
                    group_keys: local_keys,
                    computed_keys,
                    seed,
                    strict_keys,
                    determinations,
                    protected_factors: protected,
                };
                protection.__post_init__()?;
                Ok(Arc::new(protection))
            },
        )
        .collect()
}

/// py: `_project/project_joined_aggregation.py:2196`
#[allow(clippy::mutable_key_type)] // identities hash by value; no lock is read
pub fn _ordered_factors(
    final_factors: &[ProjectGrainFactorIdentity],
    values: &[ProjectGrainFactorIdentity],
) -> Checked<Vec<ProjectGrainFactorIdentity>> {
    let selected: HashSet<_> = values.iter().collect();
    let ordered: Vec<_> = final_factors
        .iter()
        .filter(|factor| selected.contains(factor))
        .cloned()
        .collect();
    if ordered.len() != selected.len() {
        return Err(value_error(
            "Contextual factors require the exact final grain universe.",
        ));
    }
    Ok(ordered)
}

/// py: `_project/project_joined_aggregation.py:2207`
pub fn _argument_factors(
    ast: &Ast,
    aggregate: &Arc<ProjectJoinedAggregateOccurrence>,
) -> Checked<Vec<ProjectGrainFactorIdentity>> {
    let final_grain = aggregate
        .input_filter
        .joined_semantics
        .property_bridge
        .grain();
    let dependencies: Vec<_> = aggregate
        .field_dependencies
        .iter()
        .map(|dependency| {
            (
                dependency.field_semantics.input_properties.grain.clone(),
                IntroductionUse::ProjectIRJoinInputUseOccurrence(
                    dependency.field_semantics.introduction_use(),
                ),
            )
        })
        .collect();
    resolved_argument_factors(
        &final_grain,
        &aggregate.function_name,
        !ast.get(aggregate.call).arguments.is_empty(),
        &dependencies,
    )
}

/// py: `_project/project_joined_aggregation.py:2225`
pub fn _null_propagating_call(name: &str) -> bool {
    use pietto_semantic::semantic::catalog::{BUILTIN_FUNCTIONS, CIVIL_DATE_PART_NAMES};
    BUILTIN_FUNCTIONS.contains_key(name)
        || CIVIL_DATE_PART_NAMES.contains(&name)
        || matches!(name, "sign" | "months_between" | "concat")
}

/// An Int constant of `expression_values` (Python's unbounded `int`): sign and canonical
/// decimal digits.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct IntConst {
    negative: bool,
    digits: String,
}
impl IntConst {
    /// The value of a literal `int`.
    pub fn from_pyint(value: &pyvalue::PyInt) -> Self {
        Self::from_decimal(&value.decimal_unlimited())
    }
    /// A canonical decimal (`-` then digits, no leading zeros) or an `i64`.
    pub fn from_decimal(text: &str) -> Self {
        let (negative, digits) = match text.strip_prefix('-') {
            Some(digits) => (true, digits),
            None => (false, text),
        };
        let digits = digits.trim_start_matches('0');
        let digits = if digits.is_empty() { "0" } else { digits };
        Self {
            negative: negative && digits != "0",
            digits: digits.to_owned(),
        }
    }
    /// `-self`.
    pub fn neg(&self) -> Self {
        Self {
            negative: !self.negative && self.digits != "0",
            digits: self.digits.clone(),
        }
    }
    /// The decimal text Python's `str()` gives.
    pub fn decimal(&self) -> String {
        if self.negative {
            format!("-{}", self.digits)
        } else {
            self.digits.clone()
        }
    }
}
impl Ord for IntConst {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        let magnitude = self
            .digits
            .len()
            .cmp(&other.digits.len())
            .then_with(|| self.digits.cmp(&other.digits));
        match (self.negative, other.negative) {
            (false, false) => magnitude,
            (true, true) => magnitude.reverse(),
            (true, false) => std::cmp::Ordering::Less,
            (false, true) => std::cmp::Ordering::Greater,
        }
    }
}
impl PartialOrd for IntConst {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

/// py: `_project/project_joined_aggregation.py:2229`: one thing an expression can be in the
/// rows asked about: `_NULL`, `True`, `False`, `("int", n)` or `_VALUE`.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Atom {
    Null,
    Bool(bool),
    Int(IntConst),
    Value,
}

/// A `frozenset` of [`Atom`]s.
pub type Values = BTreeSet<Atom>;

/// py: `_project/project_joined_aggregation.py:2235`
pub fn _only_null() -> Values {
    BTreeSet::from([Atom::Null])
}

/// py: `_project/project_joined_aggregation.py:2236`
pub fn _unknown() -> Values {
    BTreeSet::from([Atom::Null, Atom::Bool(true), Atom::Bool(false), Atom::Value])
}

fn _bools(values: &[bool]) -> Values {
    values.iter().map(|value| Atom::Bool(*value)).collect()
}

/// py: `_project/project_joined_aggregation.py:2237`
pub const _COMPARISONS: [&str; 6] = ["==", "!=", "<", "<=", ">", ">="];

/// py: `_project/project_joined_aggregation.py:2238`
pub fn _flipped(operator: &str) -> Option<&'static str> {
    match operator {
        "==" => Some("=="),
        "<" => Some(">"),
        "<=" => Some(">="),
        ">" => Some("<"),
        ">=" => Some("<="),
        _ => None,
    }
}

/// py: `_project/project_joined_aggregation.py:2241`
///
/// The SQL truth values a condition of these values can take.
pub fn _truths(values: &Values) -> Values {
    let mut out = Values::new();
    for atom in values {
        match atom {
            Atom::Null | Atom::Bool(_) => {
                out.insert(atom.clone());
            }
            _ => out.extend(_bools(&[true, false])),
        }
    }
    out
}

/// py: `_project/project_joined_aggregation.py:2253`
pub fn always_null(values: &Values) -> bool {
    *values == _only_null()
}

/// py: `_project/project_joined_aggregation.py:2257`
pub fn never_true(values: &Values) -> bool {
    !_truths(values).contains(&Atom::Bool(true))
}

/// py: `_project/project_joined_aggregation.py:2261`
pub fn _compared(operator: &str, left: &Atom, right: &Atom) -> Checked<Vec<Atom>> {
    Ok(match (left, right) {
        (Atom::Null, _) | (_, Atom::Null) => vec![Atom::Null],
        (Atom::Int(a), Atom::Int(b)) => vec![Atom::Bool(match operator {
            "==" => a == b,
            "!=" => a != b,
            "<" => a < b,
            "<=" => a <= b,
            ">" => a > b,
            ">=" => a >= b,
            _ => return Err(value_error("Invalid comparison operator.")),
        })],
        (Atom::Bool(a), Atom::Bool(b)) if matches!(operator, "==" | "!=") => {
            vec![Atom::Bool((a == b) == (operator == "=="))]
        }
        _ => vec![Atom::Bool(true), Atom::Bool(false)],
    })
}

/// py: `_project/project_joined_aggregation.py:2281`
pub fn _comparison(operator: &str, left: &Values, right: &Values) -> Checked<Values> {
    let mut values = Values::new();
    for a in left {
        for b in right {
            values.extend(_compared(operator, a, b)?);
        }
    }
    Ok(values)
}

/// py: `_project/project_joined_aggregation.py:2287`
pub fn _logical(token: &str, left: &Values, right: &Values) -> Values {
    let mut out = Values::new();
    for a in _truths(left) {
        for b in _truths(right) {
            let atom = if token == "and" && (a == Atom::Bool(false) || b == Atom::Bool(false)) {
                Atom::Bool(false)
            } else if token == "or" && (a == Atom::Bool(true) || b == Atom::Bool(true)) {
                Atom::Bool(true)
            } else if a == Atom::Null || b == Atom::Null {
                Atom::Null
            } else {
                Atom::Bool(token == "and")
            };
            out.insert(atom);
        }
    }
    out
}

/// py: `_project/project_joined_aggregation.py:2300`
pub fn _constant(values: &Values) -> Option<IntConst> {
    match values.iter().collect::<Vec<_>>().as_slice() {
        [Atom::Int(value)] => Some(value.clone()),
        _ => None,
    }
}

/// py: `_project/project_joined_aggregation.py:2308`
///
/// What an operation (compiled operator names) can be, from what each operand can be, by
/// the SQL rules: three-valued `and`, `or` and `not`; `is null` and its negation; a
/// comparison of two Int or two Bool constants is decided; `between` as two comparisons;
/// `in ()` is FALSE and `not in ()` TRUE; a conditional takes each branch its condition
/// allows; `coalesce` its first non-NULL operand; `nullif` is NULL when its first operand is
/// or both read the same field (`same_reads`); a sign, arithmetic, a cast and another
/// builtin are NULL with an operand that is, and else may be NULL (a quotient or remainder
/// also with operands that are not); anything else may be anything.
pub fn operation_values(
    role: &str,
    token: &str,
    operands: &[Values],
    same_reads: bool,
) -> Checked<Values> {
    let valid = match role {
        "not" | "unary" | "null_test" | "cast" => operands.len() == 1,
        "binary" | "comparison" => operands.len() == 2,
        "membership" => !operands.is_empty(),
        _ => true,
    };
    if !valid {
        return Err(value_error("Invalid operand count in aggregate evidence."));
    }
    let nulled = operands.iter().any(always_null);
    if role == "not" {
        return Ok(_truths(&operands[0])
            .into_iter()
            .map(|truth| match truth {
                Atom::Bool(value) => Atom::Bool(!value),
                other => other,
            })
            .collect());
    }
    if role == "binary" && matches!(token, "and" | "or") {
        return Ok(_logical(token, &operands[0], &operands[1]));
    }
    if role == "null_test" {
        let value = &operands[0];
        let mut nulls = Values::new();
        if value.contains(&Atom::Null) {
            nulls.insert(Atom::Bool(token == "is_null"));
        }
        if value.iter().any(|atom| *atom != Atom::Null) {
            nulls.insert(Atom::Bool(token != "is_null"));
        }
        return Ok(nulls);
    }
    if role == "comparison" && _COMPARISONS.contains(&token) {
        return _comparison(token, &operands[0], &operands[1]);
    }
    if role == "between" {
        let [value, lower, upper] = operands else {
            return Err(value_error("between requires three operands"));
        };
        return Ok(_logical(
            "and",
            &_comparison(">=", value, lower)?,
            &_comparison("<=", value, upper)?,
        ));
    }
    if role == "membership" {
        if operands.len() == 1 {
            return Ok(_bools(&[token == "not_in"]));
        }
        let (value, options) = (&operands[0], &operands[1..]);
        if always_null(value) {
            return Ok(_only_null());
        }
        let found = _constant(value);
        let listed: Vec<_> = options.iter().map(_constant).collect();
        if let Some(found) = found.filter(|_| listed.iter().all(Option::is_some)) {
            return Ok(_bools(&[listed.contains(&Some(found)) == (token == "in")]));
        }
        let maybe = value.contains(&Atom::Null)
            || options.iter().any(|option| option.contains(&Atom::Null));
        let mut out = _bools(&[true, false]);
        if maybe {
            out.insert(Atom::Null);
        }
        return Ok(out);
    }
    if role == "conditional" {
        let [when_true, condition, when_false] = operands else {
            return Err(value_error("a conditional has three operands"));
        };
        let truths = _truths(condition);
        let mut out = if truths.contains(&Atom::Bool(true)) {
            when_true.clone()
        } else {
            Values::new()
        };
        if truths.iter().any(|truth| *truth != Atom::Bool(true)) {
            out.extend(when_false.iter().cloned());
        }
        return Ok(out);
    }
    if role == "scalar_call" && token == "coalesce" && !operands.is_empty() {
        let mut out = Values::new();
        for operand in operands {
            out.extend(operand.iter().filter(|atom| **atom != Atom::Null).cloned());
            if !operand.contains(&Atom::Null) {
                return Ok(out);
            }
        }
        out.insert(Atom::Null);
        return Ok(out);
    }
    if role == "scalar_call" && token == "nullif" && operands.len() == 2 {
        let (first, second) = (&operands[0], &operands[1]);
        let compared = _comparison("==", first, second)?;
        if always_null(first) || same_reads || compared == _bools(&[true]) {
            return Ok(_only_null());
        }
        if compared == _bools(&[false]) {
            return Ok(first.clone());
        }
        let mut out = first.clone();
        out.insert(Atom::Null);
        return Ok(out);
    }
    let operator_role = matches!(role, "unary" | "binary" | "comparison" | "cast");
    if nulled && (operator_role || (role == "scalar_call" && _null_propagating_call(token))) {
        return Ok(_only_null());
    }
    if role == "unary"
        && matches!(token, "-" | "+")
        && let Some(constant) = _constant(&operands[0])
    {
        let value = if token == "-" {
            constant.neg()
        } else {
            constant
        };
        return Ok(BTreeSet::from([Atom::Int(value)]));
    }
    if operator_role {
        let maybe = matches!(token, "/" | "%")
            || operands.iter().any(|operand| operand.contains(&Atom::Null));
        let mut out = BTreeSet::from([Atom::Value]);
        if maybe {
            out.insert(Atom::Null);
        }
        return Ok(out);
    }
    if role == "scalar_call" && _null_propagating_call(token) {
        return Ok(BTreeSet::from([Atom::Value, Atom::Null]));
    }
    Ok(_unknown())
}

/// A field's kept interval: `(lo, lo_open, hi, hi_open)`.
pub type Bound = (Option<IntConst>, bool, Option<IntConst>, bool);

/// py: `_project/project_joined_aggregation.py:2389`
///
/// The interval of a field that `field operator constant` keeps.
pub fn _bound(operator: &str, constant: IntConst) -> Checked<Bound> {
    Ok(match operator {
        ">" => (Some(constant), true, None, false),
        ">=" => (Some(constant), false, None, false),
        "<" => (None, false, Some(constant), true),
        "<=" => (None, false, Some(constant), false),
        "==" => (Some(constant.clone()), false, Some(constant), false),
        _ => return Err(value_error("Invalid comparison operator.")),
    })
}

/// py: `_project/project_joined_aggregation.py:2401`
pub fn _meet(first: &Bound, second: &Bound) -> Bound {
    let (mut lo, mut lo_open, mut hi, mut hi_open) = first.clone();
    let (other_lo, other_lo_open, other_hi, other_hi_open) = second;
    if let Some(other) = other_lo
        && lo.as_ref().is_none_or(|lo| other >= lo)
    {
        lo_open = *other_lo_open || (lo.as_ref() == Some(other) && lo_open);
        lo = Some(other.clone());
    }
    if let Some(other) = other_hi
        && hi.as_ref().is_none_or(|hi| other <= hi)
    {
        hi_open = *other_hi_open || (hi.as_ref() == Some(other) && hi_open);
        hi = Some(other.clone());
    }
    (lo, lo_open, hi, hi_open)
}

/// py: `_project/project_joined_aggregation.py:2413`
pub fn _empty(bound: &Bound) -> bool {
    match bound {
        (Some(lo), lo_open, Some(hi), hi_open) => lo > hi || (lo == hi && (*lo_open || *hi_open)),
        _ => false,
    }
}

/// The identity of a JOIN input use in a leaf key: the `Arc` address of the current
/// `ProjectIRJoinInputUseOccurrence`, or of the compiled use's `CompiledIRReference`.
pub type UseKey = usize;

/// `(use, field position)`: the field a read reads.
pub type LeafKey = (UseKey, i64);

/// A frozenset of uses (`nulls`, `maybe`).
pub type UseSet = BTreeSet<UseKey>;

/// Kept bounds of one answer.
pub type Bounds = HashMap<LeafKey, Bound>;

/// An `expression_values` answer: what a node can be, the field it reads, the bounds it
/// keeps.
pub type Answer = (Values, Option<LeafKey>, Option<Bounds>);

fn _merge_bounds(bounds: &mut Bounds, other: Option<&Bounds>) {
    for (key, bound) in other.into_iter().flatten() {
        let merged = match bounds.get(key) {
            Some(existing) => _meet(existing, bound),
            None => bound.clone(),
        };
        bounds.insert(*key, merged);
    }
}

/// py: `_project/project_joined_aggregation.py:2422`
///
/// The fields that conditions with these `expression_values` answers, TRUE together, hold
/// to one Int constant each.
pub fn _held(answers: &[Answer]) -> HashSet<LeafKey> {
    let mut bounds = Bounds::new();
    for (_, _, kept) in answers {
        _merge_bounds(&mut bounds, kept.as_ref());
    }
    bounds
        .into_iter()
        .filter(|(_, (lo, lo_open, hi, hi_open))| {
            lo.is_some() && lo == hi && !(*lo_open || *hi_open)
        })
        .map(|(key, _)| key)
        .collect()
}

/// A literal's value as `expression_values` reads it.
#[derive(Clone, Debug)]
pub enum Literal {
    None,
    Bool(bool),
    Int(IntConst),
    Other,
}

/// One `expression_values` node shape (`describe(node)`).
#[derive(Clone, Debug)]
pub enum Shape<K> {
    /// `("leaf", values, key)`.
    Leaf(Values, Option<LeafKey>),
    /// `("pass", node)`.
    Pass(K),
    /// `("literal", value)`.
    Literal(Literal),
    /// `("operation", role, token, operands)`.
    Operation(&'static str, String, Vec<K>),
    /// `("unknown",)`.
    Unknown,
}

/// py: `_project/project_joined_aggregation.py:2437`
///
/// What `root` can be, without recursion. A condition that compares one field with an Int
/// constant, or lists one in `in`, keeps the field's bounds; an `and` whose conjuncts keep
/// bounds that no value satisfies together is never TRUE. `memo` keeps each node's answer
/// for the caller.
pub fn expression_values<K: Clone + Eq + std::hash::Hash>(
    root: &K,
    describe: &mut dyn FnMut(&K) -> Checked<Shape<K>>,
    memo: &mut HashMap<K, Answer>,
) -> Checked<Values> {
    let mut active = HashSet::new();
    let mut pending = vec![(root.clone(), None)];
    while let Some((node, expanded)) = pending.pop() {
        if memo.contains_key(&node) {
            continue;
        }
        let ready = expanded.is_some();
        // Only a previously unseen node is described. Shared descendants
        // hit memo above and cycles fail before spending another visit.
        if !ready && !active.insert(node.clone()) {
            return Err(value_error("Cyclic aggregate expression evidence."));
        }
        let shape = match expanded {
            Some(shape) => shape,
            None => describe(&node)?,
        };
        let children: &[K] = match &shape {
            Shape::Pass(child) => std::slice::from_ref(child),
            Shape::Operation(role, _, operands)
                if !(*role == "membership" && operands.len() == 1) =>
            {
                operands
            }
            _ => &[],
        };
        if !children.is_empty() && !ready {
            // Keep the original shape for evaluation, without cloning the operand table.
            let parent = pending.len();
            pending.extend(children.iter().rev().map(|child| (child.clone(), None)));
            pending.insert(parent, (node, Some(shape)));
            continue;
        }
        active.remove(&node);
        let answer = match shape {
            Shape::Leaf(values, key) => (values, key, None),
            Shape::Literal(value) => {
                let values = match value {
                    Literal::None => _only_null(),
                    Literal::Bool(value) => _bools(&[value]),
                    Literal::Int(value) => BTreeSet::from([Atom::Int(value)]),
                    Literal::Other => BTreeSet::from([Atom::Value]),
                };
                (values, None, None)
            }
            Shape::Pass(child) => memo
                .get(&child)
                .cloned()
                .ok_or_else(|| value_error("Missing aggregate pass-through value."))?,
            Shape::Operation(role, ref token, ref nodes) => {
                let token = token.as_str();
                let mut answers: Vec<Answer> = children
                    .iter()
                    .map(|child| {
                        memo.get(child)
                            .cloned()
                            .ok_or_else(|| value_error("Missing aggregate operand."))
                    })
                    .collect::<Checked<_>>()?;
                // Empty membership ignores its operand. A zero-argument scalar
                // call has the value algebra's one empty input (including coalesce).
                if (role == "membership" && nodes.len() == 1)
                    || (role == "scalar_call" && nodes.is_empty())
                {
                    answers.push((Values::new(), None, None));
                }
                let keys: Vec<_> = answers.iter().map(|answer| answer.1).collect();
                let operands: Vec<Values> = answers.iter().map(|answer| answer.0.clone()).collect();
                let same_reads = keys.len() == 2 && keys[0].is_some() && keys[0] == keys[1];
                let mut values = operation_values(role, token, &operands, same_reads)?;
                let mut bounds = None;
                if role == "comparison"
                    && let Some(flipped) = _flipped(token)
                {
                    let ((left, left_key, _), (right, right_key, _)) = (&answers[0], &answers[1]);
                    if let (Some(key), Some(constant)) = (left_key, _constant(right)) {
                        bounds = Some(Bounds::from([(*key, _bound(token, constant)?)]));
                    } else if let (Some(key), Some(constant)) = (right_key, _constant(left)) {
                        bounds = Some(Bounds::from([(*key, _bound(flipped, constant)?)]));
                    }
                } else if role == "membership" && token == "in" && answers.len() == 2 {
                    if let (Some(key), Some(constant)) = (answers[0].1, _constant(&answers[1].0)) {
                        bounds = Some(Bounds::from([(key, _bound("==", constant)?)]));
                    }
                } else if role == "binary" && token == "and" {
                    let mut merged = answers[0].2.clone().unwrap_or_default();
                    _merge_bounds(&mut merged, answers[1].2.as_ref());
                    if merged.values().any(_empty) {
                        values.remove(&Atom::Bool(true));
                    }
                    bounds = (!merged.is_empty()).then_some(merged);
                }
                (values, None, bounds)
            }
            Shape::Unknown => (_unknown(), None, None),
        };
        memo.insert(node, answer);
    }
    memo.get(root)
        .map(|item| item.0.clone())
        .ok_or_else(|| value_error("Missing root aggregate value."))
}

/// A field read's values and the field it reads (`leaf(name)`).
pub type Leaf<'a> = dyn FnMut(NameExprOrDottedNameExpr) -> Checked<(Values, Option<LeafKey>)> + 'a;

/// py: `_project/project_joined_aggregation.py:2521`
///
/// `expression_values` shape of one written expression.
pub fn _syntax(ast: &Ast, node: Expr, leaf: &mut Leaf<'_>) -> Checked<Shape<Expr>> {
    let operation = |role: &'static str, token: &str, operands: Vec<Expr>| {
        Shape::Operation(role, token.to_owned(), operands)
    };
    Ok(match node {
        Expr::NameExpr(id) => {
            let (values, key) = leaf(NameExprOrDottedNameExpr::NameExpr(id))?;
            Shape::Leaf(values, key)
        }
        Expr::DottedNameExpr(id) => {
            let (values, key) = leaf(NameExprOrDottedNameExpr::DottedNameExpr(id))?;
            Shape::Leaf(values, key)
        }
        Expr::LiteralExpr(id) => Shape::Literal(match &ast.get(id).value {
            LiteralValue::None => Literal::None,
            LiteralValue::Bool(value) => Literal::Bool(*value),
            LiteralValue::Int(value) => Literal::Int(IntConst::from_pyint(value)),
            _ => Literal::Other,
        }),
        Expr::BinaryExpr(id) => {
            let item = ast.get(id);
            operation("binary", &item.operator, vec![item.left, item.right])
        }
        Expr::UnaryExpr(id) => {
            let item = ast.get(id);
            let role = if item.operator == "not" {
                "not"
            } else {
                "unary"
            };
            operation(role, &item.operator, vec![item.operand])
        }
        Expr::ComparisonExpr(id) => {
            let item = ast.get(id);
            operation("comparison", &item.operator, vec![item.left, item.right])
        }
        Expr::IsNullExpr(id) => {
            let item = ast.get(id);
            let token = if item.negated {
                "is_not_null"
            } else {
                "is_null"
            };
            operation("null_test", token, vec![item.value])
        }
        Expr::BetweenExpr(id) => {
            let item = ast.get(id);
            operation(
                "between",
                "between",
                vec![item.value, item.lower, item.upper],
            )
        }
        Expr::MembershipExpr(id) => {
            let item = ast.get(id);
            let token = if item.negated { "not_in" } else { "in" };
            let mut operands = vec![item.value];
            operands.extend(item.options.iter().copied());
            operation("membership", token, operands)
        }
        Expr::ConditionalExpr(id) => {
            let item = ast.get(id);
            operation(
                "conditional",
                "if_else",
                vec![item.when_true, item.condition, item.when_false],
            )
        }
        Expr::CastExpr(id) => {
            let item = ast.get(id);
            let token = format!("int_to_{}", ast.get(item.target).name.to_lowercase());
            operation("cast", &token, vec![item.value])
        }
        Expr::CallExpr(id) => match ast.get(id).callee {
            NameOrDotted::NameExpr(name) => operation(
                "scalar_call",
                &ast.get(name).name,
                ast.get(id).arguments.clone(),
            ),
            NameOrDotted::DottedNameExpr(_) => Shape::Unknown,
        },
        _ => Shape::Unknown,
    })
}

/// py: `_project/project_joined_aggregation.py:2558`
///
/// The `expression_values` answer of a written expression: what it can be, the field it
/// reads and the bounds it keeps; `leaf(name)` gives a name's values and the field it reads.
pub fn written_answer(ast: &Ast, expression: Expr, leaf: &mut Leaf<'_>) -> Checked<Answer> {
    let mut memo = HashMap::new();
    expression_values(
        &expression,
        &mut |node: &Expr| _syntax(ast, *node, leaf),
        &mut memo,
    )?;
    memo.remove(&expression)
        .ok_or_else(|| value_error("Missing root aggregate value."))
}

/// py: `_project/project_joined_aggregation.py:2579`
///
/// What a written expression can be (`written_answer`).
pub fn written_values(ast: &Ast, expression: Expr, leaf: &mut Leaf<'_>) -> Checked<Values> {
    Ok(written_answer(ast, expression, leaf)?.0)
}

/// LET answers of `_namespace_leaf`, by `(id(value), nulls, maybe)`.
pub type _KnownLetAnswers = HashMap<(usize, UseSet, UseSet), (Values, Option<LeafKey>)>;

/// An aggregate argument's type as a single file names it: a field declared through an alias
/// by that alias, with the type its definition writes, such as `Money (Decimal(15, 2))`.
fn _shown_argument_type(
    ast: &Ast,
    input_filter: &Arc<ProjectConcreteJoinedRowFilter>,
    argument: Expr,
    value_type: &ValueType,
) -> Checked<String> {
    let resolved = &value_type.resolved_type.name;
    let Some(reference) = _name_of(argument) else {
        return Ok(pietto_semantic::semantic::expressions::shown_type_name(
            ast, value_type,
        ));
    };
    let (_, field, _) = _direct_field_resolution(ast, input_filter, &reference, false)?;
    let written = field
        .and_then(|field| field.scalar_field.evidence.field_def)
        .map(|definition| ast.get(ast.get(definition).type_expr).name.clone());
    Ok(match written {
        Some(written) if written != *resolved => format!(
            "{written} ({})",
            crate::_project::aggregate_grouped_clause_facts::alias_base_text(ast, &written)
                .unwrap_or_else(|| resolved.clone())
        ),
        _ => pietto_semantic::semantic::expressions::shown_type_name(ast, value_type),
    })
}

fn _name_of(expression: Expr) -> Option<NameExprOrDottedNameExpr> {
    match expression {
        Expr::NameExpr(id) => Some(NameExprOrDottedNameExpr::NameExpr(id)),
        Expr::DottedNameExpr(id) => Some(NameExprOrDottedNameExpr::DottedNameExpr(id)),
        _ => None,
    }
}

/// py: `_project/project_joined_aggregation.py:2585`
///
/// Names of one joined namespace in the rows where the inputs of `nulls` are all
/// NULL-extended: a field of such an input is NULL, a field that its input declares never
/// None and that no JOIN of `maybe` may NULL-extend is not, and a LET value is what its
/// expression is. A LET value and the values it reads, directly or through others, are
/// answered in declaration order, so each reads only answers already known and a LET chain
/// needs no recursion. (Python returns the `leaf` closure; this is its state.)
pub struct _NamespaceLeaf<'a> {
    pub input_filter: &'a Arc<ProjectConcreteJoinedRowFilter>,
    pub namespace: Arc<ProjectJoinedScalarNamespace>,
    pub nulls: &'a UseSet,
    pub maybe: &'a UseSet,
}
impl _NamespaceLeaf<'_> {
    /// `leaf(expression)`.
    pub fn leaf(
        &self,
        ast: &Ast,
        known: &mut _KnownLetAnswers,
        expression: NameExprOrDottedNameExpr,
    ) -> Checked<(Values, Option<LeafKey>)> {
        let reference = Arc::new(ProjectScalarReferenceOccurrence::new(
            self.namespace
                .binding_environment
                .scalar_environment
                .clone(),
            expression,
        ));
        let key = |value: &Arc<ProjectJoinedLetValue>| {
            (
                Arc::as_ptr(value) as usize,
                self.nulls.clone(),
                self.maybe.clone(),
            )
        };
        Ok(
            match resolve_project_joined_namespace_reference(ast, &self.namespace, &reference) {
                ProjectJoinedNamespaceReferenceResolution::ProjectJoinedLetReferenceResolution(
                    resolution,
                ) => {
                    let target = &resolution.target;
                    if !known.contains_key(&key(target)) {
                        let mut read = HashSet::from([Arc::as_ptr(target)]);
                        let mut pending = vec![target.clone()];
                        while let Some(item) = pending.pop() {
                            for resolution in &item.resolutions {
                                if let ProjectJoinedNamespaceReferenceResolution::ProjectJoinedLetReferenceResolution(resolution) = resolution
                                && read.insert(Arc::as_ptr(&resolution.target)) {
                                    pending.push(resolution.target.clone());
                                }
                            }
                        }
                        for value in target.namespace.let_values.iter().chain([target]) {
                            if !read.contains(&Arc::as_ptr(value))
                                || known.contains_key(&key(value))
                            {
                                continue;
                            }
                            let inner = _NamespaceLeaf {
                                input_filter: self.input_filter,
                                namespace: value.namespace.clone(),
                                nulls: self.nulls,
                                maybe: self.maybe,
                            };
                            let written = value.occurrence.expression;
                            let answer = match _name_of(written) {
                                Some(name) => inner.leaf(ast, known, name)?,
                                None => (
                                    written_values(ast, written, &mut |name| {
                                        inner.leaf(ast, known, name)
                                    })?,
                                    None,
                                ),
                            };
                            known.insert(key(value), answer);
                        }
                    }
                    known
                        .get(&key(target))
                        .cloned()
                        .ok_or_else(|| value_error("Missing LET evidence."))?
                }
                ProjectJoinedNamespaceReferenceResolution::ProjectScalarReferenceResolution(
                    resolution,
                ) if resolution.target.is_some() => {
                    let target = resolution
                        .target
                        .as_ref()
                        .ok_or_else(|| value_error("Missing scalar target."))?;
                    let field_semantics = _field_semantics(self.input_filter, target)?;
                    let use_ = Arc::as_ptr(&field_semantics.introduction_use()) as usize;
                    let key = (use_, field_semantics.input_field.field_position);
                    if self.nulls.contains(&use_) {
                        return Ok((_only_null(), Some(key)));
                    }
                    (
                        _field_values(&field_semantics.input_field, use_, self.maybe),
                        Some(key),
                    )
                }
                _ => (_unknown(), None),
            },
        )
    }
}

/// py: `_project/project_joined_aggregation.py:2654`
///
/// A field of an input that is not NULL-extended in the rows asked about: never NULL when
/// its input declares it never None and no JOIN of `maybe` may NULL-extend that input.
pub fn _field_values(
    input_field: &ProjectIROutputFieldOccurrence,
    use_: UseKey,
    maybe: &UseSet,
) -> Values {
    if input_field.effective_nullability == ProjectRowFieldNullability::NonNull
        && !maybe.contains(&use_)
    {
        return BTreeSet::from([Atom::Value]);
    }
    BTreeSet::from([Atom::Value, Atom::Null])
}

/// py: `_where`: the WHERE the rows of `input_filter` pass, a refused one
/// included: as in a single file, what its text determines still holds for
/// the diagnostics of the stages after it.
fn _where(
    input_filter: &ProjectConcreteJoinedRowFilter,
) -> Option<Id<pietto_ast::ast_nodes::WhereClause>> {
    match &input_filter.refused {
        None => input_filter.where_clause,
        Some(refused) => Some(refused.where_clause),
    }
}

/// py: `_project/project_joined_aggregation.py:2667` (the returned `unread` closure's state).
///
/// Whether an aggregate of `argument` reads no row in which every input of `nulls` is
/// NULL-extended: its argument is NULL there, or else WHERE is never TRUE there.
pub struct CurrentUnread {
    pub input_filter: Arc<ProjectConcreteJoinedRowFilter>,
    pub argument: Expr,
    answers: _KnownLetAnswers,
}
impl CurrentUnread {
    /// `unread(nulls, maybe)`.
    pub fn unread(&mut self, ast: &Ast, nulls: &UseSet, maybe: &UseSet) -> Checked<bool> {
        let leaf = _NamespaceLeaf {
            input_filter: &self.input_filter,
            namespace: self.input_filter.namespace.clone(),
            nulls,
            maybe,
        };
        let answers = &mut self.answers;
        if always_null(&written_values(ast, self.argument, &mut |name| {
            leaf.leaf(ast, answers, name)
        })?) {
            return Ok(true);
        }
        let Some(clause) = _where(&self.input_filter) else {
            return Ok(false);
        };
        Ok(never_true(&written_values(
            ast,
            ast.get(clause).expression,
            &mut |name| leaf.leaf(ast, answers, name),
        )?))
    }
}

/// py: `_project/project_joined_aggregation.py:2667`
pub fn current_unread(
    input_filter: &Arc<ProjectConcreteJoinedRowFilter>,
    argument: Expr,
) -> CurrentUnread {
    CurrentUnread {
        input_filter: input_filter.clone(),
        argument,
        answers: _KnownLetAnswers::new(),
    }
}

/// py: `_project/project_joined_aggregation.py:2686` (the returned `held` closure's state).
///
/// The fields that WHERE holds to one Int constant each (`_held`) in the rows in which
/// every input of `nulls` is NULL-extended.
pub struct CurrentHeld {
    pub input_filter: Arc<ProjectConcreteJoinedRowFilter>,
    answers: _KnownLetAnswers,
}
impl CurrentHeld {
    /// `held(nulls, maybe)`.
    pub fn held(&mut self, ast: &Ast, nulls: &UseSet, maybe: &UseSet) -> Checked<HashSet<LeafKey>> {
        let Some(clause) = _where(&self.input_filter) else {
            return Ok(HashSet::new());
        };
        let leaf = _NamespaceLeaf {
            input_filter: &self.input_filter,
            namespace: self.input_filter.namespace.clone(),
            nulls,
            maybe,
        };
        let answers = &mut self.answers;
        Ok(_held(&[written_answer(
            ast,
            ast.get(clause).expression,
            &mut |name| leaf.leaf(ast, answers, name),
        )?]))
    }
}

/// py: `_project/project_joined_aggregation.py:2686`
pub fn current_held(input_filter: &Arc<ProjectConcreteJoinedRowFilter>) -> CurrentHeld {
    CurrentHeld {
        input_filter: input_filter.clone(),
        answers: _KnownLetAnswers::new(),
    }
}

/// py: `_project/project_joined_aggregation.py:2704`
///
/// Whether the fields of `held` that an input (`use_key`, as a read names it) holds to one
/// value each cover a key of its `properties`: then at most one of its rows is read.
pub fn _held_key(
    properties: Option<&Arc<ProjectIROutputRelationalProperties>>,
    use_key: UseKey,
    held: &HashSet<LeafKey>,
) -> bool {
    let positions: HashSet<i64> = held
        .iter()
        .filter(|(use_, _)| *use_ == use_key)
        .map(|(_, position)| *position)
        .collect();
    let Some(properties) = properties else {
        return false;
    };
    !positions.is_empty()
        && _holds_key(
            properties,
            &properties
                .value_classes
                .iter()
                .filter(|group| {
                    group
                        .members
                        .iter()
                        .any(|member| positions.contains(&member.field_position))
                })
                .cloned()
                .collect::<Vec<_>>(),
        )
}

/// `(introducing use, source occurrence, target occurrence, field pairs, no extra ON)` of
/// `_predicate_source_match`; occurrences are identity keys.
pub type _SourceMatch = (UseKey, usize, usize, Vec<(i64, i64)>, bool);

/// py: `_project/project_joined_aggregation.py:2724`
///
/// One JOIN of an aggregate's region: its kind, whether each left row matches at most one
/// right row, its left and right inputs (grain, introduction), the inputs of its left side,
/// its right input, whether its condition is never TRUE where some inputs are all
/// NULL-extended (given the inputs an earlier JOIN may NULL-extend), and the earlier inputs
/// it pins: its relationship or its `on` equalities match a key of each one, so a right row
/// matches at most one row of it. `holds_one(held)` is whether fields held to one value each
/// cover a key of its right input.
pub struct _RegionJoin<'a> {
    pub kind: &'static str,
    pub forward_one: bool,
    pub left: (Arc<ProjectIRProvidedIntrinsicGrain>, IntroductionUse),
    pub right: (Arc<ProjectIRProvidedIntrinsicGrain>, IntroductionUse),
    pub left_inputs: UseSet,
    pub target: UseKey,
    pub rejects: Box<dyn Fn(&UseSet, &UseSet) -> Checked<bool> + 'a>,
    pub pins: UseSet,
    /// Introducing use, exact source domains, complete field pairs, and no extra ON.
    pub source_match: Option<_SourceMatch>,
    pub holds_one: Option<Box<dyn Fn(&HashSet<LeafKey>) -> bool + 'a>>,
    /// An INNER or LEFT `on` that matches every GROUP BY key of a grouped right input
    /// (`current_grouped_key_match`), which the JOIN's grain leaves out.
    pub grouped_one: bool,
}

fn _union(set: &UseSet, more: impl IntoIterator<Item = UseKey>) -> UseSet {
    let mut out = set.clone();
    out.extend(more);
    out
}

/// py: `_project/project_joined_aggregation.py:2750`
///
/// The dependencies that hold on the rows one aggregate reads and that
/// `project_ir_joins._grain` leaves out (see the Python docstring for the full law: the
/// left-to-right dependency of each RIGHT or FULL JOIN whose orphans the aggregate does not
/// read, a LEFT JOIN's mirror, and a grouped right input's `on` key match).
pub fn resolved_orphan_free_dependencies(
    final_grain: &Arc<ProjectIRProvidedIntrinsicGrain>,
    joins: &[_RegionJoin<'_>],
    unread: &mut dyn FnMut(&UseSet, &UseSet) -> Checked<bool>,
    grouped_holder: &mut dyn FnMut(UseKey) -> Checked<bool>,
    mut held: Option<&mut dyn FnMut(&UseSet, &UseSet) -> Checked<HashSet<LeafKey>>>,
) -> Checked<Vec<Arc<ProjectGrainDependencyFact>>> {
    let factors = |side: &(Arc<ProjectIRProvidedIntrinsicGrain>, IntroductionUse)| {
        _localized_input_factors(&side.0, &side.1, final_grain)
    };
    let extensible = _extensible(joins);
    let last = extensible
        .last()
        .ok_or_else(|| value_error("Missing final null-extension state."))?
        .clone();
    // Orphans of JOIN `position`, those with JOIN `holder`'s input NULL; `bounded` also
    // accepts orphans of one right row (RIGHT and FULL).
    let mut unread_orphans = |unread: &mut dyn FnMut(&UseSet, &UseSet) -> Checked<bool>,
                              position: usize,
                              nulls: &UseSet,
                              holder: Option<usize>,
                              bounded: bool|
     -> Checked<bool> {
        let mut nulls = nulls.clone();
        for (index, join) in joins.iter().enumerate().skip(position + 1) {
            let (first_match, later_match) = (&joins[position].source_match, &join.source_match);
            if let (0, true, Some(first), Some(later)) = (
                position,
                matches!(join.kind, "inner" | "semi"),
                first_match,
                later_match,
            ) {
                let mut reversed: Vec<_> = first.3.iter().map(|(a, b)| (*b, *a)).collect();
                let mut pairs = later.3.clone();
                reversed.sort_unstable();
                pairs.sort_unstable();
                if first.4
                    && later.0 == joins[position].target
                    && (later.1, later.2) == (first.2, first.1)
                    && pairs == reversed
                {
                    // A reversed match in the same source cannot exist on its orphan.
                    return Ok(true);
                }
            }
            if Some(index) == holder {
                if matches!(join.kind, "inner" | "right") {
                    return Ok(true);
                }
                nulls.insert(join.target);
            } else if (join.rejects)(&nulls, &extensible[index])? {
                if matches!(join.kind, "inner" | "semi" | "right") {
                    return Ok(true);
                }
                if matches!(join.kind, "left" | "full") {
                    nulls.insert(join.target);
                }
            }
        }
        if unread(&nulls, &last)? {
            return Ok(true);
        }
        // WHERE holds a key of the right input to one value: one orphan at most.
        Ok(bounded
            && match (held.as_mut(), &joins[position].holds_one) {
                (Some(held), Some(holds_one)) => holds_one(&held(&nulls, &last)?),
                _ => false,
            })
    };
    let mut dependencies = Vec::new();
    let fact = |determinants: Vec<ProjectGrainFactorIdentity>,
                dependents: Vec<ProjectGrainFactorIdentity>| {
        let fact = ProjectGrainDependencyFact {
            determinants,
            dependents,
        };
        fact.__post_init__();
        Arc::new(fact)
    };
    // The side of each named input: the FROM input and every JOIN's own input.
    let mut sides: HashMap<UseKey, &(Arc<ProjectIRProvidedIntrinsicGrain>, IntroductionUse)> =
        joins
            .iter()
            .map(|join| (join.target, &join.right))
            .collect();
    if let Some(first) = joins.first()
        && first.left_inputs.len() == 1
        && let Some(input) = first.left_inputs.iter().next()
    {
        sides.insert(*input, &first.left);
    }
    for (position, join) in joins.iter().enumerate() {
        if join.grouped_one {
            let (left, right) = (factors(&join.left)?, factors(&join.right)?);
            if !left.is_empty() && !right.is_empty() {
                dependencies.push(fact(left, right));
            }
        }
        if join.kind == "left" {
            let right = factors(&join.right)?;
            if !right.is_empty()
                && unread_orphans(unread, position, &UseSet::from([join.target]), None, false)?
            {
                for pin in &join.pins {
                    let Some(side) = sides.get(pin) else {
                        continue;
                    };
                    let pinned = factors(side)?;
                    if !pinned.is_empty() {
                        dependencies.push(fact(right.clone(), pinned));
                    }
                }
            }
            let left = factors(&join.left)?;
            let mut maybe = last.clone();
            maybe.remove(&join.target);
            if !right.is_empty() && !left.is_empty() && unread(&UseSet::new(), &maybe)? {
                dependencies.push(fact(left, right));
            }
            continue;
        }
        if !matches!(join.kind, "right" | "full") || !join.forward_one {
            continue;
        }
        let (determinants, dependents) = (factors(&join.left)?, factors(&join.right)?);
        if determinants.is_empty() || dependents.is_empty() {
            continue;
        }
        if unread_orphans(unread, position, &join.left_inputs, None, true)? {
            dependencies.push(fact(determinants, dependents));
            continue;
        }
        let mut reached = UseSet::from([join.target]);
        for (index, later) in joins.iter().enumerate().skip(position + 1) {
            if !matches!(later.kind, "inner" | "left" | "right" | "full")
                || later.pins.is_disjoint(&reached)
            {
                continue;
            }
            reached.insert(later.target);
            let holder = factors(&later.right)?;
            if !holder.is_empty()
                && unread_orphans(unread, position, &join.left_inputs, Some(index), true)?
            {
                let determinants = if grouped_holder(later.target)? {
                    determinants.clone()
                } else {
                    let mut combined = determinants.clone();
                    combined.extend(holder);
                    _ordered_factors(&final_grain.active, &combined)?
                };
                dependencies.push(fact(determinants, dependents.clone()));
            }
        }
    }
    Ok(dependencies)
}

/// py: `_project/project_joined_aggregation.py:2912`
///
/// The inputs that a JOIN before each JOIN, and then any JOIN, may NULL-extend.
pub fn _extensible(joins: &[_RegionJoin<'_>]) -> Vec<UseSet> {
    let mut extensible = Vec::new();
    let mut maybe = UseSet::new();
    for join in joins {
        extensible.push(maybe.clone());
        if matches!(join.kind, "left" | "full") {
            maybe.insert(join.target);
        }
        if matches!(join.kind, "right" | "full") {
            maybe = _union(&maybe, join.left_inputs.iter().copied());
        }
    }
    extensible.push(maybe);
    extensible
}

/// py: `_project/project_joined_aggregation.py:2926`
///
/// Whether matched value classes of an input cover one of its keys.
pub fn _holds_key(
    properties: &Arc<ProjectIROutputRelationalProperties>,
    matched: &[Arc<ProjectIROutputValueClass>],
) -> bool {
    !matched.is_empty() && !resolved_matching_keys(&properties.keys, matched).is_empty()
}

fn _use_key(use_: &Arc<ProjectIRJoinInputUseOccurrence>) -> UseKey {
    Arc::as_ptr(use_) as usize
}

/// py: `_project/project_joined_aggregation.py:2932`
///
/// Complete mandatory pairs and exact full-ON coverage for two source inputs.
pub fn _predicate_source_match(
    region: &Arc<ProjectCurrentJoinRegion>,
    condition: &Arc<ProjectJoinCondition>,
) -> Checked<Option<_SourceMatch>> {
    let equalities = &condition.mandatory_equalities;
    let distinct: HashSet<_> = equalities.iter().map(|item| item.comparison).collect();
    if condition.mode != "M3"
        || !condition.ready
        || equalities.is_empty()
        || distinct.len() != equalities.len()
        || equalities.iter().any(|item| {
            !Arc::ptr_eq(&item.condition(), condition)
                || condition.conjuncts.get(item.conjunct_position as usize)
                    != Some(&Expr::ComparisonExpr(item.comparison))
        })
    {
        return Ok(None);
    }
    let target = &condition.r#use.target_binding;
    let mut source = &equalities[0].left.binding;
    if Arc::ptr_eq(source, target) {
        source = &equalities[0].right.binding;
    }
    let position = condition.r#use.identity.join_position as usize;
    if Arc::ptr_eq(source, target)
        || !condition
            .ledger
            .bindings
            .get(..=position)
            .ok_or_else(|| value_error("Missing JOIN binding."))?
            .iter()
            .any(|binding| Arc::ptr_eq(source, binding))
    {
        return Ok(None);
    }
    for binding in [source, target] {
        let source_def = binding.target.as_ref().is_some_and(|item| {
            matches!(
                item.target_occurrence.definition,
                OccDef::Definition(Definition::SourceDef(_))
            )
        });
        if !source_def || binding.output.is_none() {
            return Ok(None);
        }
    }
    let mut pairs = Vec::new();
    for equality in equalities {
        let (mut first, mut second) = (&equality.left, &equality.right);
        if Arc::ptr_eq(&first.binding, target) {
            std::mem::swap(&mut first, &mut second);
        }
        if !Arc::ptr_eq(&second.binding, target) || !Arc::ptr_eq(&first.binding, source) {
            return Ok(None);
        }
        for matched in [first, second] {
            let retained = matched
                .binding
                .output
                .as_ref()
                .ok_or_else(|| value_error("Missing JOIN output."))?;
            let found = match &matched.input_field {
                ProjectCurrentSourceField::ProjectIROutputFieldOccurrence(field) => {
                    retained.fields.iter().any(|item| Arc::ptr_eq(item, field))
                }
                ProjectCurrentSourceField::ProjectCurrentInputField(_) => false,
            };
            if !found {
                return Ok(None);
            }
        }
        pairs.push((
            first.input_field.field_position(),
            second.input_field.field_position(),
        ));
    }
    let occurrence = |binding: &Arc<ProjectRelationBindingOccurrence>| {
        binding
            .target
            .as_ref()
            .map(|target| Arc::as_ptr(&target.target_occurrence) as usize)
            .ok_or_else(|| value_error("Missing JOIN target."))
    };
    Ok(Some((
        _use_key(&region.introduction(source)?),
        occurrence(source)?,
        occurrence(target)?,
        pairs,
        equalities.len() == condition.conjuncts.len()
            && equalities
                .iter()
                .zip(&condition.conjuncts)
                .all(|(item, conjunct)| Expr::ComparisonExpr(item.comparison) == *conjunct),
    )))
}

/// py: `_project/project_joined_aggregation.py:2994`
///
/// One JOIN of a current region for `resolved_orphan_free_dependencies`.
pub fn _region_join<'a>(
    ast: &'a Ast,
    region: &'a Arc<ProjectCurrentJoinRegion>,
    join: &'a Arc<ProjectCurrentBinaryJoin>,
) -> Checked<_RegionJoin<'a>> {
    let [source, target] = join.input_uses.as_slice() else {
        return Err(value_error("Current region requires both JOIN inputs."));
    };
    let left = (
        join.left_input.grain.clone(),
        IntroductionUse::ProjectIRJoinInputUseOccurrence(source.clone()),
    );
    let right = (
        join.right_input.grain.clone(),
        IntroductionUse::ProjectIRJoinInputUseOccurrence(target.clone()),
    );
    let condition = &join.condition;
    let references: HashMap<NameExprOrDottedNameExpr, Arc<ProjectJoinConditionField>> = condition
        .references
        .iter()
        .filter_map(|reference| {
            reference
                .target
                .clone()
                .map(|target| (reference.expression.clone(), target))
        })
        .collect();
    let read_fields = references;
    let rejects = move |nulls: &UseSet, maybe: &UseSet| -> Checked<bool> {
        let mut leaf = |expression: NameExprOrDottedNameExpr| {
            // A field as this JOIN reads it, before it adds NULLs.
            let Some(field) = read_fields.get(&expression) else {
                return Ok((_unknown(), None));
            };
            let use_ = _use_key(&region.introduction(&field.binding)?);
            let key = Some((Arc::as_ptr(field) as usize, 0));
            if nulls.contains(&use_) {
                return Ok((_only_null(), key));
            }
            Ok((_field_values_of(&field.input_field, use_, maybe), key))
        };
        for equality in &condition.mandatory_equalities {
            for field in [&equality.left, &equality.right] {
                if nulls.contains(&_use_key(&region.introduction(&field.binding)?)) {
                    return Ok(true);
                }
            }
        }
        Ok(match condition.expression {
            Some(expression) => never_true(&written_values(ast, expression, &mut leaf)?),
            None => false,
        })
    };
    let target_binding = &condition.r#use.target_binding;
    let mut equated: Vec<(
        Arc<ProjectRelationBindingOccurrence>,
        Vec<ProjectCurrentSourceField>,
    )> = Vec::new();
    // Only an equality that keeps a key's distinctions pins (PL.134).
    for equality in &condition.mandatory_equalities {
        let sides = (&equality.left, &equality.right);
        for (own, other) in [(sides.0, sides.1), (sides.1, sides.0)] {
            if Arc::ptr_eq(&own.binding, target_binding)
                && !Arc::ptr_eq(&other.binding, target_binding)
            {
                match equated
                    .iter_mut()
                    .find(|(binding, _)| Arc::ptr_eq(binding, &other.binding))
                {
                    Some((_, fields)) => fields.push(other.input_field.clone()),
                    None => equated.push((other.binding.clone(), vec![other.input_field.clone()])),
                }
            }
        }
    }
    let mut pins = UseSet::new();
    for (binding, fields) in &equated {
        if let Some(properties) = &binding.output {
            let matched: Vec<_> = properties
                .value_classes
                .iter()
                .filter(|group| {
                    group.members.iter().any(|member| {
                        fields.iter().any(|item| match item {
                            ProjectCurrentSourceField::ProjectIROutputFieldOccurrence(item) => {
                                Arc::ptr_eq(member, item)
                            }
                            ProjectCurrentSourceField::ProjectCurrentInputField(_) => false,
                        })
                    })
                })
                .cloned()
                .collect();
            if _holds_key(properties, &matched) {
                pins.insert(_use_key(&region.introduction(binding)?));
            }
        }
    }
    // Every independently proven prior input key remains an exact pin.
    for proof in &condition.key_matches {
        if !Arc::ptr_eq(&proof.binding, target_binding) {
            pins.insert(_use_key(&region.introduction(&proof.binding)?));
        }
    }
    let target_output = condition.r#use.target_binding.output.clone();
    let target_key = _use_key(target);
    let left_count = join.left_input.fields.len();
    Ok(_RegionJoin {
        kind: join.kind.value(),
        forward_one: current_forward_at_most_one(condition),
        left,
        right,
        left_inputs: join
            .output
            .row_shape
            .fields
            .get(..left_count)
            .ok_or_else(|| value_error("Current JOIN lost its left fields."))?
            .iter()
            .map(|field| _use_key(&field.introduction_use))
            .collect(),
        target: target_key,
        rejects: Box::new(rejects),
        pins,
        source_match: _predicate_source_match(region, condition)?,
        holds_one: Some(Box::new(move |held: &HashSet<LeafKey>| {
            _held_key(target_output.as_ref(), target_key, held)
        })),
        grouped_one: matches!(join.kind, AuthoredJoinKind::Inner | AuthoredJoinKind::Left)
            && current_grouped_key_match(join),
    })
}

/// `_field_values` of a JOIN condition's field (`field.input_field`).
fn _field_values_of(
    input_field: &ProjectCurrentSourceField,
    use_: UseKey,
    maybe: &UseSet,
) -> Values {
    if input_field.effective_nullability() == ProjectRowFieldNullability::NonNull
        && !maybe.contains(&use_)
    {
        return BTreeSet::from([Atom::Value]);
    }
    BTreeSet::from([Atom::Value, Atom::Null])
}

/// py: `_project/project_joined_aggregation.py:3081`
pub fn orphan_free_dependencies(
    ast: &Ast,
    aggregate: &Arc<ProjectJoinedAggregateOccurrence>,
) -> Checked<Vec<Arc<ProjectGrainDependencyFact>>> {
    let input_filter = &aggregate.input_filter;
    let region = input_filter.joined_semantics.multifact_region();
    let arguments = &ast.get(aggregate.call).arguments;
    if arguments.is_empty() {
        return Ok(Vec::new());
    }
    let mut groups: Option<Vec<ProjectJoinedProtectionMember>> = None;
    let mut grouped_holder = |target: UseKey| -> Checked<bool> {
        let groups = match &groups {
            Some(groups) => groups,
            None => {
                let keys: Vec<_> = _build_group_keys(ast, input_filter)?
                    .into_iter()
                    .filter_map(|key| match key {
                        ProjectJoinedGroupKeyResult::ProjectJoinedGroupKeyOccurrence(key) => Some(
                            ProjectJoinedAnyGroupKey::ProjectJoinedGroupKeyOccurrence(key),
                        ),
                        _ => None,
                    })
                    .collect();
                groups.insert(_protection_members(&keys))
            }
        };
        for (properties, use_, keys, _) in groups {
            if _use_key(use_) == target
                && _grouped_nullable_key(
                    properties,
                    &keys
                        .iter()
                        .map(|key| _value_class_for_input_field(properties, &key.field_semantics))
                        .collect::<Checked<Vec<_>>>()?,
                    &_current_non_null_classes(input_filter, properties, use_),
                )
            {
                return Ok(true);
            }
        }
        Ok(false)
    };
    let joins: Vec<_> = region
        .region
        .joins
        .iter()
        .map(|join| _region_join(ast, &region.region, join))
        .collect::<Checked<_>>()?;
    let mut unread = current_unread(input_filter, arguments[0]);
    let mut held = current_held(input_filter);
    resolved_orphan_free_dependencies(
        &region.final_properties.relational.grain,
        &joins,
        &mut |nulls, maybe| unread.unread(ast, nulls, maybe),
        &mut grouped_holder,
        Some(&mut |nulls, maybe| held.held(ast, nulls, maybe)),
    )
}

/// py: `_project/project_joined_aggregation.py:3125`
///
/// The positions of the LEFT JOINs that keep every row one aggregate reads without a match:
/// it reads no row in which their own input is not NULL-extended, as under
/// `where x.id is None`. Their `on` matches nothing in those rows, so it proves no key there.
pub fn unmatched_only_joins(
    ast: &Ast,
    aggregate: &Arc<ProjectJoinedAggregateOccurrence>,
) -> Checked<BTreeSet<usize>> {
    let input_filter = &aggregate.input_filter;
    let region = input_filter.joined_semantics.multifact_region();
    let arguments = &ast.get(aggregate.call).arguments;
    if arguments.is_empty() {
        return Ok(BTreeSet::new());
    }
    let joins: Vec<_> = region
        .region
        .joins
        .iter()
        .map(|join| _region_join(ast, &region.region, join))
        .collect::<Checked<_>>()?;
    let mut unread = current_unread(input_filter, arguments[0]);
    let maybe = _extensible(&joins)
        .pop()
        .ok_or_else(|| value_error("Missing final null-extension state."))?;
    let mut unmatched = BTreeSet::new();
    for (position, join) in joins.iter().enumerate() {
        let mut without = maybe.clone();
        without.remove(&join.target);
        if join.kind == "left" && unread.unread(ast, &UseSet::new(), &without)? {
            unmatched.insert(position);
        }
    }
    Ok(unmatched)
}

/// py: `_project/project_joined_aggregation.py:3173`
///
/// The active factors of the final grain that `seed` determines through the
/// region's dependency index and one aggregate's own dependencies. A
/// dependency may lead through a factor the final grain keeps inactive, as a
/// group of a query grouped by a unique key determines its source row, read
/// through a query over that one; the aggregate's contextual grain keeps the
/// active ones.
pub fn aggregate_closure(
    index: &Arc<ProjectGrainDependencyIndex>,
    dependencies: &[Arc<ProjectGrainDependencyFact>],
    seed: &Arc<ProjectGrainFactorSet>,
    active: &[ProjectGrainFactorIdentity],
) -> Checked<Arc<ProjectGrainFactorSet>> {
    let index = if dependencies.is_empty() {
        index.clone()
    } else {
        let mut facts = index.facts.clone();
        facts.extend(dependencies.iter().cloned());
        _compile_grain_dependency_index(&index.universe, &facts)?
    };
    let closure = grain_dependency_closure(&index, seed)?;
    ProjectGrainFactorSet::new(
        &closure.universe,
        closure
            .factors
            .iter()
            .filter(|factor| active.contains(factor))
            .cloned()
            .collect(),
    )
}

/// py: `_project/project_joined_aggregation.py:3165`
///
/// The aggregates whose value is a function of the set of non-NULL argument values of a
/// group: a JOIN that repeats a row repeats a value already in that set, so, as `count()`
/// counts every JOIN row, they read the full JOIN grain.
pub const SET_INSENSITIVE_AGGREGATES: [&str; 3] = ["min", "max", "count_distinct"];

/// py: `_project/project_joined_aggregation.py:3168`
pub fn resolved_argument_factors(
    final_grain: &Arc<ProjectIRProvidedIntrinsicGrain>,
    function: &str,
    has_arguments: bool,
    dependencies: &[(Arc<ProjectIRProvidedIntrinsicGrain>, IntroductionUse)],
) -> Checked<Vec<ProjectGrainFactorIdentity>> {
    if !has_arguments || SET_INSENSITIVE_AGGREGATES.contains(&function) {
        return Ok(final_grain.active.clone());
    }
    let mut factors = Vec::new();
    for (grain, introduction) in dependencies {
        factors.extend(_localized_input_factors(grain, introduction, final_grain)?);
    }
    _ordered_factors(&final_grain.active, &factors)
}

/// py: `_project/project_joined_aggregation.py:3181`
pub fn _multiplicity_exposures(
    aggregate: &Arc<ProjectJoinedAggregateOccurrence>,
    comparison: &Arc<ProjectFactGrainComparison>,
) -> Checked<Vec<Arc<ProjectCurrentMultiplicityExposure>>> {
    let region = aggregate
        .input_filter
        .joined_semantics
        .row_source()
        .region
        .clone();
    let joins: Vec<_> = region
        .joins
        .iter()
        .map(|join| {
            (
                join.clone(),
                join.input_uses
                    .iter()
                    .map(|use_| JoinUseRef::Project(use_.r#ref.clone()))
                    .collect::<Vec<_>>(),
            )
        })
        .collect();
    resolved_multiplicity_exposures(comparison, &joins)?
        .into_iter()
        .map(|(join, additions)| {
            let additions = additions
                .into_iter()
                .map(|factor| match factor {
                    ProjectGrainFactorIdentity::ProjectJoinGrainFactorIdentity(factor) => {
                        Ok(factor)
                    }
                    _ => Err(value_error(
                        "Source aggregate exposure requires source JOIN factors.",
                    )),
                })
                .collect::<Checked<_>>()?;
            let exposure = ProjectCurrentMultiplicityExposure {
                join,
                factor_additions: additions,
            };
            exposure.__post_init__()?;
            Ok(Arc::new(exposure))
        })
        .collect()
}

/// py: `_project/project_joined_aggregation.py:3210`
///
/// Cover every unresolved finer factor in original JOIN authority order.
#[allow(clippy::mutable_key_type)] // identities hash by value; no lock is read
pub fn resolved_multiplicity_exposures<J: Clone>(
    comparison: &ProjectFactGrainComparison,
    joins: &[(J, Vec<JoinUseRef>)],
) -> Checked<Vec<(J, Vec<ProjectGrainFactorIdentity>)>> {
    if comparison.status != ProjectIRGrainComparisonStatus::RightFiner {
        return Ok(Vec::new());
    }
    let closure = &comparison.left_to_right.closure.factors;
    let unresolved: Vec<_> = comparison
        .right
        .factors
        .iter()
        .filter(|factor| !closure.contains(factor))
        .cloned()
        .collect();
    let mut result = Vec::new();
    let mut covered = HashSet::new();
    for (join, uses) in joins {
        let additions: Vec<_> = unresolved
            .iter()
            .filter(|factor| _is_join_factor(factor) && uses.contains(&_introduction_use(factor)))
            .cloned()
            .collect();
        if !additions.is_empty() {
            covered.extend(additions.iter().cloned());
            result.push((join.clone(), additions));
        }
    }
    if covered != unresolved.iter().cloned().collect::<HashSet<_>>() {
        return Err(value_error(
            "Aggregate fanout evidence must cover every finer factor.",
        ));
    }
    Ok(result)
}

/// py: `_project/project_joined_aggregation.py:3240` (`eq=False`: identity)
///
/// One aggregate's exact contextual grain and final fanout proof.
pub struct ProjectJoinedAggregateGrainLinkage {
    pub aggregate: Arc<ProjectJoinedAggregateOccurrence>,
    pub multifact_region: Arc<ProjectCurrentMultiFactRegion>,
    pub argument_factors: Vec<ProjectGrainFactorIdentity>,
    pub group_protection_factors: Vec<ProjectGrainFactorIdentity>,
    /// The JOIN-side factors computed determinants read; recorded, never seeded.
    pub computed_key_factors: Vec<ProjectGrainFactorIdentity>,
    pub combined_seed: Arc<ProjectGrainFactorSet>,
    pub closure: Arc<ProjectGrainFactorSet>,
    pub contextual_grain: Arc<ProjectFactContextualGrain>,
    pub final_grain: Arc<ProjectIRProvidedIntrinsicGrain>,
    pub final_comparison: Arc<ProjectFactGrainComparison>,
    pub multiplicity_exposures: Vec<Arc<ProjectCurrentMultiplicityExposure>>,
    pub multiplicity_risks: Vec<ProjectMultiFactMultiplicityRisk>,
    pub requirements: Vec<ProjectMultiFactRequirement>,
}
impl PartialEq for ProjectJoinedAggregateGrainLinkage {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectJoinedAggregateGrainLinkage {}
impl std::hash::Hash for ProjectJoinedAggregateGrainLinkage {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

fn _risks_and_requirements(
    fanout: bool,
    chasm: bool,
    reaggregation: bool,
) -> (
    Vec<ProjectMultiFactMultiplicityRisk>,
    Vec<ProjectMultiFactRequirement>,
) {
    let mut risks = Vec::new();
    if fanout {
        risks.push(ProjectMultiFactMultiplicityRisk::FanoutRisk);
    }
    if chasm {
        risks.push(ProjectMultiFactMultiplicityRisk::CrossFactMultiplication);
    }
    let requirements = if reaggregation || !risks.is_empty() {
        vec![ProjectMultiFactRequirement::AggregateAlgebraRequired]
    } else {
        Vec::new()
    };
    (risks, requirements)
}

impl ProjectJoinedAggregateGrainLinkage {
    /// py: line 3262
    #[allow(clippy::mutable_key_type)] // identities hash by value; no lock is read
    pub fn __post_init__(&self, ast: &Ast) -> Result<(), pyvalue::PyError> {
        let expected_argument = _argument_factors(ast, &self.aggregate)?;
        let mut combined = self.argument_factors.clone();
        combined.extend(self.group_protection_factors.iter().cloned());
        let expected_combined = _ordered_factors(&self.final_grain.active, &combined)?;
        let expected_closure = aggregate_closure(
            &self.multifact_region.evidence()?.grain_index,
            &orphan_free_dependencies(ast, &self.aggregate)?,
            &self.combined_seed,
            &self.final_grain.active,
        )?;
        if !Arc::ptr_eq(
            &self.multifact_region,
            &self
                .aggregate
                .input_filter
                .joined_semantics
                .multifact_region(),
        ) || !Arc::ptr_eq(
            &self.final_grain,
            &self.multifact_region.final_properties.relational.grain,
        ) || !Arc::ptr_eq(
            &self.combined_seed.universe,
            &self.multifact_region.evidence()?.grain_index.universe,
        ) || !Arc::ptr_eq(&self.closure.universe, &self.combined_seed.universe)
            || !Arc::ptr_eq(&self.contextual_grain.authority, &self.final_grain)
            || self.contextual_grain.factors != self.closure.factors
            || !Arc::ptr_eq(&self.final_comparison.left, &self.contextual_grain)
            || !Arc::ptr_eq(&self.final_comparison.right.authority, &self.final_grain)
            || self.argument_factors != expected_argument
            || self.computed_key_factors
                != _ordered_factors(&self.final_grain.active, &self.computed_key_factors)?
            || self.combined_seed.factors != expected_combined
            || self.closure.factors != expected_closure.factors
        {
            return Err(value_error(
                "Aggregate grain linkage requires exact Phase-62 roots.",
            ));
        }
        let has_risk = !self.multiplicity_exposures.is_empty();
        let closure = &self.final_comparison.left_to_right.closure.factors;
        let unresolved: HashSet<_> = self
            .final_comparison
            .right
            .factors
            .iter()
            .filter(|factor| !closure.contains(factor))
            .cloned()
            .collect();
        let retained: Vec<_> = self
            .multiplicity_exposures
            .iter()
            .flat_map(|exposure| exposure.factor_additions.iter().cloned())
            .map(ProjectGrainFactorIdentity::ProjectJoinGrainFactorIdentity)
            .collect();
        let retained_set: HashSet<_> = retained.iter().cloned().collect();
        let (expected_risks, expected_requirements) =
            _risks_and_requirements(has_risk, false, false);
        if self.multiplicity_risks != expected_risks
            || self.requirements != expected_requirements
            || has_risk
                != (self.final_comparison.status == ProjectIRGrainComparisonStatus::RightFiner)
            || retained_set.len() != retained.len()
            || retained_set != unresolved
        {
            return Err(value_error(
                "Aggregate risk must derive from exact finer grain.",
            ));
        }
        Ok(())
    }
}

/// py: `_project/project_joined_aggregation.py:3340`
///
/// The localized factors of every JOIN side a computed determinant reads.
pub fn _computed_key_factors(
    input_filter: &Arc<ProjectConcreteJoinedRowFilter>,
    group_keys: &[ProjectJoinedAnyGroupKey],
) -> Checked<Vec<ProjectGrainFactorIdentity>> {
    let final_grain = input_filter
        .joined_semantics
        .multifact_region()
        .final_properties
        .relational
        .grain
        .clone();
    let reads: Vec<_> = group_keys
        .iter()
        .filter_map(|key| match key {
            ProjectJoinedAnyGroupKey::ProjectJoinedComputedGroupKeyOccurrence(key) => Some(key),
            _ => None,
        })
        .flat_map(|key| key.field_dependencies.iter())
        .map(|read| {
            (
                read.input_properties.grain.clone(),
                IntroductionUse::ProjectIRJoinInputUseOccurrence(read.introduction_use()),
            )
        })
        .collect();
    computed_key_factors(&final_grain, &reads)
}

/// py: `_project/project_joined_aggregation.py:3360`
///
/// Original side law shared with compiled replay; it never feeds a seed.
pub fn computed_key_factors(
    final_grain: &Arc<ProjectIRProvidedIntrinsicGrain>,
    reads: &[(Arc<ProjectIRProvidedIntrinsicGrain>, IntroductionUse)],
) -> Checked<Vec<ProjectGrainFactorIdentity>> {
    let mut factors = Vec::new();
    for (grain, introduction) in reads {
        factors.extend(_localized_input_factors(grain, introduction, final_grain)?);
    }
    _ordered_factors(&final_grain.active, &factors)
}

/// py: `_project/project_joined_aggregation.py:3374`
pub fn _build_grain_linkages(
    ast: &Ast,
    input_filter: &Arc<ProjectConcreteJoinedRowFilter>,
    group_keys: &[ProjectJoinedAnyGroupKey],
    aggregates: &[Arc<ProjectJoinedAggregateOccurrence>],
    protections: &[Arc<ProjectJoinedGroupProtection>],
) -> Checked<Vec<Arc<ProjectJoinedAggregateGrainLinkage>>> {
    let region = input_filter.joined_semantics.multifact_region();
    let final_grain = region.final_properties.relational.grain.clone();
    // An UNKNOWN grain has no contextual factors; only a result that already has a
    // group-key, aggregate or output issue reaches here with one.
    if aggregates.is_empty() || final_grain.state == ProjectGrainBasisState::Unknown {
        return Ok(Vec::new());
    }
    let index = &region.evidence()?.grain_index;
    let protected: Vec<_> = protections
        .iter()
        .flat_map(|protection| protection.protected_factors.iter().cloned())
        .collect();
    let protection_factors = _ordered_factors(&final_grain.active, &protected)?;
    let computed_factors = _computed_key_factors(input_filter, group_keys)?;
    let full = ProjectFactContextualGrain::new(
        final_grain.clone(),
        final_grain.state,
        final_grain.active.clone(),
        region.final_properties.clone(),
    )?;
    aggregates
        .iter()
        .map(|aggregate| {
            let argument_factors = _argument_factors(ast, aggregate)?;
            let mut combined = argument_factors.clone();
            combined.extend(protection_factors.iter().cloned());
            let combined = _ordered_factors(&final_grain.active, &combined)?;
            let seed = _factor_set(index, &combined)?;
            let closure = aggregate_closure(
                index,
                &orphan_free_dependencies(ast, aggregate)?,
                &seed,
                &final_grain.active,
            )?;
            let contextual = ProjectFactContextualGrain::new(
                final_grain.clone(),
                if closure.factors.is_empty() {
                    ProjectGrainBasisState::Global
                } else {
                    ProjectGrainBasisState::Factorized
                },
                closure.factors.clone(),
                aggregate.clone(),
            )?;
            let comparison = _compare_grains(index, &contextual, &full)?;
            let exposures = _multiplicity_exposures(aggregate, &comparison)?;
            let (risks, requirements) =
                _risks_and_requirements(!exposures.is_empty(), false, false);
            let linkage = ProjectJoinedAggregateGrainLinkage {
                aggregate: aggregate.clone(),
                multifact_region: region.clone(),
                argument_factors,
                group_protection_factors: protection_factors.clone(),
                computed_key_factors: computed_factors.clone(),
                combined_seed: seed,
                closure,
                contextual_grain: contextual,
                final_grain: final_grain.clone(),
                final_comparison: comparison,
                multiplicity_exposures: exposures,
                multiplicity_risks: risks,
                requirements,
            };
            linkage.__post_init__(ast)?;
            Ok(Arc::new(linkage))
        })
        .collect()
}

/// py: `_project/project_joined_aggregation.py:3457`
pub fn _pair_shape(
    left: &Arc<ProjectJoinedAggregateGrainLinkage>,
    right: &Arc<ProjectJoinedAggregateGrainLinkage>,
    comparison: &ProjectFactGrainComparison,
    common: &ProjectCommonGrainResult,
) -> (
    ProjectMultiFactStructuralAlignment,
    Option<Arc<ProjectJoinedAggregateGrainLinkage>>,
    Vec<Arc<ProjectCommonGrainCandidateEvidence>>,
) {
    let (structural, finer, chasm_candidates) = resolved_pair_shape(
        &left.contextual_grain,
        &right.contextual_grain,
        comparison,
        common,
    );
    let finer = finer.map(|side| {
        if side == 0 {
            left.clone()
        } else {
            right.clone()
        }
    });
    (structural, finer, chasm_candidates)
}

/// py: `_project/project_joined_aggregation.py:3478`
///
/// Original winner-free contextual grain alignment law (`finer` is the finer side's
/// position, 0 or 1).
pub fn resolved_pair_shape(
    left: &ProjectFactContextualGrain,
    right: &ProjectFactContextualGrain,
    comparison: &ProjectFactGrainComparison,
    common: &ProjectCommonGrainResult,
) -> (
    ProjectMultiFactStructuralAlignment,
    Option<usize>,
    Vec<Arc<ProjectCommonGrainCandidateEvidence>>,
) {
    use ProjectMultiFactStructuralAlignment as S;
    let chasm_candidates = if comparison.status == ProjectIRGrainComparisonStatus::Incomparable
        && !left.factors.is_empty()
        && !right.factors.is_empty()
    {
        common.candidates.clone()
    } else {
        Vec::new()
    };
    let (structural, finer) = if left.state == right.state && left.factors == right.factors {
        (S::ExactlyAligned, None)
    } else {
        match comparison.status {
            ProjectIRGrainComparisonStatus::Equal => (S::StructurallyAlignable, None),
            ProjectIRGrainComparisonStatus::LeftFiner => (S::ReaggregationRequired, Some(0)),
            ProjectIRGrainComparisonStatus::RightFiner => (S::ReaggregationRequired, Some(1)),
            _ if matches!(
                common.status,
                ProjectCommonGrainStatus::Unique | ProjectCommonGrainStatus::Ambiguous
            ) =>
            {
                (S::ReaggregationRequired, None)
            }
            _ => (S::Incompatible, None),
        }
    };
    (structural, finer, chasm_candidates)
}

/// py: `_project/project_joined_aggregation.py:3517` (`eq=False`: identity)
///
/// Winner-free pairwise contextual-grain and chasm evidence.
pub struct ProjectJoinedAggregatePairLinkage {
    pub left: Arc<ProjectJoinedAggregateGrainLinkage>,
    pub right: Arc<ProjectJoinedAggregateGrainLinkage>,
    pub grain_comparison: Arc<ProjectFactGrainComparison>,
    pub common_grain: Arc<ProjectCommonGrainResult>,
    pub chasm_candidates: Vec<Arc<ProjectCommonGrainCandidateEvidence>>,
    pub structural: ProjectMultiFactStructuralAlignment,
    pub finer: Option<Arc<ProjectJoinedAggregateGrainLinkage>>,
    pub multiplicity_risks: Vec<ProjectMultiFactMultiplicityRisk>,
    pub requirements: Vec<ProjectMultiFactRequirement>,
}
impl PartialEq for ProjectJoinedAggregatePairLinkage {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectJoinedAggregatePairLinkage {}
impl std::hash::Hash for ProjectJoinedAggregatePairLinkage {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectJoinedAggregatePairLinkage {
    /// py: line 3530
    pub fn __post_init__(&self) -> Result<(), pyvalue::PyError> {
        if Arc::ptr_eq(&self.left, &self.right)
            || !Arc::ptr_eq(&self.left.multifact_region, &self.right.multifact_region)
            || !Arc::ptr_eq(&self.grain_comparison.left, &self.left.contextual_grain)
            || !Arc::ptr_eq(&self.grain_comparison.right, &self.right.contextual_grain)
            || self.chasm_candidates.iter().any(|candidate| {
                !self
                    .common_grain
                    .candidates
                    .iter()
                    .any(|retained| Arc::ptr_eq(candidate, retained))
            })
        {
            return Err(value_error(
                "Aggregate pair linkage requires exact shared authority.",
            ));
        }
        let (expected_structural, expected_finer, expected_chasms) = _pair_shape(
            &self.left,
            &self.right,
            &self.grain_comparison,
            &self.common_grain,
        );
        let (expected_risks, expected_requirements) = _risks_and_requirements(
            !self.left.multiplicity_exposures.is_empty()
                || !self.right.multiplicity_exposures.is_empty(),
            !self.chasm_candidates.is_empty(),
            self.structural == ProjectMultiFactStructuralAlignment::ReaggregationRequired,
        );
        let finer_is = match (&self.finer, &expected_finer) {
            (Some(actual), Some(expected)) => Arc::ptr_eq(actual, expected),
            (None, None) => true,
            _ => false,
        };
        if self.structural != expected_structural
            || !finer_is
            || !_same_arcs(&self.chasm_candidates, &expected_chasms)
            || self.multiplicity_risks != expected_risks
            || self.requirements != expected_requirements
        {
            return Err(value_error(
                "Aggregate pair risks must replay exact grain evidence.",
            ));
        }
        Ok(())
    }
}

/// py: `_project/project_joined_aggregation.py:3582`
pub fn _build_pair_linkage(
    left: &Arc<ProjectJoinedAggregateGrainLinkage>,
    right: &Arc<ProjectJoinedAggregateGrainLinkage>,
) -> Checked<Arc<ProjectJoinedAggregatePairLinkage>> {
    let region = &left.multifact_region;
    if !Arc::ptr_eq(&right.multifact_region, region) {
        return Err(value_error(
            "Aggregate pair requires one exact multi-fact region.",
        ));
    }
    let comparison = _compare_grains(
        &region.evidence()?.grain_index,
        &left.contextual_grain,
        &right.contextual_grain,
    )?;
    let common = _common_grain(
        &region.evidence()?.grain_index,
        &left.contextual_grain,
        &right.contextual_grain,
        &region.evidence()?.actual_candidates,
    )?;
    let (structural, finer, chasm_candidates) = _pair_shape(left, right, &comparison, &common);
    let (risks, requirements) = _risks_and_requirements(
        !left.multiplicity_exposures.is_empty() || !right.multiplicity_exposures.is_empty(),
        !chasm_candidates.is_empty(),
        structural == ProjectMultiFactStructuralAlignment::ReaggregationRequired,
    );
    let pair = ProjectJoinedAggregatePairLinkage {
        left: left.clone(),
        right: right.clone(),
        grain_comparison: comparison,
        common_grain: common,
        chasm_candidates,
        structural,
        finer,
        multiplicity_risks: risks,
        requirements,
    };
    pair.__post_init__()?;
    Ok(Arc::new(pair))
}

/// py: `_project/project_joined_aggregation.py:3633`
pub fn _build_pair_linkages(
    linkages: &[Arc<ProjectJoinedAggregateGrainLinkage>],
) -> Checked<Vec<Arc<ProjectJoinedAggregatePairLinkage>>> {
    (0..linkages.len())
        .flat_map(|left| ((left + 1)..linkages.len()).map(move |right| (left, right)))
        .map(|(left, right)| _build_pair_linkage(&linkages[left], &linkages[right]))
        .collect()
}

/// py: `_project/project_joined_aggregation.py:3644` (`eq=False`: identity)
///
/// One exact satisfying name resolved to one stage output occurrence.
pub struct ProjectJoinedSatisfyingOutputReference {
    pub expression: Id<NameExpr>,
    pub output: Arc<ProjectJoinedStageOutputOccurrence>,
}
impl PartialEq for ProjectJoinedSatisfyingOutputReference {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectJoinedSatisfyingOutputReference {}
impl std::hash::Hash for ProjectJoinedSatisfyingOutputReference {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectJoinedSatisfyingOutputReference {
    /// py: line 3650
    pub fn __post_init__(&self, ast: &Ast) -> Result<(), pyvalue::PyError> {
        if ast.get(self.expression).name != self.output.output_name {
            return Err(value_error(
                "Satisfying output reference requires exact name lookup.",
            ));
        }
        Ok(())
    }
}

/// py: `_project/project_joined_aggregation.py:3658` (`eq=False`: identity)
///
/// One approved aggregate-LET call resolved to an existing occurrence.
pub struct ProjectJoinedSatisfyingAggregateReference {
    pub expression: Id<CallExpr>,
    pub aggregate: Arc<ProjectJoinedAggregateOccurrence>,
}
impl PartialEq for ProjectJoinedSatisfyingAggregateReference {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectJoinedSatisfyingAggregateReference {}
impl std::hash::Hash for ProjectJoinedSatisfyingAggregateReference {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectJoinedSatisfyingAggregateReference {
    /// py: line 3664
    pub fn __post_init__(&self, ast: &Ast) -> Result<(), pyvalue::PyError> {
        if semantic_aggregates::semantic_aggregate_call_name(ast, Expr::CallExpr(self.expression))
            .as_deref()
            != Some(self.aggregate.function_name.as_str())
        {
            return Err(value_error(
                "Satisfying aggregate reference requires an exact call.",
            ));
        }
        Ok(())
    }
}

/// py: `_project/project_joined_aggregation.py:3672`
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectJoinedSatisfyingReference {
    ProjectJoinedSatisfyingOutputReference(Arc<ProjectJoinedSatisfyingOutputReference>),
    ProjectJoinedSatisfyingAggregateReference(Arc<ProjectJoinedSatisfyingAggregateReference>),
}

/// py: `_project/project_joined_aggregation.py:3677`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectJoinedSatisfyingStatus {
    /// `CONCRETE`
    Concrete,
    /// `NON_CONCRETE`
    NonConcrete,
}
impl ProjectJoinedSatisfyingStatus {
    pub const ALL: &'static [Self] = &[Self::Concrete, Self::NonConcrete];
    pub fn value(self) -> &'static str {
        match self {
            Self::Concrete => "concrete",
            Self::NonConcrete => "non_concrete",
        }
    }
}
impl PartialOrd for ProjectJoinedSatisfyingStatus {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectJoinedSatisfyingStatus {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_joined_aggregation.py:3684`
pub static _SATISFYING_RETENTION_EFFECTS: LazyLock<Vec<Arc<ProjectJoinedRowRetentionEffect>>> =
    LazyLock::new(|| {
        [
            (ProjectSQLPredicateTruth::True, true),
            (ProjectSQLPredicateTruth::False, false),
            (ProjectSQLPredicateTruth::Unknown, false),
        ]
        .into_iter()
        .map(|(truth, retain_row)| {
            let effect = ProjectJoinedRowRetentionEffect { truth, retain_row };
            effect.__post_init__();
            Arc::new(effect)
        })
        .collect()
    });

/// `definition.satisfying_clause`.
fn _satisfying_clause(ast: &Ast, definition: &TableDefOrQueryDef) -> Option<Id<SatisfyingClause>> {
    match definition {
        TableDefOrQueryDef::TableDef(id) => ast.get(*id).satisfying_clause,
        TableDefOrQueryDef::QueryDef(id) => ast.get(*id).satisfying_clause,
    }
}

fn _semantic_relation(definition: &TableDefOrQueryDef) -> pietto_semantic::py::TableDefOrQueryDef {
    match *definition {
        TableDefOrQueryDef::TableDef(id) => pietto_semantic::py::TableDefOrQueryDef::TableDef(id),
        TableDefOrQueryDef::QueryDef(id) => pietto_semantic::py::TableDefOrQueryDef::QueryDef(id),
    }
}

fn _derived_relation(definition: &TableDefOrQueryDef) -> semantic_group_by::DerivedRelation {
    match *definition {
        TableDefOrQueryDef::TableDef(id) => semantic_group_by::DerivedRelation::TableDef(id),
        TableDefOrQueryDef::QueryDef(id) => semantic_group_by::DerivedRelation::QueryDef(id),
    }
}

/// Python's `==` of two expressions: frozen dataclasses compare by value, span included.
fn _same_expression(ast: &Ast, left: Expr, right: Expr) -> Checked<bool> {
    let encode = |expression: Expr| {
        encode_document(ast, Some(expression.raw()))
            .map_err(|_| value_error("Cannot compare aggregate expressions."))
    };
    Ok(left == right || encode(left)? == encode(right)?)
}

/// py: `_project/project_joined_aggregation.py:3701` (`eq=False`: identity)
///
/// Exact grouped-output predicate evidence without runtime evaluation.
pub struct ProjectJoinedSatisfyingAnalysis {
    pub input_filter: Arc<ProjectConcreteJoinedRowFilter>,
    pub mode: ProjectJoinedAggregationMode,
    pub stage_outputs: Vec<Arc<ProjectJoinedStageOutputOccurrence>>,
    pub aggregates: Vec<Arc<ProjectJoinedAggregateOccurrence>>,
    pub status: ProjectJoinedSatisfyingStatus,
    pub predicate_value_type: Arc<ValueType>,
    pub value_types: IndexMap<Expr, Arc<ValueType>>,
    pub references: Vec<ProjectJoinedSatisfyingReference>,
    /// Outputs read whose def argument does not fit: Unknown here, and their
    /// PIE-S2395 blocks the predicate.
    pub unfit_outputs: Vec<String>,
    pub diagnostics: Vec<Arc<Diagnostic>>,
    pub retention_effects: Vec<Arc<ProjectJoinedRowRetentionEffect>>,
}
impl PartialEq for ProjectJoinedSatisfyingAnalysis {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectJoinedSatisfyingAnalysis {}
impl std::hash::Hash for ProjectJoinedSatisfyingAnalysis {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectJoinedSatisfyingAnalysis {
    /// py: line 3734
    pub fn __post_init__(&self, ast: &Ast) -> Result<(), pyvalue::PyError> {
        let clause = _satisfying_clause(ast, &_definition(&self.input_filter)?);
        if !clause.is_some_and(|clause| {
            self.value_types
                .get(&ast.get(clause).expression)
                .is_some_and(|found| Arc::ptr_eq(found, &self.predicate_value_type))
        }) || self
            .stage_outputs
            .iter()
            .any(|output| !Arc::ptr_eq(&output.input_filter, &self.input_filter))
            || self
                .aggregates
                .iter()
                .any(|aggregate| !Arc::ptr_eq(&aggregate.input_filter, &self.input_filter))
        {
            return Err(value_error(
                "Satisfying analysis requires exact grouped-stage roots.",
            ));
        }
        if self.status == ProjectJoinedSatisfyingStatus::Concrete {
            if self.mode != ProjectJoinedAggregationMode::Grouped
                || self.predicate_value_type.kind != ValueTypeKind::Known
                || self.predicate_value_type.resolved_type.name != "Bool"
                || self
                    .diagnostics
                    .iter()
                    .any(|diagnostic| diagnostic.severity == Severity::Error)
                || !self.unfit_outputs.is_empty()
                || self.retention_effects != *_SATISFYING_RETENTION_EFFECTS
            {
                return Err(value_error(
                    "Concrete satisfying requires one known Bool result.",
                ));
            }
        } else if (self.diagnostics.is_empty()
            && self.unfit_outputs.is_empty()
            && self.predicate_value_type.kind != ValueTypeKind::Unknown)
            || !self.retention_effects.is_empty()
        {
            // A predicate of unknown type with no error of its own blocks
            // alone; the relation then fails closed with PIE-S2333.
            return Err(value_error(
                "Non-concrete satisfying requires exact blockers only.",
            ));
        }
        Ok(())
    }
}

/// py: `_project/project_joined_aggregation.py:3791`
pub fn _authored_unsupported_output_names(
    ast: &Ast,
    input_filter: &Arc<ProjectConcreteJoinedRowFilter>,
    outputs: &[Arc<ProjectJoinedStageOutputOccurrence>],
) -> Checked<BTreeSet<String>> {
    let supported: HashSet<&str> = outputs
        .iter()
        .map(|output| output.output_name.as_str())
        .collect();
    Ok(_select_items(ast, &_definition(input_filter)?)
        .iter()
        .filter_map(|item| _projection_output_name(ast, *item))
        .filter(|name| !supported.contains(name.as_str()))
        .collect())
}

/// py: `_project/project_joined_aggregation.py:3804`
pub fn _matching_aggregate_reference(
    ast: &mut Ast,
    input_filter: &Arc<ProjectConcreteJoinedRowFilter>,
    expression: Id<CallExpr>,
    aggregates: &[Arc<ProjectJoinedAggregateOccurrence>],
) -> Checked<Vec<Arc<ProjectJoinedAggregateOccurrence>>> {
    let Some(function_name) =
        semantic_aggregates::semantic_aggregate_call_name(ast, Expr::CallExpr(expression))
    else {
        return Ok(Vec::new());
    };
    let [argument] = ast.get(expression).arguments[..] else {
        return Ok(Vec::new());
    };
    let let_expansions = _let_expansions(ast, input_filter);
    if !semantic_aggregates::aggregate_argument_can_use_let_scope(
        ast,
        &function_name,
        argument,
        Some(&let_expansions),
    ) {
        return Ok(Vec::new());
    }
    let Expr::NameExpr(name) = argument else {
        return Err(value_error(
            "Approved aggregate LET reference lost its name root.",
        ));
    };
    if !matches!(
        _resolve(
            ast,
            &input_filter.namespace,
            &NameExprOrDottedNameExpr::NameExpr(name)
        ),
        ProjectJoinedNamespaceReferenceResolution::ProjectJoinedLetReferenceResolution(_)
    ) {
        return Ok(Vec::new());
    }
    let effective = semantic_aggregates::effective_semantic_aggregate_argument_expression(
        ast,
        &function_name,
        argument,
        Some(&let_expansions),
    );
    let satisfying_fields: Vec<Arc<ProjectJoinedRowFieldSemantics>> =
        _resolved_field_dependencies(ast, input_filter, &input_filter.namespace, argument, &[])?
            .into_iter()
            .map(|(_, _, _, field_semantics)| field_semantics)
            .collect();
    let mut found = Vec::new();
    for aggregate in aggregates {
        if aggregate.function_name != function_name {
            continue;
        }
        let [aggregate_argument] = ast.get(aggregate.call).arguments[..] else {
            continue;
        };
        let aggregate_effective =
            semantic_aggregates::effective_semantic_aggregate_argument_expression(
                ast,
                &function_name,
                aggregate_argument,
                Some(&let_expansions),
            );
        if _same_expression(ast, aggregate_effective, effective)?
            && aggregate.field_dependencies.len() == satisfying_fields.len()
            && aggregate
                .field_dependencies
                .iter()
                .zip(&satisfying_fields)
                .all(|(dependency, field_semantics)| {
                    Arc::ptr_eq(&dependency.field_semantics, field_semantics)
                })
        {
            found.push(aggregate.clone());
        }
    }
    Ok(found)
}

/// The read-only inputs of `_infer_satisfying_value` and `_infer_satisfying_predicate`.
pub struct _SatisfyingScope<'a> {
    pub input_filter: &'a Arc<ProjectConcreteJoinedRowFilter>,
    pub outputs: &'a [Arc<ProjectJoinedStageOutputOccurrence>],
    pub unsupported_names: &'a BTreeSet<String>,
    pub mismatched_names: &'a BTreeSet<String>,
    pub aggregates: &'a [Arc<ProjectJoinedAggregateOccurrence>],
}

/// `@checks_inlined_arguments` around one typer call: the type it records for the
/// expression is the checked one.
fn _checks_inlined_arguments(
    ast: &mut Ast,
    expression: Expr,
    diagnostics: &mut Vec<Arc<Diagnostic>>,
    value_types: &mut IndexMap<Expr, Arc<ValueType>>,
    infer: impl FnOnce(
        &mut Ast,
        &mut Vec<Arc<Diagnostic>>,
        &mut IndexMap<Expr, Arc<ValueType>>,
    ) -> Checked<Arc<ValueType>>,
) -> Checked<Arc<ValueType>> {
    let reported = diagnostics.len();
    let inferred = infer(ast, diagnostics, value_types)?;
    let value_type =
        _check_inlined_argument(ast, expression, inferred, diagnostics, None, Some(reported));
    value_types.insert(expression, value_type.clone());
    Ok(value_type)
}

/// py: `_project/project_joined_aggregation.py:3868` (`@checks_inlined_arguments`)
pub fn _infer_satisfying_value(
    ast: &mut Ast,
    expression: Expr,
    scope: &_SatisfyingScope<'_>,
    diagnostics: &mut Vec<Arc<Diagnostic>>,
    value_types: &mut IndexMap<Expr, Arc<ValueType>>,
    references: &mut Vec<ProjectJoinedSatisfyingReference>,
) -> Checked<Arc<ValueType>> {
    _checks_inlined_arguments(
        ast,
        expression,
        diagnostics,
        value_types,
        |ast, diagnostics, value_types| {
            let value_type =
                _satisfying_value_body(ast, expression, scope, diagnostics, references)?;
            value_types.insert(expression, value_type.clone());
            Ok(value_type)
        },
    )
}

fn _satisfying_value_body(
    ast: &mut Ast,
    expression: Expr,
    scope: &_SatisfyingScope<'_>,
    diagnostics: &mut Vec<Arc<Diagnostic>>,
    references: &mut Vec<ProjectJoinedSatisfyingReference>,
) -> Checked<Arc<ValueType>> {
    let unknown = || semantic_satisfying::_UNKNOWN_VALUE_TYPE.clone();
    Ok(match expression {
        Expr::LiteralExpr(id) => semantic_satisfying::_literal_value_type(ast, id),
        Expr::ParameterRefExpr(id) => {
            let parameter = ast.get(id);
            query_parameter_value_type(ast, &parameter.type_name, parameter.nullability)
        }
        Expr::NameExpr(id) => {
            let name = ast.get(id).name.clone();
            let matches: Vec<&Arc<ProjectJoinedStageOutputOccurrence>> = scope
                .outputs
                .iter()
                .filter(|output| output.output_name == name)
                .collect();
            match matches[..] {
                [output] => {
                    let reference = ProjectJoinedSatisfyingOutputReference {
                        expression: id,
                        output: Arc::clone(output),
                    };
                    reference.__post_init__(ast)?;
                    references.push(
                        ProjectJoinedSatisfyingReference::ProjectJoinedSatisfyingOutputReference(
                            Arc::new(reference),
                        ),
                    );
                    output.value_type.clone()
                }
                [_, _, ..] => {
                    return Err(value_error(
                        "Concrete stage output names must remain unique.",
                    ));
                }
                // The output's def argument does not fit (PIE-S2395), so it is
                // Unknown here, as in a single file.
                [] if scope.mismatched_names.contains(&name) => unknown(),
                [] => {
                    let diagnostic = if scope.unsupported_names.contains(&name) {
                        semantic_satisfying::_unsupported_output_diagnostic(ast, id)
                    } else if scope
                        .input_filter
                        .namespace
                        .visible_fields()
                        .iter()
                        .any(|field| field.evidence.name == name)
                    {
                        semantic_satisfying::_input_field_reference_diagnostic(ast, id)
                    } else {
                        semantic_satisfying::_unknown_output_diagnostic(ast, id)
                    };
                    diagnostics.push(diagnostic);
                    unknown()
                }
            }
        }
        Expr::CallExpr(id) => {
            if !semantic_aggregates::is_semantic_aggregate_call(ast, expression) {
                diagnostics.push(semantic_satisfying::_unsupported_expression_diagnostic(
                    ast, expression, None,
                ));
                return Ok(unknown());
            }
            let matches =
                _matching_aggregate_reference(ast, scope.input_filter, id, scope.aggregates)?;
            let [aggregate] = &matches[..] else {
                diagnostics.push(semantic_aggregates::invalid_context_diagnostic(
                    ast,
                    expression,
                    "having clause",
                ));
                return Ok(unknown());
            };
            let reference = ProjectJoinedSatisfyingAggregateReference {
                expression: id,
                aggregate: aggregate.clone(),
            };
            reference.__post_init__(ast)?;
            references.push(
                ProjectJoinedSatisfyingReference::ProjectJoinedSatisfyingAggregateReference(
                    Arc::new(reference),
                ),
            );
            // The `let:` name must fit each `def` parameter it is the
            // argument of, as wherever it is typed.
            let argument = *ast.get(id).arguments.first().ok_or_else(|| {
                value_error("Approved aggregate LET reference lost its argument.")
            })?;
            let Expr::NameExpr(argument_name) = argument else {
                return Err(value_error(
                    "Approved aggregate LET reference lost its name root.",
                ));
            };
            let argument_name = ast.get(argument_name).name.clone();
            for value in &scope.input_filter.namespace.let_values {
                if ast.get(value.occurrence.binding).name == argument_name {
                    _check_inlined_argument(
                        ast,
                        argument,
                        value.value_type.clone(),
                        diagnostics,
                        None,
                        None,
                    );
                }
            }
            aggregate.result_value_type.clone()
        }
        _ if semantic_aggregates::contains_semantic_aggregate(ast, expression) => {
            diagnostics.push(semantic_aggregates::invalid_context_diagnostic(
                ast,
                expression,
                "having clause",
            ));
            unknown()
        }
        _ => {
            diagnostics.push(semantic_satisfying::_unsupported_expression_diagnostic(
                ast, expression, None,
            ));
            unknown()
        }
    })
}

/// py: `_project/project_joined_aggregation.py:3977` (`@checks_inlined_arguments`)
pub fn _infer_satisfying_predicate(
    ast: &mut Ast,
    expression: Expr,
    scope: &_SatisfyingScope<'_>,
    diagnostics: &mut Vec<Arc<Diagnostic>>,
    value_types: &mut IndexMap<Expr, Arc<ValueType>>,
    references: &mut Vec<ProjectJoinedSatisfyingReference>,
) -> Checked<Arc<ValueType>> {
    _checks_inlined_arguments(
        ast,
        expression,
        diagnostics,
        value_types,
        |ast, diagnostics, value_types| {
            _satisfying_predicate_body(ast, expression, scope, diagnostics, value_types, references)
        },
    )
}

fn _satisfying_predicate_body(
    ast: &mut Ast,
    expression: Expr,
    scope: &_SatisfyingScope<'_>,
    diagnostics: &mut Vec<Arc<Diagnostic>>,
    value_types: &mut IndexMap<Expr, Arc<ValueType>>,
    references: &mut Vec<ProjectJoinedSatisfyingReference>,
) -> Checked<Arc<ValueType>> {
    let unknown = || semantic_satisfying::_UNKNOWN_VALUE_TYPE.clone();
    let value_type = match expression {
        Expr::NameExpr(_)
        | Expr::LiteralExpr(_)
        | Expr::ParameterRefExpr(_)
        | Expr::CallExpr(_) => {
            return _infer_satisfying_value(
                ast,
                expression,
                scope,
                diagnostics,
                value_types,
                references,
            );
        }
        Expr::ComparisonExpr(id) => {
            let node = ast.get(id).clone();
            if !semantic_satisfying::_ALLOWED_COMPARISON_OPERATORS.contains(&node.operator.as_str())
            {
                diagnostics.push(semantic_satisfying::_unsupported_expression_diagnostic(
                    ast,
                    expression,
                    Some(&format!("comparison operator `{}`", node.operator)),
                ));
                unknown()
            } else {
                let left = _infer_satisfying_value(
                    ast,
                    node.left,
                    scope,
                    diagnostics,
                    value_types,
                    references,
                )?;
                let right = _infer_satisfying_value(
                    ast,
                    node.right,
                    scope,
                    diagnostics,
                    value_types,
                    references,
                )?;
                if left.kind == ValueTypeKind::Unknown || right.kind == ValueTypeKind::Unknown {
                    unknown()
                } else {
                    let literals = comparison_literals(
                        ast,
                        node.left,
                        node.right,
                        &RowSchema::default(),
                        None,
                    );
                    let (value_type, expected) =
                        resolved_comparison_value_type(ast, &left, &right, None, Some(&literals));
                    if let Some(expected) = expected {
                        diagnostics.push(semantic_satisfying::comparison_operands_diagnostic(
                            ast,
                            expression,
                            &node.operator,
                            expected,
                            [&left, &right],
                            &literals,
                            None,
                        ));
                    }
                    value_type
                }
            }
        }
        Expr::BinaryExpr(id) if matches!(ast.get(id).operator.as_str(), "and" | "or") => {
            let node = ast.get(id).clone();
            let left = _infer_satisfying_predicate(
                ast,
                node.left,
                scope,
                diagnostics,
                value_types,
                references,
            )?;
            let right = _infer_satisfying_predicate(
                ast,
                node.right,
                scope,
                diagnostics,
                value_types,
                references,
            )?;
            if left.kind == ValueTypeKind::Unknown || right.kind == ValueTypeKind::Unknown {
                unknown()
            } else if semantic_satisfying::_is_bool(ast, &left, None)
                && semantic_satisfying::_is_bool(ast, &right, None)
            {
                semantic_satisfying::_BOOL_VALUE_TYPE.clone()
            } else {
                diagnostics.push(semantic_satisfying::_invalid_operands_diagnostic(
                    ast,
                    expression,
                    &node.operator,
                    "Bool operands",
                ));
                unknown()
            }
        }
        _ => {
            diagnostics.push(semantic_satisfying::_unsupported_expression_diagnostic(
                ast, expression, None,
            ));
            unknown()
        }
    };
    value_types.insert(expression, value_type.clone());
    Ok(value_type)
}

/// py: `_project/project_joined_aggregation.py:4094`
pub fn _build_satisfying_analysis(
    ast: &mut Ast,
    input_filter: &Arc<ProjectConcreteJoinedRowFilter>,
    mode: ProjectJoinedAggregationMode,
    outputs: &[Arc<ProjectJoinedStageOutputOccurrence>],
    aggregates: &[Arc<ProjectJoinedAggregateOccurrence>],
    mismatched_names: &BTreeSet<String>,
) -> Checked<Option<Arc<ProjectJoinedSatisfyingAnalysis>>> {
    let definition = _definition(input_filter)?;
    let Some(clause) = _satisfying_clause(ast, &definition) else {
        return Ok(None);
    };
    let predicate = ast.get(clause).expression;
    let analysis = |ast: &Ast,
                    status,
                    predicate_value_type,
                    value_types,
                    references,
                    unfit_outputs,
                    diagnostics,
                    retention_effects| {
        let analysis = ProjectJoinedSatisfyingAnalysis {
            input_filter: input_filter.clone(),
            mode,
            stage_outputs: outputs.to_vec(),
            aggregates: aggregates.to_vec(),
            status,
            predicate_value_type,
            value_types,
            references,
            unfit_outputs,
            diagnostics,
            retention_effects,
        };
        analysis.__post_init__(ast)?;
        Ok(Some(Arc::new(analysis)))
    };
    if let Some(diagnostic) =
        semantic_satisfying::no_group_satisfying_diagnostic(ast, _semantic_relation(&definition))
    {
        let unknown = semantic_satisfying::_UNKNOWN_VALUE_TYPE.clone();
        let value_types = IndexMap::from([(predicate, unknown.clone())]);
        return analysis(
            ast,
            ProjectJoinedSatisfyingStatus::NonConcrete,
            unknown,
            value_types,
            Vec::new(),
            Vec::new(),
            vec![diagnostic],
            Vec::new(),
        );
    }

    let mut diagnostics = Vec::new();
    let mut value_types = IndexMap::new();
    let mut references = Vec::new();
    let unsupported_names = _authored_unsupported_output_names(ast, input_filter, outputs)?;
    let scope = _SatisfyingScope {
        input_filter,
        outputs,
        unsupported_names: &unsupported_names,
        mismatched_names,
        aggregates,
    };
    let value_type = _infer_satisfying_predicate(
        ast,
        predicate,
        &scope,
        &mut diagnostics,
        &mut value_types,
        &mut references,
    )?;
    if diagnostics.is_empty() {
        if let Some(bool_diagnostic) =
            semantic_satisfying::_bool_predicate_diagnostic(ast, predicate, &value_type, None)
        {
            diagnostics.push(bool_diagnostic);
        } else if value_type.kind == ValueTypeKind::Unknown {
            // As in a single file, a null literal compared or combined in the
            // predicate is PIE-S2327; any other predicate of unknown type
            // leaves the relation to its completion's PIE-S2333.
            if let Some(null_literal) = semantic_satisfying::_null_literal_leaf(ast, predicate) {
                diagnostics.push(semantic_satisfying::_unsupported_expression_diagnostic(
                    ast,
                    Expr::LiteralExpr(null_literal),
                    Some("null literal"),
                ));
            }
        }
    }
    let status = if diagnostics.is_empty()
        && value_type.kind == ValueTypeKind::Known
        && value_type.resolved_type.name == "Bool"
    {
        ProjectJoinedSatisfyingStatus::Concrete
    } else {
        ProjectJoinedSatisfyingStatus::NonConcrete
    };
    let mut unfit_outputs: Vec<String> = Vec::new();
    for expression in value_types.keys() {
        if let Expr::NameExpr(id) = expression {
            let name = &ast.get(*id).name;
            if mismatched_names.contains(name) && !unfit_outputs.contains(name) {
                unfit_outputs.push(name.clone());
            }
        }
    }
    let retention_effects = if status == ProjectJoinedSatisfyingStatus::Concrete {
        _SATISFYING_RETENTION_EFFECTS.clone()
    } else {
        Vec::new()
    };
    analysis(
        ast,
        status,
        value_type,
        value_types,
        references,
        unfit_outputs,
        diagnostics,
        retention_effects,
    )
}

fn _key_item(key: &ProjectJoinedAnyGroupKey) -> Id<GroupByItem> {
    match key {
        ProjectJoinedAnyGroupKey::ProjectJoinedGroupKeyOccurrence(key) => key.item,
        ProjectJoinedAnyGroupKey::ProjectJoinedComputedGroupKeyOccurrence(key) => key.item,
    }
}

/// py: `_project/project_joined_aggregation.py:4184`
pub fn _require_stage_evidence(
    ast: &Ast,
    input_filter: &Arc<ProjectConcreteJoinedRowFilter>,
    mode: ProjectJoinedAggregationMode,
    group_keys: &[ProjectJoinedAnyGroupKey],
    aggregates: &[Arc<ProjectJoinedAggregateOccurrence>],
    stage_outputs: &[Arc<ProjectJoinedStageOutputOccurrence>],
    group_protections: &[Arc<ProjectJoinedGroupProtection>],
    grain_linkages: &[Arc<ProjectJoinedAggregateGrainLinkage>],
    pair_linkages: &[Arc<ProjectJoinedAggregatePairLinkage>],
) -> Checked<()> {
    let definition = _definition(input_filter)?;
    let select_items = _select_items(ast, &definition);
    let expected_aggregate_items: Vec<(Id<SelectItem>, Expr)> = select_items
        .iter()
        .filter(|item| !matches!(ast.get(**item).expression, Expr::WindowExpr(_)))
        .flat_map(|item| {
            semantic_aggregates::aggregate_composition_leaves(ast, ast.get(*item).expression)
                .unwrap_or_default()
                .into_iter()
                .filter(|call| semantic_aggregates::is_semantic_aggregate_call(ast, *call))
                .map(|call| (*item, call))
        })
        .collect();
    let final_grain = input_filter
        .joined_semantics
        .multifact_region()
        .final_properties
        .relational
        .grain
        .clone();
    let staged: Vec<(i64, Id<SelectItem>)> = select_items
        .iter()
        .enumerate()
        .filter(|(_, item)| {
            mode != ProjectJoinedAggregationMode::Absent
                && !matches!(ast.get(**item).expression, Expr::WindowExpr(_))
        })
        .map(|(ordinal, item)| (ordinal as i64, *item))
        .collect();
    let output_leaves: Vec<Arc<ProjectJoinedAggregateOccurrence>> = stage_outputs
        .iter()
        .flat_map(|output| match &output.aggregate {
            Some(aggregate) => vec![aggregate.clone()],
            None => output.composition_aggregates.clone(),
        })
        .collect();
    if group_keys
        .iter()
        .any(|key| !Arc::ptr_eq(_any_key_parts(key).0, input_filter))
        || aggregates
            .iter()
            .any(|aggregate| !Arc::ptr_eq(&aggregate.input_filter, input_filter))
        || stage_outputs
            .iter()
            .any(|output| !Arc::ptr_eq(&output.input_filter, input_filter))
        || !_same_arcs(aggregates, &output_leaves)
        || stage_outputs.iter().any(|output| {
            output
                .composition_group_keys
                .values()
                .any(|key| !group_keys.contains(key))
        })
        || !stage_outputs
            .iter()
            .map(|output| (output.selected_output_ordinal, output.item))
            .eq(staged.iter().copied())
        || group_protections
            .iter()
            .any(|protection| !Arc::ptr_eq(&protection.input_filter, input_filter))
        || aggregates.len() != expected_aggregate_items.len()
        || aggregates
            .iter()
            .zip(&expected_aggregate_items)
            .any(|(aggregate, (item, call))| {
                aggregate.item != *item || Expr::CallExpr(aggregate.call) != *call
            })
        || grain_linkages.len() != aggregates.len()
        || grain_linkages
            .iter()
            .zip(aggregates)
            .any(|(linkage, aggregate)| !Arc::ptr_eq(&linkage.aggregate, aggregate))
    {
        return Err(value_error(
            "Joined aggregation evidence lost exact source order.",
        ));
    }
    // A plain projection has no aggregate witnesses. Keep its JOIN grain deferred.
    if !grain_linkages.is_empty() {
        let protected: Vec<ProjectGrainFactorIdentity> = group_protections
            .iter()
            .flat_map(|protection| protection.protected_factors.iter().cloned())
            .collect();
        let expected_computed = _computed_key_factors(input_filter, group_keys)?;
        let expected_protected = _ordered_factors(&final_grain.active, &protected)?;
        if grain_linkages.iter().any(|linkage| {
            linkage.computed_key_factors != expected_computed
                || linkage.group_protection_factors != expected_protected
        }) {
            return Err(value_error(
                "Joined aggregation evidence lost exact source order.",
            ));
        }
    }
    let expected_pairs: Vec<(usize, usize)> = (0..grain_linkages.len())
        .flat_map(|left| ((left + 1)..grain_linkages.len()).map(move |right| (left, right)))
        .collect();
    if pair_linkages.len() != expected_pairs.len()
        || pair_linkages
            .iter()
            .zip(&expected_pairs)
            .any(|(pair, (left, right))| {
                !Arc::ptr_eq(&pair.left, &grain_linkages[*left])
                    || !Arc::ptr_eq(&pair.right, &grain_linkages[*right])
            })
    {
        return Err(value_error(
            "Aggregate pairs must retain deterministic i < j order.",
        ));
    }
    if mode == ProjectJoinedAggregationMode::Grouped {
        let clause = _group_by_clause(ast, &definition);
        let members = _protection_members(group_keys);
        let exact = clause.is_some_and(|clause| {
            let items = &ast.get(clause).items;
            group_keys.len() == items.len()
                && group_keys
                    .iter()
                    .zip(items)
                    .all(|(key, item)| _key_item(key) == *item)
        });
        // Every JOIN side a key reads keeps exactly its own protection record.
        if !exact
            || group_protections.len() != members.len()
            || group_protections.iter().zip(&members).any(
                |(protection, (properties, introduction_use, direct, computed))| {
                    !Arc::ptr_eq(&protection.input_properties, properties)
                        || !Arc::ptr_eq(&protection.introduction_use, introduction_use)
                        || !_same_arcs(&protection.group_keys, direct)
                        || !_same_arcs(&protection.computed_keys, computed)
                },
            )
        {
            return Err(value_error(
                "Concrete grouped evidence must cover every group key.",
            ));
        }
    } else if !group_keys.is_empty() || !group_protections.is_empty() {
        return Err(value_error(
            "Non-grouped modes cannot retain group authority.",
        ));
    }
    Ok(())
}

/// py: `_project/project_joined_aggregation.py:4331` (`eq=False`: identity)
///
/// Exact Slice-10 input namespace without final-output identity.
pub struct ProjectJoinedPostAggregateNamespace {
    pub input_filter: Arc<ProjectConcreteJoinedRowFilter>,
    pub mode: ProjectJoinedAggregationMode,
    pub outputs: Vec<Arc<ProjectJoinedStageOutputOccurrence>>,
    pub input_namespace: Option<Arc<ProjectJoinedScalarNamespace>>,
}
impl PartialEq for ProjectJoinedPostAggregateNamespace {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectJoinedPostAggregateNamespace {}
impl std::hash::Hash for ProjectJoinedPostAggregateNamespace {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectJoinedPostAggregateNamespace {
    /// py: line 4343 (`__post_init__` sets the `init=False` `input_namespace`)
    pub fn new(
        input_filter: Arc<ProjectConcreteJoinedRowFilter>,
        mode: ProjectJoinedAggregationMode,
        outputs: Vec<Arc<ProjectJoinedStageOutputOccurrence>>,
    ) -> Checked<Self> {
        if outputs
            .iter()
            .any(|output| !Arc::ptr_eq(&output.input_filter, &input_filter))
        {
            return Err(value_error(
                "Post-aggregate namespace requires exact stage outputs.",
            ));
        }
        let names: HashSet<&str> = outputs
            .iter()
            .map(|output| output.output_name.as_str())
            .collect();
        if names.len() != outputs.len() {
            return Err(value_error("Post-aggregate output names must be unique."));
        }
        let input_namespace = if mode == ProjectJoinedAggregationMode::Absent {
            if !outputs.is_empty() {
                return Err(value_error(
                    "Absent aggregation has no stage output occurrence.",
                ));
            }
            Some(input_filter.namespace.clone())
        } else {
            if outputs.is_empty() {
                return Err(value_error(
                    "Aggregate namespace requires selected stage outputs.",
                ));
            }
            None
        };
        Ok(Self {
            input_filter,
            mode,
            outputs,
            input_namespace,
        })
    }
    /// py: line 4363
    pub fn find_output(&self, name: &str) -> Vec<Arc<ProjectJoinedStageOutputOccurrence>> {
        self.outputs
            .iter()
            .filter(|output| output.output_name == name)
            .cloned()
            .collect()
    }
}

/// py: `_project/project_joined_aggregation.py:4373` (`eq=False`: identity)
///
/// One closed risk-free joined aggregate stage or exact absent stage.
pub struct ProjectConcreteJoinedAggregation {
    pub filter_set: Arc<ProjectJoinedRowFilterSet>,
    pub input_filter: Arc<ProjectConcreteJoinedRowFilter>,
    pub mode: ProjectJoinedAggregationMode,
    pub group_keys: Vec<ProjectJoinedAnyGroupKey>,
    pub aggregates: Vec<Arc<ProjectJoinedAggregateOccurrence>>,
    pub stage_outputs: Vec<Arc<ProjectJoinedStageOutputOccurrence>>,
    pub group_protections: Vec<Arc<ProjectJoinedGroupProtection>>,
    pub grain_linkages: Vec<Arc<ProjectJoinedAggregateGrainLinkage>>,
    pub pair_linkages: Vec<Arc<ProjectJoinedAggregatePairLinkage>>,
    pub satisfying: Option<Arc<ProjectJoinedSatisfyingAnalysis>>,
    pub post_aggregate: Arc<ProjectJoinedPostAggregateNamespace>,
    pub diagnostics: Vec<Arc<Diagnostic>>,
}
impl PartialEq for ProjectConcreteJoinedAggregation {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectConcreteJoinedAggregation {}
impl std::hash::Hash for ProjectConcreteJoinedAggregation {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectConcreteJoinedAggregation {
    /// py: line 4397
    pub fn __post_init__(&self, ast: &Ast) -> Result<(), pyvalue::PyError> {
        _require_stage_evidence(
            ast,
            &self.input_filter,
            self.mode,
            &self.group_keys,
            &self.aggregates,
            &self.stage_outputs,
            &self.group_protections,
            &self.grain_linkages,
            &self.pair_linkages,
        )?;
        let retained =
            ProjectJoinedRowFilterResult::ProjectConcreteJoinedRowFilter(self.input_filter.clone());
        if !self.filter_set.results.contains(&retained)
            || !Arc::ptr_eq(&self.post_aggregate.input_filter, &self.input_filter)
            || self.post_aggregate.mode != self.mode
            || !_same_arcs(&self.post_aggregate.outputs, &self.stage_outputs)
            || self
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.severity == Severity::Error)
            || self
                .grain_linkages
                .iter()
                .any(|linkage| !linkage.requirements.is_empty())
            || self
                .pair_linkages
                .iter()
                .any(|linkage| !linkage.requirements.is_empty())
            || self.satisfying.as_ref().is_some_and(|satisfying| {
                satisfying.status != ProjectJoinedSatisfyingStatus::Concrete
            })
        {
            return Err(value_error(
                "Concrete joined aggregation requires closed exact authority.",
            ));
        }
        match self.mode {
            ProjectJoinedAggregationMode::Absent => {
                if !self.group_keys.is_empty()
                    || !self.aggregates.is_empty()
                    || !self.stage_outputs.is_empty()
                    || !self.group_protections.is_empty()
                    || !self.grain_linkages.is_empty()
                    || !self.pair_linkages.is_empty()
                    || self.satisfying.is_some()
                {
                    return Err(value_error(
                        "Absent aggregation cannot manufacture a stage.",
                    ));
                }
            }
            ProjectJoinedAggregationMode::Grouped => {
                if self.group_keys.is_empty() || self.aggregates.is_empty() {
                    return Err(value_error(
                        "Concrete GROUPED mode requires keys and aggregates.",
                    ));
                }
            }
            ProjectJoinedAggregationMode::Global => {
                if !self.group_keys.is_empty()
                    || self.aggregates.is_empty()
                    || !self.group_protections.is_empty()
                {
                    return Err(value_error(
                        "Concrete GLOBAL mode requires only aggregate authority.",
                    ));
                }
            }
        }
        Ok(())
    }
}

/// py: `_project/project_joined_aggregation.py:4451`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectJoinedAggregationNonConcreteReason {
    /// `UPSTREAM_FILTER_NON_CONCRETE`
    UpstreamFilterNonConcrete,
    /// `GROUP_KEY_NON_CONCRETE`
    GroupKeyNonConcrete,
    /// `AGGREGATE_NON_CONCRETE`
    AggregateNonConcrete,
    /// `SELECTED_OUTPUT_NON_CONCRETE`
    SelectedOutputNonConcrete,
    /// `INTRINSIC_GRAIN_NON_CONCRETE`
    IntrinsicGrainNonConcrete,
    /// `AGGREGATE_ALGEBRA_REQUIRED`
    AggregateAlgebraRequired,
    /// `SATISFYING_NON_CONCRETE`
    SatisfyingNonConcrete,
}
impl ProjectJoinedAggregationNonConcreteReason {
    pub const ALL: &'static [Self] = &[
        Self::UpstreamFilterNonConcrete,
        Self::GroupKeyNonConcrete,
        Self::AggregateNonConcrete,
        Self::SelectedOutputNonConcrete,
        Self::IntrinsicGrainNonConcrete,
        Self::AggregateAlgebraRequired,
        Self::SatisfyingNonConcrete,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::UpstreamFilterNonConcrete => "upstream_filter_non_concrete",
            Self::GroupKeyNonConcrete => "group_key_non_concrete",
            Self::AggregateNonConcrete => "aggregate_non_concrete",
            Self::SelectedOutputNonConcrete => "selected_output_non_concrete",
            Self::IntrinsicGrainNonConcrete => "intrinsic_grain_non_concrete",
            Self::AggregateAlgebraRequired => "aggregate_algebra_required",
            Self::SatisfyingNonConcrete => "satisfying_non_concrete",
        }
    }
}
impl PartialOrd for ProjectJoinedAggregationNonConcreteReason {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectJoinedAggregationNonConcreteReason {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_joined_aggregation.py:4464` (`eq=False`: identity)
///
/// One complete Slice-9 blocker with no post-aggregate namespace.
pub struct ProjectNonConcreteJoinedAggregation {
    pub filter_set: Arc<ProjectJoinedRowFilterSet>,
    pub input_filter: ProjectJoinedRowFilterResult,
    pub reason: ProjectJoinedAggregationNonConcreteReason,
    pub mode: Option<ProjectJoinedAggregationMode>,
    pub group_key_results: Vec<ProjectJoinedGroupKeyResult>,
    pub aggregate_results: Vec<ProjectJoinedAggregateResult>,
    pub stage_outputs: Vec<Arc<ProjectJoinedStageOutputOccurrence>>,
    pub selected_output_issues: Vec<Arc<ProjectJoinedSelectedOutputIssue>>,
    pub group_protections: Vec<Arc<ProjectJoinedGroupProtection>>,
    pub grain_linkages: Vec<Arc<ProjectJoinedAggregateGrainLinkage>>,
    pub pair_linkages: Vec<Arc<ProjectJoinedAggregatePairLinkage>>,
    pub grain_blocker: Option<Arc<ProjectIRProvidedIntrinsicGrain>>,
    pub satisfying: Option<Arc<ProjectJoinedSatisfyingAnalysis>>,
    pub diagnostics: Vec<Arc<Diagnostic>>,
    pub post_aggregate: (),
}
impl PartialEq for ProjectNonConcreteJoinedAggregation {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectNonConcreteJoinedAggregation {}
impl std::hash::Hash for ProjectNonConcreteJoinedAggregation {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectNonConcreteJoinedAggregation {
    /// A terminal with every stage field empty (the Python defaults).
    fn empty(
        filter_set: &Arc<ProjectJoinedRowFilterSet>,
        input_filter: ProjectJoinedRowFilterResult,
        reason: ProjectJoinedAggregationNonConcreteReason,
        mode: Option<ProjectJoinedAggregationMode>,
    ) -> Self {
        Self {
            filter_set: filter_set.clone(),
            input_filter,
            reason,
            mode,
            group_key_results: Vec::new(),
            aggregate_results: Vec::new(),
            stage_outputs: Vec::new(),
            selected_output_issues: Vec::new(),
            group_protections: Vec::new(),
            grain_linkages: Vec::new(),
            pair_linkages: Vec::new(),
            grain_blocker: None,
            satisfying: None,
            diagnostics: Vec::new(),
            post_aggregate: (),
        }
    }

    /// py: line 4493
    pub fn __post_init__(&self) -> Result<(), pyvalue::PyError> {
        use ProjectJoinedAggregationNonConcreteReason as Reason;
        if !self.filter_set.results.contains(&self.input_filter) {
            return Err(value_error(
                "Joined aggregation terminal requires exact filter roots.",
            ));
        }
        if self.reason == Reason::UpstreamFilterNonConcrete {
            if !matches!(
                self.input_filter,
                ProjectJoinedRowFilterResult::ProjectNonConcreteJoinedRowFilter(_)
            ) || self.mode.is_some()
                || !self.group_key_results.is_empty()
                || !self.aggregate_results.is_empty()
                || !self.stage_outputs.is_empty()
                || !self.selected_output_issues.is_empty()
                || !self.group_protections.is_empty()
                || !self.grain_linkages.is_empty()
                || !self.pair_linkages.is_empty()
                || self.grain_blocker.is_some()
                || self.satisfying.is_some()
                || !self.diagnostics.is_empty()
            {
                return Err(value_error(
                    "Upstream filter terminal cannot publish partial stage.",
                ));
            }
            return Ok(());
        }
        let ProjectJoinedRowFilterResult::ProjectConcreteJoinedRowFilter(input_filter) =
            &self.input_filter
        else {
            return Err(value_error(
                "Local aggregation blocker requires concrete filtered rows.",
            ));
        };
        let Some(mode) = self.mode else {
            return Err(value_error(
                "Local aggregation blocker requires concrete filtered rows.",
            ));
        };
        let has_group_issue = self.group_key_results.iter().any(|item| {
            matches!(
                item,
                ProjectJoinedGroupKeyResult::ProjectJoinedGroupKeyIssue(_)
            )
        });
        let has_aggregate_issue = self.aggregate_results.iter().any(|item| {
            matches!(
                item,
                ProjectJoinedAggregateResult::ProjectJoinedAggregateIssue(_)
            )
        });
        if self.reason == Reason::IntrinsicGrainNonConcrete {
            let final_grain = input_filter
                .joined_semantics
                .multifact_region()
                .final_properties
                .relational
                .grain
                .clone();
            if !self
                .grain_blocker
                .as_ref()
                .is_some_and(|blocker| Arc::ptr_eq(blocker, &final_grain))
                || final_grain.state != ProjectGrainBasisState::Unknown
                || mode == ProjectJoinedAggregationMode::Absent
                || self.aggregate_results.is_empty()
                || has_group_issue
                || has_aggregate_issue
                || !self.selected_output_issues.is_empty()
                || !self.grain_linkages.is_empty()
                || !self.pair_linkages.is_empty()
                || self.satisfying.is_some()
                || !self.diagnostics.is_empty()
            {
                return Err(value_error(
                    "Unknown-grain terminal requires its exact aggregate blocker.",
                ));
            }
            return Ok(());
        }
        if self.grain_blocker.is_some() {
            return Err(value_error(
                "Other aggregate terminals cannot borrow a grain blocker.",
            ));
        }
        let has_output_issue = !self.selected_output_issues.is_empty();
        let has_risk = self
            .grain_linkages
            .iter()
            .any(|item| !item.requirements.is_empty())
            || self
                .pair_linkages
                .iter()
                .any(|item| !item.requirements.is_empty());
        let has_satisfying_issue = self.satisfying.as_ref().is_some_and(|satisfying| {
            satisfying.status == ProjectJoinedSatisfyingStatus::NonConcrete
        });
        let expected = _non_concrete_reason(
            has_group_issue,
            has_aggregate_issue,
            has_output_issue,
            has_risk,
        );
        if self.reason != expected
            || !(has_group_issue
                || has_aggregate_issue
                || has_output_issue
                || has_risk
                || has_satisfying_issue)
        {
            return Err(value_error(
                "Joined aggregation terminal reason lost its root cause.",
            ));
        }
        Ok(())
    }
}

/// The first root cause, in the order Python's nested conditional tests them.
fn _non_concrete_reason(
    has_group_issue: bool,
    has_aggregate_issue: bool,
    has_output_issue: bool,
    has_risk: bool,
) -> ProjectJoinedAggregationNonConcreteReason {
    use ProjectJoinedAggregationNonConcreteReason as Reason;
    if has_group_issue {
        Reason::GroupKeyNonConcrete
    } else if has_aggregate_issue {
        Reason::AggregateNonConcrete
    } else if has_output_issue {
        Reason::SelectedOutputNonConcrete
    } else if has_risk {
        Reason::AggregateAlgebraRequired
    } else {
        Reason::SatisfyingNonConcrete
    }
}

/// py: `_project/project_joined_aggregation.py:4606`
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectJoinedAggregationResult {
    ProjectConcreteJoinedAggregation(Arc<ProjectConcreteJoinedAggregation>),
    ProjectNonConcreteJoinedAggregation(Arc<ProjectNonConcreteJoinedAggregation>),
}

/// py: `_project/project_joined_aggregation.py:4611`
pub fn _mode(ast: &Ast, definition: &TableDefOrQueryDef) -> ProjectJoinedAggregationMode {
    if _group_by_clause(ast, definition).is_some() {
        return ProjectJoinedAggregationMode::Grouped;
    }
    if _select_items(ast, definition).iter().any(|item| {
        let expression = ast.get(*item).expression;
        !matches!(expression, Expr::WindowExpr(_))
            && semantic_aggregates::contains_semantic_aggregate(ast, expression)
    }) {
        return ProjectJoinedAggregationMode::Global;
    }
    ProjectJoinedAggregationMode::Absent
}

/// py: `_project/project_joined_aggregation.py:4623`
pub fn _ordered_diagnostics(
    group_key_results: &[ProjectJoinedGroupKeyResult],
    aggregate_results: &[ProjectJoinedAggregateResult],
    selected_output_issues: &[Arc<ProjectJoinedSelectedOutputIssue>],
    satisfying: Option<&Arc<ProjectJoinedSatisfyingAnalysis>>,
) -> Vec<Arc<Diagnostic>> {
    let mut ordered: Vec<Arc<Diagnostic>> = group_key_results
        .iter()
        .filter_map(|item| match item {
            ProjectJoinedGroupKeyResult::ProjectJoinedGroupKeyIssue(issue) => {
                Some(issue.diagnostics.iter().cloned())
            }
            _ => None,
        })
        .flatten()
        .collect();
    let mut selected: Vec<(i64, &[Arc<Diagnostic>])> = aggregate_results
        .iter()
        .filter_map(|item| match item {
            ProjectJoinedAggregateResult::ProjectJoinedAggregateIssue(issue) => {
                Some((issue.selected_output_ordinal, issue.diagnostics.as_slice()))
            }
            ProjectJoinedAggregateResult::ProjectJoinedAggregateOccurrence(_) => None,
        })
        .chain(selected_output_issues.iter().map(|item| {
            (
                item.selected_output_ordinal.unwrap_or(-1),
                item.diagnostics.as_slice(),
            )
        }))
        .collect();
    // `sorted(..., key=ordinal)` is stable, as is `sort_by_key`.
    selected.sort_by_key(|(ordinal, _)| *ordinal);
    ordered.extend(
        selected
            .into_iter()
            .flat_map(|(_, values)| values.iter().cloned()),
    );
    if let Some(satisfying) = satisfying {
        ordered.extend(satisfying.diagnostics.iter().cloned());
    }
    ordered
}

/// py: `_project/project_joined_aggregation.py:4662`
///
/// Build one exact Slice-9 result without Project IR allocation or repair.
pub fn build_project_joined_aggregation(
    ast: &mut Ast,
    filter_set: &Arc<ProjectJoinedRowFilterSet>,
    input_filter: &ProjectJoinedRowFilterResult,
) -> Checked<ProjectJoinedAggregationResult> {
    use ProjectJoinedAggregationNonConcreteReason as Reason;
    let terminal = |terminal: ProjectNonConcreteJoinedAggregation| {
        terminal.__post_init__()?;
        Ok(ProjectJoinedAggregationResult::ProjectNonConcreteJoinedAggregation(Arc::new(terminal)))
    };
    if !filter_set.results.contains(input_filter) {
        return Err(value_error(
            "Joined aggregation requires exact Slice-8 membership.",
        ));
    }
    let input_filter = match input_filter {
        ProjectJoinedRowFilterResult::ProjectNonConcreteJoinedRowFilter(_) => {
            return terminal(ProjectNonConcreteJoinedAggregation::empty(
                filter_set,
                input_filter.clone(),
                Reason::UpstreamFilterNonConcrete,
                None,
            ));
        }
        ProjectJoinedRowFilterResult::ProjectConcreteJoinedRowFilter(input_filter) => input_filter,
    };
    let retained =
        ProjectJoinedRowFilterResult::ProjectConcreteJoinedRowFilter(input_filter.clone());
    let definition = _definition(input_filter)?;
    let mode = _mode(ast, &definition);
    let group_key_results = _build_group_keys(ast, input_filter)?;
    let group_keys: Vec<ProjectJoinedAnyGroupKey> = group_key_results
        .iter()
        .filter_map(|item| match item {
            ProjectJoinedGroupKeyResult::ProjectJoinedGroupKeyOccurrence(key) => Some(
                ProjectJoinedAnyGroupKey::ProjectJoinedGroupKeyOccurrence(key.clone()),
            ),
            ProjectJoinedGroupKeyResult::ProjectJoinedComputedGroupKeyOccurrence(key) => {
                Some(ProjectJoinedAnyGroupKey::ProjectJoinedComputedGroupKeyOccurrence(key.clone()))
            }
            ProjectJoinedGroupKeyResult::ProjectJoinedGroupKeyIssue(_) => None,
        })
        .collect();
    let aggregate_results = _build_aggregate_results(ast, input_filter)?;
    let aggregates: Vec<Arc<ProjectJoinedAggregateOccurrence>> = aggregate_results
        .iter()
        .filter_map(|item| match item {
            ProjectJoinedAggregateResult::ProjectJoinedAggregateOccurrence(item) => {
                Some(item.clone())
            }
            ProjectJoinedAggregateResult::ProjectJoinedAggregateIssue(_) => None,
        })
        .collect();
    let (stage_outputs, selected_output_issues) = _build_stage_outputs(
        ast,
        input_filter,
        mode,
        &group_keys,
        &aggregate_results,
        &aggregates,
    )?;
    let has_group_issue = group_keys.len() != group_key_results.len();
    let has_aggregate_issue = aggregates.len() != aggregate_results.len();
    let group_protections = if mode == ProjectJoinedAggregationMode::Grouped && !has_group_issue {
        _build_group_protections(input_filter, &group_keys)?
    } else {
        Vec::new()
    };
    if !has_group_issue
        && !has_aggregate_issue
        && selected_output_issues.is_empty()
        && !aggregates.is_empty()
    {
        let final_grain = input_filter
            .joined_semantics
            .multifact_region()
            .final_properties
            .relational
            .grain
            .clone();
        if final_grain.state == ProjectGrainBasisState::Unknown {
            return terminal(ProjectNonConcreteJoinedAggregation {
                group_key_results,
                aggregate_results,
                stage_outputs,
                group_protections,
                grain_blocker: Some(final_grain),
                ..ProjectNonConcreteJoinedAggregation::empty(
                    filter_set,
                    retained,
                    Reason::IntrinsicGrainNonConcrete,
                    Some(mode),
                )
            });
        }
    }
    let grain_linkages = _build_grain_linkages(
        ast,
        input_filter,
        &group_keys,
        &aggregates,
        &group_protections,
    )?;
    let pair_linkages = _build_pair_linkages(&grain_linkages)?;
    // Outputs whose def argument does not fit (PIE-S2395).
    let mismatched_items = aggregate_results
        .iter()
        .filter_map(|item| match item {
            ProjectJoinedAggregateResult::ProjectJoinedAggregateIssue(issue)
                if issue.kind == ProjectJoinedAggregateIssueKind::DefArgumentMismatch =>
            {
                Some(issue.item)
            }
            _ => None,
        })
        .chain(selected_output_issues.iter().filter_map(|issue| {
            (issue.kind == ProjectJoinedSelectedOutputIssueKind::DefArgumentMismatch)
                .then_some(issue.item)
                .flatten()
        }))
        .collect::<Vec<_>>();
    let mismatched_names: BTreeSet<String> = mismatched_items
        .into_iter()
        .filter_map(|item| _projection_output_name(ast, item))
        .collect();
    let satisfying = _build_satisfying_analysis(
        ast,
        input_filter,
        mode,
        &stage_outputs,
        &aggregates,
        &mismatched_names,
    )?;
    let diagnostics = _ordered_diagnostics(
        &group_key_results,
        &aggregate_results,
        &selected_output_issues,
        satisfying.as_ref(),
    );
    let has_risk = grain_linkages
        .iter()
        .any(|item| !item.requirements.is_empty())
        || pair_linkages
            .iter()
            .any(|item| !item.requirements.is_empty());
    let has_satisfying_issue = satisfying
        .as_ref()
        .is_some_and(|satisfying| satisfying.status == ProjectJoinedSatisfyingStatus::NonConcrete);
    if has_group_issue
        || has_aggregate_issue
        || !selected_output_issues.is_empty()
        || has_risk
        || has_satisfying_issue
    {
        let reason = _non_concrete_reason(
            has_group_issue,
            has_aggregate_issue,
            !selected_output_issues.is_empty(),
            has_risk,
        );
        return terminal(ProjectNonConcreteJoinedAggregation {
            group_key_results,
            aggregate_results,
            stage_outputs,
            selected_output_issues,
            group_protections,
            grain_linkages,
            pair_linkages,
            satisfying,
            diagnostics,
            ..ProjectNonConcreteJoinedAggregation::empty(filter_set, retained, reason, Some(mode))
        });
    }
    let post_aggregate = Arc::new(ProjectJoinedPostAggregateNamespace::new(
        input_filter.clone(),
        mode,
        stage_outputs.clone(),
    )?);
    let concrete = ProjectConcreteJoinedAggregation {
        filter_set: filter_set.clone(),
        input_filter: input_filter.clone(),
        mode,
        group_keys,
        aggregates,
        stage_outputs,
        group_protections,
        grain_linkages,
        pair_linkages,
        satisfying,
        post_aggregate,
        diagnostics,
    };
    concrete.__post_init__(ast)?;
    Ok(ProjectJoinedAggregationResult::ProjectConcreteJoinedAggregation(Arc::new(concrete)))
}

/// py: `_project/project_joined_aggregation.py:4843` (`eq=False`: identity)
///
/// Canonical Slice-8-order joined aggregation results.
pub struct ProjectJoinedAggregationSet {
    pub filter_set: Arc<ProjectJoinedRowFilterSet>,
    pub results: Vec<ProjectJoinedAggregationResult>,
}
impl PartialEq for ProjectJoinedAggregationSet {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectJoinedAggregationSet {}
impl std::hash::Hash for ProjectJoinedAggregationSet {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectJoinedAggregationSet {
    /// py: line 4853
    pub fn __post_init__(&self) -> Result<(), pyvalue::PyError> {
        let exact = |result: &ProjectJoinedAggregationResult,
                     input_filter: &ProjectJoinedRowFilterResult| match result {
            ProjectJoinedAggregationResult::ProjectConcreteJoinedAggregation(result) => {
                Arc::ptr_eq(&result.filter_set, &self.filter_set)
                    && *input_filter
                        == ProjectJoinedRowFilterResult::ProjectConcreteJoinedRowFilter(
                            result.input_filter.clone(),
                        )
            }
            ProjectJoinedAggregationResult::ProjectNonConcreteJoinedAggregation(result) => {
                Arc::ptr_eq(&result.filter_set, &self.filter_set)
                    && result.input_filter == *input_filter
            }
        };
        if self.results.len() != self.filter_set.results.len()
            || self
                .results
                .iter()
                .zip(&self.filter_set.results)
                .any(|(result, input_filter)| !exact(result, input_filter))
        {
            return Err(value_error(
                "Joined aggregation set must retain canonical Slice-8 order.",
            ));
        }
        Ok(())
    }
}

/// py: `_project/project_joined_aggregation.py:4877`
///
/// Build one closed Slice-9 result per exact Slice-8 result.
pub fn build_project_joined_aggregations(
    ast: &mut Ast,
    filter_set: &Arc<ProjectJoinedRowFilterSet>,
) -> Checked<Arc<ProjectJoinedAggregationSet>> {
    let results = filter_set
        .results
        .iter()
        .map(|input_filter| build_project_joined_aggregation(ast, filter_set, input_filter))
        .collect::<Checked<_>>()?;
    let set = ProjectJoinedAggregationSet {
        filter_set: filter_set.clone(),
        results,
    };
    set.__post_init__()?;
    Ok(Arc::new(set))
}

/// py: `_project/project_joined_aggregation.py:4893`
///
/// Input classes whose exact final joined occurrence is proved non-null.
pub fn _current_non_null_classes(
    input_filter: &Arc<ProjectConcreteJoinedRowFilter>,
    properties: &Arc<ProjectIROutputRelationalProperties>,
    introduction_use: &Arc<ProjectIRJoinInputUseOccurrence>,
) -> Vec<Arc<ProjectIROutputValueClass>> {
    let fields: Vec<_> = input_filter
        .fields
        .iter()
        .filter(|field| {
            Arc::ptr_eq(&field.input_properties, properties)
                && Arc::ptr_eq(&field.introduction_use(), introduction_use)
                && field.effective_nullability() == ProjectRowFieldNullability::NonNull
        })
        .map(|field| field.input_field.clone())
        .collect();
    properties
        .value_classes
        .iter()
        .filter(|value_class| {
            value_class
                .members
                .iter()
                .any(|member| fields.iter().any(|field| Arc::ptr_eq(field, member)))
        })
        .cloned()
        .collect()
}

/// py: `_project/project_joined_aggregation.py:4909`
///
/// A fixed non-null key for one orphan holder, never a generic grain seed.
pub fn _grouped_nullable_key(
    properties: &Arc<ProjectIROutputRelationalProperties>,
    classes: &[Arc<ProjectIROutputValueClass>],
    non_null_classes: &[Arc<ProjectIROutputValueClass>],
) -> bool {
    let keys: Vec<_> = properties
        .keys
        .iter()
        .filter(|key| {
            key.strength == ProjectRowUniquenessStrength::Lax
                && key.determinants.iter().all(|value_class| {
                    non_null_classes
                        .iter()
                        .any(|item| Arc::ptr_eq(item, value_class))
                })
        })
        .collect();
    if keys.is_empty() {
        return false;
    }
    let seed = _value_class_set(properties, classes);
    keys.iter().any(|key| {
        strictly_determines_output(
            &properties.fd_index,
            &seed,
            &_value_class_set(properties, &key.determinants),
        )
        .status
            == ProjectIROutputDeterminationStatus::Proven
    })
}

/// The result of `resolved_group_protection`: `(seed, strict keys, determinations,
/// protected factors)`.
pub type ProjectResolvedGroupProtection = (
    Arc<ProjectIROutputValueClassSet>,
    Vec<Arc<ProjectIROutputCandidateKey>>,
    Vec<Arc<ProjectIROutputDeterminationResult>>,
    Vec<ProjectGrainFactorIdentity>,
);

/// py: `_project/project_joined_aggregation.py:4929`
///
/// Original complete STRICT-key proof law after field/use resolution.
pub fn resolved_group_protection(
    properties: &Arc<ProjectIROutputRelationalProperties>,
    introduction_use: &IntroductionUse,
    final_grain: &Arc<ProjectIRProvidedIntrinsicGrain>,
    classes: &[Arc<ProjectIROutputValueClass>],
) -> Checked<ProjectResolvedGroupProtection> {
    let seed = _value_class_set(properties, classes);
    let strict_keys: Vec<_> = properties
        .keys
        .iter()
        .filter(|key| key.strength == ProjectRowUniquenessStrength::Strict)
        .cloned()
        .collect();
    let determinations: Vec<_> = strict_keys
        .iter()
        .map(|key| {
            strictly_determines_output(
                &properties.fd_index,
                &seed,
                &_value_class_set(properties, &key.determinants),
            )
        })
        .collect();
    let protected = if determinations
        .iter()
        .any(|determination| determination.status == ProjectIROutputDeterminationStatus::Proven)
    {
        _localized_input_factors(&properties.grain, introduction_use, final_grain)?
    } else {
        Vec::new()
    };
    Ok((seed, strict_keys, determinations, protected))
}

/// `ir.completed.root.records` (records are identities: `Arc`s by address).
type _RootRecords = IndexMap<Arc<Address>, Arc<Record>>;

/// `ir.completed.root.records`.
fn _records(ir: &dyn CompiledIrBlock) -> &_RootRecords {
    &ir.completed().root.records
}

/// The records as the schema helpers take them (`predicate_equalities`,
/// `compiled_forward_at_most_one`).
/// shortcut: copies every record once per call; share one view per IR if this shows up
/// in a profile.
fn _schema_records(records: &_RootRecords) -> Records {
    records
        .iter()
        .map(|(address, record)| ((**address).clone(), (**record).clone()))
        .collect()
}

fn compiled_evidence_error(error: pyvalue::PyError) -> CompiledError {
    match error.message.as_str() {
        "COMPILED_AGGREGATE_DEPENDENCY"
        | "COMPILED_AGGREGATE_DEPENDENCY_EXPANSION"
        | "COMPILED_GROUP_KEY_CLASS"
        | "COMPILED_MULTIPLICITY_EXPOSURE" => CompiledError::new(&error.message),
        _ => CompiledError::new("COMPILED_AGGREGATE_EVIDENCE"),
    }
}

fn invalid_dependency() -> pyvalue::PyError {
    value_error("COMPILED_AGGREGATE_DEPENDENCY")
}

/// `record.get(name)`: a schema field the record kind must have.
fn _field<'a>(record: &'a Record, name: &str) -> Checked<&'a Value> {
    record.get(name).map_err(|_| invalid_dependency())
}

/// `record.get(name)` read as an address.
fn _field_address<'a>(record: &'a Record, name: &str) -> Checked<&'a Address> {
    _field(record, name)?
        .address()
        .ok_or_else(invalid_dependency)
}

/// `record.get(name)` read as a tuple of addresses.
fn _field_addresses(record: &Record, name: &str) -> Checked<Vec<Address>> {
    _field(record, name)?
        .tuple()
        .ok_or_else(invalid_dependency)?
        .iter()
        .map(|item| item.address().cloned().ok_or_else(invalid_dependency))
        .collect()
}

/// `record.get(name)` read as an int.
fn _field_int(record: &Record, name: &str) -> Checked<i64> {
    match _field(record, name)? {
        Value::Int(value) => Ok(*value),
        Value::Bool(value) => Ok(i64::from(*value)),
        _ => Err(invalid_dependency()),
    }
}

fn _field_str<'a>(record: &'a Record, name: &str) -> Checked<&'a str> {
    match _field(record, name)? {
        Value::Str(value) => Ok(value),
        _ => Err(invalid_dependency()),
    }
}

/// `records[address]`.
fn _at<'a>(records: &'a _RootRecords, address: &Address) -> Checked<&'a Record> {
    records
        .get(address)
        .map(AsRef::as_ref)
        .ok_or_else(invalid_dependency)
}

/// `records[address]` over the schema helpers' records.
fn _at_schema<'a>(records: &'a Records, address: &Address) -> Checked<&'a Record> {
    records.get(address).ok_or_else(invalid_dependency)
}

/// `ir.references[address]`.
fn _compiled_ref(ir: &dyn CompiledIrBlock, address: &Address) -> Checked<Arc<CompiledIRReference>> {
    ir.references()
        .get(address)
        .cloned()
        .ok_or_else(invalid_dependency)
}

/// Whether the producer of use `address` is not one of `joins` (`records[use].get("producer") not in joins`).
fn _not_join_produced(
    records: &_RootRecords,
    address: &Address,
    joins: &HashSet<&Address>,
) -> Checked<bool> {
    Ok(_field(_at(records, address)?, "producer")?
        .address()
        .is_none_or(|producer| !joins.contains(producer)))
}

/// py: `_project/project_joined_aggregation.py:4961` (`eq=False`: identity)
pub struct CompiledAggregateFieldDependency {
    pub expression: Arc<CompiledIRReference>,
    pub path: Vec<Arc<CompiledIRReference>>,
    pub input_properties: Arc<ProjectIROutputRelationalProperties>,
    pub introduction_use: Arc<CompiledGrainUse>,
    pub input_field: Arc<ProjectIROutputFieldOccurrence>,
}
impl PartialEq for CompiledAggregateFieldDependency {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for CompiledAggregateFieldDependency {}
impl std::hash::Hash for CompiledAggregateFieldDependency {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_joined_aggregation.py:4970` (`eq=False`: identity)
pub struct CompiledAggregateOccurrence {
    pub stage: Arc<dyn CompiledIrOperator>,
    pub r#ref: Arc<CompiledIRReference>,
    pub function: String,
    pub arguments: Vec<Arc<CompiledIRReference>>,
    pub field_dependencies: Vec<Arc<CompiledAggregateFieldDependency>>,
}
impl PartialEq for CompiledAggregateOccurrence {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for CompiledAggregateOccurrence {}
impl std::hash::Hash for CompiledAggregateOccurrence {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_joined_aggregation.py:4979` (`eq=False`: identity)
pub struct CompiledGroupProtection {
    pub stage: Arc<dyn CompiledIrOperator>,
    pub input_properties: Arc<ProjectIROutputRelationalProperties>,
    pub introduction_use: Arc<CompiledGrainUse>,
    pub group_keys: Vec<Arc<CompiledIRReference>>,
    pub computed_keys: Vec<Arc<CompiledIRReference>>,
    pub seed: Arc<ProjectIROutputValueClassSet>,
    pub strict_keys: Vec<Arc<ProjectIROutputCandidateKey>>,
    pub determinations: Vec<Arc<ProjectIROutputDeterminationResult>>,
    pub protected_factors: Vec<ProjectGrainFactorIdentity>,
}
impl PartialEq for CompiledGroupProtection {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for CompiledGroupProtection {}
impl std::hash::Hash for CompiledGroupProtection {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_joined_aggregation.py:4992` (`eq=False`: identity)
pub struct CompiledAggregateGrainLinkage {
    pub aggregate: Arc<CompiledAggregateOccurrence>,
    pub multifact_region: Arc<CompiledMultiFactRegion>,
    pub argument_factors: Vec<ProjectGrainFactorIdentity>,
    pub group_protection_factors: Vec<ProjectGrainFactorIdentity>,
    pub computed_key_factors: Vec<ProjectGrainFactorIdentity>,
    pub combined_seed: Arc<ProjectGrainFactorSet>,
    pub closure: Arc<ProjectGrainFactorSet>,
    pub contextual_grain: Arc<ProjectFactContextualGrain>,
    pub final_grain: Arc<ProjectIRProvidedIntrinsicGrain>,
    pub final_comparison: Arc<ProjectFactGrainComparison>,
    pub multiplicity_exposures: Vec<Arc<CompiledMultiplicityExposure>>,
    pub multiplicity_risks: Vec<ProjectMultiFactMultiplicityRisk>,
    pub requirements: Vec<ProjectMultiFactRequirement>,
}
impl PartialEq for CompiledAggregateGrainLinkage {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for CompiledAggregateGrainLinkage {}
impl std::hash::Hash for CompiledAggregateGrainLinkage {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_joined_aggregation.py:5009` (`eq=False`: identity)
pub struct CompiledAggregatePairLinkage {
    pub left: Arc<CompiledAggregateGrainLinkage>,
    pub right: Arc<CompiledAggregateGrainLinkage>,
    pub grain_comparison: Arc<ProjectFactGrainComparison>,
    pub common_grain: Arc<ProjectCommonGrainResult>,
    pub chasm_candidates: Vec<Arc<ProjectCommonGrainCandidateEvidence>>,
    pub structural: ProjectMultiFactStructuralAlignment,
    pub finer: Option<Arc<CompiledAggregateGrainLinkage>>,
    pub multiplicity_risks: Vec<ProjectMultiFactMultiplicityRisk>,
    pub requirements: Vec<ProjectMultiFactRequirement>,
}
impl PartialEq for CompiledAggregatePairLinkage {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for CompiledAggregatePairLinkage {}
impl std::hash::Hash for CompiledAggregatePairLinkage {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// One item of `CompiledAggregateEvidence.risks`: a protection, a grain linkage or a pair.
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum CompiledAggregateRisk {
    CompiledGroupProtection(Arc<CompiledGroupProtection>),
    CompiledAggregateGrainLinkage(Arc<CompiledAggregateGrainLinkage>),
    CompiledAggregatePairLinkage(Arc<CompiledAggregatePairLinkage>),
}

/// py: `_project/project_joined_aggregation.py:5022` (`eq=False`: identity)
pub struct CompiledAggregateEvidence {
    pub stage: Arc<dyn CompiledIrOperator>,
    pub region: Arc<CompiledMultiFactRegion>,
    pub group_protections: Vec<Arc<CompiledGroupProtection>>,
    pub aggregates: Vec<Arc<CompiledAggregateOccurrence>>,
    pub grain_linkages: Vec<Arc<CompiledAggregateGrainLinkage>>,
    pub pair_linkages: Vec<Arc<CompiledAggregatePairLinkage>>,
}
impl PartialEq for CompiledAggregateEvidence {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for CompiledAggregateEvidence {}
impl std::hash::Hash for CompiledAggregateEvidence {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl CompiledAggregateEvidence {
    /// py: line 5031
    pub fn risks(&self) -> Vec<CompiledAggregateRisk> {
        self.group_protections
            .iter()
            .cloned()
            .map(CompiledAggregateRisk::CompiledGroupProtection)
            .chain(
                self.grain_linkages
                    .iter()
                    .cloned()
                    .map(CompiledAggregateRisk::CompiledAggregateGrainLinkage),
            )
            .chain(
                self.pair_linkages
                    .iter()
                    .cloned()
                    .map(CompiledAggregateRisk::CompiledAggregatePairLinkage),
            )
            .collect()
    }
}

/// One `compiled_field_dependencies` entry: the read, its ancestry, and the introducing
/// input's properties, use and field.
pub type CompiledFieldDependencyParts = (
    Arc<CompiledIRReference>,
    Vec<Arc<CompiledIRReference>>,
    Arc<ProjectIROutputRelationalProperties>,
    Arc<CompiledGrainUse>,
    Arc<ProjectIROutputFieldOccurrence>,
);

/// py: `_project/project_joined_aggregation.py:5035`
///
/// Resolved field-use ancestry, stopping at each original JOIN introduction.
pub fn compiled_field_dependencies(
    ir: &dyn CompiledIrBlock,
    region: &CompiledMultiFactRegion,
    arguments: &[Address],
) -> Checked<Vec<CompiledFieldDependencyParts>> {
    let records = _records(ir);
    let joins: HashSet<&Address> = region
        .joins
        .iter()
        .map(|join| &join.record().address)
        .collect();
    let mut retained = Vec::new();
    let mut visits = 0usize;
    for argument in arguments {
        // Keep one ordered ancestry per DFS path. Siblings may revisit the same read.
        let mut path = IndexSet::new();
        let mut pending = vec![(argument.clone(), 0)];
        while let Some((address, depth)) = pending.pop() {
            visits += 1;
            path.truncate(depth);
            if visits > MAX_RECORDS || !path.insert(address.clone()) {
                return Err(value_error("COMPILED_AGGREGATE_DEPENDENCY_EXPANSION"));
            }
            let record = _at(records, &address)?;
            match address.kind.as_str() {
                "read" => {
                    if let Some(use_address) = _field(record, "use")?.address()
                        && let Some(use_) = region.uses.get(use_address)
                        && _not_join_produced(records, use_address, &joins)?
                    {
                        let properties = use_.producer.relational().clone();
                        let port = _at(records, _field_address(record, "port")?)?;
                        let ordinal = usize::try_from(_field_int(port, "ordinal")?)
                            .map_err(|_| invalid_dependency())?;
                        retained.push((
                            _compiled_ref(ir, &address)?,
                            path.iter()
                                .map(|item| _compiled_ref(ir, item))
                                .collect::<Checked<_>>()?,
                            properties.clone(),
                            use_.clone(),
                            properties
                                .fields
                                .get(ordinal)
                                .cloned()
                                .ok_or_else(invalid_dependency)?,
                        ));
                        continue;
                    }
                    pending.push((_field_address(record, "port")?.clone(), depth + 1));
                }
                "port" => pending.push((_field_address(record, "source")?.clone(), depth + 1)),
                "join_value" => pending.push((_field_address(record, "input")?.clone(), depth + 1)),
                "operation" => pending.extend(
                    _field_addresses(record, "operands")?
                        .into_iter()
                        .rev()
                        .map(|operand| (operand, depth + 1)),
                ),
                "literal" | "null_literal" => {}
                _ => return Err(value_error("COMPILED_AGGREGATE_DEPENDENCY")),
            }
        }
    }
    Ok(retained)
}

/// The introducing input and field ordinal one compiled read takes (`origin`).
type _CompiledOrigin = (Address, i64);

/// `_compiled_predicate_source_match`'s result: introducing use, the two source
/// declarations, the field pairs, and no extra ON.
pub type _CompiledSourceMatch = (Address, Address, Address, Vec<(i64, i64)>, bool);

/// py: `_project/project_joined_aggregation.py:5082`
///
/// The source-free counterpart of `_predicate_source_match`.
pub fn _compiled_predicate_source_match(
    records: &Records,
    join: &Record,
    origin: &dyn Fn(&Address) -> Checked<Option<_CompiledOrigin>>,
    earlier: &HashSet<Address>,
) -> Checked<Option<_CompiledSourceMatch>> {
    let predicate = _field(join, "predicate")?;
    if *_field(join, "law")? != Value::str("current")
        || _field(join, "equalities")?
            .tuple()
            .is_some_and(|items| !items.is_empty())
        || predicate.is_none()
    {
        return Ok(None);
    }
    let authorized: HashSet<Address> = predicate_equalities(records, join)
        .map_err(|_| invalid_dependency())?
        .into_iter()
        .map(|item| item.address.clone())
        .collect();
    if authorized.is_empty() {
        return Ok(None);
    }
    let right = _field_addresses(join, "inputs")?
        .get(1)
        .cloned()
        .ok_or_else(invalid_dependency)?;
    let mut pending = vec![predicate.address().ok_or_else(invalid_dependency)?.clone()];
    let mut seen: HashSet<Address> = HashSet::new();
    let mut pairs: Vec<(_CompiledOrigin, _CompiledOrigin)> = Vec::new();
    let mut matched: HashSet<Address> = HashSet::new();
    let mut unconditional = true;
    while let Some(address) = pending.pop() {
        // Shared expression addresses have no separate occurrence authority in
        // predicate_equalities; never silently collapse their multiplicity.
        if seen.contains(&address) || seen.len() >= MAX_RECORDS {
            return Ok(None);
        }
        seen.insert(address.clone());
        if address.kind != "operation" {
            unconditional = false;
            continue;
        }
        let record = _at_schema(records, &address)?;
        let operands = _field_addresses(record, "operands")?;
        if _field(record, "operator")?.is_pair("binary", "and") {
            pending.extend(operands.into_iter().rev());
            continue;
        }
        if !authorized.contains(&address) {
            unconditional = false;
            continue;
        }
        let [first, second] = &operands[..] else {
            return Ok(None);
        };
        matched.insert(address.clone());
        let (Some(mut first), Some(mut second)) = (origin(first)?, origin(second)?) else {
            return Ok(None);
        };
        if first.0 == right {
            std::mem::swap(&mut first, &mut second);
        }
        if !earlier.contains(&first.0) || second.0 != right {
            return Ok(None);
        }
        pairs.push((first, second));
    }
    if matched != authorized
        || pairs.is_empty()
        || pairs.iter().any(|(first, _)| first.0 != pairs[0].0.0)
    {
        return Ok(None);
    }
    let source = pairs[0].0.0.clone();
    let mut declarations = Vec::with_capacity(2);
    for (position, use_) in [&source, &right].into_iter().enumerate() {
        let producer = _at_schema(
            records,
            _field_address(_at_schema(records, use_)?, "producer")?,
        )?;
        if producer.address.kind != "source" {
            return Ok(None);
        }
        let count = _field(producer, "fields")?
            .tuple()
            .ok_or_else(invalid_dependency)?
            .len();
        if pairs.iter().any(|(first, second)| {
            let ordinal = if position == 0 { first.1 } else { second.1 };
            ordinal < 0 || ordinal as usize >= count
        }) {
            return Ok(None);
        }
        let declaration = _at_schema(records, _field_address(producer, "declaration")?)?;
        if *_field(declaration, "namespace")? != Value::str("relation")
            || *_field(declaration, "kind")? != Value::str("source")
            || !_field(declaration, "let")?.is_none()
        {
            return Ok(None);
        }
        declarations.push(declaration);
    }
    Ok(Some((
        source,
        declarations[0].address.clone(),
        declarations[1].address.clone(),
        pairs
            .iter()
            .map(|(first, second)| (first.1, second.1))
            .collect(),
        unconditional,
    )))
}

/// `_RegionJoin.kind` as a static string (the kinds the orphan law tests).
fn _static_kind(kind: &str) -> &'static str {
    match kind {
        "inner" => "inner",
        "left" => "left",
        "right" => "right",
        "full" => "full",
        "semi" => "semi",
        "anti" => "anti",
        "cross" => "cross",
        _ => "other",
    }
}

/// An operator role as `operation_values` reads it (the roles it tests, else `other`).
fn _static_role(role: &str) -> &'static str {
    match role {
        "binary" => "binary",
        "comparison" => "comparison",
        "membership" => "membership",
        "between" => "between",
        "conditional" => "conditional",
        "not" => "not",
        "null_test" => "null_test",
        "scalar_call" => "scalar_call",
        "cast" => "cast",
        "unary" => "unary",
        _ => "other",
    }
}

/// The memoized `answer`/`values` of `compiled_orphan_free_dependencies`.
struct _CompiledAnswers<'a> {
    records: &'a _RootRecords,
    region: &'a CompiledMultiFactRegion,
    joins: HashSet<&'a Address>,
    memos: RefCell<HashMap<(UseSet, UseSet), HashMap<Address, Answer>>>,
    visits: Cell<usize>,
}

impl _CompiledAnswers<'_> {
    /// The identity key of a region use (its position in `region.uses`).
    fn key(&self, address: &Address) -> Checked<UseKey> {
        self.region
            .uses
            .get_index_of(address)
            .ok_or_else(invalid_dependency)
    }

    /// `origin(address)`: the introducing input and its field ordinal one read takes.
    fn origin(&self, address: &Address) -> Checked<Option<_CompiledOrigin>> {
        // A read can pass through a chain of ports and JOIN values. Reject a
        // repeated address before following an invalid producer indefinitely.
        let mut current = address;
        for _ in 0..=self.records.len() {
            let record = _at(self.records, current)?;
            current = match current.kind.as_str() {
                "read" => {
                    let port = _field_address(record, "port")?;
                    if let Some(use_) = _field(record, "use")?.address()
                        && self.region.uses.contains_key(use_)
                        && _not_join_produced(self.records, use_, &self.joins)?
                    {
                        let ordinal = _field_int(_at(self.records, port)?, "ordinal")?;
                        return Ok(Some((use_.clone(), ordinal)));
                    }
                    port
                }
                "port" => _field_address(record, "source")?,
                "join_value" => _field_address(record, "input")?,
                _ => return Ok(None),
            };
        }
        Err(value_error("COMPILED_AGGREGATE_DEPENDENCY_EXPANSION"))
    }

    fn describe(&self, node: &Address, nulls: &UseSet, maybe: &UseSet) -> Checked<Shape<Address>> {
        // expression_values calls describe once per address per (nulls, maybe)
        // memo. The visit budget is shared by all such states of this analysis.
        if self.visits.get() >= MAX_RECORDS {
            return Err(value_error("COMPILED_AGGREGATE_DEPENDENCY_EXPANSION"));
        }
        self.visits.set(self.visits.get() + 1);
        let record = _at(self.records, node)?;
        Ok(match node.kind.as_str() {
            "read" => {
                if let Some(use_) = _field(record, "use")?.address()
                    && let Some(grain_use) = self.region.uses.get(use_)
                    && _not_join_produced(self.records, use_, &self.joins)?
                {
                    let ordinal = _field_int(
                        _at(self.records, _field_address(record, "port")?)?,
                        "ordinal",
                    )?;
                    let key = self.key(use_)?;
                    if nulls.contains(&key) {
                        return Ok(Shape::Leaf(_only_null(), Some((key, ordinal))));
                    }
                    let relational = grain_use.producer.relational();
                    let input_field = relational
                        .fields
                        .get(usize::try_from(ordinal).map_err(|_| invalid_dependency())?)
                        .ok_or_else(invalid_dependency)?;
                    return Ok(Shape::Leaf(
                        _field_values(input_field, key, maybe),
                        Some((key, ordinal)),
                    ));
                }
                Shape::Pass(_field_address(record, "port")?.clone())
            }
            "port" => Shape::Pass(_field_address(record, "source")?.clone()),
            "join_value" => Shape::Pass(_field_address(record, "input")?.clone()),
            "operation" => {
                let Some([Value::Str(role), Value::Str(token)]) =
                    _field(record, "operator")?.tuple()
                else {
                    return Err(invalid_dependency());
                };
                Shape::Operation(
                    _static_role(role),
                    token.clone(),
                    _field_addresses(record, "operands")?,
                )
            }
            "literal" => Shape::Literal(match _field(record, "value")? {
                Value::Scalar(scalar) => match &scalar.value {
                    ScalarValue::Bool(value) => Literal::Bool(*value),
                    ScalarValue::Int(value) => {
                        Literal::Int(IntConst::from_decimal(&value.to_string()))
                    }
                    ScalarValue::Float(_) | ScalarValue::Str(_) => Literal::Other,
                },
                _ => return Err(invalid_dependency()),
            }),
            "null_literal" => Shape::Literal(Literal::None),
            _ => Shape::Unknown,
        })
    }

    /// `answer(address, nulls, maybe)`.
    fn answer(&self, address: &Address, nulls: &UseSet, maybe: &UseSet) -> Checked<Answer> {
        let state = (nulls.clone(), maybe.clone());
        let mut memo = self.memos.borrow_mut().remove(&state).unwrap_or_default();
        expression_values(
            address,
            &mut |node: &Address| self.describe(node, nulls, maybe),
            &mut memo,
        )?;
        let answer = memo.get(address).cloned().ok_or_else(invalid_dependency)?;
        self.memos.borrow_mut().insert(state, memo);
        Ok(answer)
    }

    /// `values(address, nulls, maybe)`.
    fn values(&self, address: &Address, nulls: &UseSet, maybe: &UseSet) -> Checked<Values> {
        Ok(self.answer(address, nulls, maybe)?.0)
    }
}

/// py: `_project/project_joined_aggregation.py:5157`
///
/// `orphan_free_dependencies` over compiled records: a read is followed through the
/// region's JOIN outputs to the input that introduced it, and WHERE is the predicate of
/// each row stage between the JOINs and `stage`.
pub fn compiled_orphan_free_dependencies(
    ir: &dyn CompiledIrBlock,
    region: &CompiledMultiFactRegion,
    stage: &Arc<dyn CompiledIrOperator>,
    arguments: &[Address],
) -> Checked<Vec<Arc<ProjectGrainDependencyFact>>> {
    let records = _records(ir);
    let join_by_address: HashMap<&Address, &Arc<dyn CompiledIrOperator>> = region
        .joins
        .iter()
        .map(|join| (&join.record().address, join))
        .collect();
    let answers = _CompiledAnswers {
        records,
        region,
        joins: join_by_address.keys().copied().collect(),
        memos: RefCell::new(HashMap::new()),
        visits: Cell::new(0),
    };
    fn introductions(
        records: &_RootRecords,
        joins: &HashMap<&Address, &Arc<dyn CompiledIrOperator>>,
        use_: &Address,
    ) -> Checked<HashSet<Address>> {
        let mut result = HashSet::new();
        let mut pending = vec![use_.clone()];
        let mut visited = HashSet::new();
        while let Some(input) = pending.pop() {
            if !visited.insert(input.clone()) {
                return Err(value_error("COMPILED_AGGREGATE_DEPENDENCY_EXPANSION"));
            }
            let producer = _field(_at(records, &input)?, "producer")?.address();
            let Some(join) = producer.and_then(|producer| joins.get(producer)) else {
                result.insert(input);
                continue;
            };
            let mut inputs = _field_addresses(join.record(), "inputs")?;
            if matches!(_field_str(join.record(), "kind")?, "semi" | "anti") {
                inputs.truncate(1);
            }
            pending.extend(inputs);
        }
        Ok(result)
    }
    if arguments.is_empty() {
        return Ok(Vec::new());
    }
    let schema_records = _schema_records(records);
    // Only an outer JOIN, or an INNER or LEFT JOIN onto a grouped input
    // (`grouped_one`), gives an aggregate a dependency back.
    let mut relevant = false;
    for join in &region.joins {
        let record = join.record();
        relevant = match _field_str(record, "kind")? {
            "left" | "right" | "full" => true,
            "inner" => compiled_grouped_input(
                &schema_records,
                _field_addresses(record, "inputs")?
                    .get(1)
                    .ok_or_else(invalid_dependency)?,
            )
            .map_err(|_| invalid_dependency())?
            .is_some(),
            _ => false,
        };
        if relevant {
            break;
        }
    }
    if !relevant {
        return Ok(Vec::new());
    }
    let answers = &answers;
    let mut declarations: IndexSet<Address> = IndexSet::new();
    let mut entries: Vec<_RegionJoin<'_>> = Vec::new();
    for join in &region.joins {
        let record = join.record();
        let kind = _field_str(record, "kind")?;
        let inputs = _field_addresses(record, "inputs")?;
        let [left_address, right_address]: [Address; 2] =
            inputs.try_into().map_err(|_| invalid_dependency())?;
        let (left, right) = (
            region
                .uses
                .get(&left_address)
                .ok_or_else(invalid_dependency)?,
            region
                .uses
                .get(&right_address)
                .ok_or_else(invalid_dependency)?,
        );
        let right_properties = right.producer.relational().clone();
        let equality_addresses = _field_addresses(record, "equalities")?;
        let equalities: Vec<Address> = equality_addresses
            .iter()
            .map(|address| Ok(_field_address(_at(records, address)?, "left")?.clone()))
            .collect::<Checked<_>>()?;
        let predicate = _field(record, "predicate")?.address().cloned();
        // The fields each other input's equalities with the right input match.
        let mut equated: IndexMap<Address, HashSet<i64>> = IndexMap::new();
        let reads: Vec<_CompiledOrigin> = equalities
            .iter()
            .filter_map(|address| answers.origin(address).transpose())
            .collect::<Checked<_>>()?;
        if reads.len() == equalities.len()
            && reads
                .iter()
                .map(|(use_, _)| use_)
                .collect::<HashSet<_>>()
                .len()
                == 1
        {
            equated.insert(
                reads[0].0.clone(),
                reads.iter().map(|(_, ordinal)| *ordinal).collect(),
            );
        }
        // Only an equality that keeps a key's distinctions pins (PL.134).
        for equality in
            predicate_equalities(&schema_records, record).map_err(|_| invalid_dependency())?
        {
            let sides: Vec<Option<_CompiledOrigin>> = _field_addresses(equality, "operands")?
                .iter()
                .map(|operand| answers.origin(operand))
                .collect::<Checked<_>>()?;
            if sides.len() != 2 {
                return Err(invalid_dependency());
            }
            for (own, other) in [(&sides[0], &sides[1]), (&sides[1], &sides[0])] {
                if let (Some(own), Some(other)) = (own, other)
                    && own.0 == right_address
                    && other.0 != right_address
                {
                    equated.entry(other.0.clone()).or_default().insert(other.1);
                }
            }
        }
        let mut pins = UseSet::new();
        for (use_, ordinals) in &equated {
            let properties = region
                .uses
                .get(use_)
                .ok_or_else(invalid_dependency)?
                .producer
                .relational();
            let matched: Vec<_> = properties
                .value_classes
                .iter()
                .filter(|group| {
                    group
                        .members
                        .iter()
                        .any(|member| ordinals.contains(&member.field_position))
                })
                .cloned()
                .collect();
            if _holds_key(properties, &matched) {
                pins.insert(answers.key(use_)?);
            }
        }
        let mut source_match: Option<_CompiledSourceMatch> = None;
        let correspondence: Vec<(Option<_CompiledOrigin>, Option<_CompiledOrigin>)> =
            equality_addresses
                .iter()
                .map(|address| {
                    let equality = _at(records, address)?;
                    Ok((
                        answers.origin(_field_address(equality, "left")?)?,
                        answers.origin(_field_address(equality, "right")?)?,
                    ))
                })
                .collect::<Checked<_>>()?;
        let pairs: Vec<(&_CompiledOrigin, &_CompiledOrigin)> = correspondence
            .iter()
            .filter_map(|(a, b)| a.as_ref().zip(b.as_ref()))
            .collect();
        if !pairs.is_empty()
            && pairs.len() == correspondence.len()
            && pairs
                .iter()
                .map(|(a, _)| &a.0)
                .collect::<HashSet<_>>()
                .len()
                == 1
            && pairs.iter().all(|(_, b)| b.0 == right_address)
        {
            let source_use = pairs[0].0.0.clone();
            let producers: Vec<&Record> = [&source_use, &right_address]
                .iter()
                .map(|use_| _at(records, _field_address(_at(records, use_)?, "producer")?))
                .collect::<Checked<_>>()?;
            if producers
                .iter()
                .all(|producer| producer.address.kind == "source")
            {
                source_match = Some((
                    source_use,
                    _field_address(producers[0], "declaration")?.clone(),
                    _field_address(producers[1], "declaration")?.clone(),
                    pairs.iter().map(|(a, b)| (a.1, b.1)).collect(),
                    predicate.is_none(),
                ));
            }
        }
        let earlier = introductions(records, &join_by_address, &left_address)?;
        if source_match.is_none() {
            source_match = _compiled_predicate_source_match(
                &schema_records,
                record,
                &|address: &Address| answers.origin(address),
                &earlier,
            )?;
        }
        let source_match = source_match
            .map(|(use_, first, second, fields, unconditional)| {
                Ok((
                    answers.key(&use_)?,
                    declarations.insert_full(first).0,
                    declarations.insert_full(second).0,
                    fields,
                    unconditional,
                ))
            })
            .transpose()?;
        let target = answers.key(&right_address)?;
        let held_properties = right_properties.clone();
        let rejects = move |nulls: &UseSet, maybe: &UseSet| {
            for address in &equalities {
                if always_null(&answers.values(address, nulls, maybe)?) {
                    return Ok(true);
                }
            }
            Ok(match &predicate {
                Some(predicate) => never_true(&answers.values(predicate, nulls, maybe)?),
                None => false,
            })
        };
        entries.push(_RegionJoin {
            kind: _static_kind(kind),
            forward_one: matches!(kind, "right" | "full")
                && compiled_forward_at_most_one(&schema_records, record, &right_properties)
                    .map_err(|_| invalid_dependency())?,
            left: (
                left.producer.relational().grain.clone(),
                IntroductionUse::CompiledGrainUse(left.clone()),
            ),
            right: (
                right_properties.grain.clone(),
                IntroductionUse::CompiledGrainUse(right.clone()),
            ),
            left_inputs: earlier
                .iter()
                .map(|use_| answers.key(use_))
                .collect::<Checked<_>>()?,
            target,
            rejects: Box::new(rejects),
            pins,
            source_match,
            holds_one: Some(Box::new(move |held: &HashSet<LeafKey>| {
                _held_key(Some(&held_properties), target, held)
            })),
            grouped_one: matches!(kind, "inner" | "left")
                && compiled_grouped_key_match(&schema_records, record, &right_properties)
                    .map_err(|_| invalid_dependency())?,
        });
    }
    let mut predicates: Vec<Address> = Vec::new();
    let owner = _field(stage.record(), "owner")?;
    let mut producer = _field_address(stage.record(), "input")?.clone();
    let mut remaining = records.len();
    while producer.kind == "row" && _field(_at(records, &producer)?, "owner")? == owner {
        remaining = remaining.checked_sub(1).ok_or_else(invalid_dependency)?;
        let row = _at(records, &producer)?;
        if let Some(predicate) = _field(row, "predicate")?.address() {
            predicates.push(predicate.clone());
        }
        producer = _field_address(row, "input")?.clone();
    }
    let mut groups: Option<Vec<CompiledProtectionGroup>> = None;
    let mut grouped_holder = |target: UseKey| {
        let groups = match &groups {
            Some(groups) => groups,
            None => groups.insert(_compiled_protection_inputs(ir, stage, region)?.0),
        };
        let (_, target_use) = region
            .uses
            .get_index(target)
            .ok_or_else(invalid_dependency)?;
        for (properties, use_, keys, classes, _) in groups {
            if Arc::ptr_eq(use_, target_use)
                && !keys.is_empty()
                && _grouped_nullable_key(
                    properties,
                    classes,
                    &_compiled_non_null_classes(ir, region, properties, use_)?,
                )
            {
                return Ok(true);
            }
        }
        Ok(false)
    };
    let predicate_answers = |nulls: &UseSet, maybe: &UseSet| -> Checked<Vec<Answer>> {
        predicates
            .iter()
            .map(|predicate| answers.answer(predicate, nulls, maybe))
            .collect()
    };
    let mut unread = |nulls: &UseSet, maybe: &UseSet| {
        Ok(always_null(&answers.values(&arguments[0], nulls, maybe)?)
            || _never_all(&predicate_answers(nulls, maybe)?))
    };
    let mut held = |nulls: &UseSet, maybe: &UseSet| Ok(_held(&predicate_answers(nulls, maybe)?));
    resolved_orphan_free_dependencies(
        &region.final_properties.grain,
        &entries,
        &mut unread,
        &mut grouped_holder,
        Some(&mut held),
    )
}

/// py: `_project/project_joined_aggregation.py:5377`
///
/// Whether conditions with these `expression_values` answers are never all TRUE: one of
/// them is never TRUE, or the field bounds they keep together are empty, as for the
/// conjuncts of one `and`.
pub fn _never_all(answers: &[Answer]) -> bool {
    let mut bounds = Bounds::new();
    for (values, _, kept) in answers {
        if never_true(values) {
            return true;
        }
        _merge_bounds(&mut bounds, kept.as_ref());
    }
    bounds.values().any(_empty)
}

/// py: `_project/project_joined_aggregation.py:5391`
pub fn _compiled_non_null_classes(
    ir: &dyn CompiledIrBlock,
    region: &CompiledMultiFactRegion,
    properties: &Arc<ProjectIROutputRelationalProperties>,
    use_: &Arc<CompiledGrainUse>,
) -> Checked<Vec<Arc<ProjectIROutputValueClass>>> {
    let mut fields: Vec<Arc<ProjectIROutputFieldOccurrence>> = Vec::new();
    let last = region.joins.last().ok_or_else(invalid_dependency)?;
    for (reference, nullability) in last.fields() {
        if nullability != ProjectRowFieldNullability::NonNull {
            continue;
        }
        let address = Address::new(&reference.kind, reference.position);
        for (_, _, incoming, introduction, original) in
            compiled_field_dependencies(ir, region, &[address])?
        {
            if Arc::ptr_eq(&incoming, properties) && Arc::ptr_eq(&introduction, use_) {
                fields.push(original);
            }
        }
    }
    Ok(properties
        .value_classes
        .iter()
        .filter(|value_class| {
            value_class
                .members
                .iter()
                .any(|member| fields.contains(member))
        })
        .cloned()
        .collect())
}

/// One JOIN-side root of `_compiled_protection_inputs`: its properties and use, its direct
/// keys with their classes, and the computed keys reading it.
pub type CompiledProtectionGroup = (
    Arc<ProjectIROutputRelationalProperties>,
    Arc<CompiledGrainUse>,
    Vec<Arc<CompiledIRReference>>,
    Vec<Arc<ProjectIROutputValueClass>>,
    Vec<Arc<CompiledIRReference>>,
);

/// py: `_project/project_joined_aggregation.py:5413`
///
/// Per JOIN-side root: direct keys with their classes, then computed keys. A determinant
/// is direct iff it reaches exactly one field without any operation; any other
/// determinant is a computed LET value, recorded on every side it reads and never seeding
/// a class. Also returns those computed reads.
pub fn _compiled_protection_inputs(
    ir: &dyn CompiledIrBlock,
    stage: &Arc<dyn CompiledIrOperator>,
    region: &CompiledMultiFactRegion,
) -> Checked<(
    Vec<CompiledProtectionGroup>,
    Vec<(Arc<ProjectIRProvidedIntrinsicGrain>, IntroductionUse)>,
)> {
    let mut groups: Vec<CompiledProtectionGroup> = Vec::new();
    let mut computed_reads = Vec::new();
    fn root<'a>(
        groups: &'a mut Vec<CompiledProtectionGroup>,
        properties: &Arc<ProjectIROutputRelationalProperties>,
        use_: &Arc<CompiledGrainUse>,
    ) -> &'a mut CompiledProtectionGroup {
        let position = groups
            .iter()
            .position(|group| Arc::ptr_eq(&group.0, properties) && Arc::ptr_eq(&group.1, use_))
            .unwrap_or_else(|| {
                groups.push((
                    properties.clone(),
                    use_.clone(),
                    Vec::new(),
                    Vec::new(),
                    Vec::new(),
                ));
                groups.len() - 1
            });
        &mut groups[position]
    }
    for key in _field_addresses(stage.record(), "keys")? {
        let reference = _compiled_ref(ir, &key)?;
        let dependencies = compiled_field_dependencies(ir, region, std::slice::from_ref(&key))?;
        if let [(_, path, properties, use_, field)] = &dependencies[..]
            && !path.iter().any(|step| step.kind == "operation")
        {
            let matches: Vec<_> = properties
                .value_classes
                .iter()
                .filter(|value_class| {
                    value_class
                        .members
                        .iter()
                        .any(|member| Arc::ptr_eq(member, field))
                })
                .cloned()
                .collect();
            let [matched] = &matches[..] else {
                return Err(value_error("COMPILED_GROUP_KEY_CLASS"));
            };
            let existing = root(&mut groups, properties, use_);
            existing.2.push(reference);
            existing.3.push(matched.clone());
            continue;
        }
        for (_, _, properties, use_, _) in &dependencies {
            let existing = root(&mut groups, properties, use_);
            if !existing.4.iter().any(|item| Arc::ptr_eq(item, &reference)) {
                existing.4.push(reference.clone());
            }
            computed_reads.push((
                properties.grain.clone(),
                IntroductionUse::CompiledGrainUse(use_.clone()),
            ));
        }
    }
    Ok((groups, computed_reads))
}

/// `_compiled_pair_values`' result: comparison, common grain, chasm candidates, structural
/// alignment, the finer side, risks and requirements.
pub type CompiledPairValues = (
    Arc<ProjectFactGrainComparison>,
    Arc<ProjectCommonGrainResult>,
    Vec<Arc<ProjectCommonGrainCandidateEvidence>>,
    ProjectMultiFactStructuralAlignment,
    Option<Arc<CompiledAggregateGrainLinkage>>,
    Vec<ProjectMultiFactMultiplicityRisk>,
    Vec<ProjectMultiFactRequirement>,
);

/// py: `_project/project_joined_aggregation.py:5457`
pub fn _compiled_pair_values(
    left: &Arc<CompiledAggregateGrainLinkage>,
    right: &Arc<CompiledAggregateGrainLinkage>,
) -> Checked<CompiledPairValues> {
    let region = &left.multifact_region;
    let comparison = _compare_grains(
        &region.grain_index,
        &left.contextual_grain,
        &right.contextual_grain,
    )?;
    let common = _common_grain(
        &region.grain_index,
        &left.contextual_grain,
        &right.contextual_grain,
        &region.actual_candidates,
    )?;
    let (structural, finer, chasms) = resolved_pair_shape(
        &left.contextual_grain,
        &right.contextual_grain,
        &comparison,
        &common,
    );
    let (risks, requirements) = _risks_and_requirements(
        !left.multiplicity_exposures.is_empty() || !right.multiplicity_exposures.is_empty(),
        !chasms.is_empty(),
        structural == ProjectMultiFactStructuralAlignment::ReaggregationRequired,
    );
    let finer = finer.map(|side| {
        if side == 0 {
            left.clone()
        } else {
            right.clone()
        }
    });
    Ok((
        comparison,
        common,
        chasms,
        structural,
        finer,
        risks,
        requirements,
    ))
}

/// The compiled factor identities of `resolved_multiplicity_exposures` additions.
fn _compiled_factors(
    factors: Vec<ProjectGrainFactorIdentity>,
) -> Checked<Vec<Arc<CompiledGrainFactorIdentity>>> {
    factors
        .into_iter()
        .map(|factor| match factor {
            ProjectGrainFactorIdentity::CompiledGrainFactorIdentity(factor) => Ok(factor),
            _ => Err(value_error("COMPILED_MULTIPLICITY_EXPOSURE")),
        })
        .collect()
}

/// The aggregate stages that carry a risk law.
fn _risk_stages(ir: &Arc<dyn CompiledIrBlock>) -> Checked<Vec<Arc<dyn CompiledIrOperator>>> {
    let mut stages = Vec::new();
    for operator in ir.operators() {
        if operator.kind() == "aggregate" && !_field(operator.record(), "risk_law")?.is_none() {
            stages.push(operator);
        }
    }
    Ok(stages)
}

/// `(join, refs of its inputs)` for `resolved_multiplicity_exposures`.
fn _join_inputs(
    ir: &dyn CompiledIrBlock,
    region: &CompiledMultiFactRegion,
) -> Checked<Vec<(Arc<dyn CompiledIrOperator>, Vec<JoinUseRef>)>> {
    let mut inputs = Vec::new();
    for join in &region.joins {
        let mut references = Vec::new();
        for address in _field_addresses(join.record(), "inputs")? {
            references.push(JoinUseRef::Compiled(_compiled_ref(ir, &address)?));
        }
        inputs.push((join.clone(), references));
    }
    Ok(inputs)
}

/// py: `_project/project_joined_aggregation.py:5498`
pub fn build_compiled_aggregate_evidence(
    ir: &Arc<dyn CompiledIrBlock>,
) -> Result<Vec<Arc<CompiledAggregateEvidence>>, CompiledError> {
    let records = _records(&**ir);
    let mut result = Vec::new();
    for stage in _risk_stages(ir).map_err(compiled_evidence_error)? {
        let region = build_compiled_region(ir, &stage)?;
        let (grain, index) = (&region.final_properties.grain, &region.grain_index);
        let (groups, computed_reads) =
            _compiled_protection_inputs(&**ir, &stage, &region).map_err(compiled_evidence_error)?;
        let computed_factors =
            computed_key_factors(grain, &computed_reads).map_err(compiled_evidence_error)?;
        let protections: Vec<Arc<CompiledGroupProtection>> = groups
            .into_iter()
            .map(|(properties, use_, keys, classes, computed)| {
                let (seed, strict_keys, determinations, factors) = resolved_group_protection(
                    &properties,
                    &IntroductionUse::CompiledGrainUse(use_.clone()),
                    grain,
                    &classes,
                )
                .map_err(compiled_evidence_error)?;
                Ok(Arc::new(CompiledGroupProtection {
                    stage: stage.clone(),
                    input_properties: properties,
                    introduction_use: use_,
                    group_keys: keys,
                    computed_keys: computed,
                    seed,
                    strict_keys,
                    determinations,
                    protected_factors: factors,
                }))
            })
            .collect::<Result<_, CompiledError>>()?;
        let protected = _ordered_factors(
            &grain.active,
            &protections
                .iter()
                .flat_map(|protection| protection.protected_factors.iter().cloned())
                .collect::<Vec<_>>(),
        )
        .map_err(compiled_evidence_error)?;
        let mut aggregates = Vec::new();
        let mut linkages: Vec<Arc<CompiledAggregateGrainLinkage>> = Vec::new();
        let full = ProjectFactContextualGrain::new(
            grain.clone(),
            grain.state,
            grain.active.clone(),
            region.final_properties.clone(),
        )
        .map_err(compiled_evidence_error)?;
        for address in
            _field_addresses(stage.record(), "values").map_err(compiled_evidence_error)?
        {
            let record = _at(records, &address).map_err(compiled_evidence_error)?;
            let arguments =
                _field_addresses(record, "arguments").map_err(compiled_evidence_error)?;
            let function = _field_str(record, "function")
                .map_err(compiled_evidence_error)?
                .to_owned();
            let dependencies: Vec<Arc<CompiledAggregateFieldDependency>> =
                compiled_field_dependencies(&**ir, &region, &arguments)
                    .map_err(compiled_evidence_error)?
                    .into_iter()
                    .map(
                        |(expression, path, input_properties, introduction_use, input_field)| {
                            Arc::new(CompiledAggregateFieldDependency {
                                expression,
                                path,
                                input_properties,
                                introduction_use,
                                input_field,
                            })
                        },
                    )
                    .collect();
            let aggregate = Arc::new(CompiledAggregateOccurrence {
                stage: stage.clone(),
                r#ref: _compiled_ref(&**ir, &address).map_err(compiled_evidence_error)?,
                function: function.clone(),
                arguments: arguments
                    .iter()
                    .map(|argument| _compiled_ref(&**ir, argument))
                    .collect::<Checked<_>>()
                    .map_err(compiled_evidence_error)?,
                field_dependencies: dependencies.clone(),
            });
            aggregates.push(aggregate.clone());
            let argument_factors = resolved_argument_factors(
                grain,
                &function,
                !arguments.is_empty(),
                &dependencies
                    .iter()
                    .map(|dependency| {
                        (
                            dependency.input_properties.grain.clone(),
                            IntroductionUse::CompiledGrainUse(dependency.introduction_use.clone()),
                        )
                    })
                    .collect::<Vec<_>>(),
            )
            .map_err(compiled_evidence_error)?;
            let mut combined = argument_factors.clone();
            combined.extend(protected.iter().cloned());
            let combined =
                _ordered_factors(&grain.active, &combined).map_err(compiled_evidence_error)?;
            let seed = _factor_set(index, &combined).map_err(compiled_evidence_error)?;
            let closure = aggregate_closure(
                index,
                &compiled_orphan_free_dependencies(&**ir, &region, &stage, &arguments)
                    .map_err(compiled_evidence_error)?,
                &seed,
                &grain.active,
            )
            .map_err(compiled_evidence_error)?;
            let contextual = ProjectFactContextualGrain::new(
                grain.clone(),
                if closure.factors.is_empty() {
                    ProjectGrainBasisState::Global
                } else {
                    ProjectGrainBasisState::Factorized
                },
                closure.factors.clone(),
                aggregate.clone(),
            )
            .map_err(compiled_evidence_error)?;
            let comparison =
                _compare_grains(index, &contextual, &full).map_err(compiled_evidence_error)?;
            let exposures: Vec<Arc<CompiledMultiplicityExposure>> =
                resolved_multiplicity_exposures(
                    &comparison,
                    &_join_inputs(&**ir, &region).map_err(compiled_evidence_error)?,
                )
                .map_err(compiled_evidence_error)?
                .into_iter()
                .map(|(join, factors)| {
                    let exposure = CompiledMultiplicityExposure {
                        join,
                        factor_additions: _compiled_factors(factors)
                            .map_err(compiled_evidence_error)?,
                    };
                    exposure.__post_init__()?;
                    Ok(Arc::new(exposure))
                })
                .collect::<Result<_, CompiledError>>()?;
            let (risks, requirements) =
                _risks_and_requirements(!exposures.is_empty(), false, false);
            linkages.push(Arc::new(CompiledAggregateGrainLinkage {
                aggregate,
                multifact_region: region.clone(),
                argument_factors,
                group_protection_factors: protected.clone(),
                computed_key_factors: computed_factors.clone(),
                combined_seed: seed,
                closure,
                contextual_grain: contextual,
                final_grain: grain.clone(),
                final_comparison: comparison,
                multiplicity_exposures: exposures,
                multiplicity_risks: risks,
                requirements,
            }));
        }
        let pairs = (0..linkages.len())
            .flat_map(|left| ((left + 1)..linkages.len()).map(move |right| (left, right)))
            .map(|(left, right)| {
                let (left, right) = (&linkages[left], &linkages[right]);
                let (
                    grain_comparison,
                    common_grain,
                    chasm_candidates,
                    structural,
                    finer,
                    multiplicity_risks,
                    requirements,
                ) = _compiled_pair_values(left, right).map_err(compiled_evidence_error)?;
                Ok(Arc::new(CompiledAggregatePairLinkage {
                    left: left.clone(),
                    right: right.clone(),
                    grain_comparison,
                    common_grain,
                    chasm_candidates,
                    structural,
                    finer,
                    multiplicity_risks,
                    requirements,
                }))
            })
            .collect::<Result<_, CompiledError>>()?;
        result.push(Arc::new(CompiledAggregateEvidence {
            stage,
            region,
            group_protections: protections,
            aggregates,
            grain_linkages: linkages,
            pair_linkages: pairs,
        }));
    }
    Ok(result)
}

/// `ProjectCommonGrainResult.__eq__` (a value dataclass).
/// shortcut: candidate evidence compares by its candidate (`py_eq`), whose two directions
/// are derived from that candidate and the same contextual grains; compare the directions
/// too if either side may ever come from elsewhere.
fn _same_common_grain(left: &ProjectCommonGrainResult, right: &ProjectCommonGrainResult) -> bool {
    let same_evidence = |a: &[Arc<ProjectCommonGrainCandidateEvidence>],
                         b: &[Arc<ProjectCommonGrainCandidateEvidence>]| {
        a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.candidate == y.candidate)
    };
    left.status == right.status
        && left.actual_candidates == right.actual_candidates
        && same_evidence(&left.common_candidates, &right.common_candidates)
        && same_evidence(&left.candidates, &right.candidates)
}

/// Python `a is b` on two compiled operators.
fn _same_stage(a: &Arc<dyn CompiledIrOperator>, b: &Arc<dyn CompiledIrOperator>) -> bool {
    std::ptr::addr_eq(Arc::as_ptr(a), Arc::as_ptr(b))
}

/// py: `_project/project_joined_aggregation.py:5638`
///
/// Inspect every current FD, dependency, localization and pair relationship.
/// shortcut: factor tuples compare by value (`==`), not Python's element identity; the
/// factors are the region's own interned identities, so the two agree on every built
/// evidence; upgrade if a caller ever supplies foreign factor objects.
pub fn verify_compiled_aggregate_evidence(
    ir: &Arc<dyn CompiledIrBlock>,
    supplied: &[Arc<CompiledAggregateEvidence>],
) -> Result<(), CompiledError> {
    let stages = _risk_stages(ir).map_err(compiled_evidence_error)?;
    let records = _records(&**ir);
    need(
        supplied.len() == stages.len(),
        "AGGREGATE_EVIDENCE_INVENTORY",
    )?;
    for (evidence, stage) in supplied.iter().zip(&stages) {
        need(
            _same_stage(&evidence.stage, stage),
            "AGGREGATE_EVIDENCE_ROOT",
        )?;
        let region = &evidence.region;
        verify_compiled_region(region, ir, stage)?;
        let (grain, index) = (&region.final_properties.grain, &region.grain_index);
        let (groups, computed_reads) =
            _compiled_protection_inputs(&**ir, stage, region).map_err(compiled_evidence_error)?;
        let computed_factors =
            computed_key_factors(grain, &computed_reads).map_err(compiled_evidence_error)?;
        need(
            evidence.group_protections.len() == groups.len(),
            "GROUP_PROTECTION_INVENTORY",
        )?;
        for (protection, (properties, use_, keys, classes, computed)) in
            evidence.group_protections.iter().zip(&groups)
        {
            let seed_classes: Vec<_> = properties
                .fd_index
                .universe
                .iter()
                .filter(|item| classes.contains(item))
                .cloned()
                .collect();
            need(
                _same_stage(&protection.stage, stage)
                    && Arc::ptr_eq(&protection.input_properties, properties)
                    && Arc::ptr_eq(&protection.introduction_use, use_)
                    && _same_arcs(&protection.group_keys, keys)
                    && _same_arcs(&protection.computed_keys, computed)
                    && Arc::ptr_eq(&protection.seed.index, &properties.fd_index)
                    && _same_arcs(&protection.seed.classes, &seed_classes),
                "GROUP_PROTECTION_ROOT",
            )?;
            let strict_keys: Vec<_> = properties
                .keys
                .iter()
                .filter(|key| key.strength == ProjectRowUniquenessStrength::Strict)
                .cloned()
                .collect();
            need(
                _same_arcs(&protection.strict_keys, &strict_keys)
                    && protection.determinations.len() == strict_keys.len(),
                "GROUP_PROTECTION_KEYS",
            )?;
            let closure = strict_output_fd_closure(&properties.fd_index, &protection.seed);
            for (determination, key) in protection.determinations.iter().zip(&strict_keys) {
                let status = if key
                    .determinants
                    .iter()
                    .all(|item| closure.classes.classes.contains(item))
                {
                    ProjectIROutputDeterminationStatus::Proven
                } else {
                    ProjectIROutputDeterminationStatus::NotProven
                };
                need(
                    Arc::ptr_eq(&determination.seed, &protection.seed)
                        && Arc::ptr_eq(&determination.requested.index, &properties.fd_index)
                        && _same_arcs(
                            &determination.requested.classes,
                            &properties
                                .fd_index
                                .universe
                                .iter()
                                .filter(|c| key.determinants.iter().any(|d| Arc::ptr_eq(c, d)))
                                .cloned()
                                .collect::<Vec<_>>(),
                        )
                        && *determination.closure == *closure
                        && determination.status == status,
                    "GROUP_PROTECTION_DETERMINATION",
                )?;
            }
            let proven = protection.determinations.iter().any(|determination| {
                determination.status == ProjectIROutputDeterminationStatus::Proven
            });
            let factors = if proven {
                _localized_input_factors(
                    &properties.grain,
                    &IntroductionUse::CompiledGrainUse(use_.clone()),
                    grain,
                )
                .map_err(compiled_evidence_error)?
            } else {
                Vec::new()
            };
            need(
                protection.protected_factors == factors,
                "GROUP_PROTECTION_FACTORS",
            )?;
        }
        let values = _field_addresses(stage.record(), "values").map_err(compiled_evidence_error)?;
        need(
            evidence.aggregates.len() == values.len()
                && values.len() == evidence.grain_linkages.len(),
            "AGGREGATE_LINKAGE_INVENTORY",
        )?;
        let protected = _ordered_factors(
            &grain.active,
            &evidence
                .group_protections
                .iter()
                .flat_map(|protection| protection.protected_factors.iter().cloned())
                .collect::<Vec<_>>(),
        )
        .map_err(compiled_evidence_error)?;
        for ((aggregate, linkage), address) in evidence
            .aggregates
            .iter()
            .zip(&evidence.grain_linkages)
            .zip(&values)
        {
            let record = _at(records, address).map_err(compiled_evidence_error)?;
            let arguments =
                _field_addresses(record, "arguments").map_err(compiled_evidence_error)?;
            let function = _field_str(record, "function").map_err(compiled_evidence_error)?;
            let parts = compiled_field_dependencies(&**ir, region, &arguments)
                .map_err(compiled_evidence_error)?;
            let argument_refs: Vec<_> = arguments
                .iter()
                .map(|argument| _compiled_ref(&**ir, argument))
                .collect::<Checked<_>>()
                .map_err(compiled_evidence_error)?;
            need(
                _same_stage(&aggregate.stage, stage)
                    && Arc::ptr_eq(
                        &aggregate.r#ref,
                        &_compiled_ref(&**ir, address).map_err(compiled_evidence_error)?,
                    )
                    && aggregate.function == function
                    && _same_arcs(&aggregate.arguments, &argument_refs)
                    && aggregate.field_dependencies.len() == parts.len(),
                "AGGREGATE_OCCURRENCE",
            )?;
            for (dependency, (expression, path, properties, use_, input_field)) in
                aggregate.field_dependencies.iter().zip(&parts)
            {
                need(
                    Arc::ptr_eq(&dependency.expression, expression)
                        && _same_arcs(&dependency.path, path)
                        && Arc::ptr_eq(&dependency.input_properties, properties)
                        && Arc::ptr_eq(&dependency.introduction_use, use_)
                        && Arc::ptr_eq(&dependency.input_field, input_field),
                    "AGGREGATE_FIELD_DEPENDENCY",
                )?;
            }
            let argument_factors = resolved_argument_factors(
                grain,
                function,
                !arguments.is_empty(),
                &parts
                    .iter()
                    .map(|part| {
                        (
                            part.2.grain.clone(),
                            IntroductionUse::CompiledGrainUse(part.3.clone()),
                        )
                    })
                    .collect::<Vec<_>>(),
            )
            .map_err(compiled_evidence_error)?;
            let mut combined = argument_factors.clone();
            combined.extend(protected.iter().cloned());
            let combined =
                _ordered_factors(&grain.active, &combined).map_err(compiled_evidence_error)?;
            need(
                Arc::ptr_eq(&linkage.aggregate, aggregate)
                    && Arc::ptr_eq(&linkage.multifact_region, region)
                    && linkage.argument_factors == argument_factors
                    && linkage.group_protection_factors == protected
                    && linkage.computed_key_factors == computed_factors
                    && Arc::ptr_eq(&linkage.combined_seed.universe, &index.universe)
                    && linkage.combined_seed.factors == combined
                    && Arc::ptr_eq(&linkage.final_grain, grain),
                "AGGREGATE_LINKAGE_ROOT",
            )?;
            let closure = aggregate_closure(
                index,
                &compiled_orphan_free_dependencies(&**ir, region, stage, &arguments)
                    .map_err(compiled_evidence_error)?,
                &linkage.combined_seed,
                &grain.active,
            )
            .map_err(compiled_evidence_error)?;
            let evidence_is_aggregate = std::ptr::addr_eq(
                Arc::as_ptr(&linkage.contextual_grain.evidence),
                Arc::as_ptr(aggregate),
            );
            need(
                Arc::ptr_eq(&linkage.closure.universe, &index.universe)
                    && linkage.closure.factors == closure.factors
                    && Arc::ptr_eq(&linkage.contextual_grain.authority, grain)
                    && evidence_is_aggregate
                    && linkage.contextual_grain.factors == closure.factors,
                "AGGREGATE_LINKAGE_CLOSURE",
            )?;
            let comparison = &linkage.final_comparison;
            need(
                Arc::ptr_eq(&comparison.left, &linkage.contextual_grain)
                    && Arc::ptr_eq(&comparison.right.authority, grain)
                    && comparison.right.factors == grain.active
                    && std::ptr::addr_eq(
                        Arc::as_ptr(&comparison.right.evidence),
                        Arc::as_ptr(&region.final_properties),
                    ),
                "AGGREGATE_FINAL_COMPARISON",
            )?;
            verify_compiled_grain_comparison(
                comparison,
                index,
                &linkage.contextual_grain,
                &comparison.right,
            )?;
            let additions = resolved_multiplicity_exposures(
                comparison,
                &_join_inputs(&**ir, region).map_err(compiled_evidence_error)?,
            )
            .map_err(compiled_evidence_error)?;
            need(
                linkage.multiplicity_exposures.len() == additions.len(),
                "AGGREGATE_EXPOSURE_INVENTORY",
            )?;
            for (exposure, (join, factors)) in linkage.multiplicity_exposures.iter().zip(&additions)
            {
                need(
                    _same_stage(&exposure.join, join)
                        && _same_arcs(
                            &exposure.factor_additions,
                            &_compiled_factors(factors.clone()).map_err(compiled_evidence_error)?,
                        ),
                    "AGGREGATE_EXPOSURE",
                )?;
            }
            let (risks, requirements) =
                _risks_and_requirements(!additions.is_empty(), false, false);
            need(
                linkage.multiplicity_risks == risks && linkage.requirements == requirements,
                "AGGREGATE_RISKS",
            )?;
        }
        let pairs: Vec<(usize, usize)> = (0..evidence.grain_linkages.len())
            .flat_map(|left| {
                ((left + 1)..evidence.grain_linkages.len()).map(move |right| (left, right))
            })
            .collect();
        need(
            evidence.pair_linkages.len() == pairs.len(),
            "AGGREGATE_PAIR_INVENTORY",
        )?;
        for (pair, (left, right)) in evidence.pair_linkages.iter().zip(&pairs) {
            let (left, right) = (
                &evidence.grain_linkages[*left],
                &evidence.grain_linkages[*right],
            );
            need(
                Arc::ptr_eq(&pair.left, left) && Arc::ptr_eq(&pair.right, right),
                "AGGREGATE_PAIR_ROOT",
            )?;
            let comparison = &pair.grain_comparison;
            need(
                Arc::ptr_eq(&comparison.left, &left.contextual_grain)
                    && Arc::ptr_eq(&comparison.right, &right.contextual_grain),
                "AGGREGATE_PAIR_COMPARISON",
            )?;
            verify_compiled_grain_comparison(
                comparison,
                index,
                &left.contextual_grain,
                &right.contextual_grain,
            )?;
            let expected_common = _common_grain(
                index,
                &left.contextual_grain,
                &right.contextual_grain,
                &region.actual_candidates,
            )
            .map_err(compiled_evidence_error)?;
            need(
                _same_common_grain(&pair.common_grain, &expected_common),
                "AGGREGATE_COMMON_GRAIN",
            )?;
            let (structural, finer, chasms) = resolved_pair_shape(
                &left.contextual_grain,
                &right.contextual_grain,
                comparison,
                &pair.common_grain,
            );
            let expected_finer = finer.map(|side| if side == 0 { left } else { right });
            need(
                pair.structural == structural
                    && match (&pair.finer, expected_finer) {
                        (None, None) => true,
                        (Some(found), Some(expected)) => Arc::ptr_eq(found, expected),
                        _ => false,
                    }
                    && _same_arcs(&pair.chasm_candidates, &chasms),
                "AGGREGATE_PAIR_SHAPE",
            )?;
            let (risks, requirements) = _risks_and_requirements(
                !left.multiplicity_exposures.is_empty() || !right.multiplicity_exposures.is_empty(),
                !chasms.is_empty(),
                structural == ProjectMultiFactStructuralAlignment::ReaggregationRequired,
            );
            need(
                pair.multiplicity_risks == risks && pair.requirements == requirements,
                "AGGREGATE_PAIR_RISKS",
            )?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn never_all_reads_truth_and_kept_bounds() -> Checked<()> {
        let one = IntConst::from_decimal("1");
        let two = IntConst::from_decimal("2");
        let at = |constant: &IntConst| -> Checked<Answer> {
            Ok((
                BTreeSet::from([Atom::Bool(true), Atom::Bool(false)]),
                None,
                Some(Bounds::from([((7, 0), _bound("==", constant.clone())?)])),
            ))
        };
        // `x == 1` and `x == 2` are never TRUE together; `x == 1` twice can be.
        assert!(_never_all(&[at(&one)?, at(&two)?]));
        assert!(!_never_all(&[at(&one)?, at(&one)?]));
        // A condition that is never TRUE decides alone.
        assert!(_never_all(&[(BTreeSet::from([Atom::Null]), None, None)]));
        assert!(!_never_all(&[]));
        Ok(())
    }

    #[test]
    fn non_concrete_reason_keeps_the_root_cause_order() {
        use ProjectJoinedAggregationNonConcreteReason as Reason;
        assert_eq!(
            _non_concrete_reason(true, true, true, true),
            Reason::GroupKeyNonConcrete
        );
        assert_eq!(
            _non_concrete_reason(false, true, true, true),
            Reason::AggregateNonConcrete
        );
        assert_eq!(
            _non_concrete_reason(false, false, true, true),
            Reason::SelectedOutputNonConcrete
        );
        assert_eq!(
            _non_concrete_reason(false, false, false, true),
            Reason::AggregateAlgebraRequired
        );
        assert_eq!(
            _non_concrete_reason(false, false, false, false),
            Reason::SatisfyingNonConcrete
        );
    }
}
