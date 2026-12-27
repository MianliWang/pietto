//! Mirror of `pietto._project.project_joined_qualify` (`src/pietto/_project/project_joined_qualify.py`, 1015 lines; Pietto 191f0eed).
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

use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{Ast, Expr, Id, NameExpr, NodeKind, QualifyClause, SelectItem};
use pietto_diag::errors::{Diagnostic, Severity, SourceLocation};
use pietto_semantic::semantic::aggregates::{
    child_expressions, contains_semantic_aggregate, invalid_context_diagnostic,
};
use pietto_semantic::semantic::expressions::infer_row_expression;
use pietto_semantic::semantic::group_by::no_key_hint;
use pietto_semantic::semantic::inline_functions::_tree_nodes;
use pietto_semantic::semantic::model::{RowSchema, ValueType, ValueTypeKind};
use pietto_semantic::semantic::predicate_checks as semantic_predicates;

use crate::_project::module_semantic_fact_preservation::{
    ProjectModuleCandidateBucketStatus, with_nested_references,
};
use crate::_project::project_joined_aggregation::{
    ProjectJoinedAggregationMode, ProjectJoinedAggregationResult, build_project_joined_aggregations,
};
use crate::_project::project_joined_row_filter::{
    _SQL_ROW_RETENTION_EFFECTS, ProjectJoinedRowFilterResult, ProjectJoinedRowRetentionEffect,
};
use crate::_project::project_joined_windows::{
    ProjectConcreteJoinedWindowStage, ProjectConcreteWindowComputation,
    ProjectHiddenWindowComputationResult, ProjectJoinedWindowStageResult,
    ProjectJoinedWindowStageSet, WindowReferenceCandidate,
    analyze_hidden_project_window_computation, build_project_joined_window_stages,
    window_reference_bucket,
};
use crate::_project::query_parameters::parameter_ordinals;
use crate::_project::row_expression_type_facts::{
    is_nested_relation_field, nested_reference_diagnostic,
};
use crate::py::{
    DefinitionOrValuesRelationDefEtcab6652, NameExprOrDottedNameExpr, TableDefOrQueryDef,
};

fn leaf_expr(leaf: &NameExprOrDottedNameExpr) -> Expr {
    match *leaf {
        NameExprOrDottedNameExpr::NameExpr(id) => id.into(),
        NameExprOrDottedNameExpr::DottedNameExpr(id) => id.into(),
    }
}

fn qualify_clause_of(ast: &Ast, definition: &TableDefOrQueryDef) -> Option<Id<QualifyClause>> {
    match *definition {
        TableDefOrQueryDef::TableDef(id) => ast.get(id).qualify_clause,
        TableDefOrQueryDef::QueryDef(id) => ast.get(id).qualify_clause,
    }
}

fn location(span: &pietto_ast::ast_nodes::Span) -> Arc<SourceLocation> {
    Arc::new(SourceLocation::new(
        span.path.as_deref().cloned(),
        span.line.into(),
        span.column.into(),
        Some(span.end_line.into()),
        Some(span.end_column.into()),
    ))
}

/// `effects is _SQL_ROW_RETENTION_EFFECTS` (the one shared tuple).
pub(crate) fn is_sql_row_retention(effects: &[Arc<ProjectJoinedRowRetentionEffect>]) -> bool {
    effects.len() == _SQL_ROW_RETENTION_EFFECTS.len()
        && effects
            .iter()
            .zip(_SQL_ROW_RETENTION_EFFECTS.iter())
            .all(|(a, b)| Arc::ptr_eq(a, b))
}

fn same_type(left: Option<&Arc<ValueType>>, right: &Arc<ValueType>) -> bool {
    left.is_some_and(|left| Arc::ptr_eq(left, right))
}

fn is_known_bool(value_type: &ValueType) -> bool {
    value_type.kind == ValueTypeKind::Known && value_type.resolved_type.name == "Bool"
}

/// py: `_project/project_joined_qualify.py:66`
pub fn _definition(
    stage: &crate::_project::project_joined_windows::ProjectJoinedWindowStageResult,
) -> crate::py::TableDefOrQueryDef {
    match &_owner(stage).definition {
        DefinitionOrValuesRelationDefEtcab6652::Definition(
            pietto_ast::ast_nodes::Definition::TableDef(id),
        ) => TableDefOrQueryDef::TableDef(*id),
        DefinitionOrValuesRelationDefEtcab6652::Definition(
            pietto_ast::ast_nodes::Definition::QueryDef(id),
        ) => TableDefOrQueryDef::QueryDef(*id),
        _ => panic!("TypeError: Joined QUALIFY requires a table or query owner."),
    }
}

fn _owner(
    stage: &crate::_project::project_joined_windows::ProjectJoinedWindowStageResult,
) -> Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence> {
    let entry = match stage {
        ProjectJoinedWindowStageResult::ProjectConcreteJoinedWindowStage(stage) => {
            Arc::clone(&stage.input_aggregation.input_filter.entry)
        }
        ProjectJoinedWindowStageResult::ProjectNonConcreteJoinedWindowStage(stage) => {
            match &stage.input_aggregation {
                ProjectJoinedAggregationResult::ProjectConcreteJoinedAggregation(aggregation) => {
                    Arc::clone(&aggregation.input_filter.entry)
                }
                ProjectJoinedAggregationResult::ProjectNonConcreteJoinedAggregation(
                    aggregation,
                ) => match &aggregation.input_filter {
                    ProjectJoinedRowFilterResult::ProjectConcreteJoinedRowFilter(filter) => {
                        Arc::clone(&filter.entry)
                    }
                    ProjectJoinedRowFilterResult::ProjectNonConcreteJoinedRowFilter(filter) => {
                        Arc::clone(&filter.entry)
                    }
                },
            }
        }
    };
    entry.owner.clone()
}

fn concrete_stage(stage: &Arc<ProjectConcreteJoinedWindowStage>) -> ProjectJoinedWindowStageResult {
    ProjectJoinedWindowStageResult::ProjectConcreteJoinedWindowStage(Arc::clone(stage))
}

/// py: `_project/project_joined_qualify.py:75`
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectQualifyReferenceCandidate {
    ProjectJoinedWindowInputBinding(
        std::sync::Arc<crate::_project::project_joined_windows::ProjectJoinedWindowInputBinding>,
    ),
    ProjectSelectedWindowResultBinding(
        std::sync::Arc<crate::_project::project_joined_windows::ProjectSelectedWindowResultBinding>,
    ),
    /// A computed SELECT output, which has no value before the projection.
    SelectItem(Id<SelectItem>),
    /// A computed LET of the rows, which a window beside a JOIN does not read.
    ProjectJoinedLetValue(
        std::sync::Arc<crate::_project::project_scalar_namespaces::ProjectJoinedLetValue>,
    ),
}
impl WindowReferenceCandidate for ProjectQualifyReferenceCandidate {
    fn computed_group_key_output(&self) -> bool {
        match self {
            Self::ProjectJoinedWindowInputBinding(binding) => binding.computed_group_key_output(),
            Self::ProjectSelectedWindowResultBinding(_) | Self::ProjectJoinedLetValue(_) => false,
            Self::SelectItem(_) => true,
        }
    }
}

/// Add to `candidates`, the values that `key` names already, the SELECT outputs of an ungrouped
/// relation that it names: the input that a plain one reads through `inputs`, or the `computed`
/// one. An output of the input that `key` reads itself, also through `let` names, adds nothing. A
/// window result, and an output of a grouped relation, which its windows already read, have their
/// own candidates.
pub(crate) fn add_row_outputs<C: PartialEq>(
    ast: &Ast,
    definition: &TableDefOrQueryDef,
    key: Id<NameExpr>,
    inputs: impl Fn(&NameExprOrDottedNameExpr) -> Vec<C>,
    computed: impl Fn(Id<SelectItem>) -> C,
    candidates: &mut Vec<C>,
) {
    if crate::_project::project_joined_aggregation::_mode(ast, definition)
        != crate::_project::project_joined_aggregation::ProjectJoinedAggregationMode::Absent
    {
        return;
    }
    let (items, lets) = match *definition {
        TableDefOrQueryDef::TableDef(id) => {
            let relation = ast.get(id);
            (&relation.select_items, &relation.let_clause)
        }
        TableDefOrQueryDef::QueryDef(id) => {
            let relation = ast.get(id);
            (&relation.select_items, &relation.let_clause)
        }
    };
    let plain = |expression| match expression {
        Expr::NameExpr(id) => Some(NameExprOrDottedNameExpr::NameExpr(id)),
        Expr::DottedNameExpr(id) => Some(NameExprOrDottedNameExpr::DottedNameExpr(id)),
        _ => None,
    };
    let input = |mut leaf: NameExprOrDottedNameExpr| {
        let mut unread: Vec<_> = (lets.iter()).flat_map(|c| &ast.get(*c).bindings).collect();
        while let NameExprOrDottedNameExpr::NameExpr(id) = leaf
            && let Some(at) = (unread.iter()).position(|b| ast.get(**b).name == ast.get(id).name)
            && let Some(value) = plain(ast.get(*unread.swap_remove(at)).expression)
        {
            leaf = value;
        }
        inputs(&leaf)
    };
    let name = &ast.get(key).name;
    let read = input(NameExprOrDottedNameExpr::NameExpr(key));
    for &item in items {
        if crate::_project::model::_projection_output_name(ast, item).as_ref() != Some(name) {
            continue;
        }
        let expression = ast.get(item).expression;
        let added = match plain(expression) {
            Some(leaf) if input(leaf.clone()) == read => continue,
            Some(leaf) => inputs(&leaf),
            None if matches!(expression, Expr::WindowExpr(_)) => continue,
            None => vec![computed(item)],
        };
        for candidate in added {
            if !candidates.contains(&candidate) {
                candidates.push(candidate);
            }
        }
    }
}

/// py: `_project/project_joined_qualify.py:80`
pub fn _reference_candidates(
    ast: &Ast,
    stage: &std::sync::Arc<
        crate::_project::project_joined_windows::ProjectConcreteJoinedWindowStage,
    >,
    expression: &crate::py::NameExprOrDottedNameExpr,
) -> Vec<crate::_project::project_joined_qualify::ProjectQualifyReferenceCandidate> {
    let pre_window = &stage.post_window.pre_window;
    let aggregation = &pre_window.aggregation;
    let inputs = |leaf: &NameExprOrDottedNameExpr| {
        let mut found: Vec<_> = (pre_window.candidates(ast, leaf).into_iter())
            .map(ProjectQualifyReferenceCandidate::ProjectJoinedWindowInputBinding)
            .collect();
        if let NameExprOrDottedNameExpr::NameExpr(id) = *leaf
            && aggregation.mode == ProjectJoinedAggregationMode::Absent
        {
            let name = &ast.get(id).name;
            let lets = &aggregation.input_filter.namespace.let_values;
            let computed = lets.iter().filter(|value| {
                ast.get(value.occurrence.binding).name == *name
                    && !(pre_window.bindings.iter())
                        .filter_map(|binding| binding.let_value.as_ref())
                        .any(|field| Arc::ptr_eq(field, value))
            });
            found.extend(
                computed
                    .cloned()
                    .map(ProjectQualifyReferenceCandidate::ProjectJoinedLetValue),
            );
        }
        found
    };
    let mut candidates = inputs(expression);
    if let NameExprOrDottedNameExpr::NameExpr(id) = *expression {
        candidates.extend(
            stage
                .post_window
                .selected_candidates(&ast.get(id).name)
                .into_iter()
                .map(ProjectQualifyReferenceCandidate::ProjectSelectedWindowResultBinding),
        );
        add_row_outputs(
            ast,
            &_definition(&concrete_stage(stage)),
            id,
            inputs,
            ProjectQualifyReferenceCandidate::SelectItem,
            &mut candidates,
        );
    }
    candidates
}

/// py: `_project/project_joined_qualify.py:93` — one outer QUALIFY reference with its complete
/// cross-domain bucket.
pub struct ProjectQualifyReferenceResolution {
    pub stage:
        std::sync::Arc<crate::_project::project_joined_windows::ProjectConcreteJoinedWindowStage>,
    pub expression: crate::py::NameExprOrDottedNameExpr,
    pub candidates: Vec<crate::_project::project_joined_qualify::ProjectQualifyReferenceCandidate>,
    pub status:
        crate::_project::module_semantic_fact_preservation::ProjectModuleCandidateBucketStatus,
    pub target: Option<crate::_project::project_joined_qualify::ProjectQualifyReferenceCandidate>,
}
impl PartialEq for ProjectQualifyReferenceResolution {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectQualifyReferenceResolution {}
impl std::hash::Hash for ProjectQualifyReferenceResolution {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectQualifyReferenceResolution {
    /// py: line 93 (the `__post_init__` of line 110 sets `status` and `target`)
    pub fn new(
        ast: &Ast,
        stage: &Arc<ProjectConcreteJoinedWindowStage>,
        expression: NameExprOrDottedNameExpr,
        candidates: Vec<ProjectQualifyReferenceCandidate>,
    ) -> Arc<Self> {
        assert!(
            candidates == _reference_candidates(ast, stage, &expression),
            "ValueError: QUALIFY candidates must be complete and ordered."
        );
        let (status, target) = window_reference_bucket(&candidates);
        Arc::new(Self {
            stage: Arc::clone(stage),
            expression,
            candidates,
            status,
            target,
        })
    }
}

/// py: `_project/project_joined_qualify.py:131`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum _QualifyOperand {
    NameExpr(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::NameExpr>),
    DottedNameExpr(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::DottedNameExpr>),
    WindowExpr(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::WindowExpr>),
}

/// py: `_project/project_joined_qualify.py:134` — outer references and atomic hidden windows in
/// source order.
pub fn _qualify_operands(
    ast: &pietto_ast::ast_nodes::Ast,
    expression: pietto_ast::ast_nodes::Expr,
) -> Vec<crate::_project::project_joined_qualify::_QualifyOperand> {
    match expression {
        Expr::NameExpr(id) => vec![_QualifyOperand::NameExpr(id)],
        Expr::DottedNameExpr(id) => vec![_QualifyOperand::DottedNameExpr(id)],
        Expr::WindowExpr(id) => vec![_QualifyOperand::WindowExpr(id)],
        _ => child_expressions(ast, expression)
            .into_iter()
            .flat_map(|child| _qualify_operands(ast, child))
            .collect(),
    }
}

/// py: `_project/project_joined_qualify.py:146`
pub fn _reference_diagnostic(
    ast: &Ast,
    resolution: &std::sync::Arc<
        crate::_project::project_joined_qualify::ProjectQualifyReferenceResolution,
    >,
) -> std::sync::Arc<pietto_diag::errors::Diagnostic> {
    let owner = &(resolution.stage.input_aggregation.input_filter.entry).owner;
    _qualify_reference_diagnostic(ast, owner, &resolution.expression, resolution.status)
}

/// py: `_project/project_joined_qualify.py:155` — the shared exact 0/1/N QUALIFY reference
/// diagnostic.
pub fn _qualify_reference_diagnostic(
    ast: &Ast,
    owner: &std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
    expression: &crate::py::NameExprOrDottedNameExpr,
    status: crate::_project::module_semantic_fact_preservation::ProjectModuleCandidateBucketStatus,
) -> std::sync::Arc<pietto_diag::errors::Diagnostic> {
    use ProjectModuleCandidateBucketStatus as Status;
    assert!(
        matches!(status, Status::Absent | Status::Ambiguous | Status::Blocked),
        "ValueError: QUALIFY diagnostics require one blocking reference."
    );
    let (name, span) = match *expression {
        NameExprOrDottedNameExpr::NameExpr(id) => (ast.get(id).name.clone(), &ast.get(id).span),
        NameExprOrDottedNameExpr::DottedNameExpr(id) => {
            (ast.get(id).parts.join("."), &ast.get(id).span)
        }
    };
    let definition = crate::_project::project_relationship_uses::_derived_definition(owner);
    let (relation, lets, items, filter) = match definition {
        TableDefOrQueryDef::TableDef(id) => {
            let body = ast.get(id);
            (
                id.raw(),
                body.let_clause,
                &body.select_items,
                body.where_clause,
            )
        }
        TableDefOrQueryDef::QueryDef(id) => {
            let body = ast.get(id);
            (
                id.raw(),
                body.let_clause,
                &body.select_items,
                body.where_clause,
            )
        }
    };
    let is_let = |name: &str| {
        lets.is_some_and(|id| {
            (ast.get(id).bindings.iter()).any(|binding| ast.get(*binding).name == name)
        })
    };
    // Also an output that only names a `let`.
    let output = items.iter().map(|item| ast.get(*item)).find(|item| {
        item.alias.as_ref() == Some(&name)
            && matches!(item.expression, Expr::NameExpr(id) if is_let(&ast.get(id).name))
    });
    // A blocked computed determinant keeps its former unknown-name refusal.
    let adjective = if status == Status::Ambiguous {
        "Ambiguous"
    } else {
        "Unknown"
    };
    let way = if status == Status::Ambiguous {
        "; write the input before a field, or give the output a name that no field has".to_owned()
    } else if is_let(&name) || output.is_some() {
        match crate::_project::project_joined_aggregation::_mode(ast, &definition) {
            ProjectJoinedAggregationMode::Grouped => format!("; {}", no_key_hint(&name)),
            // No window stands beside its one row.
            ProjectJoinedAggregationMode::Global => String::new(),
            ProjectJoinedAggregationMode::Absent => {
                // A `let` block reads a header parameter, which no other relation does, but
                // stands in no query with an `any(...)`.
                let nodes = _tree_nodes(ast, relation);
                let tests = nodes
                    .iter()
                    .any(|node| ast.kind(*node) == NodeKind::AnyExpr);
                let reads = |root| match definition {
                    TableDefOrQueryDef::QueryDef(id) => {
                        !parameter_ordinals(ast, id, root).is_empty()
                    }
                    TableDefOrQueryDef::TableDef(_) => false,
                };
                let windows = nodes.into_iter().filter(|node| {
                    matches!(
                        ast.kind(*node),
                        NodeKind::WindowExpr | NodeKind::NamedWindowDeclaration
                    )
                });
                // An earlier query cannot hold windows over a parameter, or a `where` before them.
                let held = tests && windows.chain(filter.map(|id| id.raw())).any(reads);
                let value = output.map_or(leaf_expr(expression), |item| item.expression);
                if held {
                    let way = "; select the value of this `let` in an earlier query, and read its \
                               column";
                    if reads(value.raw()) {
                        String::new()
                    } else {
                        way.to_owned()
                    }
                } else {
                    let place = if tests {
                        "an earlier query"
                    } else {
                        "a `let` block"
                    };
                    format!(
                        "; select the windows in {place}, and write this test in the `where` of \
                         the query that reads it"
                    )
                }
            }
        }
    } else {
        String::new()
    };
    Arc::new(Diagnostic::new(
        "PIE-S2332",
        Severity::Error,
        format!("{adjective} QUALIFY reference: {name}{way}"),
        location(span),
        None,
    ))
}

/// py: `_project/project_joined_qualify.py:193`
pub fn _window_required_diagnostic(
    ast: &pietto_ast::ast_nodes::Ast,
    clause: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::QualifyClause>,
) -> std::sync::Arc<pietto_diag::errors::Diagnostic> {
    Arc::new(Diagnostic::new(
        "PIE-S2331",
        Severity::Error,
        "QUALIFY requires at least one selected or predicate window computation",
        location(&ast.get(clause).span),
        None,
    ))
}

/// py: `_project/project_joined_qualify.py:211`
pub fn _candidate_value_type(
    candidate: &crate::_project::project_joined_qualify::ProjectQualifyReferenceCandidate,
) -> std::sync::Arc<pietto_semantic::semantic::model::ValueType> {
    match candidate {
        ProjectQualifyReferenceCandidate::ProjectJoinedWindowInputBinding(binding) => {
            Arc::clone(&binding.value_type)
        }
        ProjectQualifyReferenceCandidate::ProjectSelectedWindowResultBinding(binding) => {
            Arc::clone(&binding.value_type)
        }
        ProjectQualifyReferenceCandidate::SelectItem(_) => {
            panic!("AssertionError: A computed output is no QUALIFY target.")
        }
        ProjectQualifyReferenceCandidate::ProjectJoinedLetValue(value) => {
            Arc::clone(&value.value_type)
        }
    }
}

/// py: `_project/project_joined_qualify.py:219`
pub fn _hidden_value_type(
    computation: &std::sync::Arc<
        crate::_project::project_joined_windows::ProjectConcreteWindowComputation,
    >,
) -> std::sync::Arc<pietto_semantic::semantic::model::ValueType> {
    computation
        .analysis
        .result()
        .value_type
        .clone()
        .expect("ValueError: Concrete hidden window requires one result value type.")
}

/// py: `_project/project_joined_qualify.py:226`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum _ProjectQualifyPredicateNonConcreteReason {
    /// `WINDOW_COMPUTATION_REQUIRED`
    WindowComputationRequired,
    /// `HIDDEN_WINDOW_NON_CONCRETE`
    HiddenWindowNonConcrete,
    /// `REFERENCE_NON_CONCRETE`
    ReferenceNonConcrete,
    /// `SCALAR_KERNEL_NON_CONCRETE`
    ScalarKernelNonConcrete,
    /// `KNOWN_NON_BOOL_PREDICATE`
    KnownNonBoolPredicate,
}
impl _ProjectQualifyPredicateNonConcreteReason {
    pub const ALL: &'static [Self] = &[
        Self::WindowComputationRequired,
        Self::HiddenWindowNonConcrete,
        Self::ReferenceNonConcrete,
        Self::ScalarKernelNonConcrete,
        Self::KnownNonBoolPredicate,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::WindowComputationRequired => "window_computation_required",
            Self::HiddenWindowNonConcrete => "hidden_window_non_concrete",
            Self::ReferenceNonConcrete => "reference_non_concrete",
            Self::ScalarKernelNonConcrete => "scalar_kernel_non_concrete",
            Self::KnownNonBoolPredicate => "known_non_bool_predicate",
        }
    }
}
impl PartialOrd for _ProjectQualifyPredicateNonConcreteReason {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for _ProjectQualifyPredicateNonConcreteReason {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_joined_qualify.py:237` — one scope-neutral QUALIFY predicate result
/// from exact supplied seeds.
#[derive(Debug)]
pub struct _ProjectQualifyPredicateAnalysis {
    pub clause: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::QualifyClause>,
    pub reason:
        Option<crate::_project::project_joined_qualify::_ProjectQualifyPredicateNonConcreteReason>,
    pub kernel_value_type: Option<std::sync::Arc<pietto_semantic::semantic::model::ValueType>>,
    pub value_types: indexmap::IndexMap<
        pietto_ast::ast_nodes::Expr,
        std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
    >,
    pub diagnostics: Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>>,
    pub retention_effects: Vec<
        std::sync::Arc<crate::_project::project_joined_row_filter::ProjectJoinedRowRetentionEffect>,
    >,
}
impl PartialEq for _ProjectQualifyPredicateAnalysis {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for _ProjectQualifyPredicateAnalysis {}
impl std::hash::Hash for _ProjectQualifyPredicateAnalysis {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl _ProjectQualifyPredicateAnalysis {
    /// py: line 237 (with the `__post_init__` checks of line 252)
    pub fn new(
        clause: Id<QualifyClause>,
        reason: Option<_ProjectQualifyPredicateNonConcreteReason>,
        kernel_value_type: Option<Arc<ValueType>>,
        value_types: IndexMap<Expr, Arc<ValueType>>,
        diagnostics: Vec<Arc<Diagnostic>>,
        retention_effects: Vec<Arc<ProjectJoinedRowRetentionEffect>>,
    ) -> Arc<Self> {
        match reason {
            None => assert!(
                kernel_value_type.is_some() && is_sql_row_retention(&retention_effects),
                "ValueError: Concrete QUALIFY predicate requires exact authority."
            ),
            Some(_) => assert!(
                retention_effects.is_empty(),
                "ValueError: Non-concrete QUALIFY predicate cannot retain rows."
            ),
        }
        Arc::new(Self {
            clause,
            reason,
            kernel_value_type,
            value_types,
            diagnostics,
            retention_effects,
        })
    }
}

/// py: `_project/project_joined_qualify.py:285` — consume scope-owned seeds through the one
/// shared QUALIFY predicate kernel.
pub fn _analyze_qualify_predicate(
    ast: &pietto_ast::ast_nodes::Ast,
    clause: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::QualifyClause>,
    has_window: bool,
    hidden_blocked: bool,
    reference_blocked: bool,
    value_types: &indexmap::IndexMap<
        pietto_ast::ast_nodes::Expr,
        std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
    >,
    diagnostics: &[std::sync::Arc<pietto_diag::errors::Diagnostic>],
) -> std::sync::Arc<crate::_project::project_joined_qualify::_ProjectQualifyPredicateAnalysis> {
    use _ProjectQualifyPredicateNonConcreteReason as R;
    let analysis = _ProjectQualifyPredicateAnalysis::new;
    if !has_window {
        let mut retained = vec![_window_required_diagnostic(ast, clause)];
        retained.extend_from_slice(diagnostics);
        return analysis(
            clause,
            Some(R::WindowComputationRequired),
            None,
            IndexMap::new(),
            retained,
            Vec::new(),
        );
    }
    if hidden_blocked || reference_blocked {
        let reason = if hidden_blocked {
            R::HiddenWindowNonConcrete
        } else {
            R::ReferenceNonConcrete
        };
        return analysis(
            clause,
            Some(reason),
            None,
            IndexMap::new(),
            diagnostics.to_vec(),
            Vec::new(),
        );
    }

    let expression = ast.get(clause).expression;
    let mut inferred_types = value_types.clone();
    let mut retained_diagnostics = diagnostics.to_vec();
    if contains_semantic_aggregate(ast, expression) {
        retained_diagnostics.push(invalid_context_diagnostic(
            ast,
            expression,
            "qualify clause",
        ));
    }
    let empty_row = Arc::new(RowSchema {
        fields: IndexMap::new(),
        is_unknown: false,
        joined: false,
    });
    #[allow(clippy::unnecessary_mut_passed)]
    // the kernel records subexpression types and appends diagnostics (Python out-parameters)
    let predicate_type = infer_row_expression(
        ast,
        expression,
        &empty_row,
        &mut inferred_types,
        &mut retained_diagnostics,
        true,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        &[],
    );
    if predicate_type.kind == ValueTypeKind::Unknown
        || retained_diagnostics
            .iter()
            .any(|diagnostic| diagnostic.severity == Severity::Error)
    {
        return analysis(
            clause,
            Some(R::ScalarKernelNonConcrete),
            Some(predicate_type),
            inferred_types,
            retained_diagnostics,
            Vec::new(),
        );
    }

    let bool_diagnostic = semantic_predicates::_check_bool_expression(
        ast,
        expression,
        "qualify clause",
        &inferred_types,
        None,
        false,
        None,
        None,
    );
    if let Some(bool_diagnostic) = bool_diagnostic {
        retained_diagnostics.push(bool_diagnostic);
        return analysis(
            clause,
            Some(R::KnownNonBoolPredicate),
            Some(predicate_type),
            inferred_types,
            retained_diagnostics,
            Vec::new(),
        );
    }
    analysis(
        clause,
        None,
        Some(predicate_type),
        inferred_types,
        retained_diagnostics,
        _SQL_ROW_RETENTION_EFFECTS.clone(),
    )
}

/// py: `_project/project_joined_qualify.py:377`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectJoinedQualifyStageKind {
    /// `ABSENT`
    Absent,
    /// `AUTHORED_QUALIFY`
    AuthoredQualify,
}
impl ProjectJoinedQualifyStageKind {
    pub const ALL: &'static [Self] = &[Self::Absent, Self::AuthoredQualify];
    pub fn value(self) -> &'static str {
        match self {
            Self::Absent => "absent",
            Self::AuthoredQualify => "authored_qualify",
        }
    }
}
impl PartialOrd for ProjectJoinedQualifyStageKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectJoinedQualifyStageKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_joined_qualify.py:385` — reference-only preservation over one exact
/// concrete Slice-10 stage.
pub struct ProjectJoinedQualifyPreservationWitness {
    pub window_stage:
        std::sync::Arc<crate::_project::project_joined_windows::ProjectConcreteJoinedWindowStage>,
    pub filters_rows: bool,
    pub window_preservation: std::sync::Arc<
        crate::_project::project_joined_windows::ProjectJoinedWindowPreservationWitness,
    >,
    pub input_filter_preservation: std::sync::Arc<
        crate::_project::project_joined_row_filter::ProjectJoinedRowFilterPreservationWitness,
    >,
    pub multiplicity: crate::_project::project_joined_row_filter::ProjectJoinedRowMultiplicity,
    pub establishes_relation_order: bool,
    pub selected_results: Vec<
        std::sync::Arc<crate::_project::project_joined_windows::ProjectSelectedWindowResultBinding>,
    >,
}
impl PartialEq for ProjectJoinedQualifyPreservationWitness {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectJoinedQualifyPreservationWitness {}
impl std::hash::Hash for ProjectJoinedQualifyPreservationWitness {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectJoinedQualifyPreservationWitness {
    /// py: line 385 (the `__post_init__` of line 410 sets the `init=False` fields)
    pub fn new(
        ast: &Ast,
        window_stage: &Arc<ProjectConcreteJoinedWindowStage>,
        filters_rows: bool,
    ) -> Arc<Self> {
        let expected_filters =
            qualify_clause_of(ast, &_definition(&concrete_stage(window_stage))).is_some();
        assert!(
            filters_rows == expected_filters,
            "ValueError: QUALIFY filter effect must match exact clause authorship."
        );
        let window_preservation = Arc::clone(&window_stage.preservation);
        Arc::new(Self {
            window_stage: Arc::clone(window_stage),
            filters_rows,
            input_filter_preservation: Arc::clone(&window_preservation.input_filter_preservation),
            multiplicity: window_preservation.multiplicity,
            window_preservation,
            establishes_relation_order: false,
            selected_results: window_stage.selected_results.clone(),
        })
    }
    /// py: line 429
    pub fn intrinsic_grain(
        &self,
    ) -> Arc<crate::_project::project_ir_relational_properties::ProjectIRProvidedIntrinsicGrain>
    {
        self.window_stage.preservation.intrinsic_grain()
    }
    /// py: line 433
    pub fn relation_ordering(
        &self,
    ) -> Arc<crate::_project::project_ir_joins::ProjectIRJoinUnavailableProperty> {
        self.window_stage.preservation.relation_ordering()
    }
}

/// py: `_project/project_joined_qualify.py:438` — exact pass-through row/window authority ready
/// for Slice 12.
pub struct ProjectJoinedPostQualifyReadiness {
    pub window_stage:
        std::sync::Arc<crate::_project::project_joined_windows::ProjectConcreteJoinedWindowStage>,
    pub preservation: std::sync::Arc<
        crate::_project::project_joined_qualify::ProjectJoinedQualifyPreservationWitness,
    >,
    pub post_window:
        std::sync::Arc<crate::_project::project_joined_windows::ProjectJoinedPostWindowNamespace>,
    pub selected_results: Vec<
        std::sync::Arc<crate::_project::project_joined_windows::ProjectSelectedWindowResultBinding>,
    >,
}
impl PartialEq for ProjectJoinedPostQualifyReadiness {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectJoinedPostQualifyReadiness {}
impl std::hash::Hash for ProjectJoinedPostQualifyReadiness {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectJoinedPostQualifyReadiness {
    /// py: line 438 (the `__post_init__` of line 450 sets the `init=False` fields)
    pub fn new(
        window_stage: &Arc<ProjectConcreteJoinedWindowStage>,
        preservation: &Arc<ProjectJoinedQualifyPreservationWitness>,
    ) -> Arc<Self> {
        assert!(
            Arc::ptr_eq(&preservation.window_stage, window_stage),
            "ValueError: Post-QUALIFY readiness requires exact window authority."
        );
        Arc::new(Self {
            window_stage: Arc::clone(window_stage),
            preservation: Arc::clone(preservation),
            post_window: Arc::clone(&window_stage.post_window),
            selected_results: window_stage.selected_results.clone(),
        })
    }
}

/// py: `_project/project_joined_qualify.py:460`
pub fn _require_operand_coverage(
    ast: &pietto_ast::ast_nodes::Ast,
    stage: &std::sync::Arc<
        crate::_project::project_joined_windows::ProjectConcreteJoinedWindowStage,
    >,
    clause: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::QualifyClause>,
    references: &[std::sync::Arc<
        crate::_project::project_joined_qualify::ProjectQualifyReferenceResolution,
    >],
    hidden: &[crate::_project::project_joined_windows::ProjectHiddenWindowComputationResult],
) {
    let operands = _qualify_operands(ast, ast.get(clause).expression);
    let expected_references: Vec<NameExprOrDottedNameExpr> = operands
        .iter()
        .filter_map(|operand| match *operand {
            _QualifyOperand::NameExpr(id) => Some(NameExprOrDottedNameExpr::NameExpr(id)),
            _QualifyOperand::DottedNameExpr(id) => {
                Some(NameExprOrDottedNameExpr::DottedNameExpr(id))
            }
            _QualifyOperand::WindowExpr(_) => None,
        })
        .collect();
    let expected_hidden: Vec<_> = operands
        .iter()
        .filter_map(|operand| match *operand {
            _QualifyOperand::WindowExpr(id) => Some(id),
            _ => None,
        })
        .collect();
    assert!(
        references.len() == expected_references.len()
            && references
                .iter()
                .zip(&expected_references)
                .all(|(resolution, expression)| {
                    Arc::ptr_eq(&resolution.stage, stage) && resolution.expression == *expression
                }),
        "ValueError: QUALIFY references must cover exact outer occurrences."
    );
    assert!(
        hidden.len() == expected_hidden.len(),
        "ValueError: QUALIFY hidden attempts must cover exact WindowExpr values."
    );
    use crate::py::ProjectConcreteJoinedAggregationOrProjectConcreteJoinedWindowStageEtc863fda as SiteRoot;
    let site_stage = |root: &SiteRoot| match root {
        SiteRoot::ProjectConcreteJoinedWindowStage(root) => Some(Arc::clone(root)),
        SiteRoot::ProjectConcreteJoinedAggregation(_) => None,
    };
    for (attempt, expression) in hidden.iter().zip(&expected_hidden) {
        let (retained_expression, retained_stage) = match attempt {
            ProjectHiddenWindowComputationResult::ProjectNonConcreteHiddenWindowComputation(
                attempt,
            ) => (attempt.expression, Some(Arc::clone(&attempt.stage))),
            ProjectHiddenWindowComputationResult::ProjectConcreteWindowComputation(attempt) => {
                (attempt.site.expression, site_stage(&attempt.site.root))
            }
            ProjectHiddenWindowComputationResult::ProjectNonConcreteWindowComputation(attempt) => {
                (attempt.site.expression, site_stage(&attempt.site.root))
            }
        };
        assert!(
            retained_expression == *expression
                && retained_stage.is_some_and(|retained| Arc::ptr_eq(&retained, stage)),
            "ValueError: QUALIFY hidden attempts must retain exact site order."
        );
    }
}

/// py: `_project/project_joined_qualify.py:506`
pub fn _has_exact_value_type_seeds(
    references: &[std::sync::Arc<
        crate::_project::project_joined_qualify::ProjectQualifyReferenceResolution,
    >],
    hidden: &[std::sync::Arc<
        crate::_project::project_joined_windows::ProjectConcreteWindowComputation,
    >],
    value_types: &indexmap::IndexMap<
        pietto_ast::ast_nodes::Expr,
        std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
    >,
) -> bool {
    references.iter().all(|resolution| {
        resolution.target.as_ref().is_some_and(|target| {
            same_type(
                value_types.get(&leaf_expr(&resolution.expression)),
                &_candidate_value_type(target),
            )
        })
    }) && hidden.iter().all(|computation| {
        same_type(
            value_types.get(&Expr::from(computation.site.expression)),
            &_hidden_value_type(computation),
        )
    })
}

/// py: `_project/project_joined_qualify.py:523` — one closed absent or known-Bool joined QUALIFY
/// stage.
pub struct ProjectConcreteJoinedQualify {
    pub window_set:
        std::sync::Arc<crate::_project::project_joined_windows::ProjectJoinedWindowStageSet>,
    pub window_stage:
        std::sync::Arc<crate::_project::project_joined_windows::ProjectConcreteJoinedWindowStage>,
    pub kind: crate::_project::project_joined_qualify::ProjectJoinedQualifyStageKind,
    pub qualify_clause: Option<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::QualifyClause>>,
    pub references: Vec<
        std::sync::Arc<crate::_project::project_joined_qualify::ProjectQualifyReferenceResolution>,
    >,
    pub hidden_computations: Vec<
        std::sync::Arc<crate::_project::project_joined_windows::ProjectConcreteWindowComputation>,
    >,
    pub predicate_value_type: Option<std::sync::Arc<pietto_semantic::semantic::model::ValueType>>,
    pub value_types: indexmap::IndexMap<
        pietto_ast::ast_nodes::Expr,
        std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
    >,
    pub diagnostics: Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>>,
    pub retention_effects: Vec<
        std::sync::Arc<crate::_project::project_joined_row_filter::ProjectJoinedRowRetentionEffect>,
    >,
    pub preservation: std::sync::Arc<
        crate::_project::project_joined_qualify::ProjectJoinedQualifyPreservationWitness,
    >,
    pub post_qualify:
        std::sync::Arc<crate::_project::project_joined_qualify::ProjectJoinedPostQualifyReadiness>,
}
impl PartialEq for ProjectConcreteJoinedQualify {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectConcreteJoinedQualify {}
impl std::hash::Hash for ProjectConcreteJoinedQualify {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectConcreteJoinedQualify {
    /// py: line 557
    pub fn __post_init__(&self, ast: &Ast) {
        let stage = concrete_stage(&self.window_stage);
        let definition_clause = qualify_clause_of(ast, &_definition(&stage));
        assert!(
            self.window_set.results.contains(&stage)
                && self
                    .diagnostics
                    .iter()
                    .all(|diagnostic| diagnostic.severity != Severity::Error)
                && Arc::ptr_eq(&self.preservation.window_stage, &self.window_stage)
                && Arc::ptr_eq(&self.post_qualify.window_stage, &self.window_stage)
                && Arc::ptr_eq(&self.post_qualify.preservation, &self.preservation),
            "ValueError: Concrete QUALIFY requires exact Slice-10 authority."
        );
        match self.kind {
            ProjectJoinedQualifyStageKind::Absent => assert!(
                definition_clause.is_none()
                    && self.qualify_clause.is_none()
                    && self.references.is_empty()
                    && self.hidden_computations.is_empty()
                    && self.predicate_value_type.is_none()
                    && self.value_types.is_empty()
                    && self.diagnostics.is_empty()
                    && self.retention_effects.is_empty()
                    && !self.preservation.filters_rows,
                "ValueError: Absent QUALIFY cannot manufacture a predicate."
            ),
            ProjectJoinedQualifyStageKind::AuthoredQualify => {
                let valid = match (self.qualify_clause, &self.predicate_value_type) {
                    (Some(clause), Some(predicate)) => {
                        Some(clause) == definition_clause
                            && is_known_bool(predicate)
                            && same_type(
                                self.value_types.get(&ast.get(clause).expression),
                                predicate,
                            )
                            && is_sql_row_retention(&self.retention_effects)
                            && self.preservation.filters_rows
                            && (!self.window_stage.selected_results.is_empty()
                                || !self.hidden_computations.is_empty())
                    }
                    _ => false,
                };
                assert!(
                    valid,
                    "ValueError: Authored QUALIFY requires one known Bool predicate."
                );
                let hidden: Vec<_> = self
                    .hidden_computations
                    .iter()
                    .map(|item| {
                        ProjectHiddenWindowComputationResult::ProjectConcreteWindowComputation(
                            Arc::clone(item),
                        )
                    })
                    .collect();
                _require_operand_coverage(
                    ast,
                    &self.window_stage,
                    self.qualify_clause.expect("checked above"),
                    &self.references,
                    &hidden,
                );
                assert!(
                    _has_exact_value_type_seeds(
                        &self.references,
                        &self.hidden_computations,
                        &self.value_types
                    ),
                    "ValueError: Concrete QUALIFY must retain exact value-type seeds."
                );
            }
        }
    }
}

/// py: `_project/project_joined_qualify.py:622`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectJoinedQualifyNonConcreteReason {
    /// `UPSTREAM_WINDOW_NON_CONCRETE`
    UpstreamWindowNonConcrete,
    /// `WINDOW_COMPUTATION_REQUIRED`
    WindowComputationRequired,
    /// `REFERENCE_NON_CONCRETE`
    ReferenceNonConcrete,
    /// `HIDDEN_WINDOW_NON_CONCRETE`
    HiddenWindowNonConcrete,
    /// `SCALAR_KERNEL_NON_CONCRETE`
    ScalarKernelNonConcrete,
    /// `KNOWN_NON_BOOL_PREDICATE`
    KnownNonBoolPredicate,
}
impl ProjectJoinedQualifyNonConcreteReason {
    pub const ALL: &'static [Self] = &[
        Self::UpstreamWindowNonConcrete,
        Self::WindowComputationRequired,
        Self::ReferenceNonConcrete,
        Self::HiddenWindowNonConcrete,
        Self::ScalarKernelNonConcrete,
        Self::KnownNonBoolPredicate,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::UpstreamWindowNonConcrete => "upstream_window_non_concrete",
            Self::WindowComputationRequired => "window_computation_required",
            Self::ReferenceNonConcrete => "reference_non_concrete",
            Self::HiddenWindowNonConcrete => "hidden_window_non_concrete",
            Self::ScalarKernelNonConcrete => "scalar_kernel_non_concrete",
            Self::KnownNonBoolPredicate => "known_non_bool_predicate",
        }
    }
}
impl PartialOrd for ProjectJoinedQualifyNonConcreteReason {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectJoinedQualifyNonConcreteReason {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_joined_qualify.py:634` — one exact QUALIFY blocker with no post-stage
/// readiness.
pub struct ProjectNonConcreteJoinedQualify {
    pub window_set:
        std::sync::Arc<crate::_project::project_joined_windows::ProjectJoinedWindowStageSet>,
    pub window_stage: crate::_project::project_joined_windows::ProjectJoinedWindowStageResult,
    pub reason: crate::_project::project_joined_qualify::ProjectJoinedQualifyNonConcreteReason,
    pub qualify_clause: Option<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::QualifyClause>>,
    pub references: Vec<
        std::sync::Arc<crate::_project::project_joined_qualify::ProjectQualifyReferenceResolution>,
    >,
    pub hidden_attempts:
        Vec<crate::_project::project_joined_windows::ProjectHiddenWindowComputationResult>,
    pub kernel_value_type: Option<std::sync::Arc<pietto_semantic::semantic::model::ValueType>>,
    pub value_types: indexmap::IndexMap<
        pietto_ast::ast_nodes::Expr,
        std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
    >,
    pub diagnostics: Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>>,
    pub preservation: (),
    pub post_qualify: (),
}
impl PartialEq for ProjectNonConcreteJoinedQualify {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectNonConcreteJoinedQualify {}
impl std::hash::Hash for ProjectNonConcreteJoinedQualify {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectNonConcreteJoinedQualify {
    /// py: line 667
    pub fn __post_init__(&self, ast: &Ast) {
        use ProjectJoinedQualifyNonConcreteReason as R;
        assert!(
            self.window_set.results.contains(&self.window_stage),
            "ValueError: QUALIFY terminal requires exact Slice-10 authority."
        );
        let definition_clause = qualify_clause_of(ast, &_definition(&self.window_stage));
        let valid = if self.reason == R::UpstreamWindowNonConcrete {
            matches!(
                self.window_stage,
                ProjectJoinedWindowStageResult::ProjectNonConcreteJoinedWindowStage(_)
            ) && self.qualify_clause == definition_clause
                && self.references.is_empty()
                && self.hidden_attempts.is_empty()
                && self.kernel_value_type.is_none()
                && self.value_types.is_empty()
                && self.diagnostics.is_empty()
        } else {
            match (&self.window_stage, self.qualify_clause) {
                (
                    ProjectJoinedWindowStageResult::ProjectConcreteJoinedWindowStage(stage),
                    Some(clause),
                ) if Some(clause) == definition_clause => {
                    _require_operand_coverage(
                        ast,
                        stage,
                        clause,
                        &self.references,
                        &self.hidden_attempts,
                    );
                    let concrete_hidden: Vec<Arc<ProjectConcreteWindowComputation>> = self
                        .hidden_attempts
                        .iter()
                        .filter_map(|attempt| {
                            match attempt {
                            ProjectHiddenWindowComputationResult::ProjectConcreteWindowComputation(
                                computation,
                            ) => Some(Arc::clone(computation)),
                            _ => None,
                        }
                        })
                        .collect();
                    let hidden_failures = concrete_hidden.len() != self.hidden_attempts.len();
                    let reference_failures = self
                        .references
                        .iter()
                        .any(|resolution| resolution.target.is_none());
                    let has_window =
                        !stage.selected_results.is_empty() || !self.hidden_attempts.is_empty();
                    match self.reason {
                        R::WindowComputationRequired => {
                            !has_window
                                && self.kernel_value_type.is_none()
                                && self.value_types.is_empty()
                                && self.diagnostics.iter().any(|item| item.code == "PIE-S2331")
                        }
                        R::HiddenWindowNonConcrete => {
                            hidden_failures
                                && self.kernel_value_type.is_none()
                                && self.value_types.is_empty()
                        }
                        R::ReferenceNonConcrete => {
                            !hidden_failures
                                && reference_failures
                                && self.kernel_value_type.is_none()
                                && self.value_types.is_empty()
                        }
                        R::ScalarKernelNonConcrete | R::KnownNonBoolPredicate => {
                            let seeds_are_exact = !hidden_failures
                                && !reference_failures
                                && has_window
                                && self.kernel_value_type.is_some()
                                && _has_exact_value_type_seeds(
                                    &self.references,
                                    &concrete_hidden,
                                    &self.value_types,
                                );
                            match &self.kernel_value_type {
                                Some(kernel) if self.reason == R::ScalarKernelNonConcrete => {
                                    seeds_are_exact
                                        && (kernel.kind == ValueTypeKind::Unknown
                                            || self
                                                .diagnostics
                                                .iter()
                                                .any(|item| item.severity == Severity::Error))
                                }
                                Some(kernel) => {
                                    seeds_are_exact
                                        && kernel.kind == ValueTypeKind::Known
                                        && kernel.resolved_type.name != "Bool"
                                        && self
                                            .diagnostics
                                            .iter()
                                            .any(|item| item.code == "PIE-S2202")
                                }
                                None => false,
                            }
                        }
                        R::UpstreamWindowNonConcrete => unreachable!("handled above"),
                    }
                }
                _ => false,
            }
        };
        assert!(
            valid,
            "ValueError: QUALIFY terminal reason must retain exact causal roots."
        );
    }
}

/// py: `_project/project_joined_qualify.py:791`
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectJoinedQualifyResult {
    ProjectConcreteJoinedQualify(
        std::sync::Arc<crate::_project::project_joined_qualify::ProjectConcreteJoinedQualify>,
    ),
    ProjectNonConcreteJoinedQualify(
        std::sync::Arc<crate::_project::project_joined_qualify::ProjectNonConcreteJoinedQualify>,
    ),
}
impl ProjectJoinedQualifyResult {
    /// `result.window_set`.
    pub fn window_set(&self) -> &Arc<ProjectJoinedWindowStageSet> {
        match self {
            Self::ProjectConcreteJoinedQualify(result) => &result.window_set,
            Self::ProjectNonConcreteJoinedQualify(result) => &result.window_set,
        }
    }
    /// `result.window_stage`.
    pub fn window_stage(&self) -> ProjectJoinedWindowStageResult {
        match self {
            Self::ProjectConcreteJoinedQualify(result) => concrete_stage(&result.window_stage),
            Self::ProjectNonConcreteJoinedQualify(result) => result.window_stage.clone(),
        }
    }
}

/// py: `_project/project_joined_qualify.py:796`
pub fn _analyze_operands(
    ast: &mut pietto_ast::ast_nodes::Ast,
    stage: &std::sync::Arc<
        crate::_project::project_joined_windows::ProjectConcreteJoinedWindowStage,
    >,
    clause: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::QualifyClause>,
) -> (
    Vec<std::sync::Arc<crate::_project::project_joined_qualify::ProjectQualifyReferenceResolution>>,
    Vec<crate::_project::project_joined_windows::ProjectHiddenWindowComputationResult>,
    Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>>,
) {
    let mut references = Vec::new();
    let mut hidden = Vec::new();
    let mut diagnostics = Vec::new();
    // A read of a refused binding reports nothing.
    let refused = stage
        .input_aggregation
        .input_filter
        .namespace
        .refused_names(ast);
    for operand in _qualify_operands(ast, ast.get(clause).expression) {
        let expression = match operand {
            _QualifyOperand::WindowExpr(window) => {
                let attempt = analyze_hidden_project_window_computation(ast, stage, window);
                if let ProjectHiddenWindowComputationResult::ProjectNonConcreteWindowComputation(
                    failed,
                ) = &attempt
                {
                    diagnostics.extend(failed.diagnostics.iter().cloned());
                }
                hidden.push(attempt);
                continue;
            }
            _QualifyOperand::NameExpr(id) => NameExprOrDottedNameExpr::NameExpr(id),
            _QualifyOperand::DottedNameExpr(id) => NameExprOrDottedNameExpr::DottedNameExpr(id),
        };
        let refused_name = matches!(&expression, NameExprOrDottedNameExpr::NameExpr(id)
            if refused.contains(&ast.get(*id).name));
        let candidates = _reference_candidates(ast, stage, &expression);
        let resolution = ProjectQualifyReferenceResolution::new(ast, stage, expression, candidates);
        if resolution.target.is_none() && !refused_name {
            diagnostics.push(_reference_diagnostic(ast, &resolution));
        }
        references.push(resolution);
    }
    (references, hidden, diagnostics)
}

/// py: `_project/project_joined_qualify.py:828`
pub fn _build_preservation(
    ast: &Ast,
    stage: &std::sync::Arc<
        crate::_project::project_joined_windows::ProjectConcreteJoinedWindowStage,
    >,
    filters_rows: bool,
) -> (
    std::sync::Arc<
        crate::_project::project_joined_qualify::ProjectJoinedQualifyPreservationWitness,
    >,
    std::sync::Arc<crate::_project::project_joined_qualify::ProjectJoinedPostQualifyReadiness>,
) {
    let preservation = ProjectJoinedQualifyPreservationWitness::new(ast, stage, filters_rows);
    let readiness = ProjectJoinedPostQualifyReadiness::new(stage, &preservation);
    (preservation, readiness)
}

/// py: `_project/project_joined_qualify.py:846` — one exact Slice-11 result without rebuilding
/// Slice-10 authority.
pub fn build_project_joined_qualify(
    ast: &mut Ast,
    window_set: &std::sync::Arc<
        crate::_project::project_joined_windows::ProjectJoinedWindowStageSet,
    >,
    window_stage: &crate::_project::project_joined_windows::ProjectJoinedWindowStageResult,
) -> crate::_project::project_joined_qualify::ProjectJoinedQualifyResult {
    use ProjectJoinedQualifyNonConcreteReason as R;
    assert!(
        window_set.results.contains(window_stage),
        "ValueError: Joined QUALIFY requires exact Slice-10 membership."
    );
    let clause = qualify_clause_of(ast, &_definition(window_stage));
    let non_concrete = |ast: &Ast,
                        reason,
                        references,
                        hidden_attempts,
                        kernel_value_type,
                        value_types,
                        diagnostics| {
        let result = ProjectNonConcreteJoinedQualify {
            window_set: Arc::clone(window_set),
            window_stage: window_stage.clone(),
            reason,
            qualify_clause: clause,
            references,
            hidden_attempts,
            kernel_value_type,
            value_types,
            diagnostics,
            preservation: (),
            post_qualify: (),
        };
        result.__post_init__(ast);
        ProjectJoinedQualifyResult::ProjectNonConcreteJoinedQualify(Arc::new(result))
    };
    let stage = match window_stage {
        ProjectJoinedWindowStageResult::ProjectNonConcreteJoinedWindowStage(_) => {
            return non_concrete(
                ast,
                R::UpstreamWindowNonConcrete,
                Vec::new(),
                Vec::new(),
                None,
                IndexMap::new(),
                Vec::new(),
            );
        }
        ProjectJoinedWindowStageResult::ProjectConcreteJoinedWindowStage(stage) => stage,
    };
    let concrete = |ast: &Ast,
                    kind,
                    references,
                    hidden_computations,
                    predicate_value_type,
                    value_types,
                    diagnostics,
                    retention_effects,
                    filters_rows| {
        let (preservation, post_qualify) = _build_preservation(ast, stage, filters_rows);
        let result = ProjectConcreteJoinedQualify {
            window_set: Arc::clone(window_set),
            window_stage: Arc::clone(stage),
            kind,
            qualify_clause: clause,
            references,
            hidden_computations,
            predicate_value_type,
            value_types,
            diagnostics,
            retention_effects,
            preservation,
            post_qualify,
        };
        result.__post_init__(ast);
        ProjectJoinedQualifyResult::ProjectConcreteJoinedQualify(Arc::new(result))
    };
    let Some(clause) = clause else {
        return concrete(
            ast,
            ProjectJoinedQualifyStageKind::Absent,
            Vec::new(),
            Vec::new(),
            None,
            IndexMap::new(),
            Vec::new(),
            Vec::new(),
            false,
        );
    };

    let (references, hidden_attempts, operand_diagnostics) = _analyze_operands(ast, stage, clause);
    // A collected relation has no value to test (PIE-S2805), each in its
    // source place.
    let definition = _definition(window_stage);
    let relation_let = _owner(window_stage).let_position.is_some();
    let nested: Vec<Arc<Diagnostic>> = references
        .iter()
        .filter(|resolution| {
            matches!(
                &resolution.target,
                Some(ProjectQualifyReferenceCandidate::ProjectJoinedWindowInputBinding(target))
                    if target.joined_field.as_ref().is_some_and(|field| {
                        is_nested_relation_field(Some(&field.scalar_field.evidence))
                    })
            )
        })
        .map(|resolution| {
            nested_reference_diagnostic(
                ast,
                leaf_expr(&resolution.expression),
                &definition,
                None,
                relation_let,
            )
        })
        .collect();
    let operand_diagnostics = with_nested_references(&operand_diagnostics, &nested);
    let hidden: Vec<Arc<ProjectConcreteWindowComputation>> = hidden_attempts
        .iter()
        .filter_map(|attempt| match attempt {
            ProjectHiddenWindowComputationResult::ProjectConcreteWindowComputation(item) => {
                Some(Arc::clone(item))
            }
            _ => None,
        })
        .collect();
    let hidden_failures = hidden.len() != hidden_attempts.len();
    let hidden = if hidden_failures { Vec::new() } else { hidden };
    let reference_failures = references
        .iter()
        .any(|resolution| resolution.target.is_none());
    let mut value_types: IndexMap<Expr, Arc<ValueType>> = IndexMap::new();
    if !hidden_failures && !reference_failures {
        for resolution in &references {
            let target = resolution
                .target
                .as_ref()
                .expect("AssertionError: Concrete QUALIFY reference lost its target.");
            value_types.insert(
                leaf_expr(&resolution.expression),
                _candidate_value_type(target),
            );
        }
        for computation in &hidden {
            value_types.insert(
                Expr::from(computation.site.expression),
                _hidden_value_type(computation),
            );
        }
    }
    let predicate = _analyze_qualify_predicate(
        ast,
        clause,
        !stage.selected_results.is_empty() || !hidden_attempts.is_empty(),
        hidden_failures,
        reference_failures,
        &value_types,
        &operand_diagnostics,
    );
    if let Some(reason) = predicate.reason {
        let reason = match reason {
            _ProjectQualifyPredicateNonConcreteReason::WindowComputationRequired => {
                R::WindowComputationRequired
            }
            _ProjectQualifyPredicateNonConcreteReason::HiddenWindowNonConcrete => {
                R::HiddenWindowNonConcrete
            }
            _ProjectQualifyPredicateNonConcreteReason::ReferenceNonConcrete => {
                R::ReferenceNonConcrete
            }
            _ProjectQualifyPredicateNonConcreteReason::ScalarKernelNonConcrete => {
                R::ScalarKernelNonConcrete
            }
            _ProjectQualifyPredicateNonConcreteReason::KnownNonBoolPredicate => {
                R::KnownNonBoolPredicate
            }
        };
        return non_concrete(
            ast,
            reason,
            references,
            hidden_attempts,
            predicate.kernel_value_type.clone(),
            predicate.value_types.clone(),
            predicate.diagnostics.clone(),
        );
    }
    concrete(
        ast,
        ProjectJoinedQualifyStageKind::AuthoredQualify,
        references,
        hidden,
        predicate.kernel_value_type.clone(),
        predicate.value_types.clone(),
        predicate.diagnostics.clone(),
        predicate.retention_effects.clone(),
        true,
    )
}

/// py: `_project/project_joined_qualify.py:964` — canonical Slice-10-order Slice-11 results.
pub struct ProjectJoinedQualifySet {
    pub window_set:
        std::sync::Arc<crate::_project::project_joined_windows::ProjectJoinedWindowStageSet>,
    pub results: Vec<crate::_project::project_joined_qualify::ProjectJoinedQualifyResult>,
}
impl PartialEq for ProjectJoinedQualifySet {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectJoinedQualifySet {}
impl std::hash::Hash for ProjectJoinedQualifySet {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectJoinedQualifySet {
    /// py: line 974
    pub fn __post_init__(&self) {
        assert!(
            self.results.len() == self.window_set.results.len()
                && self.results.iter().zip(&self.window_set.results).all(
                    |(result, window_stage)| {
                        Arc::ptr_eq(result.window_set(), &self.window_set)
                            && result.window_stage() == *window_stage
                    }
                ),
            "ValueError: QUALIFY results must retain canonical Slice-10 order."
        );
    }
}

/// py: `_project/project_joined_qualify.py:993` — one closed Slice-11 result per exact Slice-10
/// result.
pub fn build_project_joined_qualifies(
    ast: &mut Ast,
    window_set: &std::sync::Arc<
        crate::_project::project_joined_windows::ProjectJoinedWindowStageSet,
    >,
) -> std::sync::Arc<crate::_project::project_joined_qualify::ProjectJoinedQualifySet> {
    let set = ProjectJoinedQualifySet {
        window_set: Arc::clone(window_set),
        results: window_set
            .results
            .iter()
            .map(|stage| build_project_joined_qualify(ast, window_set, stage))
            .collect(),
    };
    set.__post_init__();
    Arc::new(set)
}

/// py: `_project/project_joined_qualify.py:1009` — run existing tail stages for a historical
/// batch or explicit owner scope.
pub fn build_project_joined_tail(
    ast: &mut Ast,
    filter_set: &std::sync::Arc<
        crate::_project::project_joined_row_filter::ProjectJoinedRowFilterSet,
    >,
) -> Result<
    std::sync::Arc<crate::_project::project_joined_qualify::ProjectJoinedQualifySet>,
    pyvalue::PyError,
> {
    let aggregations = build_project_joined_aggregations(ast, filter_set)?;
    let windows = build_project_joined_window_stages(ast, &aggregations)?;
    Ok(build_project_joined_qualifies(ast, &windows))
}
