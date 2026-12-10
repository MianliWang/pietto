//! Mirror of `pietto._project.window_semantics` (`src/pietto/_project/window_semantics.py`, 929 lines; Pietto 191f0eed).
//!
//! Each carrier here has one constructor, `_build_window_result_project_fact`, which derives
//! every field from the one validated analysis and its input scope. It runs the value checks of
//! the `__post_init__`s of `WindowResultIdentity`, `WindowDependencyOccurrence` and
//! `WindowResultProjectFact` (with `_validate_target_result_role`), as Python's constructors do;
//! a failure there is a defect and panics with the exception name and Python's message. Python's
//! exact-type `TypeError`s have no Rust image (the fields are typed). The retained
//! computation's checks (`WindowComputationInput::__post_init__`,
//! `WindowDependencyOccurrence::_retention`) need the AST and run in the builder too;
//! `WindowSemanticProvenance`'s restate the builder's own derivation and are not ported
//! (blueprint 2.5). `_source_location` is `project_values::span_location`;
//! `WINDOW_ANALYSIS_TYPES` is the `WindowAnalysis` enum.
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
use pietto_ast::ast_nodes::{Ast, Expr, Id, WindowExpr, WindowUseKind};
use pietto_diag::errors::{Diagnostic, SourceLocation};
use pietto_semantic::semantic::expressions::Lets;
use pietto_semantic::semantic::model::ValueType;
use pietto_semantic::semantic::window_input_analysis::{
    WindowInputOriginKind, build_window_input_scope,
};
use pietto_semantic::semantic::window_semantics::{
    ResolvedNamedWindowUse, ValidatedWindowSpecification, WindowExpressionSemanticFact,
    WindowExpressionUnsupported,
};

use crate::_project::model::{
    ProjectRowFieldProvenance, ProjectRowFieldProvenanceKind, ProjectRowResultRole,
};
use crate::_project::project_values::{expression_span, span_location};
use crate::_project::row_dependency_graph::{
    ProjectRowDependencyNode, ProjectRowDependencyNodeKind,
};
use crate::py::{
    TableDefOrQueryDef, WindowAnalysisOrWindowExpressionUnsupported,
    WindowResultProjectFactOrWindowExpressionUnsupported,
};
use pyvalue::{PyError, PyErrorKind};

type Node = Arc<ProjectRowDependencyNode>;

fn value_error(message: &str) -> PyError {
    PyError {
        kind: PyErrorKind::ValueError,
        message: message.to_owned(),
    }
}

/// A builder-side check failed: a defect, raised as Python's exception text.
fn must(result: Result<(), PyError>) {
    if let Err(error) = result {
        panic!("{error}");
    }
}

/// py: `_project/window_semantics.py:63`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum WindowAnalysis {
    WindowExpressionAnalysis(
        std::sync::Arc<pietto_semantic::semantic::window_semantics::WindowExpressionAnalysis>,
    ),
    AggregateWindowAnalysis(
        std::sync::Arc<pietto_semantic::semantic::window_semantics::AggregateWindowAnalysis>,
    ),
}
impl WindowAnalysis {
    /// `analysis.semantic_fact`.
    pub fn semantic_fact(&self) -> &Arc<WindowExpressionSemanticFact> {
        match self {
            Self::WindowExpressionAnalysis(analysis) => &analysis.semantic_fact,
            Self::AggregateWindowAnalysis(analysis) => &analysis.semantic_fact,
        }
    }
    /// `analysis.authored_expression`.
    pub fn authored_expression(&self) -> Id<WindowExpr> {
        match self {
            Self::WindowExpressionAnalysis(analysis) => analysis.authored_expression(),
            Self::AggregateWindowAnalysis(analysis) => analysis.authored_expression(),
        }
    }
    /// `analysis.validated_specification`.
    pub fn validated_specification(&self) -> &Arc<ValidatedWindowSpecification> {
        match self {
            Self::WindowExpressionAnalysis(analysis) => &analysis.validated_specification,
            Self::AggregateWindowAnalysis(analysis) => &analysis.validated_specification,
        }
    }
    /// `analysis.resolved_named_use`.
    pub fn resolved_named_use(&self) -> Option<&Arc<ResolvedNamedWindowUse>> {
        match self {
            Self::WindowExpressionAnalysis(analysis) => analysis.resolved_named_use.as_ref(),
            Self::AggregateWindowAnalysis(analysis) => analysis.resolved_named_use.as_ref(),
        }
    }
    /// Python `is`: the same analysis object.
    pub fn is(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::WindowExpressionAnalysis(left), Self::WindowExpressionAnalysis(right)) => {
                Arc::ptr_eq(left, right)
            }
            (Self::AggregateWindowAnalysis(left), Self::AggregateWindowAnalysis(right)) => {
                Arc::ptr_eq(left, right)
            }
            _ => false,
        }
    }
}

/// py: `_project/window_semantics.py:66`
pub const VALUE_ARGUMENT_FUNCTIONS: &[&str] = &[
    "lag",
    "lead",
    "first_value",
    "last_value",
    "nth_value",
    "sum",
    "count",
    "avg",
    "min",
    "max",
];

/// py: `_project/window_semantics.py:73`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct WindowResultIdentity {
    pub definition: crate::py::TableDefOrQueryDef,
    pub output_name: String,
    pub occurrence:
        std::sync::Arc<pietto_semantic::semantic::window_semantics::WindowOccurrenceIdentity>,
    pub role: crate::_project::model::ProjectRowResultRole,
}
impl WindowResultIdentity {
    /// py: line 81 (its value checks).
    ///
    /// # Errors
    /// Python's `ValueError`.
    pub fn __post_init__(&self, ast: &Ast) -> Result<(), PyError> {
        // `not output_name.strip()`: empty or only `str.isspace` characters
        if (self.output_name.chars()).all(|c| pyvalue::unicode::is_space(c as u32)) {
            return Err(value_error("output_name must be nonblank"));
        }
        if self.role != ProjectRowResultRole::WindowResult {
            return Err(value_error(
                "window result identity role must be WINDOW_RESULT",
            ));
        }
        if relation_name(ast, &self.definition) != self.occurrence.relation_name {
            return Err(value_error(
                "definition name must equal occurrence relation_name",
            ));
        }
        Ok(())
    }
}

/// py: `_project/window_semantics.py:98`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WindowDependencyRole {
    /// `RELATION_INPUT`
    RelationInput,
    /// `WINDOW_ARGUMENT`
    WindowArgument,
    /// `WINDOW_DEFAULT`
    WindowDefault,
    /// `WINDOW_PARTITION`
    WindowPartition,
    /// `WINDOW_ORDER`
    WindowOrder,
}
impl WindowDependencyRole {
    pub const ALL: &'static [Self] = &[
        Self::RelationInput,
        Self::WindowArgument,
        Self::WindowDefault,
        Self::WindowPartition,
        Self::WindowOrder,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::RelationInput => "relation_input",
            Self::WindowArgument => "window_argument",
            Self::WindowDefault => "window_default",
            Self::WindowPartition => "window_partition",
            Self::WindowOrder => "window_order",
        }
    }
}
impl PartialOrd for WindowDependencyRole {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for WindowDependencyRole {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/window_semantics.py:109`
#[derive(Debug)]
pub struct WindowComputationInput {
    pub definition: crate::py::TableDefOrQueryDef,
    pub item: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SelectItem>,
    pub analysis: crate::_project::window_semantics::WindowAnalysis,
    pub scope: std::sync::Arc<pietto_semantic::semantic::window_input_analysis::WindowInputScope>,
    pub upstream_symbol: std::sync::Arc<crate::_project::model::ProjectSymbol>,
    pub project_schema: Option<std::sync::Arc<crate::_project::model::ProjectRowSchema>>,
    pub project_targets: Vec<crate::py::ProjectRowFieldOrLetBindingOrSelectItem>,
}
impl PartialEq for WindowComputationInput {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for WindowComputationInput {}
impl std::hash::Hash for WindowComputationInput {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl WindowComputationInput {
    /// py: line 120 (its value checks; the exact-type `TypeError`s are the Rust types).
    ///
    /// # Errors
    /// Python's `ValueError`.
    pub fn __post_init__(&self, ast: &Ast) -> Result<(), PyError> {
        let ordinal = self
            .analysis
            .semantic_fact()
            .occurrence
            .selected_output_ordinal;
        let items = match self.definition {
            TableDefOrQueryDef::TableDef(id) => &ast.get(id).select_items,
            TableDefOrQueryDef::QueryDef(id) => &ast.get(id).select_items,
        };
        let selected = usize::try_from(ordinal).ok().and_then(|i| items.get(i));
        let authored = Expr::WindowExpr(self.analysis.authored_expression());
        if selected != Some(&self.item) || ast.get(self.item).expression != authored {
            return Err(value_error(
                "Window computation input lost its authored occurrence",
            ));
        }
        match &self.project_schema {
            None if !self.project_targets.is_empty() => Err(value_error(
                "Window project targets require their input schema",
            )),
            Some(_) if self.project_targets.len() != self.scope.bindings.len() => Err(value_error(
                "Window project input correspondence must be complete",
            )),
            _ => Ok(()),
        }
    }
}

/// py: `_project/window_semantics.py:154`
///
/// `computation`, `expression` and `binding` are `compare=False, hash=False` (the
/// `_construction` retention), so equality and hashing skip them.
#[derive(Debug, Clone)]
pub struct WindowDependencyOccurrence {
    pub global_ordinal: i64,
    pub role_ordinal: i64,
    pub role: crate::_project::window_semantics::WindowDependencyRole,
    pub target: std::sync::Arc<crate::_project::row_dependency_graph::ProjectRowDependencyNode>,
    pub location: std::sync::Arc<pietto_diag::errors::SourceLocation>,
    pub target_result_role: Option<crate::_project::model::ProjectRowResultRole>,
    pub computation:
        Option<std::sync::Arc<crate::_project::window_semantics::WindowComputationInput>>,
    pub expression: Option<pietto_ast::ast_nodes::Expr>,
    pub binding: Option<
        std::sync::Arc<pietto_semantic::semantic::window_input_analysis::WindowInputBinding>,
    >,
}
impl WindowDependencyOccurrence {
    fn key(
        &self,
    ) -> (
        i64,
        i64,
        WindowDependencyRole,
        &ProjectRowDependencyNode,
        &SourceLocation,
        Option<ProjectRowResultRole>,
    ) {
        (
            self.global_ordinal,
            self.role_ordinal,
            self.role,
            &self.target,
            &self.location,
            self.target_result_role,
        )
    }
}
impl PartialEq for WindowDependencyOccurrence {
    fn eq(&self, other: &Self) -> bool {
        self.key() == other.key()
    }
}
impl Eq for WindowDependencyOccurrence {}
impl std::hash::Hash for WindowDependencyOccurrence {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.key().hash(state);
    }
}
impl WindowDependencyOccurrence {
    /// py: line 177 (its value checks). With a retained computation, Python also re-derives
    /// the source occurrence and binding the builder took them from: by construction here.
    ///
    /// # Errors
    /// Python's `ValueError`.
    pub fn __post_init__(&self) -> Result<(), PyError> {
        if self.global_ordinal < 0 {
            return Err(value_error("global_ordinal must be nonnegative"));
        }
        if self.role_ordinal < 0 {
            return Err(value_error("role_ordinal must be nonnegative"));
        }
        _validate_role_target(self.role, &self.target, self.target_result_role)?;
        if self.computation.is_none() && (self.expression.is_some() || self.binding.is_some()) {
            return Err(value_error(
                "Partial window dependency retention is invalid",
            ));
        }
        Ok(())
    }
}

impl WindowDependencyOccurrence {
    /// py: lines 222-268: `__post_init__`'s checks of a retained construction (the exact
    /// source occurrence, the scope's own binding, its admitted direct expression, original
    /// source and target, and result role); they need the AST, so they are a second call.
    ///
    /// # Errors
    /// Python's `ValueError`.
    pub fn _retention(&self, ast: &Ast) -> Result<(), PyError> {
        use WindowInputOriginKind as Origin;
        let Some(computation) = &self.computation else {
            return Ok(());
        };
        let sources =
            window_dependency_sources(ast, computation.analysis.semantic_fact().expression);
        let ordinal = usize::try_from(self.global_ordinal).ok();
        let exact = match (ordinal.and_then(|i| sources.get(i)), self.expression) {
            (Some(&(role, source)), Some(expression)) => {
                let earlier = sources[..ordinal.unwrap_or(0)].iter();
                role == self.role
                    && source == expression
                    && self.role_ordinal == earlier.filter(|(r, _)| *r == self.role).count() as i64
                    && *self.location == *span_location(expression_span(ast, expression))
            }
            _ => false,
        };
        let (true, Some(expression)) = (exact, self.expression) else {
            return Err(value_error(
                "Window dependency lost its exact source occurrence",
            ));
        };
        if self.role == WindowDependencyRole::RelationInput {
            return match self.binding {
                Some(_) => Err(value_error("Relation input cannot invent a field binding")),
                None => Ok(()),
            };
        }
        let scope = &computation.scope;
        let Some(binding) = (self.binding.as_ref())
            .filter(|binding| scope.bindings.iter().any(|b| Arc::ptr_eq(b, binding)))
        else {
            return Err(value_error(
                "Window dependency binding must belong to its exact scope",
            ));
        };
        let from = match computation.definition {
            TableDefOrQueryDef::TableDef(id) => ast.get(ast.get(id).from_clause),
            TableDefOrQueryDef::QueryDef(id) => ast.get(ast.get(id).from_clause),
        };
        let qualifier = (from.binding_name.as_deref())
            .filter(|name| !name.is_empty())
            .unwrap_or(&from.source_name);
        let source_name = match expression {
            Expr::NameExpr(id) => ast.get(id).name.as_str(),
            Expr::DottedNameExpr(id)
                if scope.allows_qualified_fields
                    && ast.get(id).parts.len() == 2
                    && ast.get(id).parts[0] == qualifier =>
            {
                ast.get(id).parts[1].as_str()
            }
            _ => {
                return Err(value_error(
                    "Window binding requires its admitted direct expression",
                ));
            }
        };
        let target_name = match binding.origin {
            Origin::UpstreamField => &self.target.field_name,
            Origin::LetBinding => &self.target.binding_name,
            Origin::GroupKey | Origin::AggregateResult => &self.target.output_name,
        };
        if source_name != binding.name || target_name.as_deref() != Some(&*binding.target_name) {
            return Err(value_error(
                "Window binding lost its original source and target",
            ));
        }
        let expected = match binding.origin {
            Origin::GroupKey => Some(ProjectRowResultRole::GroupKey),
            Origin::AggregateResult => Some(ProjectRowResultRole::AggregateResult),
            Origin::UpstreamField | Origin::LetBinding => None,
        };
        if self.target_result_role != expected {
            return Err(value_error(
                "Window dependency lost its original result role",
            ));
        }
        Ok(())
    }
}

/// py: `_project/window_semantics.py:272`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct WindowDependencyEdge {
    pub role: crate::_project::window_semantics::WindowDependencyRole,
    pub target: std::sync::Arc<crate::_project::row_dependency_graph::ProjectRowDependencyNode>,
    pub target_result_role: Option<crate::_project::model::ProjectRowResultRole>,
}
impl WindowDependencyEdge {
    /// py: line 279 (its value checks).
    ///
    /// # Errors
    /// Python's `ValueError`.
    pub fn __post_init__(&self) -> Result<(), PyError> {
        _validate_role_target(self.role, &self.target, self.target_result_role)
    }
}

/// The role and target checks the occurrence and the edge share (py: lines 201-212, 284-295).
fn _validate_role_target(
    role: WindowDependencyRole,
    target: &ProjectRowDependencyNode,
    target_result_role: Option<ProjectRowResultRole>,
) -> Result<(), PyError> {
    use ProjectRowDependencyNodeKind as Kind;
    if role == WindowDependencyRole::RelationInput {
        if target.kind != Kind::RelationInput {
            return Err(value_error(
                "RELATION_INPUT requires a relation-input target",
            ));
        }
    } else if !matches!(
        target.kind,
        Kind::UpstreamField | Kind::LetBinding | Kind::OutputField
    ) {
        return Err(value_error(
            "window expression dependencies require bounded field targets",
        ));
    }
    _validate_target_result_role(target, target_result_role)
}

/// py: `_project/window_semantics.py:330`
///
/// # Errors
/// Python's `ValueError`.
pub fn _validate_target_result_role(
    target: &ProjectRowDependencyNode,
    target_result_role: Option<ProjectRowResultRole>,
) -> Result<(), PyError> {
    if target.kind == ProjectRowDependencyNodeKind::OutputField {
        if !matches!(
            target_result_role,
            Some(ProjectRowResultRole::GroupKey | ProjectRowResultRole::AggregateResult)
        ) {
            return Err(value_error(
                "OUTPUT_FIELD window dependency requires GROUP_KEY or AGGREGATE_RESULT",
            ));
        }
        return Ok(());
    }
    if target_result_role.is_some() {
        return Err(value_error(
            "non-output window dependency forbids target_result_role",
        ));
    }
    Ok(())
}

/// py: `_project/window_semantics.py:298`
pub fn deduplicate_window_dependency_edges(
    occurrences: &[std::sync::Arc<crate::_project::window_semantics::WindowDependencyOccurrence>],
) -> Vec<std::sync::Arc<crate::_project::window_semantics::WindowDependencyEdge>> {
    let mut seen: IndexMap<(WindowDependencyRole, Node), Option<ProjectRowResultRole>> =
        IndexMap::new();
    let mut edges = Vec::new();
    for occurrence in occurrences {
        let key = (occurrence.role, occurrence.target.clone());
        if let Some(role) = seen.get(&key) {
            assert!(
                *role == occurrence.target_result_role,
                "ValueError: one role-target pair cannot carry conflicting roles"
            );
            continue;
        }
        seen.insert(key, occurrence.target_result_role);
        edges.push(Arc::new(WindowDependencyEdge {
            role: occurrence.role,
            target: occurrence.target.clone(),
            target_result_role: occurrence.target_result_role,
        }));
    }
    edges
}

/// py: `_project/window_semantics.py:348`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct WindowSemanticProvenance {
    pub analysis: crate::_project::window_semantics::WindowAnalysis,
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

/// py: `_project/window_semantics.py:414`
pub fn _analysis_modifiers(
    analysis: &crate::_project::window_semantics::WindowAnalysis,
) -> Option<
    std::sync::Arc<pietto_semantic::semantic::window_semantics::ResolvedWindowFunctionModifiers>,
> {
    let WindowAnalysis::WindowExpressionAnalysis(analysis) = analysis else {
        return None;
    };
    if let Some(fact) = &analysis.navigation_fact {
        return Some(fact.modifiers.clone());
    }
    analysis
        .frame_value_fact
        .as_ref()
        .map(|fact| fact.modifiers.clone())
}

/// py: `_project/window_semantics.py:426`
pub fn _window_semantic_provenance(
    ast: &Ast,
    analysis: &crate::_project::window_semantics::WindowAnalysis,
) -> std::sync::Arc<crate::_project::window_semantics::WindowSemanticProvenance> {
    let resolved = &analysis.validated_specification().resolved;
    let frame = &resolved.frame;
    let modifiers = _analysis_modifiers(analysis);
    Arc::new(WindowSemanticProvenance {
        analysis: analysis.clone(),
        function_identity: analysis.semantic_fact().identity.clone(),
        use_kind: ast.get(analysis.authored_expression()).use_kind,
        named_target: analysis
            .resolved_named_use()
            .map(|named| named.composed.target_template.occurrence.clone()),
        partition_origin: resolved.partition_origin,
        order_origin: resolved.ordering_origin,
        frame_origin: frame.origin,
        frame_applicability: frame.applicability,
        frame_unit: frame.unit,
        frame_start: frame.start,
        frame_end: frame.end,
        frame_exclusion: frame.exclusion,
        null_treatment: modifiers.as_ref().and_then(|item| item.null_treatment),
        null_treatment_is_explicit: modifiers
            .as_ref()
            .is_some_and(|item| item.null_treatment_is_explicit()),
        nth_direction: modifiers.as_ref().and_then(|item| item.nth_direction),
        nth_direction_is_explicit: modifiers
            .as_ref()
            .is_some_and(|item| item.nth_direction_is_explicit()),
    })
}

/// py: `_project/window_semantics.py:460`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct WindowResultProjectFact {
    pub semantic_fact:
        std::sync::Arc<pietto_semantic::semantic::window_semantics::WindowExpressionSemanticFact>,
    pub analysis: crate::_project::window_semantics::WindowAnalysis,
    pub semantic_provenance:
        std::sync::Arc<crate::_project::window_semantics::WindowSemanticProvenance>,
    pub result_identity: std::sync::Arc<crate::_project::window_semantics::WindowResultIdentity>,
    pub dependency_occurrences:
        Vec<std::sync::Arc<crate::_project::window_semantics::WindowDependencyOccurrence>>,
    pub dependency_edges:
        Vec<std::sync::Arc<crate::_project::window_semantics::WindowDependencyEdge>>,
    pub provenance: std::sync::Arc<crate::_project::model::ProjectRowFieldProvenance>,
}
impl WindowResultProjectFact {
    /// py: line 471 (its value checks).
    ///
    /// # Errors
    /// Python's `ValueError` (a conflicting role-target pair panics with it, as
    /// `deduplicate_window_dependency_edges` raises it).
    pub fn __post_init__(&self, ast: &Ast) -> Result<(), PyError> {
        use WindowDependencyRole as Role;
        if !Arc::ptr_eq(self.analysis.semantic_fact(), &self.semantic_fact) {
            return Err(value_error(
                "project window analysis must retain its semantic core",
            ));
        }
        if !self.semantic_provenance.analysis.is(&self.analysis) {
            return Err(value_error(
                "window semantic provenance must retain exact analysis",
            ));
        }
        if self.semantic_fact.occurrence != self.result_identity.occurrence {
            return Err(value_error("semantic and result occurrences must match"));
        }
        if relation_name(ast, &self.result_identity.definition)
            != self.semantic_fact.occurrence.relation_name
        {
            return Err(value_error("output relation identity must be consistent"));
        }
        let occurrences = &self.dependency_occurrences;
        if !(occurrences.iter().zip(0..)).all(|(item, ordinal)| item.global_ordinal == ordinal) {
            return Err(value_error("dependency global ordinals must be contiguous"));
        }
        // `tuple(WindowDependencyRole).index(role)`: declaration order, not the str order of `Ord`
        let position = |role: Role| Role::ALL.iter().position(|item| *item == role);
        if !(occurrences.windows(2)).all(|pair| position(pair[0].role) <= position(pair[1].role)) {
            return Err(value_error(
                "dependency occurrences must preserve role block order",
            ));
        }
        for role in Role::ALL {
            let in_role = occurrences.iter().filter(|item| item.role == *role);
            if !in_role
                .zip(0..)
                .all(|(item, ordinal)| item.role_ordinal == ordinal)
            {
                return Err(value_error("dependency role ordinals must be contiguous"));
            }
        }
        if self.dependency_edges != deduplicate_window_dependency_edges(occurrences) {
            return Err(value_error(
                "dependency edges must equal first-occurrence derivation",
            ));
        }
        let relation_occurrences = (occurrences.iter())
            .filter(|item| item.role == Role::RelationInput)
            .count();
        let relation_edges = (self.dependency_edges.iter())
            .filter(|item| item.role == Role::RelationInput)
            .count();
        let has_argument_or_default = (occurrences.iter())
            .any(|item| matches!(item.role, Role::WindowArgument | Role::WindowDefault));
        if !has_argument_or_default {
            if relation_occurrences != 1 || relation_edges != 1 {
                return Err(value_error(
                    "dependency-free window readiness requires one relation input",
                ));
            }
        } else if relation_occurrences > 0 || relation_edges > 0 {
            return Err(value_error(
                "argument-dependent window readiness forbids relation input",
            ));
        }
        if self.provenance.kind != ProjectRowFieldProvenanceKind::DerivedExpression {
            return Err(value_error(
                "window result provenance must be DERIVED_EXPRESSION",
            ));
        }
        let expected = span_location(&self.semantic_fact.occurrence.span);
        if self.provenance.location.as_deref() != Some(&*expected) {
            return Err(value_error(
                "provenance location must match occurrence location",
            ));
        }
        Ok(())
    }
}

/// py: `_project/window_semantics.py:594`
///
/// Python also requires `context.item.expression is fact.analysis.authored_expression`; the
/// one constructor builds the context from that item and its analysis, so `context.analysis
/// is fact.analysis` implies it.
pub fn retained_window_computation_input(
    fact: &std::sync::Arc<crate::_project::window_semantics::WindowResultProjectFact>,
) -> Option<std::sync::Arc<crate::_project::window_semantics::WindowComputationInput>> {
    let context = fact.dependency_occurrences.first()?.computation.clone()?;
    let same_symbol = fact
        .provenance
        .symbol
        .as_ref()
        .is_some_and(|symbol| Arc::ptr_eq(symbol, &context.upstream_symbol));
    let kept = fact.dependency_occurrences.iter().all(|item| {
        item.computation
            .as_ref()
            .is_some_and(|computation| Arc::ptr_eq(computation, &context))
    }) && context.analysis.is(&fact.analysis)
        && context.definition == fact.result_identity.definition
        && same_symbol
        && Arc::ptr_eq(
            &fact.result_identity.occurrence,
            &fact.semantic_fact.occurrence,
        );
    kept.then_some(context)
}

/// The semantic crate's spelling of a derived relation.
fn semantic_definition(definition: &TableDefOrQueryDef) -> pietto_semantic::py::TableDefOrQueryDef {
    match *definition {
        TableDefOrQueryDef::TableDef(id) => pietto_semantic::py::TableDefOrQueryDef::TableDef(id),
        TableDefOrQueryDef::QueryDef(id) => pietto_semantic::py::TableDefOrQueryDef::QueryDef(id),
    }
}

/// `definition.name`.
pub(crate) fn relation_name<'a>(ast: &'a Ast, definition: &TableDefOrQueryDef) -> &'a str {
    match *definition {
        TableDefOrQueryDef::TableDef(id) => &ast.get(id).name,
        TableDefOrQueryDef::QueryDef(id) => &ast.get(id).name,
    }
}

/// `definition.from_clause.binding_name or definition.from_clause.source_name`.
fn field_qualifier(ast: &Ast, definition: &TableDefOrQueryDef) -> String {
    let clause = ast.get(match *definition {
        TableDefOrQueryDef::TableDef(id) => ast.get(id).from_clause,
        TableDefOrQueryDef::QueryDef(id) => ast.get(id).from_clause,
    });
    clause
        .binding_name
        .clone()
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| clause.source_name.clone())
}

fn is_field(expression: Expr) -> bool {
    matches!(expression, Expr::NameExpr(_) | Expr::DottedNameExpr(_))
}

/// py: `_project/window_semantics.py:613`
///
/// Takes the arena mutably: the semantic analysis builds the effective named-window
/// expression into it.
pub fn build_window_result_project_fact(
    ast: &mut Ast,
    definition: &crate::py::TableDefOrQueryDef,
    item: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SelectItem>,
    selected_output_ordinal: i64,
    source_id: &pyvalue::PyStr,
    input_schema: &std::sync::Arc<crate::_project::model::ProjectRowSchema>,
    upstream_symbol: &std::sync::Arc<crate::_project::model::ProjectSymbol>,
    let_value_types: Option<
        &indexmap::IndexMap<String, std::sync::Arc<pietto_semantic::semantic::model::ValueType>>,
    >,
    let_expressions: Option<&indexmap::IndexMap<String, pietto_ast::ast_nodes::Expr>>,
) -> crate::py::WindowResultProjectFactOrWindowExpressionUnsupported {
    use pietto_semantic::py::WindowExpressionAnalysisOrAggregateWindowAnalysisEtc25bfe4 as Outcome;
    let no_types = IndexMap::new();
    let no_expressions = IndexMap::new();
    let let_value_types = let_value_types.unwrap_or(&no_types);
    let let_expressions = let_expressions.unwrap_or(&no_expressions);
    let semantic_input_schema =
        crate::_project::row_expression_type_facts::project_row_schema_to_semantic_row_schema(
            input_schema,
            false,
        );
    let qualifier = field_qualifier(ast, definition);
    let mut value_types: IndexMap<Expr, Arc<ValueType>> = IndexMap::new();
    let mut diagnostics: Vec<Arc<Diagnostic>> = Vec::new();
    let outcome = pietto_semantic::semantic::window_analysis::analyze_window_expression(
        ast,
        &semantic_definition(definition),
        item,
        selected_output_ordinal,
        source_id,
        &semantic_input_schema,
        &qualifier,
        &mut value_types,
        &mut diagnostics,
        Some(let_value_types),
        Some(Lets::Plain(let_expressions)),
        None,
        None,
        true,
        false,
        true,
        true,
    );
    let semantic_result = match outcome {
        Outcome::WindowExpressionAnalysis(analysis) => {
            WindowAnalysisOrWindowExpressionUnsupported::WindowAnalysis(
                WindowAnalysis::WindowExpressionAnalysis(analysis),
            )
        }
        Outcome::AggregateWindowAnalysis(analysis) => {
            WindowAnalysisOrWindowExpressionUnsupported::WindowAnalysis(
                WindowAnalysis::AggregateWindowAnalysis(analysis),
            )
        }
        Outcome::WindowExpressionUnsupported(unsupported) => {
            WindowAnalysisOrWindowExpressionUnsupported::WindowExpressionUnsupported(unsupported)
        }
    };
    let analysis = match _project_window_analysis_boundary(ast, item, &semantic_result) {
        WindowAnalysisOrWindowExpressionUnsupported::WindowExpressionUnsupported(unsupported) => {
            return WindowResultProjectFactOrWindowExpressionUnsupported::WindowExpressionUnsupported(
                unsupported,
            );
        }
        WindowAnalysisOrWindowExpressionUnsupported::WindowAnalysis(analysis) => analysis,
    };
    let input_scope = build_window_input_scope(
        ast,
        &match *definition {
            TableDefOrQueryDef::TableDef(id) => {
                pietto_semantic::semantic::window_input_analysis::DerivedRelation::TableDef(id)
            }
            TableDefOrQueryDef::QueryDef(id) => {
                pietto_semantic::semantic::window_input_analysis::DerivedRelation::QueryDef(id)
            }
        },
        &semantic_input_schema,
        &qualifier,
        &value_types,
        Some(let_value_types),
        Some(let_expressions),
        None,
        true,
    );
    WindowResultProjectFactOrWindowExpressionUnsupported::WindowResultProjectFact(
        _build_window_result_project_fact(
            ast,
            &analysis,
            definition,
            item,
            upstream_symbol,
            &input_scope,
            None,
            &[],
        ),
    )
}

/// py: `_project/window_semantics.py:674`
pub fn window_dependency_sources(
    ast: &pietto_ast::ast_nodes::Ast,
    expression: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::WindowExpr>,
) -> Vec<(
    crate::_project::window_semantics::WindowDependencyRole,
    pietto_ast::ast_nodes::Expr,
)> {
    let window = ast.get(expression);
    let arguments = &ast.get(window.call).arguments;
    let name = window.identity.name.as_str();
    let value_dependent = VALUE_ARGUMENT_FUNCTIONS.contains(&name) && !arguments.is_empty();
    let offset_navigation = matches!(name, "lag" | "lead");
    let argument = (value_dependent && is_field(arguments[0])).then(|| arguments[0]);
    let default =
        (offset_navigation && arguments.len() == 3 && is_field(arguments[2])).then(|| arguments[2]);
    let spec = ast.get(window.spec);
    let mut sources = Vec::new();
    if argument.is_none() && default.is_none() {
        sources.push((
            WindowDependencyRole::RelationInput,
            Expr::CallExpr(window.call),
        ));
    }
    sources.extend(argument.map(|source| (WindowDependencyRole::WindowArgument, source)));
    sources.extend(default.map(|source| (WindowDependencyRole::WindowDefault, source)));
    sources.extend(
        spec.partition_by
            .iter()
            .map(|&source| (WindowDependencyRole::WindowPartition, source)),
    );
    sources.extend(
        spec.order_by
            .iter()
            .map(|&item| (WindowDependencyRole::WindowOrder, ast.get(item).expression)),
    );
    sources
}

/// py: `_project/window_semantics.py:713`
pub fn _build_window_result_project_fact(
    ast: &pietto_ast::ast_nodes::Ast,
    analysis: &crate::_project::window_semantics::WindowAnalysis,
    definition: &crate::py::TableDefOrQueryDef,
    item: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SelectItem>,
    upstream_symbol: &std::sync::Arc<crate::_project::model::ProjectSymbol>,
    input_scope: &std::sync::Arc<
        pietto_semantic::semantic::window_input_analysis::WindowInputScope,
    >,
    project_schema: Option<&std::sync::Arc<crate::_project::model::ProjectRowSchema>>,
    project_targets: &[crate::py::ProjectRowFieldOrLetBindingOrSelectItem],
) -> std::sync::Arc<crate::_project::window_semantics::WindowResultProjectFact> {
    let semantic_fact = analysis.semantic_fact();
    let Some(alias) = ast.get(item).alias.clone() else {
        panic!("AssertionError: successful window project fact requires an alias");
    };
    let window = ast.get(semantic_fact.expression);
    let arguments = &ast.get(window.call).arguments;
    let spec = ast.get(window.spec);
    let mut navigation_arguments = Vec::new();
    let mut navigation_defaults = Vec::new();
    if VALUE_ARGUMENT_FUNCTIONS.contains(&semantic_fact.identity.name.as_str())
        && !arguments.is_empty()
    {
        if is_field(arguments[0]) {
            navigation_arguments.push(arguments[0]);
        }
        if arguments.len() == 3 && is_field(arguments[2]) {
            navigation_defaults.push(arguments[2]);
        }
    }
    let relation_input = Arc::new(ProjectRowDependencyNode {
        kind: ProjectRowDependencyNodeKind::RelationInput,
        name: upstream_symbol.name.clone(),
        relation_name: Some(upstream_symbol.name.clone()),
        output_name: None,
        binding_name: None,
        source_name: Some(upstream_symbol.name.clone()),
        field_name: None,
    });
    let dependency = |expression: Expr| {
        let (node, role, binding) =
            _window_input_dependency(ast, expression, definition, upstream_symbol, input_scope);
        (node, role, Some(binding))
    };
    let partition_fields: Vec<_> = spec.partition_by.iter().map(|&e| dependency(e)).collect();
    let order_fields: Vec<_> = spec
        .order_by
        .iter()
        .map(|&order| dependency(ast.get(order).expression))
        .collect();
    let argument_fields: Vec<_> = navigation_arguments.into_iter().map(dependency).collect();
    let default_fields: Vec<_> = navigation_defaults.into_iter().map(dependency).collect();

    let computation = Arc::new(WindowComputationInput {
        definition: definition.clone(),
        item,
        analysis: analysis.clone(),
        scope: input_scope.clone(),
        upstream_symbol: upstream_symbol.clone(),
        project_schema: project_schema.cloned(),
        project_targets: project_targets.to_vec(),
    });
    must(computation.__post_init__(ast));
    let mut translated = Vec::new();
    if argument_fields.is_empty() && default_fields.is_empty() {
        translated.push((relation_input, None, None));
    }
    translated.extend(argument_fields);
    translated.extend(default_fields);
    translated.extend(partition_fields);
    translated.extend(order_fields);
    let sources = window_dependency_sources(ast, semantic_fact.expression);
    assert!(
        sources.len() == translated.len(),
        "ValueError: zip() arguments have different lengths"
    );
    let mut occurrences: Vec<Arc<WindowDependencyOccurrence>> = Vec::new();
    let mut role_ordinals: IndexMap<WindowDependencyRole, i64> = IndexMap::new();
    for ((role, source_expression), (target, target_result_role, binding)) in
        sources.into_iter().zip(translated)
    {
        let ordinal = role_ordinals.entry(role).or_insert(0);
        let role_ordinal = *ordinal;
        *ordinal += 1;
        let occurrence = WindowDependencyOccurrence {
            global_ordinal: i64::try_from(occurrences.len()).expect("fits"),
            role_ordinal,
            role,
            target,
            location: span_location(expression_span(ast, source_expression)),
            target_result_role,
            computation: Some(computation.clone()),
            expression: Some(source_expression),
            binding,
        };
        must(occurrence.__post_init__());
        must(occurrence._retention(ast));
        occurrences.push(Arc::new(occurrence));
    }
    let result_identity = WindowResultIdentity {
        definition: definition.clone(),
        output_name: alias,
        occurrence: semantic_fact.occurrence.clone(),
        role: ProjectRowResultRole::WindowResult,
    };
    must(result_identity.__post_init__(ast));
    let fact = WindowResultProjectFact {
        semantic_fact: semantic_fact.clone(),
        analysis: analysis.clone(),
        semantic_provenance: _window_semantic_provenance(ast, analysis),
        result_identity: Arc::new(result_identity),
        dependency_edges: deduplicate_window_dependency_edges(&occurrences),
        dependency_occurrences: occurrences,
        provenance: Arc::new(ProjectRowFieldProvenance {
            kind: ProjectRowFieldProvenanceKind::DerivedExpression,
            symbol: Some(upstream_symbol.clone()),
            location: Some(span_location(&window.span)),
            untyped_null: false,
        }),
    };
    must(fact.__post_init__(ast));
    Arc::new(fact)
}

/// py: `_project/window_semantics.py:851`
pub fn _project_window_analysis_boundary(
    ast: &pietto_ast::ast_nodes::Ast,
    item: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SelectItem>,
    analysis: &crate::py::WindowAnalysisOrWindowExpressionUnsupported,
) -> crate::py::WindowAnalysisOrWindowExpressionUnsupported {
    match analysis {
        WindowAnalysisOrWindowExpressionUnsupported::WindowExpressionUnsupported(unsupported) => {
            WindowAnalysisOrWindowExpressionUnsupported::WindowExpressionUnsupported(
                _retain_project_window_unsupported_authorship(ast, item, unsupported),
            )
        }
        WindowAnalysisOrWindowExpressionUnsupported::WindowAnalysis(_) => analysis.clone(),
    }
}

/// py: `_project/window_semantics.py:860`
pub fn _retain_project_window_unsupported_authorship(
    ast: &pietto_ast::ast_nodes::Ast,
    item: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SelectItem>,
    unsupported: &std::sync::Arc<
        pietto_semantic::semantic::window_semantics::WindowExpressionUnsupported,
    >,
) -> std::sync::Arc<pietto_semantic::semantic::window_semantics::WindowExpressionUnsupported> {
    let Expr::WindowExpr(expression) = ast.get(item).expression else {
        panic!("TypeError: project window boundary requires an exact window item");
    };
    if ast.get(expression).use_kind == WindowUseKind::Inline {
        return unsupported.clone();
    }
    Arc::new(WindowExpressionUnsupported {
        expression,
        ..(**unsupported).clone()
    })
}

/// py: `_project/window_semantics.py:872`
pub fn _window_input_dependency(
    ast: &pietto_ast::ast_nodes::Ast,
    expression: pietto_ast::ast_nodes::Expr,
    definition: &crate::py::TableDefOrQueryDef,
    upstream_symbol: &std::sync::Arc<crate::_project::model::ProjectSymbol>,
    input_scope: &std::sync::Arc<
        pietto_semantic::semantic::window_input_analysis::WindowInputScope,
    >,
) -> (
    std::sync::Arc<crate::_project::row_dependency_graph::ProjectRowDependencyNode>,
    Option<crate::_project::model::ProjectRowResultRole>,
    std::sync::Arc<pietto_semantic::semantic::window_input_analysis::WindowInputBinding>,
) {
    // The resolutions Python's `test_normal_translation_retains_every_original_resolution` observes.
    #[cfg(feature = "forge-counters")]
    pietto_semantic::forge_counters::hit("window_semantics._window_input_dependency.resolve");
    let Some(binding) = input_scope.resolve(ast, expression, &field_qualifier(ast, definition))
    else {
        panic!("AssertionError: validated window input must have one transient origin");
    };
    let target = binding.target_name.clone();
    let local = Some(relation_name(ast, definition).to_owned());
    let upstream = Some(upstream_symbol.name.clone());
    let (kind, name, role) = match binding.origin {
        WindowInputOriginKind::UpstreamField => (
            ProjectRowDependencyNodeKind::UpstreamField,
            format!("{}.{target}", upstream_symbol.name),
            None,
        ),
        WindowInputOriginKind::LetBinding => (
            ProjectRowDependencyNodeKind::LetBinding,
            target.clone(),
            None,
        ),
        WindowInputOriginKind::GroupKey => (
            ProjectRowDependencyNodeKind::OutputField,
            target.clone(),
            Some(ProjectRowResultRole::GroupKey),
        ),
        WindowInputOriginKind::AggregateResult => (
            ProjectRowDependencyNodeKind::OutputField,
            target.clone(),
            Some(ProjectRowResultRole::AggregateResult),
        ),
    };
    let only = |wanted| (kind == wanted).then(|| target.clone());
    let node = ProjectRowDependencyNode {
        kind,
        name,
        relation_name: if kind == ProjectRowDependencyNodeKind::UpstreamField {
            upstream.clone()
        } else {
            local
        },
        output_name: only(ProjectRowDependencyNodeKind::OutputField),
        binding_name: only(ProjectRowDependencyNodeKind::LetBinding),
        source_name: upstream.filter(|_| kind == ProjectRowDependencyNodeKind::UpstreamField),
        field_name: only(ProjectRowDependencyNodeKind::UpstreamField),
    };
    (Arc::new(node), role, binding)
}
