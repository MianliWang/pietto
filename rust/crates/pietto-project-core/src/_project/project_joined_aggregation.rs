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

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::{Arc, LazyLock, PoisonError};

use indexmap::{IndexMap, IndexSet};
use pietto_ast::ast_nodes::{
    Ast, CallExpr, Definition, Expr, GroupByClause, GroupByItem, Id, JoinClause, NameExpr,
    NameOrDotted, NodeId, SatisfyingClause, SelectItem,
};
use pietto_ast::codec::encode_document;
use pietto_diag::errors::{Diagnostic, Severity};
use pietto_project_base::_project::project_compiled_schema::{
    Address, CompiledError, LATEST_ROW, MAX_RECORDS, READ_ONCE, Record, Records, Value,
    compiled_grouping_sets, is_join_law, predicate_equalities,
};
use pietto_project_base::moved::_project::project_compiled_verification::need;
use pietto_semantic::py::LetBindingOrSelectItem;
use pietto_semantic::semantic::aggregates as semantic_aggregates;
use pietto_semantic::semantic::catalog::GROUPING_FLAG_NAMES;
use pietto_semantic::semantic::expressions::{
    _builtin_value_type, _call_diagnostic, _check_inlined_argument, _join_nullability,
    _reads_only_null, comparison_diagnostic, comparison_literals, conditional_part_errors,
    constants_follow, decimal_constant_type, junction_way, query_parameter_value_type,
    resolved_comparison_value_type, type_quantile_fraction, with_way,
};
use pietto_semantic::semantic::generators::{GROUP_SOURCE, generator_of, joined_test_diagnostic};
use pietto_semantic::semantic::group_by as semantic_group_by;
use pietto_semantic::semantic::join_rows::{
    self, _merge_bounds, _only_null, _unknown, Answer, Bounds, JoinSide, KeyMatch, RegionJoin,
    SourceMatch, always_null, needs_key_matches, null_extensible, written_answer,
};
pub use pietto_semantic::semantic::join_rows::{
    _held, Atom, IntConst, LeafKey, Literal, Shape, UseKey, UseSet, Values, expression_values,
    never_true, written_values,
};
use pietto_semantic::semantic::let_bindings as semantic_lets;
use pietto_semantic::semantic::model::{
    CheckMode, EffectiveNullability, RowSchema, TypeKind, ValueType, ValueTypeKind,
};
use pietto_semantic::semantic::premises::Relied;
use pietto_semantic::semantic::relation_schemas::_unnamed_projection_diagnostic;
use pietto_semantic::semantic::satisfying as semantic_satisfying;
use pietto_semantic::semantic::total_order::once;
use pietto_semantic::semantic::typed_places::keep_typed;

use crate::_project::aggregate_grouped_schema::infer_composition;
use crate::_project::existence_values::{ProjectAnyReference, ProjectAnyValue};
use crate::moved::_project::project_query_block_ir::CompiledIRReference;
use crate::ports::{CompiledIrBlock, CompiledIrOperator, PyValue};

use crate::_project::model::{
    ProjectAggregateCompositionResultFact, ProjectAggregateLeafFact, ProjectRowFieldNullability,
};
use crate::_project::module_catalog::occ_def_raw;
use crate::_project::project_current_join_inputs::ProjectCurrentSourceField;
use crate::_project::project_current_joins::{
    _matched_key, ProjectCurrentBinaryJoin, ProjectCurrentJoinRegion, compiled_forward_at_most_one,
    compiled_grouped_input, compiled_grouped_key_match, compiled_latest_one,
    current_grouped_key_match,
};
use crate::_project::project_grain::{
    CompiledGrainFactorIdentity, ProjectGrainBasisState, ProjectGrainDependencyFact,
    ProjectGrainDependencyIndex, ProjectGrainFactorIdentity, ProjectGrainFactorSet,
    grain_dependency_closure,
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
    _compare_grains, _factor_set, _localized_input_factors, _same_arcs, CompiledGrainUse,
    CompiledMultiFactRegion, CompiledMultiplicityExposure, GrainPairs,
    ProjectCommonGrainCandidateEvidence, ProjectCommonGrainResult, ProjectCommonGrainStatus,
    ProjectCurrentMultiFactRegion, ProjectCurrentMultiplicityExposure, ProjectFactContextualGrain,
    ProjectFactGrainComparison, ProjectMultiFactMultiplicityRisk, ProjectMultiFactRequirement,
    ProjectMultiFactStructuralAlignment, RegionOrphans, build_compiled_region,
    verify_compiled_grain_comparison, verify_compiled_region,
};
use crate::_project::project_once::{ProjectReads, Reader, model_reads};
use crate::_project::project_relationship_uses::ProjectRelationBindingOccurrence;
use crate::_project::project_reliances::least;
use crate::_project::project_row_keys::ProjectRowUniquenessStrength;
use crate::_project::project_scalar_namespaces::{
    _authored_bindings, _shape_value_types, ProjectConcreteJoinedNamespaceExpression,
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
use crate::_project::project_value_fds::Mask;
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

crate::project_str_enum! {
    /// py: `_project/project_joined_aggregation.py:125`
    ProjectJoinedAggregationMode {
        /// `ABSENT`
        Absent = "absent",
        /// `GROUPED`
        Grouped = "grouped",
        /// `GLOBAL`
        Global = "global",
    }
}

crate::project_str_enum! {
    /// py: `_project/project_joined_aggregation.py:133`
    ProjectJoinedGroupKeyIssueKind {
        /// `REFERENCE_NON_CONCRETE`
        ReferenceNonConcrete = "reference_non_concrete",
        /// `COMPUTED_LET_EXPRESSION`
        ComputedLetExpression = "computed_let_expression",
        /// `DUPLICATE_EFFECTIVE_FIELD`
        DuplicateEffectiveField = "duplicate_effective_field",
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
                if let Some(field) = &field {
                    let found = &field.scalar_field.value_type;
                    keep_typed(ast, _name_expr(&current), None, found);
                }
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
        return semantic_group_by::_unknown_field_diagnostic(ast, expression, computed_hint);
    }
    if let [
        ProjectJoinedNamespaceReferenceResolution::ProjectScalarReferenceResolution(resolution),
    ] = resolutions
    {
        return joined_read_diagnostic(ast, &input_filter.namespace, resolution);
    }
    semantic_group_by::_unknown_field_diagnostic(ast, expression, "")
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
                input_filter.entry.owner.let_position.is_some(),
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
pyvalue::identity_eq!(ProjectJoinedGroupKeyOccurrence);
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
pyvalue::identity_eq!(ProjectJoinedComputedGroupKeyOccurrence);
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
pyvalue::identity_eq!(ProjectJoinedGroupKeyIssue);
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

crate::project_str_enum! {
    /// py: `_project/project_joined_aggregation.py:443`
    ProjectJoinedAggregateIssueKind {
        /// `NESTED`
        Nested = "nested",
        /// `COMPOSED`
        Composed = "composed",
        /// `ALIAS_REQUIRED`
        AliasRequired = "alias_required",
        /// `WRONG_ARITY`
        WrongArity = "wrong_arity",
        /// `ARGUMENT_NON_CONCRETE`
        ArgumentNonConcrete = "argument_non_concrete",
        /// `WRONG_ARGUMENT_TYPE`
        WrongArgumentType = "wrong_argument_type",
        /// `ARGUMENT_EXPRESSION_UNSUPPORTED`
        ArgumentExpressionUnsupported = "argument_expression_unsupported",
        /// `DEF_ARGUMENT_MISMATCH`
        DefArgumentMismatch = "def_argument_mismatch",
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
pyvalue::identity_eq!(ProjectJoinedAggregateFieldDependency);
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
pyvalue::identity_eq!(ProjectJoinedAggregateOccurrence);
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
                    && !_needs_no_field(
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
pyvalue::identity_eq!(ProjectJoinedAggregateIssue);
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
                    semantic_group_by::_duplicate_group_key_diagnostic(ast, &key),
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
                    semantic_group_by::_unknown_field_diagnostic(ast, &key, ""),
                )
            } else {
                (
                    ProjectJoinedGroupKeyIssueKind::ReferenceNonConcrete,
                    _direct_read_diagnostic(
                        ast,
                        input_filter,
                        &key,
                        &resolutions,
                        &semantic_group_by::computed_key_hint(ast, &key),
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
            let diagnostic = nested_reference_diagnostic(
                ast,
                _name_expr(&key),
                &definition,
                None,
                input_filter.entry.owner.let_position.is_some(),
            );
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
                semantic_group_by::_duplicate_group_key_diagnostic(ast, &key),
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
    /// The `let` values read so far. Each gives its fields where the walk first meets it: a chain of
    /// them that each read the last twice has a path to the first for each of 2^n readings.
    followed: HashSet<*const ProjectJoinedLetValue>,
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
                if !self.followed.insert(Arc::as_ptr(target)) {
                    return Ok(());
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
                            if !self.followed.insert(Arc::as_ptr(authority)) {
                                continue;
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
        followed: HashSet::new(),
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
    let blockers = |ast: &Ast, analysis: &Analysis| match analysis {
        Analysis::ProjectNonConcreteJoinedNamespaceExpression(analysis) => {
            _reference_blocker_diagnostics(ast, analysis)
        }
        Analysis::ProjectConcreteJoinedNamespaceExpression(_) => Vec::new(),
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
    // The plan of these rows has no form for a generator over the group.
    if let Some(generator) =
        generator_of(ast, call.raw()).filter(|id| ast.get(*id).source == [GROUP_SOURCE])
    {
        let way = "join in one query, then group it in another that reads it with `from`";
        let diagnostic = joined_test_diagnostic(ast, call, generator, way);
        return issue(
            ast,
            Kind::ArgumentExpressionUnsupported,
            None,
            vec![diagnostic],
        );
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
        if GROUPING_FLAG_NAMES.contains(&function_name.as_str()) {
            // No key of a flag after the first one is read again, so an unknown name in it is named here.
            let mut blocked: Vec<Analysis> = Vec::new();
            for &key in arguments.iter().skip(1) {
                let key = analyze_project_joined_namespace_expression(
                    ast,
                    &input_filter.namespace,
                    key,
                    None,
                );
                blocked.extend(Some(key).filter(|key| !blockers(ast, key).is_empty()));
            }
            if let Some(blocker) = blocked.first().cloned() {
                let all = std::iter::once(&first).chain(&blocked);
                let diagnostics = all.flat_map(|key| blockers(ast, key)).collect();
                return issue(ast, Kind::ArgumentNonConcrete, Some(blocker), diagnostics);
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
                    && conditional_part_errors(
                        ast,
                        analysis.normalized_expression(),
                        &analysis.diagnostics,
                    )
                    .is_empty()
                    && !_unfit_argument_alone(
                        ast,
                        &function_name,
                        argument,
                        &analysis,
                        &let_expansions,
                    )
                {
                    // A `let` without a type, such as `w = None`, is still the value to name.
                    let mut lets = let_expansions;
                    for id in _authored_bindings(ast, &analysis.namespace.binding_environment) {
                        let binding = ast.get(id);
                        (lets.entry(binding.name.clone())).or_insert(binding.expression);
                    }
                    diagnostics.push(refused_argument(ast, input_filter)(
                        ast,
                        call,
                        semantic_aggregates::RefusedArgument::Untyped(
                            Some(&analysis.value_types),
                            None,
                        ),
                        Some(&lets),
                        false,
                    ));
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
            // Its fraction, a literal that reads no row, is typed beside the
            // argument, as a single-input aggregate types every argument.
            let mut value_types = analysis.value_types.clone();
            value_types.extend(
                fraction
                    .value_types
                    .iter()
                    .map(|(node, value)| (*node, value.clone())),
            );
            type_quantile_fraction(ast, arguments[1], &analysis.value_type, &mut value_types);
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
            let diagnostic = refused_argument(ast, input_filter)(
                ast,
                call,
                semantic_aggregates::RefusedArgument::Typed(&value_type),
                Some(&let_expansions),
                false,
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
            let diagnostic = semantic_aggregates::wrong_argument_type_diagnostic(
                ast,
                call,
                &shown,
                &value_type,
                Some(&let_expansions),
                None,
                false,
            );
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
            let diagnostic = refused_argument(ast, input_filter)(
                ast,
                call,
                semantic_aggregates::RefusedArgument::Typed(&value_type),
                Some(&let_expansions),
                false,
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
        let diagnostic = refused_argument(ast, input_filter)(
            ast,
            call,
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
            false,
        );
        return issue(
            ast,
            Kind::ArgumentExpressionUnsupported,
            argument_analysis.map(Analysis::ProjectConcreteJoinedNamespaceExpression),
            vec![diagnostic],
        );
    };
    if let Some(refusal) = argument_type
        .as_deref()
        .and_then(|value| semantic_aggregates::unknown_places_diagnostic(ast, call, value))
    {
        return issue(ast, Kind::WrongArity, None, vec![refusal]);
    }
    let result_type =
        semantic_aggregates::with_quantile_digits(ast, call, argument_type.as_deref(), result_type);
    keep_typed(ast, expression, argument_type.as_ref(), &result_type);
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
        && !_needs_no_field(
            ast,
            &function_name,
            first,
            &_let_expansions(ast, input_filter),
        )
    {
        // An argument that reads no JOIN field, such as `string_agg("x",
        // ...)`, links the aggregate to no JOIN side; only MIN and MAX of a
        // `let:` name (A12), the flags of a key and a value that an `any(...)`
        // decides need none, as the occurrence requires. It is the last check,
        // so the checks above keep their diagnostics.
        let diagnostic = refused_argument(ast, input_filter)(
            ast,
            call,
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
            false,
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
            refused_argument(ast, input_filter)(
                ast,
                expression,
                semantic_aggregates::RefusedArgument::Untyped(None, None),
                Some(&let_expansions),
                false,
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

/// Whether an aggregate of `argument` reads no field of the JOIN rows and is one of them all the same:
/// MIN and MAX of a `let` name, a flag of a key, which can be a constant, and a value that an `any(...)`
/// decides, as in a single file.
fn _needs_no_field(
    ast: &Ast,
    function_name: &str,
    argument: Expr,
    let_expansions: &IndexMap<String, Expr>,
) -> bool {
    if GROUPING_FLAG_NAMES.contains(&function_name)
        || _is_let_extremum(ast, function_name, argument, let_expansions)
    {
        return true;
    }
    let (mut pending, mut seen) = (vec![argument], HashSet::new());
    while let Some(node) = pending.pop() {
        if !seen.insert(node) {
            continue;
        }
        match node {
            Expr::AnyExpr(_) => return true,
            Expr::NameExpr(id) => pending.extend(let_expansions.get(&ast.get(id).name)),
            _ => pending.extend(semantic_aggregates::child_expressions(ast, node)),
        }
    }
    false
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

crate::project_str_enum! {
    /// py: `_project/project_joined_aggregation.py:1386`
    ProjectJoinedStageOutputRole {
        /// `GROUP_KEY`
        GroupKey = "group_key",
        /// `AGGREGATE_RESULT`
        AggregateResult = "aggregate_result",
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
pyvalue::identity_eq!(ProjectJoinedStageOutputOccurrence);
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
                    let shown = shown_key_type(ast, input_filter, key)?;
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
                            .is_some_and(|found| {
                                if Arc::ptr_eq(&shown, value_type) {
                                    Arc::ptr_eq(found, value_type)
                                } else {
                                    **found == *shown
                                }
                            })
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
                    .is_some_and(|found| {
                        Arc::ptr_eq(found, &self.value_type)
                            || self.value_type.kind == ValueTypeKind::Unknown
                    })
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
            for (part, key) in &self.composition_group_keys {
                values.insert(*part, shown_key_type(ast, &self.input_filter, key)?);
            }
            let mut diagnostics = Vec::new();
            let expected = infer_composition(
                ast,
                expression,
                None,
                &_averaged_types(&self.composition_aggregates),
                &mut values,
                &mut diagnostics,
            );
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
                let shown = shown_key_type(ast, input, key)?;
                Arc::ptr_eq(input, &self.input_filter)
                    && (Arc::ptr_eq(ty, &self.value_type) || *shown == *self.value_type)
                    && shown.nullability == self.value_type.nullability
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

/// The types of the arguments of `aggregates`.
fn _averaged_types(
    aggregates: &[Arc<ProjectJoinedAggregateOccurrence>],
) -> IndexMap<Expr, Arc<ValueType>> {
    (aggregates.iter())
        .flat_map(_aggregate_argument_value_types)
        .collect()
}

/// The keys that a group of every grouping set holds, all of a plain GROUP BY: what a proof about
/// each group may rest on. A set that has more keys has smaller groups.
pub fn keys_of_every_set(
    ast: &Ast,
    clause: Option<Id<GroupByClause>>,
    group_keys: &[ProjectJoinedAnyGroupKey],
) -> Vec<ProjectJoinedAnyGroupKey> {
    use pietto_semantic::semantic::grouping_sets::totalled;
    (group_keys.iter())
        .filter(|key| clause.is_none_or(|clause| !totalled(ast, clause, _key_item(key))))
        .cloned()
        .collect()
}

/// The type of `key` where the groups show it: it may be None in the rows that total it.
fn shown_key_type(
    ast: &Ast,
    input_filter: &Arc<ProjectConcreteJoinedRowFilter>,
    key: &ProjectJoinedAnyGroupKey,
) -> Checked<Arc<ValueType>> {
    let value_type = _any_key_parts(key).1;
    let definition = _definition(input_filter)?;
    let totalled = _group_by_clause(ast, &definition).is_some_and(|clause| {
        pietto_semantic::semantic::grouping_sets::totalled(ast, clause, _key_item(key))
    });
    Ok(if totalled {
        Arc::new(ValueType {
            nullability: EffectiveNullability::Nullable,
            ..(**value_type).clone()
        })
    } else {
        value_type.clone()
    })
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

/// The type of a GROUP BY key in the rows that are grouped.
pub(crate) fn key_type(key: &ProjectJoinedAnyGroupKey) -> &ValueType {
    _any_key_parts(key).1
}

crate::project_str_enum! {
    /// py: `_project/project_joined_aggregation.py:1553`
    ProjectJoinedSelectedOutputIssueKind {
        /// `DUPLICATE_OUTPUT_NAME`
        DuplicateOutputName = "duplicate_output_name",
        /// `UNKNOWN_GROUP_KEY_PROJECTION`
        UnknownGroupKeyProjection = "unknown_group_key_projection",
        /// `NON_GROUPED_FIELD_PROJECTION`
        NonGroupedFieldProjection = "non_grouped_field_projection",
        /// `GROUPED_SCALAR_PROJECTION`
        GroupedScalarProjection = "grouped_scalar_projection",
        /// `MIXED_GLOBAL_ROW_PROJECTION`
        MixedGlobalRowProjection = "mixed_global_row_projection",
        /// `PURE_GROUPING`
        PureGrouping = "pure_grouping",
        /// `DEF_ARGUMENT_MISMATCH`
        DefArgumentMismatch = "def_argument_mismatch",
        /// `LET_READ_PROJECTION`
        LetReadProjection = "let_read_projection",
        /// `COLLECT_READ_PROJECTION`
        CollectReadProjection = "collect_read_projection",
        /// `NESTED_FIELD_PROJECTION`
        NestedFieldProjection = "nested_field_projection",
        /// An accepted form whose value has no type.
        UntypedProjection = "untyped_projection",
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
pyvalue::identity_eq!(ProjectJoinedSelectedOutputIssue);
impl ProjectJoinedSelectedOutputIssue {
    /// py: line 1588
    pub fn __post_init__(&self, ast: &Ast) -> Result<(), pyvalue::PyError> {
        use ProjectJoinedSelectedOutputIssueKind as Kind;
        // Only an output without a type leaves its PIE-S2333 to the relation, and a Collect
        // read its own PIE-S2803.
        if self.diagnostics.is_empty()
            != matches!(
                self.kind,
                Kind::CollectReadProjection | Kind::UntypedProjection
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
        let aggregate = semantic_aggregates::contains_semantic_aggregate(ast, expression);
        let refusal = || semantic_aggregates::deferred_composition_diagnostic(ast, expression);
        Composed::List(aggregate.then(refusal).into_iter().collect())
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
    if calls.is_empty() && !grouped && !semantic_aggregates::is_constant_output(ast, expression) {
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
                        // A `let` whose own error is reported is no unknown name.
                        let reads_let = reads_let
                            || (input_filter.namespace.refused_names(ast))
                                .contains(&semantic_group_by::_field_text(ast, &reference));
                        diagnostics.push(if input_field.is_none() && !reads_let {
                            _direct_read_diagnostic(ast, input_filter, &reference, &resolutions, "")
                        } else {
                            semantic_group_by::_non_grouped_projection_diagnostic(
                                ast,
                                &reference,
                                input_field.is_some_and(|field| {
                                    semantic_aggregates::is_supported_extrema_argument(
                                        &field.scalar_field.value_type,
                                    )
                                }),
                            )
                        });
                    }
                    Some(key) => {
                        values.insert(part, shown_key_type(ast, input_filter, &key)?);
                        keys.insert(part, key);
                    }
                }
            }
            _ => {}
        }
    }
    if !diagnostics.is_empty() {
        return Ok(Composed::List(diagnostics));
    }
    let result_type = infer_composition(
        ast,
        expression,
        None,
        &_averaged_types(aggregates),
        &mut values,
        &mut diagnostics,
    );
    if !diagnostics.is_empty() {
        return Ok(Composed::List(diagnostics));
    }
    // An output that is only None has no type.
    if result_type.kind != ValueTypeKind::Known
        && !_reads_only_null(ast, expression, &IndexMap::new())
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
        let refused = (found.diagnostics.iter()).filter(|item| {
            let at = (item.location.line, item.location.column);
            // Composition has no row. Only the bound analysis knows a method receiver's
            // type, so the same call can have a different hint in the two passes.
            !diagnostics.iter().any(|bound| {
                bound == *item
                    || (item.code == "PIE-S2103"
                        && bound.code == item.code
                        && bound.location == item.location)
            }) && !(item.code == "PIE-S2318"
                && semantic_group_by::in_unknown_function(at, &diagnostics))
        });
        let refused: Vec<_> = refused.cloned().collect();
        diagnostics.extend(refused);
        diagnostics.sort_by_key(pietto_semantic::semantic::analyzer::_diagnostic_order);
        let issue = ProjectJoinedSelectedOutputIssue {
            input_filter: input_filter.clone(),
            selected_output_ordinal: found.selected_output_ordinal,
            item: found.item,
            kind: match found.kind {
                ProjectJoinedSelectedOutputIssueKind::UntypedProjection
                    if !diagnostics.is_empty() =>
                {
                    ProjectJoinedSelectedOutputIssueKind::GroupedScalarProjection
                }
                kind => kind,
            },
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
                    let aggregate =
                        semantic_aggregates::contains_semantic_aggregate(ast, expression);
                    if !composed.is_empty()
                        && _name_of(expression).is_none()
                        && (aggregate
                            || _nested_field_reads(ast, input_filter, expression)?.is_empty())
                    {
                        if !aggregate {
                            scalar.push((issues.len(), item));
                        }
                        let kind = Kind::GroupedScalarProjection;
                        issues.push(issue(Some(ordinal), Some(item), kind, composed)?);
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
        // A constant stands beside the aggregates of all rows; only its name is missing here.
        let unnamed_constant =
            output_name.is_none() && semantic_aggregates::is_constant_output(ast, expression);
        if mode == ProjectJoinedAggregationMode::Global && !unnamed_constant {
            non_aggregate_items.push((ordinal, item));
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
            let shown = shown_key_type(ast, input_filter, &key)?;
            keep_typed(ast, expression, None, &shown);
            match output(
                ordinal,
                item,
                output_name,
                ProjectJoinedStageOutputRole::GroupKey,
                shown,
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
                let (resolutions, field_semantics, _) =
                    _direct_field_resolution(ast, input_filter, &reference, false)?;
                let name = semantic_group_by::_field_text(ast, &reference);
                // As a single file's `grouped_let_select_hint`: a key that
                // names it reports it instead.
                let keyed = _group_by_clause(ast, &definition).is_some_and(|clause| {
                    ast.get(clause).items.iter().any(|key| {
                        semantic_group_by::_field_text(ast, &_key(ast.get(*key).key)) == name
                    })
                });
                let hint = if keyed {
                    String::new()
                } else {
                    semantic_group_by::no_key_hint(&name)
                };
                if let Some(
                    ProjectJoinedNamespaceReferenceResolution::ProjectJoinedLetReferenceResolution(
                        read,
                    ),
                ) = resolutions.first()
                {
                    // As a single file reports each of the two selections, the first alone
                    // where the query has both.
                    let selects = |item| semantic_lets::_selects_binding(ast, item, &name);
                    let diagnostic = if selects(item) {
                        semantic_lets::_invalid_let_name_diagnostic(
                            ast,
                            &LetBindingOrSelectItem::LetBinding(read.target.occurrence.binding),
                            &name,
                            "Let binding conflicts with projection output name",
                            &hint,
                        )
                    } else if _select_items(ast, &definition).iter().copied().any(selects) {
                        continue;
                    } else {
                        semantic_group_by::_unknown_field_diagnostic(ast, &reference, &hint)
                    };
                    (Kind::LetReadProjection, Some(diagnostic))
                } else if field_semantics.is_none() {
                    (
                        Kind::UnknownGroupKeyProjection,
                        Some(_direct_read_diagnostic(
                            ast,
                            input_filter,
                            &reference,
                            &resolutions,
                            &hint,
                        )),
                    )
                } else {
                    (
                        Kind::NonGroupedFieldProjection,
                        Some(semantic_group_by::_non_grouped_projection_diagnostic(
                            ast,
                            &reference,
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
                let refusal =
                    if let Some(form) = semantic_aggregates::refused_output_form(ast, expression) {
                        Some(semantic_group_by::_scalar_grouped_projection_diagnostic(
                            ast, expression, form,
                        ))
                    } else if ast.get(item).alias.is_none() {
                        _unnamed_projection_diagnostic(ast, item, CheckMode::Strict)
                    } else {
                        None
                    };
                let kind = if refusal.is_some() {
                    Kind::GroupedScalarProjection
                } else {
                    Kind::UntypedProjection
                };
                (kind, refusal)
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
pyvalue::identity_eq!(ProjectJoinedGroupProtection);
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
    index: &Arc<ProjectGrainDependencyIndex>,
    protected: &[ProjectGrainFactorIdentity],
) -> Checked<Vec<ProjectGrainFactorIdentity>> {
    let final_grain = aggregate
        .input_filter
        .joined_semantics
        .property_bridge
        .grain();
    if let Some(values) = argument_values(ast, aggregate, true)? {
        return conditional_factors(index, &final_grain, &values, protected);
    }
    let dependencies: Vec<_> = aggregate
        .field_dependencies
        .iter()
        .map(|dependency| grain_read(&dependency.field_semantics))
        .collect();
    resolved_argument_factors(
        &final_grain,
        &aggregate.function_name,
        !ast.get(aggregate.call).arguments.is_empty(),
        &dependencies,
    )
}

/// The input that a field read introduces, as the grain laws take it.
fn grain_read(field: &ProjectJoinedRowFieldSemantics) -> GrainRead {
    (
        field.input_properties.grain.clone(),
        IntroductionUse::ProjectIRJoinInputUseOccurrence(field.introduction_use()),
    )
}

/// The grain of the input that one read introduces, and its use there.
pub type GrainRead = (Arc<ProjectIRProvidedIntrinsicGrain>, IntroductionUse);

/// One value that a conditional argument can be: what it reads, and what holds on the rows that
/// an aggregate of it alone, or of the conditional, reads.
pub struct ArgumentValue {
    pub reads: Vec<GrainRead>,
    pub dependencies: Vec<Arc<ProjectGrainDependencyFact>>,
}

/// One value of a conditional argument: the names that it reads, its expression and the inputs
/// that it reads.
type WrittenValue = (Arc<ProjectJoinedScalarNamespace>, Expr, Vec<GrainRead>);

/// The values that the conditional argument of an aggregate that counts each row can be, each `let`
/// name read as its value; None where the argument is no conditional. A constant is left out: it
/// counts rows, as `count()` does. The test is no part of them: it decides which value a row
/// gives, as WHERE decides which rows there are.
fn written_branches(
    ast: &Ast,
    aggregate: &ProjectJoinedAggregateOccurrence,
) -> Checked<Option<Vec<WrittenValue>>> {
    let input_filter = &aggregate.input_filter;
    let (Some(analysis), true) = (
        &aggregate.argument_analysis,
        semantic_aggregates::counts_each_row(&aggregate.function_name),
    ) else {
        return Ok(None);
    };
    let mut conditional = false;
    let mut values = Vec::new();
    let mut followed = HashSet::new();
    let mut pending = vec![(
        input_filter.namespace.clone(),
        analysis.normalized_expression(),
    )];
    while let Some((namespace, value)) = pending.pop() {
        if let Expr::ConditionalExpr(id) = value {
            conditional = true;
            let node = ast.get(id);
            pending.push((namespace.clone(), node.when_false));
            pending.push((namespace, node.when_true));
            continue;
        }
        if let Some(name) = _name_of(value)
            && let ProjectJoinedNamespaceReferenceResolution::ProjectJoinedLetReferenceResolution(
                read,
            ) = _resolve(ast, &namespace, &name)
        {
            // A name read again adds no value.
            let target = &read.target;
            if followed.insert(target.normalized_expression()) {
                pending.push((target.namespace.clone(), target.normalized_expression()));
            }
            continue;
        }
        values.push((namespace, value));
    }
    if !conditional {
        return Ok(None);
    }
    let mut found = Vec::new();
    for (namespace, value) in values {
        let reads: Vec<_> =
            _resolved_field_dependencies(ast, input_filter, &namespace, value, &[])?
                .iter()
                .map(|(_, _, _, field)| grain_read(field))
                .collect();
        if !reads.is_empty() {
            found.push((namespace, value, reads));
        }
    }
    Ok(Some(found))
}

/// [`written_branches`] with what holds on the rows of each.
pub fn argument_values(
    ast: &Ast,
    aggregate: &ProjectJoinedAggregateOccurrence,
    unmatched_only: bool,
) -> Checked<Option<Vec<ArgumentValue>>> {
    let Some(values) = written_branches(ast, aggregate)? else {
        return Ok(None);
    };
    let whole = own_dependencies(ast, aggregate, unmatched_only)?;
    values
        .into_iter()
        .map(|(namespace, value, reads)| {
            let mut dependencies = value_dependencies(
                ast,
                &aggregate.input_filter,
                &namespace,
                value,
                unmatched_only,
            )?;
            dependencies.extend(whole.iter().cloned());
            Ok(ArgumentValue {
                reads,
                dependencies,
            })
        })
        .collect::<Checked<_>>()
        .map(Some)
}

/// `value`, the argument of `aggregate` or a branch of it, as one that reads the JOIN inputs at
/// `places` alone; None where the argument reads another one there.
pub fn value_of_inputs(
    ast: &Ast,
    aggregate: &ProjectJoinedAggregateOccurrence,
    value: Expr,
    places: &BTreeSet<usize>,
) -> Checked<Option<ArgumentValue>> {
    let input_filter = &aggregate.input_filter;
    let rows = input_filter.joined_semantics.row_source();
    let read = |place: &usize| {
        let introduction = rows.region.binding_introductions.get(*place)?;
        (aggregate.field_dependencies.iter())
            .map(|dependency| &dependency.field_semantics)
            .find(|field| Arc::ptr_eq(&field.introduction_use(), introduction))
            .map(|field| grain_read(field))
    };
    let Some(reads) = places.iter().map(read).collect() else {
        return Ok(None);
    };
    let mut dependencies = own_dependencies(ast, aggregate, true)?;
    let branches = written_branches(ast, aggregate)?.unwrap_or_default();
    if let Some((namespace, ..)) = branches.iter().find(|(_, branch, _)| *branch == value) {
        let own = value_dependencies(ast, input_filter, namespace, value, true)?;
        dependencies.extend(own);
    }
    Ok(Some(ArgumentValue {
        reads,
        dependencies,
    }))
}

/// Whether a repeated JOIN row changes nothing that the aggregate should say, so that it asks for
/// no key of any input: it counts JOIN rows, or takes a set of values.
pub fn reads_every_row(ast: &Ast, aggregate: &ProjectJoinedAggregateOccurrence) -> Checked<bool> {
    Ok(ast.get(aggregate.call).arguments.is_empty()
        || !semantic_aggregates::counts_each_row(&aggregate.function_name)
        || written_branches(ast, aggregate)?.is_some_and(|values| values.is_empty()))
}

/// The active factors that each value of a conditional argument determines together with the
/// `protected` ones: all of them exactly where a plain aggregate of each value is admitted. What
/// several closed sets share is closed, so the closure of the aggregate adds nothing to them.
pub fn conditional_factors(
    index: &Arc<ProjectGrainDependencyIndex>,
    final_grain: &Arc<ProjectIRProvidedIntrinsicGrain>,
    values: &[ArgumentValue],
    protected: &[ProjectGrainFactorIdentity],
) -> Checked<Vec<ProjectGrainFactorIdentity>> {
    let mut shared = final_grain.active.clone();
    for value in values {
        let mut factors = value_factors(final_grain, &value.reads)?;
        factors.extend(protected.iter().cloned());
        let seed = _factor_set(index, &_ordered_factors(&final_grain.active, &factors)?)?;
        let closure = aggregate_closure(index, &value.dependencies, &seed, &final_grain.active)?;
        shared.retain(|factor| closure.factors.contains(factor));
    }
    Ok(shared)
}

/// The first value of a conditional argument that a JOIN may repeat: the fields that it reads, as
/// written, with the factors and the dependencies that judge it.
pub fn refused_value(
    ast: &Ast,
    linkage: &ProjectJoinedAggregateGrainLinkage,
    unmatched_only: bool,
) -> Checked<Option<RefusedValue>> {
    let aggregate = &linkage.aggregate;
    let (Some(written), Some(values)) = (
        written_branches(ast, aggregate)?,
        argument_values(ast, aggregate, unmatched_only)?,
    ) else {
        return Ok(None);
    };
    let (index, grain) = (
        &linkage.multifact_region.evidence()?.grain_index,
        &linkage.final_grain,
    );
    let protected = &linkage.group_protection_factors;
    for ((namespace, expression, _), value) in written.into_iter().zip(values) {
        let judged = conditional_factors(index, grain, std::slice::from_ref(&value), protected)?;
        if judged.len() == grain.active.len() {
            continue;
        }
        let fields: IndexSet<String> = _resolved_field_dependencies(
            ast,
            &aggregate.input_filter,
            &namespace,
            expression,
            &[],
        )?
        .iter()
        .map(|(read, ..)| semantic_group_by::_field_text(ast, &read.expression))
        .collect();
        let mut factors = value_factors(grain, &value.reads)?;
        factors.extend(protected.iter().cloned());
        return Ok(Some((
            fields.into_iter().collect(),
            factors,
            value.dependencies,
        )));
    }
    Ok(None)
}

/// The fields, the factors and the dependencies of a value that [`refused_value`] finds.
pub type RefusedValue = (
    Vec<String>,
    Vec<ProjectGrainFactorIdentity>,
    Vec<Arc<ProjectGrainDependencyFact>>,
);

/// The factors of the final grain that the inputs of `reads` have.
pub fn value_factors(
    final_grain: &Arc<ProjectIRProvidedIntrinsicGrain>,
    reads: &[GrainRead],
) -> Checked<Vec<ProjectGrainFactorIdentity>> {
    let mut factors = Vec::new();
    for (grain, introduction) in reads {
        factors.extend(_localized_input_factors(grain, introduction, final_grain)?);
    }
    _ordered_factors(&final_grain.active, &factors)
}

/// LET answers of `_namespace_leaf`, by `(id(value), nulls, maybe)`.
pub type _KnownLetAnswers = HashMap<(usize, UseSet, UseSet), (Values, Option<LeafKey>)>;

/// The refusal of an argument over the rows of `input_filter`. A test in `where`, which is a SEMI or
/// ANTI JOIN by now, repeats none of them.
fn refused_argument(
    ast: &Ast,
    input_filter: &Arc<ProjectConcreteJoinedRowFilter>,
) -> semantic_aggregates::DeferredArgument {
    let joins = _definition(input_filter).map_or_else(
        |_| Vec::new(),
        |definition| match definition {
            TableDefOrQueryDef::TableDef(id) => ast.get(id).join_clauses.clone(),
            TableDefOrQueryDef::QueryDef(id) => ast.get(id).join_clauses.clone(),
        },
    );
    let test = |join: &Id<JoinClause>| {
        matches!(
            ast.get(*join).kind,
            AuthoredJoinKind::Semi | AuthoredJoinKind::Anti
        )
    };
    semantic_aggregates::deferred_argument(!joins.iter().all(test))
}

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
    pub namespace: Arc<ProjectJoinedScalarNamespace>,
    pub argument: Expr,
    answers: _KnownLetAnswers,
}
impl CurrentUnread {
    /// `unread(nulls, maybe)`.
    pub fn unread(&mut self, ast: &Ast, nulls: &UseSet, maybe: &UseSet) -> Checked<bool> {
        let read = |namespace: &Arc<ProjectJoinedScalarNamespace>| _NamespaceLeaf {
            input_filter: &self.input_filter,
            namespace: namespace.clone(),
            nulls,
            maybe,
        };
        let answers = &mut self.answers;
        let leaf = read(&self.namespace);
        if always_null(&written_values(ast, self.argument, &mut |name| {
            leaf.leaf(ast, answers, name)
        })?) {
            return Ok(true);
        }
        let clause = where_answer(ast, &self.input_filter, nulls, maybe)?;
        Ok(clause.is_some_and(|answer| never_true(&answer.0)))
    }
}

/// What WHERE can be in the rows in which every input of `nulls` is NULL-extended, given that only
/// those of `maybe` may be; None without one. All aggregates ask the same of it.
fn where_answer(
    ast: &Ast,
    input_filter: &Arc<ProjectConcreteJoinedRowFilter>,
    nulls: &UseSet,
    maybe: &UseSet,
) -> Checked<Option<Arc<Answer>>> {
    let Some(clause) = _where(input_filter) else {
        return Ok(None);
    };
    let rows = (nulls.clone(), maybe.clone());
    let known = || (input_filter.where_answers.lock()).unwrap_or_else(PoisonError::into_inner);
    if let Some(answer) = known().get(&rows) {
        return Ok(Some(answer.clone()));
    }
    let leaf = _NamespaceLeaf {
        input_filter,
        namespace: input_filter.namespace.clone(),
        nulls,
        maybe,
    };
    let mut answers = _KnownLetAnswers::new();
    let answer = Arc::new(written_answer(
        ast,
        ast.get(clause).expression,
        &mut |name| leaf.leaf(ast, &mut answers, name),
    )?);
    known().insert(rows, answer.clone());
    Ok(Some(answer))
}

/// py: `_project/project_joined_aggregation.py:2667`
pub fn current_unread(
    input_filter: &Arc<ProjectConcreteJoinedRowFilter>,
    namespace: &Arc<ProjectJoinedScalarNamespace>,
    argument: Expr,
) -> CurrentUnread {
    CurrentUnread {
        input_filter: input_filter.clone(),
        namespace: namespace.clone(),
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
}
impl CurrentHeld {
    /// `held(nulls, maybe)`.
    pub fn held(&self, ast: &Ast, nulls: &UseSet, maybe: &UseSet) -> Checked<HashSet<LeafKey>> {
        let clause = where_answer(ast, &self.input_filter, nulls, maybe)?;
        Ok(clause.map_or_else(HashSet::new, |answer| _held(std::slice::from_ref(&*answer))))
    }
}

/// py: `_project/project_joined_aggregation.py:2686`
pub fn current_held(input_filter: &Arc<ProjectConcreteJoinedRowFilter>) -> CurrentHeld {
    CurrentHeld {
        input_filter: input_filter.clone(),
    }
}

/// py: `_project/project_joined_aggregation.py:2704`
///
/// Whether the fields of `held` that an input (`use_key`, as a read names it) holds to one
/// value each cover a key of its `properties`: then at most one of its rows is read. The
/// declared keys behind that key.
pub fn _held_key(
    properties: Option<&Arc<ProjectIROutputRelationalProperties>>,
    use_key: UseKey,
    held: &HashSet<LeafKey>,
) -> Option<Relied> {
    let positions: HashSet<i64> = held
        .iter()
        .filter(|(use_, _)| *use_ == use_key)
        .map(|(_, position)| *position)
        .collect();
    let properties = properties.filter(|_| !positions.is_empty())?;
    _holds_key(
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

/// One JOIN of an aggregate's region for the shared rule, with its left and right inputs
/// (grain, introduction).
pub struct _RegionJoin<'a> {
    pub left: (Arc<ProjectIRProvidedIntrinsicGrain>, IntroductionUse),
    pub right: (Arc<ProjectIRProvidedIntrinsicGrain>, IntroductionUse),
    pub join: RegionJoin<'a>,
}

/// The dependencies of [`join_rows::orphan_free_dependencies`] on the factors of the final
/// grain, those that `project_ir_joins._grain` leaves out.
pub fn resolved_orphan_free_dependencies(
    final_grain: &Arc<ProjectIRProvidedIntrinsicGrain>,
    joins: &[_RegionJoin<'_>],
    orphans: &RegionOrphans,
    unread: &mut dyn FnMut(&UseSet, &UseSet) -> Checked<bool>,
    grouped_holder: &mut dyn FnMut(UseKey) -> Checked<bool>,
    held: &mut dyn FnMut(&UseSet, &UseSet) -> Checked<HashSet<LeafKey>>,
) -> Checked<Vec<Arc<ProjectGrainDependencyFact>>> {
    // The side of each named input: the FROM input and every JOIN's own input.
    let mut sides: HashMap<UseKey, &(Arc<ProjectIRProvidedIntrinsicGrain>, IntroductionUse)> =
        joins
            .iter()
            .map(|item| (item.join.target, &item.right))
            .collect();
    if let Some(first) = joins.first()
        && first.join.left_inputs.len() == 1
        && let Some(input) = first.join.left_inputs.iter().next()
    {
        sides.insert(*input, &first.left);
    }
    // A side without a factor, such as an input of one row, gives no dependency.
    let factors = |side: JoinSide| -> Checked<Option<Vec<ProjectGrainFactorIdentity>>> {
        let side = match side {
            JoinSide::Left(position) => joins.get(position).map(|item| &item.left),
            JoinSide::Input(input) => sides.get(&input).copied(),
        };
        let Some(side) = side else {
            return Ok(None);
        };
        let factors = _localized_input_factors(&side.0, &side.1, final_grain)?;
        Ok((!factors.is_empty()).then_some(factors))
    };
    let factors = |side: JoinSide| orphans.factors(side, || factors(side));
    let rule: Vec<_> = joins.iter().map(|item| &item.join).collect();
    let key_matches = needs_key_matches(&rule);
    let mut dependencies = Vec::new();
    for item in join_rows::orphan_free_dependencies(
        &rule,
        &orphans.rows,
        unread,
        grouped_holder,
        held,
        key_matches,
    )?
    .dependencies
    {
        let Some(dependents) = factors(JoinSide::Input(item.dependent))? else {
            continue;
        };
        // One fact for each choice of an input for every key field.
        let mut choices: Vec<Vec<Vec<ProjectGrainFactorIdentity>>> = vec![Vec::new()];
        for any in &item.determinants {
            let mut sides = Vec::new();
            for side in any {
                sides.extend(factors(*side)?);
            }
            // shortcut: past 64 choices a further key field keeps its first input, raise it
            // when a real `on` equates each field of one key with several inputs.
            if choices.len() > 1 && choices.len() * sides.len() > 64 {
                sides.truncate(1);
            }
            choices = choices
                .iter()
                .flat_map(|chosen| {
                    sides
                        .iter()
                        .map(|side| chosen.iter().chain([side]).cloned().collect())
                })
                .collect();
        }
        for chosen in choices {
            let determinants = match &chosen[..] {
                [only] => only.clone(),
                several => _ordered_factors(&final_grain.active, &several.concat())?,
            };
            let fact = ProjectGrainDependencyFact {
                determinants,
                dependents: dependents.clone(),
                relied: item.relied.clone(),
            };
            fact.__post_init__();
            dependencies.push(Arc::new(fact));
        }
    }
    Ok(dependencies)
}

/// The keys that the equalities of one `on` match, as [`RegionJoin::key_matches`] holds them:
/// for each input, given with its properties, the inputs that each field of a key equals.
fn _key_matches(
    equalities: &[[(UseKey, i64); 2]],
    inputs: &[(UseKey, &Arc<ProjectIROutputRelationalProperties>)],
) -> Vec<KeyMatch> {
    let mut matches = Vec::new();
    for (input, properties) in inputs {
        for key in &properties.keys {
            let fields: Vec<Vec<UseKey>> = key
                .determinants
                .iter()
                .map(|class| {
                    let mut others = Vec::new();
                    for [left, right] in equalities {
                        for (own, other) in [(left, right), (right, left)] {
                            if own.0 == *input
                                && other.0 != *input
                                && class
                                    .members
                                    .iter()
                                    .any(|item| item.field_position == own.1)
                                && !others.contains(&other.0)
                            {
                                others.push(other.0);
                            }
                        }
                    }
                    others
                })
                .collect();
            if !fields.is_empty() && fields.iter().all(|others| !others.is_empty()) {
                matches.push(KeyMatch {
                    input: *input,
                    fields,
                    relied: key.relied.clone(),
                });
            }
        }
    }
    matches
}

/// py: `_project/project_joined_aggregation.py:2926`
///
/// The declared keys behind a key of an input that matched value classes cover, if one is.
pub fn _holds_key(
    properties: &Arc<ProjectIROutputRelationalProperties>,
    matched: &[Arc<ProjectIROutputValueClass>],
) -> Option<Relied> {
    least(&resolved_matching_keys(&properties.keys, matched))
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
) -> Checked<Option<SourceMatch>> {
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
    let mut pins = BTreeMap::new();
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
            if let Some(relied) = _holds_key(properties, &matched) {
                pins.insert(_use_key(&region.introduction(binding)?), relied);
            }
        }
    }
    let mut equalities = Vec::new();
    for equality in &condition.mandatory_equalities {
        let side = |field: &Arc<ProjectJoinConditionField>| {
            Ok((
                _use_key(&region.introduction(&field.binding)?),
                field.input_field.field_position(),
            ))
        };
        equalities.push([side(&equality.left)?, side(&equality.right)?]);
    }
    let inputs = condition
        .match_inputs
        .iter()
        .map(|(binding, properties)| Ok((_use_key(&region.introduction(binding)?), properties)))
        .collect::<Checked<Vec<_>>>()?;
    let key_matches = _key_matches(&equalities, &inputs);
    // Every independently proven prior input key remains an exact pin.
    for proof in &condition.key_matches {
        if !Arc::ptr_eq(&proof.binding, target_binding) {
            pins.entry(_use_key(&region.introduction(&proof.binding)?))
                .or_insert_with(|| proof.key.relied.clone());
        }
    }
    let target_output = condition.r#use.target_binding.output.clone();
    let target_key = _use_key(target);
    let left_count = join.left_input.fields.len();
    Ok(_RegionJoin {
        left,
        right,
        join: RegionJoin {
            kind: join.kind.value(),
            // An INNER or LEFT JOIN's own rows say it, but for a grouped right input and an asof
            // JOIN. The statement relies on an asof JOIN's key whatever reads it (role `asof`).
            forward_one: if matches!(join.kind, AuthoredJoinKind::Inner | AuthoredJoinKind::Left) {
                (current_grouped_key_match(join) || condition.latest_one(ast)).then(Relied::default)
            } else {
                _matched_key(condition, target_binding)
            },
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
            holds_one: Box::new(move |held: &HashSet<LeafKey>| {
                _held_key(target_output.as_ref(), target_key, held)
            }),
            key_matches,
        },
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
    own_dependencies(ast, aggregate, true)
}

/// [`orphan_free_dependencies`]; without `unmatched_only`, it leaves out that any input determines
/// the row of NULLs which a JOIN of [`unmatched_only_joins`] adds.
pub fn own_dependencies(
    ast: &Ast,
    aggregate: &ProjectJoinedAggregateOccurrence,
    unmatched_only: bool,
) -> Checked<Vec<Arc<ProjectGrainDependencyFact>>> {
    let input_filter = &aggregate.input_filter;
    match ast.get(aggregate.call).arguments.first() {
        Some(&argument) => value_dependencies(
            ast,
            input_filter,
            &input_filter.namespace,
            argument,
            unmatched_only,
        ),
        None => Ok(Vec::new()),
    }
}

/// What holds on the rows in which `value` is no NULL.
fn value_dependencies(
    ast: &Ast,
    input_filter: &Arc<ProjectConcreteJoinedRowFilter>,
    namespace: &Arc<ProjectJoinedScalarNamespace>,
    value: Expr,
    unmatched_only: bool,
) -> Checked<Vec<Arc<ProjectGrainDependencyFact>>> {
    let region = input_filter.joined_semantics.multifact_region();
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
                let clause = _group_by_clause(ast, &_definition(input_filter)?);
                groups.insert(_protection_members(&keys_of_every_set(ast, clause, &keys)))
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
    let mut unread = current_unread(input_filter, namespace, value);
    let held = current_held(input_filter);
    resolved_orphan_free_dependencies(
        &region.final_properties.relational.grain,
        &joins,
        &region.orphans,
        &mut |nulls, maybe| {
            Ok((unmatched_only || !nulls.is_empty()) && unread.unread(ast, nulls, maybe)?)
        },
        &mut grouped_holder,
        &mut |nulls, maybe| held.held(ast, nulls, maybe),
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
    let mut unread = current_unread(input_filter, &input_filter.namespace, arguments[0]);
    let maybe = null_extensible(&joins.iter().map(|item| &item.join).collect::<Vec<_>>())
        .pop()
        .ok_or_else(|| value_error("Missing final null-extension state."))?;
    let mut unmatched = BTreeSet::new();
    for (position, _RegionJoin { join, .. }) in joins.iter().enumerate() {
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
        index.with_facts(dependencies)?
    };
    let closure = grain_dependency_closure(&index, seed)?;
    let active: Mask = active
        .iter()
        .filter_map(|factor| usize::try_from(*index.positions.get(factor)?).ok())
        .collect();
    Ok(ProjectGrainFactorSet::selected(
        &closure.universe,
        closure.mask.and(&active),
    ))
}

/// py: `_project/project_joined_aggregation.py:3168`
///
/// An aggregate that a repeated row does not change reads the full JOIN grain, as `count()`
/// counts every JOIN row.
pub fn resolved_argument_factors(
    final_grain: &Arc<ProjectIRProvidedIntrinsicGrain>,
    function: &str,
    has_arguments: bool,
    dependencies: &[GrainRead],
) -> Checked<Vec<ProjectGrainFactorIdentity>> {
    if !has_arguments || !semantic_aggregates::counts_each_row(function) {
        return Ok(final_grain.active.clone());
    }
    value_factors(final_grain, dependencies)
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
    /// Whether it reads each stored row once by `total_order::once` alone. Its argument then has
    /// the grain of the JOIN rows.
    pub read_once: bool,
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
pyvalue::identity_eq!(ProjectJoinedAggregateGrainLinkage);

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
        let expected_argument = if self.read_once {
            self.final_grain.active.clone()
        } else {
            _argument_factors(
                ast,
                &self.aggregate,
                &self.multifact_region.evidence()?.grain_index,
                &self.group_protection_factors,
            )?
        };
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
    // An UNKNOWN grain has no contextual factors; only aggregates that read every row, those that
    // `total_order::once` alone proves, or a result that already has a group-key, aggregate or
    // output issue, reach here with one.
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
    let linkage = |aggregate: &Arc<ProjectJoinedAggregateOccurrence>, read_once: bool| {
        let argument_factors = if read_once {
            final_grain.active.clone()
        } else {
            _argument_factors(ast, aggregate, index, &protection_factors)?
        };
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
        let (risks, requirements) = _risks_and_requirements(!exposures.is_empty(), false, false);
        let linkage = ProjectJoinedAggregateGrainLinkage {
            aggregate: aggregate.clone(),
            multifact_region: region.clone(),
            read_once,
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
        Checked::Ok(Arc::new(linkage))
    };
    let mut linkages: Vec<_> = (aggregates.iter())
        .map(|aggregate| linkage(aggregate, false))
        .collect::<Checked<_>>()?;
    let refused = |linkage: &ProjectJoinedAggregateGrainLinkage| !linkage.requirements.is_empty();
    if linkages.iter().any(|linkage| refused(linkage)) {
        let once = calls_read_once(ast, input_filter, &mut input_filter.completion.reads());
        for (place, aggregate) in aggregates.iter().enumerate() {
            if refused(&linkages[place]) && once.get(&aggregate.call) == Some(&true) {
                linkages[place] = linkage(aggregate, true)?;
            }
        }
    }
    Ok(linkages)
}

/// Whether one of `aggregates` has its proof from `total_order::once`: its linkage says so, or,
/// where the JOIN rows have an UNKNOWN grain and none has a linkage, it does not read every row.
fn _reads_once(
    ast: &Ast,
    aggregates: &[Arc<ProjectJoinedAggregateOccurrence>],
    linkages: &[Arc<ProjectJoinedAggregateGrainLinkage>],
) -> Checked<bool> {
    if linkages.len() == aggregates.len() {
        return Ok(linkages.iter().any(|linkage| linkage.read_once));
    }
    for aggregate in aggregates {
        if !reads_every_row(ast, aggregate)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Whether each aggregate over the JOIN rows of `input_filter` that a repeated row changes reads
/// each stored row once, by `total_order::once`. One of a measure counts as such, and one that takes no
/// JOIN rows: where it does not, it has a plan of its own (`ProjectReads::apart`), and no SQL of this
/// query.
#[must_use]
pub fn calls_read_once(
    ast: &Ast,
    input_filter: &ProjectConcreteJoinedRowFilter,
    reads: &mut ProjectReads,
) -> HashMap<Id<CallExpr>, bool> {
    let reader = Reader::Joined(input_filter);
    let completion = &input_filter.completion;
    let measures = model_reads(completion, &input_filter.entry.owner);
    let owner = occ_def_raw(&input_filter.entry.owner.definition);
    let answers = reads.answers(ast, completion, reader, &|_| true, &|_, _| None);
    (answers.into_iter())
        .filter_map(|(site, answer)| match site {
            Expr::CallExpr(call) => {
                let once = answer.is_ok() || reads.waits(ast, owner, &measures, site);
                Some((call, once))
            }
            _ => None,
        })
        .chain((measures.joinless_below(ast, owner).into_iter()).map(|call| (call, true)))
        .collect()
}

/// Whether `aggregates`, over JOIN rows of which some have no factor that names them, read each
/// stored row once as `calls` says.
#[must_use]
pub fn unnamed_rows_read_once(
    ast: &Ast,
    aggregates: &[Arc<ProjectJoinedAggregateOccurrence>],
    calls: &HashMap<Id<CallExpr>, bool>,
) -> bool {
    (aggregates.iter().map(|aggregate| aggregate.call)).all(|call| {
        calls
            .get(&call)
            .copied()
            .unwrap_or_else(|| !once::is_asked(ast, call))
    })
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
pyvalue::identity_eq!(ProjectJoinedAggregatePairLinkage);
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
fn _build_pair_linkage(
    linkages: &[Arc<ProjectJoinedAggregateGrainLinkage>],
    pairs: &mut GrainPairs,
    left_position: usize,
    right_position: usize,
) -> Checked<Arc<ProjectJoinedAggregatePairLinkage>> {
    let (left, right) = (&linkages[left_position], &linkages[right_position]);
    if !Arc::ptr_eq(&right.multifact_region, &left.multifact_region) {
        return Err(value_error(
            "Aggregate pair requires one exact multi-fact region.",
        ));
    }
    let comparison = pairs.comparison(
        (left_position, &left.contextual_grain),
        (right_position, &right.contextual_grain),
    )?;
    let common = pairs.common(left_position, right_position)?;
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
    let Some(first) = linkages.first() else {
        return Ok(Vec::new());
    };
    let evidence = first.multifact_region.evidence()?;
    let mut pairs = GrainPairs::new(
        &evidence.grain_index,
        &evidence.actual_candidates,
        linkages.iter().map(|linkage| &linkage.contextual_grain),
    )?;
    (0..linkages.len())
        .flat_map(|left| ((left + 1)..linkages.len()).map(move |right| (left, right)))
        .map(|(left, right)| _build_pair_linkage(linkages, &mut pairs, left, right))
        .collect()
}

mod satisfying;
use satisfying::_derived_relation;
pub use satisfying::{
    _SATISFYING_RETENTION_EFFECTS, _SatisfyingScope, _authored_unsupported_output_names,
    _build_satisfying_analysis, _infer_satisfying_predicate, _infer_satisfying_value,
    _matching_aggregate_reference, ProjectJoinedSatisfyingAggregateReference,
    ProjectJoinedSatisfyingAnalysis, ProjectJoinedSatisfyingOutputReference,
    ProjectJoinedSatisfyingReference, ProjectJoinedSatisfyingStatus,
};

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
    // Without factors for every row no aggregate has a linkage (`calls_read_once`).
    let linked = if final_grain.state == ProjectGrainBasisState::Unknown {
        &[]
    } else {
        aggregates
    };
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
        || grain_linkages.len() != linked.len()
        || grain_linkages
            .iter()
            .zip(linked)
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
        let members = _protection_members(&keys_of_every_set(ast, clause, group_keys));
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
pyvalue::identity_eq!(ProjectJoinedPostAggregateNamespace);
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
    /// Whether `total_order::once` proves an aggregate of the stage, and the factors do not.
    pub read_once: bool,
    pub pair_linkages: Vec<Arc<ProjectJoinedAggregatePairLinkage>>,
    pub satisfying: Option<Arc<ProjectJoinedSatisfyingAnalysis>>,
    pub post_aggregate: Arc<ProjectJoinedPostAggregateNamespace>,
    pub diagnostics: Vec<Arc<Diagnostic>>,
}
pyvalue::identity_eq!(ProjectConcreteJoinedAggregation);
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
            || self.read_once != _reads_once(ast, &self.aggregates, &self.grain_linkages)?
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

crate::project_str_enum! {
    /// py: `_project/project_joined_aggregation.py:4451`
    ProjectJoinedAggregationNonConcreteReason {
        /// `UPSTREAM_FILTER_NON_CONCRETE`
        UpstreamFilterNonConcrete = "upstream_filter_non_concrete",
        /// `GROUP_KEY_NON_CONCRETE`
        GroupKeyNonConcrete = "group_key_non_concrete",
        /// `AGGREGATE_NON_CONCRETE`
        AggregateNonConcrete = "aggregate_non_concrete",
        /// `SELECTED_OUTPUT_NON_CONCRETE`
        SelectedOutputNonConcrete = "selected_output_non_concrete",
        /// `INTRINSIC_GRAIN_NON_CONCRETE`
        IntrinsicGrainNonConcrete = "intrinsic_grain_non_concrete",
        /// `AGGREGATE_ALGEBRA_REQUIRED`
        AggregateAlgebraRequired = "aggregate_algebra_required",
        /// `SATISFYING_NON_CONCRETE`
        SatisfyingNonConcrete = "satisfying_non_concrete",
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
pyvalue::identity_eq!(ProjectNonConcreteJoinedAggregation);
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
    pub fn __post_init__(&self, ast: &Ast) -> Result<(), pyvalue::PyError> {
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
                || self
                    .aggregate_results
                    .iter()
                    .map(|result| match result {
                        ProjectJoinedAggregateResult::ProjectJoinedAggregateOccurrence(item) => {
                            reads_every_row(ast, item)
                        }
                        ProjectJoinedAggregateResult::ProjectJoinedAggregateIssue(_) => Ok(true),
                    })
                    .collect::<Checked<Vec<_>>>()?
                    .into_iter()
                    .all(|every| every)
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
    // A `let` stands before each clause that is read here.
    ordered.sort_by_key(|item| item.code != "PIE-S2329");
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
    let terminal = |ast: &Ast, terminal: ProjectNonConcreteJoinedAggregation| {
        terminal.__post_init__(ast)?;
        Ok(ProjectJoinedAggregationResult::ProjectNonConcreteJoinedAggregation(Arc::new(terminal)))
    };
    if !filter_set.results.contains(input_filter) {
        return Err(value_error(
            "Joined aggregation requires exact Slice-8 membership.",
        ));
    }
    let input_filter = match input_filter {
        ProjectJoinedRowFilterResult::ProjectNonConcreteJoinedRowFilter(_) => {
            return terminal(
                ast,
                ProjectNonConcreteJoinedAggregation::empty(
                    filter_set,
                    input_filter.clone(),
                    Reason::UpstreamFilterNonConcrete,
                    None,
                ),
            );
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
        let clause = _group_by_clause(ast, &definition);
        _build_group_protections(input_filter, &keys_of_every_set(ast, clause, &group_keys))?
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
        let mut every_row = true;
        for aggregate in &aggregates {
            every_row &= reads_every_row(ast, aggregate)?;
        }
        let once = |ast: &Ast| {
            let calls = calls_read_once(ast, input_filter, &mut input_filter.completion.reads());
            unnamed_rows_read_once(ast, &aggregates, &calls)
        };
        if final_grain.state == ProjectGrainBasisState::Unknown && !every_row && !once(ast) {
            return terminal(
                ast,
                ProjectNonConcreteJoinedAggregation {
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
                },
            );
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
        return terminal(
            ast,
            ProjectNonConcreteJoinedAggregation {
                group_key_results,
                aggregate_results,
                stage_outputs,
                selected_output_issues,
                group_protections,
                grain_linkages,
                pair_linkages,
                satisfying,
                diagnostics,
                ..ProjectNonConcreteJoinedAggregation::empty(
                    filter_set,
                    retained,
                    reason,
                    Some(mode),
                )
            },
        );
    }
    let post_aggregate = Arc::new(ProjectJoinedPostAggregateNamespace::new(
        input_filter.clone(),
        mode,
        stage_outputs.clone(),
    )?);
    let read_once = _reads_once(ast, &aggregates, &grain_linkages)?;
    let concrete = ProjectConcreteJoinedAggregation {
        filter_set: filter_set.clone(),
        input_filter: input_filter.clone(),
        mode,
        group_keys,
        aggregates,
        stage_outputs,
        group_protections,
        grain_linkages,
        read_once,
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
pyvalue::identity_eq!(ProjectJoinedAggregationSet);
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

mod compiled;
pub use compiled::{
    _CompiledSourceMatch, _compiled_non_null_classes, _compiled_predicate_source_match,
    _compiled_protection_inputs, _never_all, CompiledAggregateEvidence,
    CompiledAggregateFieldDependency, CompiledAggregateGrainLinkage, CompiledAggregateOccurrence,
    CompiledAggregatePairLinkage, CompiledAggregateRisk, CompiledFieldDependencyParts,
    CompiledGroupProtection, CompiledPairValues, CompiledProtectionGroup,
    build_compiled_aggregate_evidence, compiled_field_dependencies,
    compiled_orphan_free_dependencies, compiled_own_evidence, verify_compiled_aggregate_evidence,
};

#[cfg(test)]
mod tests {
    use pietto_semantic::semantic::join_rows::_bound;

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
