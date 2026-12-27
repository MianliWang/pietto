//! Mirror of `pietto._project.project_joined_windows` (`src/pietto/_project/project_joined_windows.py`, 1714 lines; Pietto 191f0eed).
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

use std::collections::BTreeSet;
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{Ast, Expr, Id, SelectItem, Span, WindowExpr, WindowUseKind};
use pietto_diag::errors::{Diagnostic, Severity, SourceLocation};
use pietto_semantic::semantic::expressions::{
    _window_literal_range_diagnostics, order_output_ambiguity_diagnostic,
};
use pietto_semantic::semantic::joins as semantic_joins;
use pietto_semantic::semantic::model::ValueType;
use pietto_semantic::semantic::window_analysis::{
    _NO_GROUP_HIDDEN_WINDOW, _WindowComputationAdmissionFailure,
    _relation_has_forbidden_window_placement, analyze_window_computation,
    named_window_resolution_diagnostics,
};
use pietto_semantic::semantic::window_input_analysis::computed_let_names;
use pietto_semantic::semantic::window_semantics::{
    ComposedNamedWindowUse, NamedWindowResolutionFailure, NamedWindowUseResolutionFailure,
    QueryBlockOccurrence, ResolvedNamedWindowUse, ValidatedWindowSpecification,
    WindowComputationUnsupported, WindowOccurrenceIdentity, WindowOrderFieldBinding,
    WindowPartitionFieldBinding, WindowResultAvailability,
};

use crate::_project::module_semantic_fact_preservation::{
    ProjectModuleCandidateBucketStatus, with_nested_references,
};
use crate::_project::project_joined_aggregation::{
    self as aggregation, ProjectConcreteJoinedAggregation, ProjectJoinedAggregationMode,
    ProjectJoinedAggregationResult, ProjectJoinedAggregationSet, ProjectJoinedAnyGroupKey,
    ProjectJoinedStageOutputOccurrence, ProjectJoinedStageOutputRole,
};
use crate::_project::project_joined_row_filter::{
    ProjectJoinedRowFilterPreservationWitness, ProjectJoinedRowMultiplicity,
};
use crate::_project::project_joined_row_semantics::ProjectJoinedRowFieldSemantics;
use crate::_project::project_scalar_bindings::resolve_project_joined_scalar_reference;
use crate::_project::project_scalar_namespaces::{
    ProjectJoinedLetValue, hint_joined_reads, joined_read_diagnostic,
};
use crate::_project::project_scalar_references::ProjectScalarReferenceOccurrence;
use crate::_project::row_expression_type_facts::{
    is_nested_relation_field, nested_reference_diagnostic, scalar_field_reference_leaves,
    without_nested_window_refusal,
};
use crate::_project::window_semantics::WindowDependencyRole;
use crate::py::{
    DefinitionOrValuesRelationDefEtcab6652, NameExprOrDottedNameExpr,
    ProjectConcreteJoinedAggregationOrProjectConcreteJoinedWindowStageEtc863fda as SiteRoot,
    ProjectJoinedWindowInputNamespaceOrProjectJoinedWindowInputBindingEtcfe7e2a as DependencyTarget,
    TableDefOrQueryDef,
};

// ---- AST and union helpers (Python reads these by duck typing) ----

fn expr_span(ast: &Ast, expression: Expr) -> &Span {
    ast.node(expression.raw())
        .span()
        .expect("an expression is a Node")
}

/// A direct field reference as an `Expression`.
fn leaf_expr(leaf: &NameExprOrDottedNameExpr) -> Expr {
    match *leaf {
        NameExprOrDottedNameExpr::NameExpr(id) => id.into(),
        NameExprOrDottedNameExpr::DottedNameExpr(id) => id.into(),
    }
}

/// `expression if type(expression) in {NameExpr, DottedNameExpr} else None`.
fn direct_leaf(expression: Expr) -> Option<NameExprOrDottedNameExpr> {
    match expression {
        Expr::NameExpr(id) => Some(NameExprOrDottedNameExpr::NameExpr(id)),
        Expr::DottedNameExpr(id) => Some(NameExprOrDottedNameExpr::DottedNameExpr(id)),
        _ => None,
    }
}

/// A navigation or frame-value operand that is a direct field reference.
fn direct_value_leaf(
    value: &pietto_semantic::py::NameExprOrDottedNameExprOrLiteralExprOrParameterRefExpr,
) -> Option<NameExprOrDottedNameExpr> {
    use pietto_semantic::py::NameExprOrDottedNameExprOrLiteralExprOrParameterRefExpr as V;
    match *value {
        V::NameExpr(id) => Some(NameExprOrDottedNameExpr::NameExpr(id)),
        V::DottedNameExpr(id) => Some(NameExprOrDottedNameExpr::DottedNameExpr(id)),
        _ => None,
    }
}

fn semantic_definition(definition: &TableDefOrQueryDef) -> pietto_semantic::py::TableDefOrQueryDef {
    match *definition {
        TableDefOrQueryDef::TableDef(id) => pietto_semantic::py::TableDefOrQueryDef::TableDef(id),
        TableDefOrQueryDef::QueryDef(id) => pietto_semantic::py::TableDefOrQueryDef::QueryDef(id),
    }
}

fn select_items<'a>(ast: &'a Ast, definition: &TableDefOrQueryDef) -> &'a [Id<SelectItem>] {
    match *definition {
        TableDefOrQueryDef::TableDef(id) => &ast.get(id).select_items,
        TableDefOrQueryDef::QueryDef(id) => &ast.get(id).select_items,
    }
}

fn definition_name<'a>(ast: &'a Ast, definition: &TableDefOrQueryDef) -> &'a str {
    match *definition {
        TableDefOrQueryDef::TableDef(id) => &ast.get(id).name,
        TableDefOrQueryDef::QueryDef(id) => &ast.get(id).name,
    }
}

fn let_name(ast: &Ast, value: &ProjectJoinedLetValue) -> String {
    ast.get(value.occurrence.binding).name.clone()
}

/// `{value.occurrence.binding.name: value.occurrence.expression ...}` of the input LETs.
fn let_expressions(ast: &Ast, result: &ProjectConcreteJoinedAggregation) -> IndexMap<String, Expr> {
    result
        .input_filter
        .namespace
        .let_values
        .iter()
        .map(|value| (let_name(ast, value), value.occurrence.expression))
        .collect()
}

fn contains<T>(items: &[Arc<T>], item: &Arc<T>) -> bool {
    items.iter().any(|candidate| Arc::ptr_eq(candidate, item))
}

fn same<T>(left: &Option<Arc<T>>, right: &Option<Arc<T>>) -> bool {
    match (left, right) {
        (Some(left), Some(right)) => Arc::ptr_eq(left, right),
        (None, None) => true,
        _ => false,
    }
}

/// py: `_project/project_joined_windows.py:87`
pub fn _definition(
    result: &std::sync::Arc<
        crate::_project::project_joined_aggregation::ProjectConcreteJoinedAggregation,
    >,
) -> crate::py::TableDefOrQueryDef {
    match &result.input_filter.entry.owner.definition {
        DefinitionOrValuesRelationDefEtcab6652::Definition(
            pietto_ast::ast_nodes::Definition::TableDef(id),
        ) => TableDefOrQueryDef::TableDef(*id),
        DefinitionOrValuesRelationDefEtcab6652::Definition(
            pietto_ast::ast_nodes::Definition::QueryDef(id),
        ) => TableDefOrQueryDef::QueryDef(*id),
        _ => panic!("TypeError: Joined windows require a table or query owner."),
    }
}

/// py: `_project/project_joined_windows.py:96`
pub fn _query_block(
    result: &std::sync::Arc<
        crate::_project::project_joined_aggregation::ProjectConcreteJoinedAggregation,
    >,
) -> std::sync::Arc<pietto_semantic::semantic::window_semantics::QueryBlockOccurrence> {
    let block = &result
        .input_filter
        .namespace
        .binding_environment
        .scalar_environment
        .query_block;
    assert!(
        Arc::ptr_eq(&block.owner_bridge.owner, &result.input_filter.entry.owner),
        "ValueError: Joined windows lost the exact query-block owner bridge."
    );
    Arc::clone(&block.owner_bridge.query_block)
}

/// py: `_project/project_joined_windows.py:105`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectJoinedWindowInputBindingKind {
    /// `JOINED_FIELD`
    JoinedField,
    /// `FIELD_BACKED_LET`
    FieldBackedLet,
    /// `GROUP_KEY`
    GroupKey,
    /// `AGGREGATE_RESULT`
    AggregateResult,
    /// `GROUP_KEY_BACKED_LET`
    GroupKeyBackedLet,
}
impl ProjectJoinedWindowInputBindingKind {
    pub const ALL: &'static [Self] = &[
        Self::JoinedField,
        Self::FieldBackedLet,
        Self::GroupKey,
        Self::AggregateResult,
        Self::GroupKeyBackedLet,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::JoinedField => "joined_field",
            Self::FieldBackedLet => "field_backed_let",
            Self::GroupKey => "group_key",
            Self::AggregateResult => "aggregate_result",
            Self::GroupKeyBackedLet => "group_key_backed_let",
        }
    }
}
impl PartialOrd for ProjectJoinedWindowInputBindingKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectJoinedWindowInputBindingKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_joined_windows.py:116`
pub struct ProjectJoinedWindowInputBinding {
    pub aggregation: std::sync::Arc<
        crate::_project::project_joined_aggregation::ProjectConcreteJoinedAggregation,
    >,
    pub name: String,
    pub qualifier: Option<String>,
    pub kind: crate::_project::project_joined_windows::ProjectJoinedWindowInputBindingKind,
    pub value_type: std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
    pub joined_field: Option<
        std::sync::Arc<
            crate::_project::project_joined_row_semantics::ProjectJoinedRowFieldSemantics,
        >,
    >,
    pub let_value:
        Option<std::sync::Arc<crate::_project::project_scalar_namespaces::ProjectJoinedLetValue>>,
    pub stage_output: Option<
        std::sync::Arc<
            crate::_project::project_joined_aggregation::ProjectJoinedStageOutputOccurrence,
        >,
    >,
}
impl PartialEq for ProjectJoinedWindowInputBinding {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectJoinedWindowInputBinding {}
impl std::hash::Hash for ProjectJoinedWindowInputBinding {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectJoinedWindowInputBinding {
    /// py: line 147
    pub fn __post_init__(&self, ast: &Ast) {
        use ProjectJoinedWindowInputBindingKind as K;
        assert!(
            !self.name.is_empty(),
            "ValueError: Window input binding name must be nonempty."
        );
        assert!(
            self.qualifier
                .as_ref()
                .is_none_or(|qualifier| !qualifier.is_empty()),
            "ValueError: Window input qualifier must be nonempty or absent."
        );
        let input_filter = &self.aggregation.input_filter;
        let in_fields =
            |field: &Arc<ProjectJoinedRowFieldSemantics>| contains(&input_filter.fields, field);
        let in_lets = |value: &Arc<ProjectJoinedLetValue>| {
            contains(&input_filter.namespace.let_values, value)
        };
        let in_outputs = |output: &Arc<ProjectJoinedStageOutputOccurrence>| {
            contains(&self.aggregation.stage_outputs, output)
        };
        let valid = match self.kind {
            K::JoinedField => match &self.joined_field {
                Some(field) => {
                    self.aggregation.mode == ProjectJoinedAggregationMode::Absent
                        && self.let_value.is_none()
                        && self.stage_output.is_none()
                        && self.qualifier.is_some()
                        && self.name == field.scalar_field.evidence.name
                        && Arc::ptr_eq(&self.value_type, &field.scalar_field.value_type)
                        && in_fields(field)
                }
                None => false,
            },
            K::FieldBackedLet => match (&self.joined_field, &self.let_value) {
                (Some(field), Some(value)) => {
                    self.aggregation.mode == ProjectJoinedAggregationMode::Absent
                        && self.stage_output.is_none()
                        && self.qualifier.is_none()
                        && self.name == let_name(ast, value)
                        && Arc::ptr_eq(&self.value_type, &value.value_type)
                        && in_lets(value)
                        && in_fields(field)
                }
                _ => false,
            },
            K::GroupKey | K::AggregateResult => {
                let expected_role = if self.kind == K::GroupKey {
                    ProjectJoinedStageOutputRole::GroupKey
                } else {
                    ProjectJoinedStageOutputRole::AggregateResult
                };
                match &self.stage_output {
                    Some(output) => {
                        self.joined_field.is_none()
                            && self.let_value.is_none()
                            && output.role == expected_role
                            && self.qualifier.is_none()
                            && self.name == output.output_name
                            && Arc::ptr_eq(&self.value_type, &output.value_type)
                            && in_outputs(output)
                    }
                    None => false,
                }
            }
            K::GroupKeyBackedLet => match (&self.joined_field, &self.let_value, &self.stage_output)
            {
                (Some(field), Some(value), Some(output)) => {
                    self.aggregation.mode == ProjectJoinedAggregationMode::Grouped
                        && output.role == ProjectJoinedStageOutputRole::GroupKey
                        && matches!(&output.group_key,
                            Some(ProjectJoinedAnyGroupKey::ProjectJoinedGroupKeyOccurrence(key))
                                if Arc::ptr_eq(&key.field_semantics, field))
                        && self.qualifier.is_none()
                        && self.name == let_name(ast, value)
                        && Arc::ptr_eq(&self.value_type, &output.value_type)
                        && in_lets(value)
                        && in_fields(field)
                        && in_outputs(output)
                }
                _ => false,
            },
        };
        assert!(
            valid,
            "ValueError: Window input binding lost its exact target authority."
        );
    }
}

/// py: `_project/project_joined_windows.py:233`
pub struct ProjectJoinedWindowInputNamespace {
    pub aggregation: std::sync::Arc<
        crate::_project::project_joined_aggregation::ProjectConcreteJoinedAggregation,
    >,
    pub bindings: Vec<
        std::sync::Arc<crate::_project::project_joined_windows::ProjectJoinedWindowInputBinding>,
    >,
    pub post_aggregate: std::sync::Arc<
        crate::_project::project_joined_aggregation::ProjectJoinedPostAggregateNamespace,
    >,
}
impl PartialEq for ProjectJoinedWindowInputNamespace {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectJoinedWindowInputNamespace {}
impl std::hash::Hash for ProjectJoinedWindowInputNamespace {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectJoinedWindowInputNamespace {
    /// py: line 233 (the `__post_init__` of line 249 checks and sets `post_aggregate`)
    pub fn new(
        ast: &Ast,
        aggregation: &Arc<ProjectConcreteJoinedAggregation>,
        bindings: Vec<Arc<ProjectJoinedWindowInputBinding>>,
    ) -> Result<Arc<Self>, pyvalue::PyError> {
        if !(bindings
            .iter()
            .all(|binding| Arc::ptr_eq(&binding.aggregation, aggregation)))
        {
            return Err(crate::_project::model::value_error(
                "Window input namespace requires exact Slice-9 bindings.",
            ));
        }
        let unique: BTreeSet<_> = bindings.iter().map(Arc::as_ptr).collect();
        if !(unique.len() == bindings.len()) {
            return Err(crate::_project::model::value_error(
                "Window input namespace cannot repeat one occurrence.",
            ));
        }
        let expected = _window_input_bindings(ast, aggregation)?;
        if !(bindings.len() == expected.len()
            && bindings.iter().zip(&expected).all(|(actual, retained)| {
                actual.kind == retained.kind
                    && actual.name == retained.name
                    && actual.qualifier == retained.qualifier
                    && Arc::ptr_eq(&actual.value_type, &retained.value_type)
                    && same(&actual.joined_field, &retained.joined_field)
                    && same(&actual.let_value, &retained.let_value)
                    && same(&actual.stage_output, &retained.stage_output)
            }))
        {
            return Err(crate::_project::model::value_error(
                "Window input namespace must be complete and ordered.",
            ));
        }
        Ok(Arc::new(Self {
            aggregation: Arc::clone(aggregation),
            bindings,
            post_aggregate: Arc::clone(&aggregation.post_aggregate),
        }))
    }
    /// py: line 275 — the complete exact lookup bucket without a winner fallback.
    pub fn candidates(
        &self,
        ast: &Ast,
        expression: &crate::py::NameExprOrDottedNameExpr,
    ) -> Vec<std::sync::Arc<crate::_project::project_joined_windows::ProjectJoinedWindowInputBinding>>
    {
        match *expression {
            NameExprOrDottedNameExpr::NameExpr(id) => {
                let name = &ast.get(id).name;
                self.bindings
                    .iter()
                    .filter(|binding| &binding.name == name)
                    .cloned()
                    .collect()
            }
            NameExprOrDottedNameExpr::DottedNameExpr(id) => {
                let [qualifier, name] = ast.get(id).parts.as_slice() else {
                    return Vec::new();
                };
                self.bindings
                    .iter()
                    .filter(|binding| {
                        binding.qualifier.as_ref() == Some(qualifier) && &binding.name == name
                    })
                    .cloned()
                    .collect()
            }
        }
    }
}

/// py: `_project/project_joined_windows.py:298`
pub struct ProjectJoinedWindowInputResolution {
    pub namespace:
        std::sync::Arc<crate::_project::project_joined_windows::ProjectJoinedWindowInputNamespace>,
    pub expression: crate::py::NameExprOrDottedNameExpr,
    pub candidates: Vec<
        std::sync::Arc<crate::_project::project_joined_windows::ProjectJoinedWindowInputBinding>,
    >,
    pub status:
        crate::_project::module_semantic_fact_preservation::ProjectModuleCandidateBucketStatus,
    pub target: Option<
        std::sync::Arc<crate::_project::project_joined_windows::ProjectJoinedWindowInputBinding>,
    >,
}
impl PartialEq for ProjectJoinedWindowInputResolution {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectJoinedWindowInputResolution {}
impl std::hash::Hash for ProjectJoinedWindowInputResolution {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectJoinedWindowInputResolution {
    /// py: line 298 (the `__post_init__` of line 315 sets `status` and `target`)
    pub fn new(
        ast: &Ast,
        namespace: &Arc<ProjectJoinedWindowInputNamespace>,
        expression: NameExprOrDottedNameExpr,
        candidates: Vec<Arc<ProjectJoinedWindowInputBinding>>,
    ) -> Arc<Self> {
        let expected = namespace.candidates(ast, &expression);
        assert!(
            candidates.len() == expected.len()
                && candidates
                    .iter()
                    .zip(&expected)
                    .all(|(a, b)| Arc::ptr_eq(a, b)),
            "ValueError: Window input candidates must be complete and ordered."
        );
        let (status, target) = window_reference_bucket(&candidates);
        Arc::new(Self {
            namespace: Arc::clone(namespace),
            expression,
            candidates,
            status,
            target,
        })
    }
}

/// A window or QUALIFY reference candidate: what `window_reference_bucket` asks of it.
pub trait WindowReferenceCandidate: Clone {
    /// A pre-window binding of a computed LET determinant's grouped output.
    fn computed_group_key_output(&self) -> bool;
}
impl WindowReferenceCandidate for Arc<ProjectJoinedWindowInputBinding> {
    fn computed_group_key_output(&self) -> bool {
        self.stage_output.as_ref().is_some_and(|output| {
            matches!(
                output.group_key,
                Some(ProjectJoinedAnyGroupKey::ProjectJoinedComputedGroupKeyOccurrence(_))
            )
        })
    }
}

/// py: `_project/project_joined_windows.py:327` — the 0/1/N status and sole target of a window
/// or QUALIFY reference. A computed LET determinant's output orders the grouped result but stays
/// outside window and QUALIFY expressions: its sole bucket is BLOCKED.
pub fn window_reference_bucket<T: WindowReferenceCandidate>(
    candidates: &[T],
) -> (
    crate::_project::module_semantic_fact_preservation::ProjectModuleCandidateBucketStatus,
    Option<T>,
) {
    let [target] = candidates else {
        return if candidates.is_empty() {
            (ProjectModuleCandidateBucketStatus::Absent, None)
        } else {
            (ProjectModuleCandidateBucketStatus::Ambiguous, None)
        };
    };
    if target.computed_group_key_output() {
        return (ProjectModuleCandidateBucketStatus::Blocked, None);
    }
    (
        ProjectModuleCandidateBucketStatus::Concrete,
        Some(target.clone()),
    )
}

/// py: `_project/project_joined_windows.py:353`
pub fn _visible_field_qualifier(
    result: &std::sync::Arc<
        crate::_project::project_joined_aggregation::ProjectConcreteJoinedAggregation,
    >,
    field_semantics: &std::sync::Arc<
        crate::_project::project_joined_row_semantics::ProjectJoinedRowFieldSemantics,
    >,
) -> String {
    let scalar_field = &field_semantics.scalar_field;
    let matches: Vec<String> = result
        .input_filter
        .namespace
        .bindings()
        .iter()
        .filter(|retained| contains(&retained.fields, scalar_field))
        .map(|retained| retained.binding.name.clone())
        .collect();
    let [qualifier] = matches.as_slice() else {
        panic!("ValueError: Visible joined field requires one authored binding.");
    };
    qualifier.clone()
}

/// py: `_project/project_joined_windows.py:368`
pub fn _field_backed_let(
    ast: &Ast,
    result: &std::sync::Arc<
        crate::_project::project_joined_aggregation::ProjectConcreteJoinedAggregation,
    >,
    value: &std::sync::Arc<crate::_project::project_scalar_namespaces::ProjectJoinedLetValue>,
) -> Result<
    Option<
        std::sync::Arc<
            crate::_project::project_joined_row_semantics::ProjectJoinedRowFieldSemantics,
        >,
    >,
    pyvalue::PyError,
> {
    let Some(leaf) = direct_leaf(value.occurrence.expression) else {
        return Ok(None);
    };
    let (_, field_semantics, computed) =
        aggregation::_direct_field_resolution(ast, &result.input_filter, &leaf, true)?;
    Ok(if computed { None } else { field_semantics })
}

/// py: `_project/project_joined_windows.py:384`
pub fn _window_input_bindings(
    ast: &Ast,
    result: &std::sync::Arc<
        crate::_project::project_joined_aggregation::ProjectConcreteJoinedAggregation,
    >,
) -> Result<
    Vec<std::sync::Arc<crate::_project::project_joined_windows::ProjectJoinedWindowInputBinding>>,
    pyvalue::PyError,
> {
    use ProjectJoinedWindowInputBindingKind as K;
    let binding =
        |name: String,
         qualifier: Option<String>,
         kind: K,
         value_type: &Arc<ValueType>,
         joined_field: Option<Arc<ProjectJoinedRowFieldSemantics>>,
         let_value: Option<&Arc<ProjectJoinedLetValue>>,
         stage_output: Option<&Arc<ProjectJoinedStageOutputOccurrence>>| {
            let binding = ProjectJoinedWindowInputBinding {
                aggregation: Arc::clone(result),
                name,
                qualifier,
                kind,
                value_type: Arc::clone(value_type),
                joined_field,
                let_value: let_value.cloned(),
                stage_output: stage_output.cloned(),
            };
            binding.__post_init__(ast);
            Arc::new(binding)
        };
    let mut bindings = Vec::new();
    let namespace = &result.input_filter.namespace;
    if result.mode == ProjectJoinedAggregationMode::Absent {
        for scalar_field in namespace.visible_fields() {
            let field_semantics =
                aggregation::_field_semantics(&result.input_filter, &scalar_field)?;
            bindings.push(binding(
                scalar_field.evidence.name.clone(),
                Some(_visible_field_qualifier(result, &field_semantics)),
                K::JoinedField,
                &scalar_field.value_type,
                Some(field_semantics),
                None,
                None,
            ));
        }
        for value in &namespace.let_values {
            if let Some(field_semantics) = _field_backed_let(ast, result, value)? {
                bindings.push(binding(
                    let_name(ast, value),
                    None,
                    K::FieldBackedLet,
                    &value.value_type,
                    Some(field_semantics),
                    Some(value),
                    None,
                ));
            }
        }
    } else {
        for output in &result.stage_outputs {
            // A computed determinant's output is bound here for grouped ORDER
            // BY; window and QUALIFY lookups block it (window_reference_bucket).
            let kind = if output.role == ProjectJoinedStageOutputRole::GroupKey {
                K::GroupKey
            } else {
                K::AggregateResult
            };
            bindings.push(binding(
                output.output_name.clone(),
                None,
                kind,
                &output.value_type,
                None,
                None,
                Some(output),
            ));
        }
        let group_outputs: Vec<_> = result
            .stage_outputs
            .iter()
            .filter(|output| output.role == ProjectJoinedStageOutputRole::GroupKey)
            .collect();
        for value in &namespace.let_values {
            let field_semantics = _field_backed_let(ast, result, value)?;
            let matches: Vec<_> = group_outputs
                .iter()
                .filter(|output| match (&output.group_key, &field_semantics) {
                    (
                        Some(ProjectJoinedAnyGroupKey::ProjectJoinedGroupKeyOccurrence(key)),
                        Some(field),
                    ) => Arc::ptr_eq(&key.field_semantics, field),
                    _ => false,
                })
                .collect();
            if let [output] = matches.as_slice() {
                bindings.push(binding(
                    let_name(ast, value),
                    None,
                    K::GroupKeyBackedLet,
                    &output.value_type,
                    field_semantics,
                    Some(value),
                    Some(output),
                ));
            }
        }
    }
    Ok(bindings)
}

/// py: `_project/project_joined_windows.py:465` — the exact pre-window namespace without a
/// joined RowSchema.
pub fn build_project_joined_window_input_namespace(
    ast: &Ast,
    result: &std::sync::Arc<
        crate::_project::project_joined_aggregation::ProjectConcreteJoinedAggregation,
    >,
) -> Result<
    std::sync::Arc<crate::_project::project_joined_windows::ProjectJoinedWindowInputNamespace>,
    pyvalue::PyError,
> {
    ProjectJoinedWindowInputNamespace::new(ast, result, _window_input_bindings(ast, result)?)
}

/// py: `_project/project_joined_windows.py:478`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectWindowComputationSiteKind {
    /// `SELECTED_OUTPUT`
    SelectedOutput,
    /// `HIDDEN_INLINE`
    HiddenInline,
}
impl ProjectWindowComputationSiteKind {
    pub const ALL: &'static [Self] = &[Self::SelectedOutput, Self::HiddenInline];
    pub fn value(self) -> &'static str {
        match self {
            Self::SelectedOutput => "selected_output",
            Self::HiddenInline => "hidden_inline",
        }
    }
}
impl PartialOrd for ProjectWindowComputationSiteKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectWindowComputationSiteKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_joined_windows.py:486`
pub struct ProjectWindowComputationSite {
    pub kind: crate::_project::project_joined_windows::ProjectWindowComputationSiteKind,
    pub root:
        crate::py::ProjectConcreteJoinedAggregationOrProjectConcreteJoinedWindowStageEtc863fda,
    pub expression: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::WindowExpr>,
    pub item: Option<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SelectItem>>,
    pub selected_output_ordinal: Option<i64>,
    pub occurrence: Option<
        std::sync::Arc<pietto_semantic::semantic::window_semantics::WindowOccurrenceIdentity>,
    >,
}
impl PartialEq for ProjectWindowComputationSite {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectWindowComputationSite {}
impl std::hash::Hash for ProjectWindowComputationSite {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectWindowComputationSite {
    /// py: line 500
    pub fn __post_init__(&self, ast: &Ast) {
        let valid = match (self.kind, &self.root) {
            (
                ProjectWindowComputationSiteKind::SelectedOutput,
                SiteRoot::ProjectConcreteJoinedAggregation(root),
            ) => {
                let definition = _definition(root);
                let items = select_items(ast, &definition);
                match (self.item, self.selected_output_ordinal, &self.occurrence) {
                    (Some(item), Some(ordinal), Some(occurrence)) => {
                        usize::try_from(ordinal)
                            .ok()
                            .and_then(|position| items.get(position))
                            .is_some_and(|selected| *selected == item)
                            && ast.get(item).expression == Expr::from(self.expression)
                            && occurrence.source_id == _query_block(root).source_id
                            && occurrence.relation_name == definition_name(ast, &definition)
                            && occurrence.selected_output_ordinal == ordinal
                            && occurrence.span == ast.get(self.expression).span
                    }
                    _ => false,
                }
            }
            (ProjectWindowComputationSiteKind::SelectedOutput, _) => {
                panic!("TypeError: Selected window site requires exact Slice-9 input.")
            }
            (ProjectWindowComputationSiteKind::HiddenInline, root) => {
                matches!(root, SiteRoot::ProjectConcreteJoinedWindowStage(_))
                    && ast.get(self.expression).use_kind == WindowUseKind::Inline
                    && self.item.is_none()
                    && self.selected_output_ordinal.is_none()
                    && self.occurrence.is_none()
            }
        };
        assert!(
            valid,
            "ValueError: Window computation site lost its exact identity law."
        );
    }
    /// py: line 535
    pub fn input_aggregation(
        &self,
    ) -> std::sync::Arc<crate::_project::project_joined_aggregation::ProjectConcreteJoinedAggregation>
    {
        match &self.root {
            SiteRoot::ProjectConcreteJoinedAggregation(root) => Arc::clone(root),
            SiteRoot::ProjectConcreteJoinedWindowStage(stage) => {
                Arc::clone(&stage.input_aggregation)
            }
        }
    }
}

/// py: `_project/project_joined_windows.py:543`
pub struct ProjectWindowDependencyOccurrence {
    pub site: std::sync::Arc<crate::_project::project_joined_windows::ProjectWindowComputationSite>,
    pub global_ordinal: i64,
    pub role_ordinal: i64,
    pub role: crate::_project::window_semantics::WindowDependencyRole,
    pub expression: pietto_ast::ast_nodes::Expr,
    pub target:
        crate::py::ProjectJoinedWindowInputNamespaceOrProjectJoinedWindowInputBindingEtcfe7e2a,
    pub location: std::sync::Arc<pietto_diag::errors::SourceLocation>,
}
impl PartialEq for ProjectWindowDependencyOccurrence {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectWindowDependencyOccurrence {}
impl std::hash::Hash for ProjectWindowDependencyOccurrence {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectWindowDependencyOccurrence {
    /// py: line 558
    pub fn __post_init__(&self, ast: &Ast) {
        assert!(
            self.global_ordinal >= 0 && self.role_ordinal >= 0,
            "ValueError: Window dependency ordinals and site must be exact."
        );
        assert!(
            *self.location == *_source_location(ast, self.expression),
            "ValueError: Window dependency location must match its expression."
        );
        let input_aggregation = self.site.input_aggregation();
        let valid = match (&self.target, self.role) {
            (
                DependencyTarget::ProjectJoinedWindowInputNamespace(target),
                WindowDependencyRole::RelationInput,
            ) => Arc::ptr_eq(&target.aggregation, &input_aggregation),
            (DependencyTarget::ProjectJoinedWindowInputBinding(target), role) => {
                role != WindowDependencyRole::RelationInput
                    && Arc::ptr_eq(&target.aggregation, &input_aggregation)
            }
            _ => false,
        };
        assert!(
            valid,
            "ValueError: Window dependency target must retain pre-window authority."
        );
    }
}

/// py: `_project/project_joined_windows.py:591`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum _Computation {
    WindowComputationAnalysis(
        std::sync::Arc<pietto_semantic::semantic::window_semantics::WindowComputationAnalysis>,
    ),
    AggregateWindowComputation(
        std::sync::Arc<pietto_semantic::semantic::window_semantics::AggregateWindowComputation>,
    ),
}
impl _Computation {
    /// `analysis.expression`: the effective window expression.
    pub fn expression(&self) -> Id<WindowExpr> {
        match self {
            Self::WindowComputationAnalysis(analysis) => analysis.expression,
            Self::AggregateWindowComputation(analysis) => analysis.expression,
        }
    }
    /// `analysis.authored_expression`.
    pub fn authored_expression(&self) -> Id<WindowExpr> {
        match self {
            Self::WindowComputationAnalysis(analysis) => analysis.authored_expression(),
            Self::AggregateWindowComputation(analysis) => analysis.authored_expression(),
        }
    }
    /// `analysis.result`.
    pub fn result(&self) -> &Arc<WindowResultAvailability> {
        match self {
            Self::WindowComputationAnalysis(analysis) => &analysis.result,
            Self::AggregateWindowComputation(analysis) => &analysis.result,
        }
    }
    /// `analysis.validated_specification`.
    pub fn validated_specification(&self) -> &Arc<ValidatedWindowSpecification> {
        match self {
            Self::WindowComputationAnalysis(analysis) => &analysis.validated_specification,
            Self::AggregateWindowComputation(analysis) => &analysis.validated_specification,
        }
    }
    /// `analysis.resolved_named_use`.
    pub fn resolved_named_use(&self) -> Option<&Arc<ResolvedNamedWindowUse>> {
        match self {
            Self::WindowComputationAnalysis(analysis) => analysis.resolved_named_use.as_ref(),
            Self::AggregateWindowComputation(analysis) => analysis.resolved_named_use.as_ref(),
        }
    }
    /// `analysis.partition_bindings`.
    pub fn partition_bindings(&self) -> &[Arc<WindowPartitionFieldBinding>] {
        match self {
            Self::WindowComputationAnalysis(analysis) => &analysis.partition_bindings,
            Self::AggregateWindowComputation(analysis) => &analysis.partition_bindings,
        }
    }
    /// `analysis.order_bindings`.
    pub fn order_bindings(&self) -> &[Arc<WindowOrderFieldBinding>] {
        match self {
            Self::WindowComputationAnalysis(analysis) => &analysis.order_bindings,
            Self::AggregateWindowComputation(analysis) => &analysis.order_bindings,
        }
    }
    /// `self is other`.
    pub fn is(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::WindowComputationAnalysis(a), Self::WindowComputationAnalysis(b)) => {
                Arc::ptr_eq(a, b)
            }
            (Self::AggregateWindowComputation(a), Self::AggregateWindowComputation(b)) => {
                Arc::ptr_eq(a, b)
            }
            _ => false,
        }
    }
    /// The same object as the wider analysis union `_window_literal_range_diagnostics` takes.
    fn as_expression_analysis(
        &self,
    ) -> pietto_semantic::py::WindowExpressionAnalysisOrAggregateWindowAnalysisEtcddcd29 {
        use pietto_semantic::py::WindowExpressionAnalysisOrAggregateWindowAnalysisEtcddcd29 as A;
        match self {
            Self::WindowComputationAnalysis(analysis) => {
                A::WindowComputationAnalysis(Arc::clone(analysis))
            }
            Self::AggregateWindowComputation(analysis) => {
                A::AggregateWindowComputation(Arc::clone(analysis))
            }
        }
    }
}

/// py: `_project/project_joined_windows.py:595`
pub fn _modifiers(
    analysis: &crate::_project::project_joined_windows::_Computation,
) -> (
    Option<pietto_semantic::semantic::window_semantics::WindowNullTreatment>,
    bool,
    Option<pietto_semantic::semantic::window_semantics::WindowNthDirection>,
    bool,
) {
    match analysis {
        _Computation::AggregateWindowComputation(_) => (None, false, None, false),
        _Computation::WindowComputationAnalysis(analysis) => {
            let modifiers = &analysis.modifiers;
            (
                modifiers.null_treatment,
                modifiers.null_treatment_is_explicit(),
                modifiers.nth_direction,
                modifiers.nth_direction_is_explicit(),
            )
        }
    }
}

/// py: `_project/project_joined_windows.py:610` — target-neutral projection of the shared
/// computation semantics.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectWindowSemanticProvenance {
    pub analysis: crate::_project::project_joined_windows::_Computation,
    pub function_identity: std::sync::Arc<pietto_ast::window_identity::WindowFunctionIdentity>,
    pub use_kind: pietto_ast::ast_nodes::WindowUseKind,
    pub named_target:
        Option<std::sync::Arc<pietto_semantic::semantic::window_semantics::NamedWindowOccurrence>>,
    pub partition_origin: pietto_semantic::semantic::window_semantics::WindowComponentOrigin,
    pub order_origin: pietto_semantic::semantic::window_semantics::WindowComponentOrigin,
    pub frame_origin: pietto_semantic::semantic::window_semantics::WindowComponentOrigin,
    pub frame_applicability: pietto_semantic::semantic::window_semantics::WindowFrameApplicability,
    pub frame_unit: Option<pietto_ast::ast_nodes::WindowFrameUnit>,
    pub frame_start: Option<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::WindowFrameBound>>,
    pub frame_end: Option<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::WindowFrameBound>>,
    pub frame_exclusion: Option<pietto_semantic::semantic::window_semantics::WindowFrameExclusion>,
    pub null_treatment: Option<pietto_semantic::semantic::window_semantics::WindowNullTreatment>,
    pub null_treatment_is_explicit: bool,
    pub nth_direction: Option<pietto_semantic::semantic::window_semantics::WindowNthDirection>,
    pub nth_direction_is_explicit: bool,
}
impl ProjectWindowSemanticProvenance {
    /// py: line 630
    pub fn __post_init__(&self, ast: &Ast) {
        let expression = ast.get(self.analysis.expression());
        assert!(
            *self.function_identity == expression.identity
                && self.use_kind == ast.get(self.analysis.authored_expression()).use_kind,
            "ValueError: Window provenance must retain its common computation."
        );
        let expected = _semantic_provenance(ast, &self.analysis);
        assert!(
            *self == *expected,
            "ValueError: Window provenance must be an exact semantic projection."
        );
    }
}

/// py: `_project/project_joined_windows.py:667`
pub fn _semantic_provenance(
    ast: &Ast,
    analysis: &crate::_project::project_joined_windows::_Computation,
) -> std::sync::Arc<crate::_project::project_joined_windows::ProjectWindowSemanticProvenance> {
    let resolved = &analysis.validated_specification().resolved;
    let frame = &resolved.frame;
    let (null_treatment, null_explicit, nth_direction, nth_explicit) = _modifiers(analysis);
    let provenance = ProjectWindowSemanticProvenance {
        analysis: analysis.clone(),
        function_identity: Arc::new(ast.get(analysis.expression()).identity.clone()),
        use_kind: ast.get(analysis.authored_expression()).use_kind,
        named_target: analysis
            .resolved_named_use()
            .map(|named| Arc::clone(&named.composed.target_template.occurrence)),
        partition_origin: resolved.partition_origin,
        order_origin: resolved.ordering_origin,
        frame_origin: frame.origin,
        frame_applicability: frame.applicability,
        frame_unit: frame.unit,
        frame_start: frame.start,
        frame_end: frame.end,
        frame_exclusion: frame.exclusion,
        null_treatment,
        null_treatment_is_explicit: null_explicit,
        nth_direction,
        nth_direction_is_explicit: nth_explicit,
    };
    Arc::new(provenance)
}

/// py: `_project/project_joined_windows.py:696`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectWindowComputationNonConcreteReason {
    /// `NAMED_USE_NON_CONCRETE`
    NamedUseNonConcrete,
    /// `SEMANTIC_NON_CONCRETE`
    SemanticNonConcrete,
}
impl ProjectWindowComputationNonConcreteReason {
    pub const ALL: &'static [Self] = &[Self::NamedUseNonConcrete, Self::SemanticNonConcrete];
    pub fn value(self) -> &'static str {
        match self {
            Self::NamedUseNonConcrete => "named_use_non_concrete",
            Self::SemanticNonConcrete => "semantic_non_concrete",
        }
    }
}
impl PartialOrd for ProjectWindowComputationNonConcreteReason {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectWindowComputationNonConcreteReason {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_joined_windows.py:704`
pub struct ProjectConcreteWindowComputation {
    pub site: std::sync::Arc<crate::_project::project_joined_windows::ProjectWindowComputationSite>,
    pub input_namespace:
        std::sync::Arc<crate::_project::project_joined_windows::ProjectJoinedWindowInputNamespace>,
    pub resolutions: Vec<
        std::sync::Arc<crate::_project::project_joined_windows::ProjectJoinedWindowInputResolution>,
    >,
    pub analysis: crate::_project::project_joined_windows::_Computation,
    pub dependencies: Vec<
        std::sync::Arc<crate::_project::project_joined_windows::ProjectWindowDependencyOccurrence>,
    >,
    pub semantic_provenance:
        std::sync::Arc<crate::_project::project_joined_windows::ProjectWindowSemanticProvenance>,
    pub diagnostics: Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>>,
}
impl PartialEq for ProjectConcreteWindowComputation {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectConcreteWindowComputation {}
impl std::hash::Hash for ProjectConcreteWindowComputation {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectConcreteWindowComputation {
    /// py: line 723
    pub fn __post_init__(&self, ast: &Ast) {
        assert!(
            Arc::ptr_eq(
                &self.input_namespace.aggregation,
                &self.site.input_aggregation()
            ) && self.analysis.authored_expression() == self.site.expression
                && self.semantic_provenance.analysis.is(&self.analysis)
                && self
                    .resolutions
                    .iter()
                    .all(|resolution| Arc::ptr_eq(&resolution.namespace, &self.input_namespace))
                && self
                    .dependencies
                    .iter()
                    .all(|dependency| Arc::ptr_eq(&dependency.site, &self.site))
                && self
                    .diagnostics
                    .iter()
                    .all(|diagnostic| diagnostic.severity != Severity::Error),
            "ValueError: Concrete window computation requires exact authority."
        );
        let references = _input_reference_expressions(ast, self.analysis.expression());
        assert!(
            self.resolutions.len() == references.len()
                && self
                    .resolutions
                    .iter()
                    .zip(&references)
                    .all(|(resolution, reference)| resolution.expression == *reference),
            "ValueError: Window resolutions must cover exact input occurrences."
        );
        let expected: Vec<_> = _dependency_inputs(
            ast,
            &self.input_namespace,
            &self.resolutions,
            &self.analysis,
        )
        .into_iter()
        .flat_map(|(role, inputs)| {
            inputs
                .into_iter()
                .enumerate()
                .map(move |(ordinal, (expression, target))| (role, ordinal, expression, target))
        })
        .collect();
        assert!(
            self.dependencies.len() == expected.len()
                && self.dependencies.iter().zip(&expected).enumerate().all(
                    |(global_ordinal, (dependency, (role, role_ordinal, expression, target)))| {
                        usize::try_from(dependency.global_ordinal) == Ok(global_ordinal)
                            && dependency.role == *role
                            && usize::try_from(dependency.role_ordinal) == Ok(*role_ordinal)
                            && dependency.expression == *expression
                            && dependency.target == *target
                    }
                ),
            "ValueError: Window dependencies must retain exact role and targets."
        );
    }
}

/// py: `_project/project_joined_windows.py:786`
pub struct ProjectNonConcreteWindowComputation {
    pub site: std::sync::Arc<crate::_project::project_joined_windows::ProjectWindowComputationSite>,
    pub input_namespace:
        std::sync::Arc<crate::_project::project_joined_windows::ProjectJoinedWindowInputNamespace>,
    pub reason: crate::_project::project_joined_windows::ProjectWindowComputationNonConcreteReason,
    pub resolutions: Vec<
        std::sync::Arc<crate::_project::project_joined_windows::ProjectJoinedWindowInputResolution>,
    >,
    pub named_failure: Option<
        std::sync::Arc<
            pietto_semantic::semantic::window_semantics::NamedWindowUseResolutionFailure,
        >,
    >,
    pub semantic_failure: Option<
        std::sync::Arc<pietto_semantic::semantic::window_semantics::WindowComputationUnsupported>,
    >,
    pub diagnostics: Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>>,
    pub result_binding: (),
}
impl PartialEq for ProjectNonConcreteWindowComputation {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectNonConcreteWindowComputation {}
impl std::hash::Hash for ProjectNonConcreteWindowComputation {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectNonConcreteWindowComputation {
    /// py: line 811
    pub fn __post_init__(&self) {
        assert!(
            Arc::ptr_eq(
                &self.input_namespace.aggregation,
                &self.site.input_aggregation()
            ) && self
                .resolutions
                .iter()
                .all(|item| Arc::ptr_eq(&item.namespace, &self.input_namespace)),
            "ValueError: Window computation blocker requires exact evidence."
        );
        let valid = match self.reason {
            ProjectWindowComputationNonConcreteReason::NamedUseNonConcrete => {
                self.named_failure.is_some()
                    && self.semantic_failure.is_none()
                    && self.resolutions.is_empty()
            }
            ProjectWindowComputationNonConcreteReason::SemanticNonConcrete => {
                self.named_failure.is_none() && self.semantic_failure.is_some()
            }
        };
        assert!(
            valid,
            "ValueError: Window computation blocker reason must match evidence."
        );
    }
}

/// py: `_project/project_joined_windows.py:842`
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectWindowComputationResult {
    ProjectConcreteWindowComputation(
        std::sync::Arc<crate::_project::project_joined_windows::ProjectConcreteWindowComputation>,
    ),
    ProjectNonConcreteWindowComputation(
        std::sync::Arc<
            crate::_project::project_joined_windows::ProjectNonConcreteWindowComputation,
        >,
    ),
}
impl ProjectWindowComputationResult {
    /// `attempt.diagnostics`.
    pub fn diagnostics(&self) -> &[Arc<Diagnostic>] {
        match self {
            Self::ProjectConcreteWindowComputation(item) => &item.diagnostics,
            Self::ProjectNonConcreteWindowComputation(item) => &item.diagnostics,
        }
    }
}

/// py: `_project/project_joined_windows.py:847`
pub fn _source_location(
    ast: &pietto_ast::ast_nodes::Ast,
    expression: pietto_ast::ast_nodes::Expr,
) -> std::sync::Arc<pietto_diag::errors::SourceLocation> {
    let span = expr_span(ast, expression);
    Arc::new(SourceLocation::new(
        span.path.as_deref().cloned(),
        span.line.into(),
        span.column.into(),
        Some(span.end_line.into()),
        Some(span.end_column.into()),
    ))
}

/// py: `_project/project_joined_windows.py:858`
pub fn _input_reference_expressions(
    ast: &pietto_ast::ast_nodes::Ast,
    expression: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::WindowExpr>,
) -> Vec<crate::py::NameExprOrDottedNameExpr> {
    let window = ast.get(expression);
    let spec = ast.get(window.spec);
    let roots = ast
        .get(window.call)
        .arguments
        .iter()
        .copied()
        .chain(spec.partition_by.iter().copied())
        .chain(spec.order_by.iter().map(|item| ast.get(*item).expression));
    roots
        .flat_map(|root| scalar_field_reference_leaves(ast, root))
        .collect()
}

/// py: `_project/project_joined_windows.py:869`
pub fn _resolution_for(
    resolutions: &[std::sync::Arc<
        crate::_project::project_joined_windows::ProjectJoinedWindowInputResolution,
    >],
    expression: &crate::py::NameExprOrDottedNameExpr,
) -> std::sync::Arc<crate::_project::project_joined_windows::ProjectJoinedWindowInputBinding> {
    let matches: Vec<_> = resolutions
        .iter()
        .filter(|item| item.expression == *expression)
        .collect();
    match matches.as_slice() {
        [only] if only.target.is_some() => Arc::clone(only.target.as_ref().expect("checked")),
        _ => panic!("ValueError: Concrete window dependency requires one exact input target."),
    }
}

/// py: `_project/project_joined_windows.py:879`
pub fn _dependency_inputs(
    ast: &pietto_ast::ast_nodes::Ast,
    namespace: &std::sync::Arc<
        crate::_project::project_joined_windows::ProjectJoinedWindowInputNamespace,
    >,
    resolutions: &[std::sync::Arc<
        crate::_project::project_joined_windows::ProjectJoinedWindowInputResolution,
    >],
    analysis: &crate::_project::project_joined_windows::_Computation,
) -> Vec<(
    crate::_project::window_semantics::WindowDependencyRole,
    Vec<(
        pietto_ast::ast_nodes::Expr,
        crate::py::ProjectJoinedWindowInputNamespaceOrProjectJoinedWindowInputBindingEtcfe7e2a,
    )>,
)> {
    let call = ast.get(analysis.expression()).call;
    let mut argument_expressions: Vec<NameExprOrDottedNameExpr> = Vec::new();
    let mut default_expressions: Vec<NameExprOrDottedNameExpr> = Vec::new();
    match analysis {
        _Computation::AggregateWindowComputation(_) => {
            // An aggregate reads its one argument, a direct field, as a value.
            argument_expressions.extend(
                ast.get(call)
                    .arguments
                    .first()
                    .and_then(|value| direct_leaf(*value)),
            );
        }
        _Computation::WindowComputationAnalysis(analysis) => {
            if let Some(navigation) = &analysis.navigation {
                argument_expressions.extend(direct_value_leaf(&navigation.value_expression));
                default_expressions.extend(
                    navigation
                        .default_fact
                        .expression
                        .as_ref()
                        .and_then(direct_value_leaf),
                );
            } else if let Some(frame_value) = &analysis.frame_value {
                argument_expressions.extend(direct_value_leaf(&frame_value.value_expression));
            }
        }
    }
    let resolved = |leaves: Vec<NameExprOrDottedNameExpr>| -> Vec<(Expr, DependencyTarget)> {
        leaves
            .into_iter()
            .map(|leaf| {
                let target = _resolution_for(resolutions, &leaf);
                (
                    leaf_expr(&leaf),
                    DependencyTarget::ProjectJoinedWindowInputBinding(target),
                )
            })
            .collect()
    };
    let relation_input = if argument_expressions.is_empty() && default_expressions.is_empty() {
        vec![(
            Expr::from(call),
            DependencyTarget::ProjectJoinedWindowInputNamespace(Arc::clone(namespace)),
        )]
    } else {
        Vec::new()
    };
    let partitions = analysis
        .partition_bindings()
        .iter()
        .map(|binding| binding.expression.clone())
        .collect();
    let orders = analysis
        .order_bindings()
        .iter()
        .map(|binding| binding.expression(ast))
        .collect();
    vec![
        (WindowDependencyRole::RelationInput, relation_input),
        (
            WindowDependencyRole::WindowArgument,
            resolved(argument_expressions),
        ),
        (
            WindowDependencyRole::WindowDefault,
            resolved(default_expressions),
        ),
        (WindowDependencyRole::WindowPartition, resolved(partitions)),
        (WindowDependencyRole::WindowOrder, resolved(orders)),
    ]
}

/// py: `_project/project_joined_windows.py:962`
pub fn _dependencies(
    ast: &Ast,
    site: &std::sync::Arc<crate::_project::project_joined_windows::ProjectWindowComputationSite>,
    namespace: &std::sync::Arc<
        crate::_project::project_joined_windows::ProjectJoinedWindowInputNamespace,
    >,
    resolutions: &[std::sync::Arc<
        crate::_project::project_joined_windows::ProjectJoinedWindowInputResolution,
    >],
    analysis: &crate::_project::project_joined_windows::_Computation,
) -> Vec<std::sync::Arc<crate::_project::project_joined_windows::ProjectWindowDependencyOccurrence>>
{
    let mut dependencies: Vec<Arc<ProjectWindowDependencyOccurrence>> = Vec::new();
    for (role, role_inputs) in _dependency_inputs(ast, namespace, resolutions, analysis) {
        for (role_ordinal, (expression, target)) in role_inputs.into_iter().enumerate() {
            let dependency = ProjectWindowDependencyOccurrence {
                site: Arc::clone(site),
                global_ordinal: i64::try_from(dependencies.len()).expect("ordinal fits"),
                role_ordinal: i64::try_from(role_ordinal).expect("ordinal fits"),
                role,
                expression,
                target,
                location: _source_location(ast, expression),
            };
            dependency.__post_init__(ast);
            dependencies.push(Arc::new(dependency));
        }
    }
    dependencies
}

/// py: `_project/project_joined_windows.py:991` — report a window input read of more than one
/// joined field as a single file does, PIE-S2335 with each candidate in input order, in place
/// of the unknown field that typing it without a field reports.
pub fn _report_ambiguous_reads(
    ast: &Ast,
    diagnostics: &mut [std::sync::Arc<pietto_diag::errors::Diagnostic>],
    resolutions: &[std::sync::Arc<
        crate::_project::project_joined_windows::ProjectJoinedWindowInputResolution,
    >],
) {
    for resolution in resolutions {
        let candidates = &resolution.candidates;
        if candidates.len() < 2
            || candidates.iter().any(|candidate| {
                candidate.qualifier.is_none()
                    || candidate.kind != ProjectJoinedWindowInputBindingKind::JoinedField
            })
        {
            continue;
        }
        let expression = &resolution.expression;
        let span = expr_span(ast, leaf_expr(expression));
        let path = span.path.as_deref().cloned();
        for diagnostic in diagnostics.iter_mut() {
            let location = &diagnostic.location;
            if diagnostic.code == "PIE-S2102"
                && location.path == path
                && location.line == i64::from(span.line)
                && location.column == i64::from(span.column)
            {
                let names: Vec<String> = candidates
                    .iter()
                    .map(|item| {
                        format!(
                            "{}.{}",
                            item.qualifier.as_deref().expect("checked above"),
                            item.name
                        )
                    })
                    .collect();
                *diagnostic = semantic_joins::_diagnostic(
                    &span.clone(),
                    "PIE-S2335",
                    &format!(
                        "Ambiguous field: {}; write {}",
                        semantic_joins::_text(ast, expression),
                        semantic_joins::_or_names(&names)
                    ),
                );
            }
        }
    }
}

/// The bare reads of a window over grouped JOIN rows that a single file refuses: a field of more
/// than one input (PIE-S2335), or the name of a field and of an output that is not that field's
/// group key (PIE-S2102).
fn _ambiguous_group_reads(
    ast: &Ast,
    namespace: &ProjectJoinedWindowInputNamespace,
    resolutions: &[Arc<ProjectJoinedWindowInputResolution>],
) -> Vec<Arc<Diagnostic>> {
    if namespace.aggregation.mode != ProjectJoinedAggregationMode::Grouped {
        return Vec::new();
    }
    let inputs = &namespace.aggregation.input_filter.namespace;
    let environment = &inputs.binding_environment;
    let refused = |resolution: &Arc<ProjectJoinedWindowInputResolution>| {
        let NameExprOrDottedNameExpr::NameExpr(name) = resolution.expression else {
            return None;
        };
        let read = resolve_project_joined_scalar_reference(
            ast,
            environment,
            &Arc::new(ProjectScalarReferenceOccurrence::new(
                Arc::clone(&environment.scalar_environment),
                NameExprOrDottedNameExpr::NameExpr(name),
            )),
        );
        if read.status == ProjectModuleCandidateBucketStatus::Ambiguous {
            return Some(joined_read_diagnostic(ast, inputs, &read));
        }
        let field = read.target.as_ref()?;
        let output = resolution.target.as_ref()?.stage_output.as_ref()?;
        if matches!(&output.group_key,
            Some(ProjectJoinedAnyGroupKey::ProjectJoinedGroupKeyOccurrence(key))
                if Arc::ptr_eq(&key.field_semantics.scalar_field, field))
        {
            return None;
        }
        let input = environment
            .bindings
            .iter()
            .find(|input| input.fields.iter().any(|item| Arc::ptr_eq(item, field)))?;
        let qualified = format!("{}.{}", input.binding.name, field.evidence.name);
        Some(order_output_ambiguity_diagnostic(
            ast, name, &qualified, false,
        ))
    };
    resolutions.iter().filter_map(refused).collect()
}

/// py: `_project/project_joined_windows.py:1027`
pub fn _analyze_site(
    ast: &mut Ast,
    site: &std::sync::Arc<crate::_project::project_joined_windows::ProjectWindowComputationSite>,
    namespace: &std::sync::Arc<
        crate::_project::project_joined_windows::ProjectJoinedWindowInputNamespace,
    >,
    named_namespace: &std::sync::Arc<
        pietto_semantic::semantic::window_semantics::ResolvedNamedWindowNamespace,
    >,
) -> crate::_project::project_joined_windows::ProjectWindowComputationResult {
    use pietto_semantic::py::ComposedNamedWindowUseOrNamedWindowUseResolutionFailure as Composition;
    use pietto_semantic::py::WindowComputationAnalysisOrAggregateWindowComputationEtc306895 as Semantic;
    let expression = site.expression;
    let window = ast.get(expression).clone();
    let mut diagnostics: Vec<Arc<Diagnostic>> = Vec::new();
    let non_concrete = |reason,
                        resolutions: Vec<Arc<ProjectJoinedWindowInputResolution>>,
                        named_failure: Option<Arc<NamedWindowUseResolutionFailure>>,
                        semantic_failure: Option<Arc<WindowComputationUnsupported>>,
                        diagnostics: Vec<Arc<Diagnostic>>| {
        let result = ProjectNonConcreteWindowComputation {
            site: Arc::clone(site),
            input_namespace: Arc::clone(namespace),
            reason,
            resolutions,
            named_failure,
            semantic_failure,
            diagnostics,
            result_binding: (),
        };
        result.__post_init__();
        ProjectWindowComputationResult::ProjectNonConcreteWindowComputation(Arc::new(result))
    };
    let mut named_composition: Option<Arc<ComposedNamedWindowUse>> = None;
    if window.use_kind != WindowUseKind::Inline {
        let ordinal = site
            .selected_output_ordinal
            .expect("ValueError: Only selected sites may compose named windows.");
        match pietto_semantic::semantic::window_semantics::compose_named_window_use(
            ast,
            named_namespace,
            expression,
            ordinal,
        )
        .expect("compose_named_window_use raised")
        {
            Composition::NamedWindowUseResolutionFailure(failure) => {
                diagnostics.extend(named_window_resolution_diagnostics(
                    ast,
                    &pietto_semantic::py::NamedWindowResolutionFailureOrNamedWindowUseResolutionFailure::NamedWindowUseResolutionFailure(
                        Arc::clone(&failure),
                    ),
                ));
                return non_concrete(
                    ProjectWindowComputationNonConcreteReason::NamedUseNonConcrete,
                    Vec::new(),
                    Some(failure),
                    None,
                    diagnostics,
                );
            }
            Composition::ComposedNamedWindowUse(composition) => {
                named_composition = Some(composition);
            }
        }
    }

    let mut admission: Option<Arc<_WindowComputationAdmissionFailure>> = None;
    if site.kind == ProjectWindowComputationSiteKind::SelectedOutput {
        let item = site.item.expect("a selected site has its item");
        let definition = _definition(&site.input_aggregation());
        if ast.get(item).alias.is_none() {
            admission = Some(Arc::new(_WindowComputationAdmissionFailure::new(format!(
                "{} requires a direct selected output alias",
                window.identity.name
            ))));
        } else if _relation_has_forbidden_window_placement(
            ast,
            &semantic_definition(&definition),
            item,
        ) {
            admission = Some(Arc::new(_WindowComputationAdmissionFailure::silent(
                "window expression appears outside one direct selected output",
            )));
        }
    }
    if admission.is_none() && site.input_aggregation().mode == ProjectJoinedAggregationMode::Global
    {
        // Only a hidden window reaches this, as in a single file (PIE-S2103).
        admission = Some(Arc::clone(&_NO_GROUP_HIDDEN_WINDOW));
    }

    let mut value_types: IndexMap<Expr, Arc<ValueType>> = IndexMap::new();
    let mut resolutions: Vec<Arc<ProjectJoinedWindowInputResolution>> = Vec::new();
    let mut nested: Vec<Arc<Diagnostic>> = Vec::new();
    let mut prepare_inputs =
        |ast: &Ast, effective: Id<WindowExpr>, value_types: &mut IndexMap<Expr, Arc<ValueType>>| {
            resolutions = _input_reference_expressions(ast, effective)
                .into_iter()
                .map(|reference| {
                    let candidates = namespace.candidates(ast, &reference);
                    ProjectJoinedWindowInputResolution::new(ast, namespace, reference, candidates)
                })
                .collect();
            for resolution in &resolutions {
                let Some(target) = &resolution.target else {
                    continue;
                };
                value_types.insert(
                    leaf_expr(&resolution.expression),
                    Arc::clone(&target.value_type),
                );
                if let Some(joined_field) = &target.joined_field
                    && is_nested_relation_field(Some(&joined_field.scalar_field.evidence))
                {
                    // A collected relation has no value to order or partition by.
                    let input = site.input_aggregation();
                    nested.push(nested_reference_diagnostic(
                        ast,
                        leaf_expr(&resolution.expression),
                        &_definition(&input),
                        Some(Expr::from(expression)),
                        input.input_filter.entry.owner.let_position.is_some(),
                    ));
                }
            }
        };
    let lets = let_expressions(ast, &namespace.aggregation);
    let let_namespace = &namespace.aggregation.input_filter.namespace;
    let computed = computed_let_names(ast, &let_namespace.written_let_expressions(ast));
    let erroneous_lets = let_namespace.refused_names(ast);
    let semantic = analyze_window_computation(
        ast,
        expression,
        None,
        "",
        &mut value_types,
        &mut diagnostics,
        None,
        false,
        named_composition.as_ref(),
        admission.as_ref(),
        Some(&mut prepare_inputs),
        None,
        &computed,
        None,
        true,
        None,
        None,
        &erroneous_lets,
    );
    _report_ambiguous_reads(ast, &mut diagnostics, &resolutions);
    if namespace.aggregation.mode != ProjectJoinedAggregationMode::Grouped {
        let reads = resolutions.iter().filter(|item| item.target.is_none());
        hint_joined_reads(
            ast,
            let_namespace,
            reads.map(|item| &item.expression),
            &mut diagnostics,
        );
    }
    let unsupported = |reason: &str| {
        Arc::new(WindowComputationUnsupported {
            expression,
            identity: Arc::new(window.identity.clone()),
            reason: reason.to_owned(),
        })
    };
    let collisions = _ambiguous_group_reads(ast, namespace, &resolutions);
    // The error of a shared name stands for that of the unknown field that it is without it.
    diagnostics.retain(|item| {
        item.code != "PIE-S2102" || collisions.iter().all(|read| read.location != item.location)
    });
    let shared = "an output and an input field share a name";
    // As in a single file, the name of one input's field hides the window's other errors, and
    // that of several stands beside them.
    if collisions.iter().any(|item| item.code == "PIE-S2102") {
        return non_concrete(
            ProjectWindowComputationNonConcreteReason::SemanticNonConcrete,
            resolutions,
            None,
            Some(unsupported(shared)),
            collisions,
        );
    }
    let is_shared = !collisions.is_empty();
    let beside = |mut errors: Vec<Arc<Diagnostic>>| {
        if is_shared {
            errors.extend(collisions);
            errors.sort_by_key(|item| (item.location.line, item.location.column));
        }
        errors
    };
    if !nested.is_empty() {
        // A nested field read is its own error; what the kernel makes of its
        // unknown value is not reported beside it, and what it refuses before
        // reading it stays, each in its source place.
        let mut own: Vec<Arc<Diagnostic>> = Vec::new();
        let mut failure = unsupported("window input reads a nested relation field");
        if let Semantic::WindowComputationUnsupported(refused) = &semantic {
            let locations: Vec<Option<Arc<SourceLocation>>> = nested
                .iter()
                .map(|item| Some(Arc::clone(&item.location)))
                .collect();
            own = without_nested_window_refusal(
                ast,
                &diagnostics,
                refused.expression,
                &refused.reason,
                &locations,
            );
            if !own.is_empty() {
                failure = Arc::clone(refused);
            }
        }
        return non_concrete(
            ProjectWindowComputationNonConcreteReason::SemanticNonConcrete,
            resolutions,
            None,
            Some(failure),
            beside(with_nested_references(&own, &nested)),
        );
    }
    let analysis = match semantic {
        Semantic::WindowComputationUnsupported(refused) => {
            return non_concrete(
                ProjectWindowComputationNonConcreteReason::SemanticNonConcrete,
                resolutions,
                None,
                Some(refused),
                beside(diagnostics),
            );
        }
        Semantic::WindowComputationAnalysis(analysis) => {
            _Computation::WindowComputationAnalysis(analysis)
        }
        Semantic::AggregateWindowComputation(analysis) => {
            _Computation::AggregateWindowComputation(analysis)
        }
    };
    // A frame offset and a count literal are checked as in a single file (PIE-S2104).
    let refused = _window_literal_range_diagnostics(
        ast,
        expression,
        &analysis.as_expression_analysis(),
        None,
        &lets,
        &BTreeSet::new(),
    );
    if !refused.is_empty() {
        diagnostics.extend(refused);
        return non_concrete(
            ProjectWindowComputationNonConcreteReason::SemanticNonConcrete,
            resolutions,
            None,
            Some(unsupported(
                "window frame offset or count that no target emits",
            )),
            beside(diagnostics),
        );
    }
    if is_shared {
        return non_concrete(
            ProjectWindowComputationNonConcreteReason::SemanticNonConcrete,
            resolutions,
            None,
            Some(unsupported(shared)),
            beside(diagnostics),
        );
    }
    let dependencies = _dependencies(ast, site, namespace, &resolutions, &analysis);
    let semantic_provenance = _semantic_provenance(ast, &analysis);
    let computation = ProjectConcreteWindowComputation {
        site: Arc::clone(site),
        input_namespace: Arc::clone(namespace),
        resolutions,
        analysis,
        dependencies,
        semantic_provenance,
        diagnostics,
    };
    computation.semantic_provenance.__post_init__(ast);
    computation.__post_init__(ast);
    ProjectWindowComputationResult::ProjectConcreteWindowComputation(Arc::new(computation))
}

/// py: `_project/project_joined_windows.py:1208`
pub struct ProjectSelectedWindowResultBinding {
    pub computation:
        std::sync::Arc<crate::_project::project_joined_windows::ProjectConcreteWindowComputation>,
    pub item: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SelectItem>,
    pub selected_output_ordinal: i64,
    pub output_name: String,
    pub occurrence:
        std::sync::Arc<pietto_semantic::semantic::window_semantics::WindowOccurrenceIdentity>,
    pub value_type: std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
}
impl PartialEq for ProjectSelectedWindowResultBinding {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSelectedWindowResultBinding {}
impl std::hash::Hash for ProjectSelectedWindowResultBinding {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectSelectedWindowResultBinding {
    /// py: line 1208 (the `__post_init__` of line 1222 sets the `init=False` fields)
    pub fn new(ast: &Ast, computation: &Arc<ProjectConcreteWindowComputation>) -> Arc<Self> {
        let site = &computation.site;
        assert!(
            site.kind == ProjectWindowComputationSiteKind::SelectedOutput,
            "TypeError: Selected result binding requires a selected computation."
        );
        let item = site.item.expect("a selected site has its item");
        let ordinal = site
            .selected_output_ordinal
            .expect("a selected site has its ordinal");
        let occurrence = site
            .occurrence
            .clone()
            .expect("a selected site has its occurrence");
        let (Some(alias), Some(value_type)) = (
            ast.get(item).alias.clone(),
            computation.analysis.result().value_type.clone(),
        ) else {
            panic!("ValueError: Selected window result requires an exact alias and type.");
        };
        Arc::new(Self {
            computation: Arc::clone(computation),
            item,
            selected_output_ordinal: ordinal,
            output_name: alias,
            occurrence,
            value_type,
        })
    }
}

/// py: `_project/project_joined_windows.py:1251`
pub struct ProjectJoinedPostWindowNamespace {
    pub pre_window:
        std::sync::Arc<crate::_project::project_joined_windows::ProjectJoinedWindowInputNamespace>,
    pub selected_results: Vec<
        std::sync::Arc<crate::_project::project_joined_windows::ProjectSelectedWindowResultBinding>,
    >,
}
impl PartialEq for ProjectJoinedPostWindowNamespace {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectJoinedPostWindowNamespace {}
impl std::hash::Hash for ProjectJoinedPostWindowNamespace {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectJoinedPostWindowNamespace {
    /// py: line 1261
    pub fn __post_init__(&self) {
        assert!(
            self.selected_results
                .iter()
                .all(|result| Arc::ptr_eq(&result.computation.input_namespace, &self.pre_window)),
            "ValueError: Post-window namespace requires exact separate domains."
        );
        assert!(
            self.selected_results
                .windows(2)
                .all(|pair| { pair[0].selected_output_ordinal < pair[1].selected_output_ordinal }),
            "ValueError: Selected window results must retain source order."
        );
    }
    /// py: line 1278
    pub fn input_candidates(
        &self,
        name: &str,
    ) -> Vec<std::sync::Arc<crate::_project::project_joined_windows::ProjectJoinedWindowInputBinding>>
    {
        self.pre_window
            .bindings
            .iter()
            .filter(|binding| binding.name == name)
            .cloned()
            .collect()
    }
    /// py: line 1287
    pub fn selected_candidates(
        &self,
        name: &str,
    ) -> Vec<
        std::sync::Arc<crate::_project::project_joined_windows::ProjectSelectedWindowResultBinding>,
    > {
        self.selected_results
            .iter()
            .filter(|result| result.output_name == name)
            .cloned()
            .collect()
    }
}

/// py: `_project/project_joined_windows.py:1299`
pub struct ProjectJoinedWindowPreservationWitness {
    pub aggregation: std::sync::Arc<
        crate::_project::project_joined_aggregation::ProjectConcreteJoinedAggregation,
    >,
    pub input_filter_preservation: std::sync::Arc<
        crate::_project::project_joined_row_filter::ProjectJoinedRowFilterPreservationWitness,
    >,
    pub multiplicity: crate::_project::project_joined_row_filter::ProjectJoinedRowMultiplicity,
    pub filters_rows: bool,
    pub establishes_relation_order: bool,
}
impl PartialEq for ProjectJoinedWindowPreservationWitness {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectJoinedWindowPreservationWitness {}
impl std::hash::Hash for ProjectJoinedWindowPreservationWitness {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectJoinedWindowPreservationWitness {
    /// py: line 1299 (the `__post_init__` of line 1317 sets the `init=False` fields)
    pub fn new(aggregation: &Arc<ProjectConcreteJoinedAggregation>) -> Arc<Self> {
        let preservation: &Arc<ProjectJoinedRowFilterPreservationWitness> =
            &aggregation.input_filter.preservation;
        let multiplicity: ProjectJoinedRowMultiplicity = preservation.multiplicity;
        Arc::new(Self {
            aggregation: Arc::clone(aggregation),
            input_filter_preservation: Arc::clone(preservation),
            multiplicity,
            filters_rows: false,
            establishes_relation_order: false,
        })
    }
    /// py: line 1325
    pub fn intrinsic_grain(
        &self,
    ) -> Arc<crate::_project::project_ir_relational_properties::ProjectIRProvidedIntrinsicGrain>
    {
        self.input_filter_preservation.input_property_bridge.grain()
    }
    /// py: line 1329
    pub fn relation_ordering(
        &self,
    ) -> Arc<crate::_project::project_ir_joins::ProjectIRJoinUnavailableProperty> {
        self.input_filter_preservation
            .input_property_bridge
            .ordering()
    }
}

/// py: `_project/project_joined_windows.py:1333`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectJoinedWindowStageKind {
    /// `ABSENT`
    Absent,
    /// `WINDOW_EVALUATION`
    WindowEvaluation,
}
impl ProjectJoinedWindowStageKind {
    pub const ALL: &'static [Self] = &[Self::Absent, Self::WindowEvaluation];
    pub fn value(self) -> &'static str {
        match self {
            Self::Absent => "absent",
            Self::WindowEvaluation => "window_evaluation",
        }
    }
}
impl PartialOrd for ProjectJoinedWindowStageKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectJoinedWindowStageKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_joined_windows.py:1341`
pub struct ProjectConcreteJoinedWindowStage {
    pub aggregation_set:
        std::sync::Arc<crate::_project::project_joined_aggregation::ProjectJoinedAggregationSet>,
    pub input_aggregation: std::sync::Arc<
        crate::_project::project_joined_aggregation::ProjectConcreteJoinedAggregation,
    >,
    pub kind: crate::_project::project_joined_windows::ProjectJoinedWindowStageKind,
    pub named_namespace:
        std::sync::Arc<pietto_semantic::semantic::window_semantics::ResolvedNamedWindowNamespace>,
    pub pre_window:
        std::sync::Arc<crate::_project::project_joined_windows::ProjectJoinedWindowInputNamespace>,
    pub computations: Vec<
        std::sync::Arc<crate::_project::project_joined_windows::ProjectConcreteWindowComputation>,
    >,
    pub selected_results: Vec<
        std::sync::Arc<crate::_project::project_joined_windows::ProjectSelectedWindowResultBinding>,
    >,
    pub post_window:
        std::sync::Arc<crate::_project::project_joined_windows::ProjectJoinedPostWindowNamespace>,
    pub preservation: std::sync::Arc<
        crate::_project::project_joined_windows::ProjectJoinedWindowPreservationWitness,
    >,
    pub diagnostics: Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>>,
}
impl PartialEq for ProjectConcreteJoinedWindowStage {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectConcreteJoinedWindowStage {}
impl std::hash::Hash for ProjectConcreteJoinedWindowStage {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectConcreteJoinedWindowStage {
    /// py: line 1363
    pub fn __post_init__(&self, ast: &Ast) {
        let definition = _definition(&self.input_aggregation);
        let query_block: Arc<QueryBlockOccurrence> = _query_block(&self.input_aggregation);
        let selected_items: Vec<Id<SelectItem>> = select_items(ast, &definition)
            .iter()
            .copied()
            .filter(|item| matches!(ast.get(*item).expression, Expr::WindowExpr(_)))
            .collect();
        assert!(
            in_aggregation_set(&self.aggregation_set, &self.input_aggregation)
                && self.named_namespace.definition == semantic_definition(&definition)
                && Arc::ptr_eq(&self.named_namespace.query_block, &query_block)
                && Arc::ptr_eq(&self.pre_window.aggregation, &self.input_aggregation)
                && self.computations.len() == selected_items.len()
                && self
                    .computations
                    .iter()
                    .zip(&selected_items)
                    .all(|(computation, item)| computation.site.item == Some(*item))
                && self.selected_results.len() == self.computations.len()
                && self
                    .selected_results
                    .iter()
                    .zip(&self.computations)
                    .all(|(result, computation)| Arc::ptr_eq(&result.computation, computation))
                && Arc::ptr_eq(&self.post_window.pre_window, &self.pre_window)
                && self.post_window.selected_results.len() == self.selected_results.len()
                && self
                    .post_window
                    .selected_results
                    .iter()
                    .zip(&self.selected_results)
                    .all(|(a, b)| Arc::ptr_eq(a, b))
                && Arc::ptr_eq(&self.preservation.aggregation, &self.input_aggregation)
                && self
                    .diagnostics
                    .iter()
                    .all(|diagnostic| diagnostic.severity != Severity::Error),
            "ValueError: Concrete window stage requires complete exact authority."
        );
        match self.kind {
            ProjectJoinedWindowStageKind::Absent => assert!(
                self.computations.is_empty() && self.selected_results.is_empty(),
                "ValueError: Absent window stage cannot manufacture an operator."
            ),
            ProjectJoinedWindowStageKind::WindowEvaluation => assert!(
                !self.computations.is_empty()
                    && self.input_aggregation.mode != ProjectJoinedAggregationMode::Global,
                "ValueError: Window evaluation requires supported selected sites."
            ),
        }
    }
}

/// `any(input_aggregation is item for item in aggregation_set.results)`.
fn in_aggregation_set(
    aggregation_set: &ProjectJoinedAggregationSet,
    input_aggregation: &Arc<ProjectConcreteJoinedAggregation>,
) -> bool {
    aggregation_set.results.iter().any(|item| {
        matches!(item, ProjectJoinedAggregationResult::ProjectConcreteJoinedAggregation(item)
            if Arc::ptr_eq(item, input_aggregation))
    })
}

/// py: `_project/project_joined_windows.py:1409`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectJoinedWindowStageNonConcreteReason {
    /// `UPSTREAM_AGGREGATION_NON_CONCRETE`
    UpstreamAggregationNonConcrete,
    /// `NAMED_NAMESPACE_NON_CONCRETE`
    NamedNamespaceNonConcrete,
    /// `SELECTED_COMPUTATION_NON_CONCRETE`
    SelectedComputationNonConcrete,
}
impl ProjectJoinedWindowStageNonConcreteReason {
    pub const ALL: &'static [Self] = &[
        Self::UpstreamAggregationNonConcrete,
        Self::NamedNamespaceNonConcrete,
        Self::SelectedComputationNonConcrete,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::UpstreamAggregationNonConcrete => "upstream_aggregation_non_concrete",
            Self::NamedNamespaceNonConcrete => "named_namespace_non_concrete",
            Self::SelectedComputationNonConcrete => "selected_computation_non_concrete",
        }
    }
}
impl PartialOrd for ProjectJoinedWindowStageNonConcreteReason {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectJoinedWindowStageNonConcreteReason {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_joined_windows.py:1418`
pub struct ProjectNonConcreteJoinedWindowStage {
    pub aggregation_set:
        std::sync::Arc<crate::_project::project_joined_aggregation::ProjectJoinedAggregationSet>,
    pub input_aggregation:
        crate::_project::project_joined_aggregation::ProjectJoinedAggregationResult,
    pub reason: crate::_project::project_joined_windows::ProjectJoinedWindowStageNonConcreteReason,
    pub pre_window: Option<
        std::sync::Arc<crate::_project::project_joined_windows::ProjectJoinedWindowInputNamespace>,
    >,
    pub named_failure: Option<
        std::sync::Arc<pietto_semantic::semantic::window_semantics::NamedWindowResolutionFailure>,
    >,
    pub attempts: Vec<crate::_project::project_joined_windows::ProjectWindowComputationResult>,
    pub diagnostics: Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>>,
    pub post_window: (),
    pub selected_results: Vec<
        std::sync::Arc<crate::_project::project_joined_windows::ProjectSelectedWindowResultBinding>,
    >,
}
impl PartialEq for ProjectNonConcreteJoinedWindowStage {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectNonConcreteJoinedWindowStage {}
impl std::hash::Hash for ProjectNonConcreteJoinedWindowStage {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectNonConcreteJoinedWindowStage {
    /// py: line 1418 (the `__post_init__` of line 1452 checks the evidence)
    pub fn new(
        aggregation_set: &Arc<ProjectJoinedAggregationSet>,
        input_aggregation: &ProjectJoinedAggregationResult,
        reason: ProjectJoinedWindowStageNonConcreteReason,
        pre_window: Option<Arc<ProjectJoinedWindowInputNamespace>>,
        named_failure: Option<Arc<NamedWindowResolutionFailure>>,
        attempts: Vec<ProjectWindowComputationResult>,
        diagnostics: Vec<Arc<Diagnostic>>,
    ) -> Arc<Self> {
        use ProjectJoinedWindowStageNonConcreteReason as R;
        assert!(
            aggregation_set
                .results
                .iter()
                .any(|item| item == input_aggregation),
            "ValueError: Window stage terminal requires exact Slice-9 authority."
        );
        let concrete = matches!(
            input_aggregation,
            ProjectJoinedAggregationResult::ProjectConcreteJoinedAggregation(_)
        );
        let valid = match reason {
            R::UpstreamAggregationNonConcrete => {
                !concrete
                    && pre_window.is_none()
                    && named_failure.is_none()
                    && attempts.is_empty()
                    && diagnostics.is_empty()
            }
            R::NamedNamespaceNonConcrete => {
                concrete && pre_window.is_some() && named_failure.is_some() && attempts.is_empty()
            }
            R::SelectedComputationNonConcrete => {
                concrete
                    && pre_window.is_some()
                    && named_failure.is_none()
                    && attempts.iter().any(|item| {
                        matches!(
                            item,
                            ProjectWindowComputationResult::ProjectNonConcreteWindowComputation(_)
                        )
                    })
            }
        };
        assert!(
            valid,
            "ValueError: Window stage terminal reason must match its evidence."
        );
        Arc::new(Self {
            aggregation_set: Arc::clone(aggregation_set),
            input_aggregation: input_aggregation.clone(),
            reason,
            pre_window,
            named_failure,
            attempts,
            diagnostics,
            post_window: (),
            selected_results: Vec::new(),
        })
    }
}

/// py: `_project/project_joined_windows.py:1496`
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectJoinedWindowStageResult {
    ProjectConcreteJoinedWindowStage(
        std::sync::Arc<crate::_project::project_joined_windows::ProjectConcreteJoinedWindowStage>,
    ),
    ProjectNonConcreteJoinedWindowStage(
        std::sync::Arc<
            crate::_project::project_joined_windows::ProjectNonConcreteJoinedWindowStage,
        >,
    ),
}
impl ProjectJoinedWindowStageResult {
    /// `result.aggregation_set`.
    pub fn aggregation_set(&self) -> &Arc<ProjectJoinedAggregationSet> {
        match self {
            Self::ProjectConcreteJoinedWindowStage(stage) => &stage.aggregation_set,
            Self::ProjectNonConcreteJoinedWindowStage(stage) => &stage.aggregation_set,
        }
    }
    /// `result.input_aggregation is item`.
    pub fn has_input_aggregation(&self, item: &ProjectJoinedAggregationResult) -> bool {
        match (self, item) {
            (
                Self::ProjectConcreteJoinedWindowStage(stage),
                ProjectJoinedAggregationResult::ProjectConcreteJoinedAggregation(item),
            ) => Arc::ptr_eq(&stage.input_aggregation, item),
            (Self::ProjectNonConcreteJoinedWindowStage(stage), item) => {
                stage.input_aggregation == *item
            }
            _ => false,
        }
    }
}

/// py: `_project/project_joined_windows.py:1501` — one exact Slice-10 result without partial
/// downstream authority.
pub fn build_project_joined_window_stage(
    ast: &mut Ast,
    aggregation_set: &std::sync::Arc<
        crate::_project::project_joined_aggregation::ProjectJoinedAggregationSet,
    >,
    input_aggregation: &crate::_project::project_joined_aggregation::ProjectJoinedAggregationResult,
) -> Result<crate::_project::project_joined_windows::ProjectJoinedWindowStageResult, pyvalue::PyError>
{
    use ProjectJoinedWindowStageNonConcreteReason as R;
    if !(aggregation_set
        .results
        .iter()
        .any(|item| item == input_aggregation))
    {
        return Err(crate::_project::model::value_error(
            "Joined windows require exact Slice-9 membership.",
        ));
    }
    let terminal =
        |stage| Ok(ProjectJoinedWindowStageResult::ProjectNonConcreteJoinedWindowStage(stage));
    let ProjectJoinedAggregationResult::ProjectConcreteJoinedAggregation(concrete) =
        input_aggregation
    else {
        return terminal(ProjectNonConcreteJoinedWindowStage::new(
            aggregation_set,
            input_aggregation,
            R::UpstreamAggregationNonConcrete,
            None,
            None,
            Vec::new(),
            Vec::new(),
        ));
    };

    let definition = _definition(concrete);
    let pre_window = build_project_joined_window_input_namespace(ast, concrete)?;
    let named = match pietto_semantic::semantic::window_semantics::resolve_named_window_namespace_for_query_block(
        ast,
        &semantic_definition(&definition),
        &_query_block(concrete),
    )
    .expect("resolve_named_window_namespace_for_query_block raised")
    {
        pietto_semantic::py::ResolvedNamedWindowNamespaceOrNamedWindowResolutionFailure::NamedWindowResolutionFailure(failure) => {
            let diagnostics = named_window_resolution_diagnostics(
                    ast,
                &pietto_semantic::py::NamedWindowResolutionFailureOrNamedWindowUseResolutionFailure::NamedWindowResolutionFailure(
                    Arc::clone(&failure),
                ),
            );
            return terminal(ProjectNonConcreteJoinedWindowStage::new(
                aggregation_set,
                input_aggregation,
                R::NamedNamespaceNonConcrete,
                Some(pre_window),
                Some(failure),
                Vec::new(),
                diagnostics,
            ));
        }
        pietto_semantic::py::ResolvedNamedWindowNamespaceOrNamedWindowResolutionFailure::ResolvedNamedWindowNamespace(named) => named,
    };

    let relation_name = definition_name(ast, &definition).to_owned();
    let sites: Vec<Arc<ProjectWindowComputationSite>> = select_items(ast, &definition)
        .iter()
        .enumerate()
        .filter_map(|(ordinal, item)| {
            let Expr::WindowExpr(window) = ast.get(*item).expression else {
                return None;
            };
            let ordinal = i64::try_from(ordinal).expect("ordinal fits");
            let site = ProjectWindowComputationSite {
                kind: ProjectWindowComputationSiteKind::SelectedOutput,
                root: SiteRoot::ProjectConcreteJoinedAggregation(Arc::clone(concrete)),
                expression: window,
                item: Some(*item),
                selected_output_ordinal: Some(ordinal),
                occurrence: Some(Arc::new(WindowOccurrenceIdentity {
                    source_id: named.query_block.source_id.clone(),
                    relation_name: relation_name.clone(),
                    selected_output_ordinal: ordinal,
                    span: ast.get(window).span.clone(),
                })),
            };
            site.__post_init__(ast);
            Some(Arc::new(site))
        })
        .collect();
    let attempts: Vec<ProjectWindowComputationResult> = sites
        .iter()
        .map(|site| _analyze_site(ast, site, &pre_window, &named))
        .collect();
    let diagnostics: Vec<Arc<Diagnostic>> = attempts
        .iter()
        .flat_map(|attempt| attempt.diagnostics().iter().cloned())
        .collect();
    let mut computations = Vec::with_capacity(attempts.len());
    for attempt in &attempts {
        match attempt {
            ProjectWindowComputationResult::ProjectConcreteWindowComputation(computation) => {
                computations.push(Arc::clone(computation));
            }
            ProjectWindowComputationResult::ProjectNonConcreteWindowComputation(_) => {
                return terminal(ProjectNonConcreteJoinedWindowStage::new(
                    aggregation_set,
                    input_aggregation,
                    R::SelectedComputationNonConcrete,
                    Some(pre_window),
                    None,
                    attempts,
                    diagnostics,
                ));
            }
        }
    }
    let selected_results: Vec<_> = computations
        .iter()
        .map(|computation| ProjectSelectedWindowResultBinding::new(ast, computation))
        .collect();
    let post_window = ProjectJoinedPostWindowNamespace {
        pre_window: Arc::clone(&pre_window),
        selected_results: selected_results.clone(),
    };
    post_window.__post_init__();
    let stage = ProjectConcreteJoinedWindowStage {
        aggregation_set: Arc::clone(aggregation_set),
        input_aggregation: Arc::clone(concrete),
        kind: if computations.is_empty() {
            ProjectJoinedWindowStageKind::Absent
        } else {
            ProjectJoinedWindowStageKind::WindowEvaluation
        },
        named_namespace: named,
        pre_window,
        computations,
        selected_results,
        post_window: Arc::new(post_window),
        preservation: ProjectJoinedWindowPreservationWitness::new(concrete),
        diagnostics,
    };
    stage.__post_init__(ast);
    Ok(ProjectJoinedWindowStageResult::ProjectConcreteJoinedWindowStage(Arc::new(stage)))
}

/// py: `_project/project_joined_windows.py:1605`
pub struct ProjectJoinedWindowStageSet {
    pub aggregation_set:
        std::sync::Arc<crate::_project::project_joined_aggregation::ProjectJoinedAggregationSet>,
    pub results: Vec<crate::_project::project_joined_windows::ProjectJoinedWindowStageResult>,
}
impl PartialEq for ProjectJoinedWindowStageSet {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectJoinedWindowStageSet {}
impl std::hash::Hash for ProjectJoinedWindowStageSet {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectJoinedWindowStageSet {
    /// py: line 1615
    pub fn __post_init__(&self) {
        assert!(
            self.results.len() == self.aggregation_set.results.len()
                && self.results.iter().zip(&self.aggregation_set.results).all(
                    |(result, input_aggregation)| {
                        Arc::ptr_eq(result.aggregation_set(), &self.aggregation_set)
                            && result.has_input_aggregation(input_aggregation)
                    }
                ),
            "ValueError: Window stage set must retain canonical Slice-9 order."
        );
    }
}

/// py: `_project/project_joined_windows.py:1636` — one closed Slice-10 result per exact
/// Slice-9 result.
pub fn build_project_joined_window_stages(
    ast: &mut Ast,
    aggregation_set: &std::sync::Arc<
        crate::_project::project_joined_aggregation::ProjectJoinedAggregationSet,
    >,
) -> Result<
    std::sync::Arc<crate::_project::project_joined_windows::ProjectJoinedWindowStageSet>,
    pyvalue::PyError,
> {
    let set = ProjectJoinedWindowStageSet {
        aggregation_set: Arc::clone(aggregation_set),
        results: aggregation_set
            .results
            .iter()
            .map(|result| build_project_joined_window_stage(ast, aggregation_set, result))
            .collect::<Result<_, _>>()?,
    };
    set.__post_init__();
    Ok(Arc::new(set))
}

/// py: `_project/project_joined_windows.py:1652`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectHiddenWindowComputationNonConcreteReason {
    /// `NAMED_USE_FORBIDDEN`
    NamedUseForbidden,
}
impl ProjectHiddenWindowComputationNonConcreteReason {
    pub const ALL: &'static [Self] = &[Self::NamedUseForbidden];
    pub fn value(self) -> &'static str {
        match self {
            Self::NamedUseForbidden => "named_use_forbidden",
        }
    }
}
impl PartialOrd for ProjectHiddenWindowComputationNonConcreteReason {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectHiddenWindowComputationNonConcreteReason {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_joined_windows.py:1659`
pub struct ProjectNonConcreteHiddenWindowComputation {
    pub stage:
        std::sync::Arc<crate::_project::project_joined_windows::ProjectConcreteJoinedWindowStage>,
    pub expression: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::WindowExpr>,
    pub reason:
        crate::_project::project_joined_windows::ProjectHiddenWindowComputationNonConcreteReason,
    pub site: (),
    pub occurrence: (),
    pub result_binding: (),
}
impl PartialEq for ProjectNonConcreteHiddenWindowComputation {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectNonConcreteHiddenWindowComputation {}
impl std::hash::Hash for ProjectNonConcreteHiddenWindowComputation {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectNonConcreteHiddenWindowComputation {
    /// py: line 1673
    pub fn __post_init__(&self, ast: &Ast) {
        assert!(
            ast.get(self.expression).use_kind != WindowUseKind::Inline
                && self.reason
                    == ProjectHiddenWindowComputationNonConcreteReason::NamedUseForbidden,
            "ValueError: Hidden named-window rejection must retain exact input."
        );
    }
}

/// py: `_project/project_joined_windows.py:1684`
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectHiddenWindowComputationResult {
    ProjectConcreteWindowComputation(
        std::sync::Arc<crate::_project::project_joined_windows::ProjectConcreteWindowComputation>,
    ),
    ProjectNonConcreteWindowComputation(
        std::sync::Arc<
            crate::_project::project_joined_windows::ProjectNonConcreteWindowComputation,
        >,
    ),
    ProjectNonConcreteHiddenWindowComputation(
        std::sync::Arc<
            crate::_project::project_joined_windows::ProjectNonConcreteHiddenWindowComputation,
        >,
    ),
}

/// py: `_project/project_joined_windows.py:1691` — analyze one caller-supplied hidden inline
/// use without mutating the stage.
pub fn analyze_hidden_project_window_computation(
    ast: &mut pietto_ast::ast_nodes::Ast,
    stage: &std::sync::Arc<
        crate::_project::project_joined_windows::ProjectConcreteJoinedWindowStage,
    >,
    expression: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::WindowExpr>,
) -> crate::_project::project_joined_windows::ProjectHiddenWindowComputationResult {
    if ast.get(expression).use_kind != WindowUseKind::Inline {
        let rejected = ProjectNonConcreteHiddenWindowComputation {
            stage: Arc::clone(stage),
            expression,
            reason: ProjectHiddenWindowComputationNonConcreteReason::NamedUseForbidden,
            site: (),
            occurrence: (),
            result_binding: (),
        };
        rejected.__post_init__(ast);
        return ProjectHiddenWindowComputationResult::ProjectNonConcreteHiddenWindowComputation(
            Arc::new(rejected),
        );
    }
    let site = ProjectWindowComputationSite {
        kind: ProjectWindowComputationSiteKind::HiddenInline,
        root: SiteRoot::ProjectConcreteJoinedWindowStage(Arc::clone(stage)),
        expression,
        item: None,
        selected_output_ordinal: None,
        occurrence: None,
    };
    site.__post_init__(ast);
    match _analyze_site(
        ast,
        &Arc::new(site),
        &stage.pre_window,
        &stage.named_namespace,
    ) {
        ProjectWindowComputationResult::ProjectConcreteWindowComputation(item) => {
            ProjectHiddenWindowComputationResult::ProjectConcreteWindowComputation(item)
        }
        ProjectWindowComputationResult::ProjectNonConcreteWindowComputation(item) => {
            ProjectHiddenWindowComputationResult::ProjectNonConcreteWindowComputation(item)
        }
    }
}
