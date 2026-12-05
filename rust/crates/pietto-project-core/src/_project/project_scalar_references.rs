//! Mirror of `pietto._project.project_scalar_references` (`src/pietto/_project/project_scalar_references.py`, 532 lines; Pietto 191f0eed).
//!
//! Private Phase-63 scalar-reference facts over exact query-block row sources.
//! `raise ValueError(msg)` on an invariant is `panic!("ValueError: msg")`;
//! `init=False` fields are computed by the `new` constructors.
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
use pietto_ast::ast_nodes::{Ast, Expr};
use pietto_diag::errors::{Diagnostic, Severity};
use pietto_semantic::semantic::model::{RowSchema, ValueType, ValueTypeKind};

use crate::_project::model::{ProjectRowField, ProjectRowFieldNullability};
use crate::_project::module_semantic_fact_preservation::ProjectModuleCandidateBucketStatus;
use crate::_project::project_ir::ProjectIRRelationConstructionState;
use crate::_project::project_ir_properties::{
    ProjectIRCurrentRowShape, ProjectIRJoinedRowField, ProjectIRRowField, ProjectIRStageRowField,
};
use crate::_project::project_query_block::{
    ProjectConcreteQueryBlock, ProjectExistingRelationRowSource, ProjectNonConcreteQueryBlock,
    ProjectQueryBlockConstructionResult, ProjectQueryBlockRowSource,
};
use crate::_project::row_expression_type_facts::{
    project_row_field_to_semantic_value_type, scalar_field_reference_leaves,
};
use crate::py::NameExprOrDottedNameExpr;

/// Python identity (`eq=False`) for the classes below.
macro_rules! identity_eq {
    ($($name:ident),*) => {$(
        impl PartialEq for $name {
            fn eq(&self, other: &Self) -> bool {
                std::ptr::eq(self, other)
            }
        }
        impl Eq for $name {}
        impl std::hash::Hash for $name {
            fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
                std::ptr::hash(self, state)
            }
        }
    )*};
}
identity_eq!(
    ProjectScalarEnvironmentField,
    ProjectConcreteScalarEnvironment,
    ProjectNonConcreteScalarEnvironment,
    ProjectScalarReferenceOccurrence,
    ProjectScalarReferenceResolution,
    ProjectConcreteScalarTypeResult,
    ProjectNonConcreteScalarTypeResult
);

/// `NameExpr | DottedNameExpr` as an expression.
pub fn _name_expr(name: &NameExprOrDottedNameExpr) -> Expr {
    match name {
        NameExprOrDottedNameExpr::NameExpr(id) => Expr::NameExpr(*id),
        NameExprOrDottedNameExpr::DottedNameExpr(id) => Expr::DottedNameExpr(*id),
    }
}

/// py: `_project/project_scalar_references.py:43`
#[derive(Clone)]
pub enum ProjectScalarSourceField {
    ProjectIRRowField(Arc<ProjectIRRowField>),
    ProjectIRStageRowField(Arc<ProjectIRStageRowField>),
    ProjectIRJoinedRowField(Arc<ProjectIRJoinedRowField>),
}

/// py: `_project/project_scalar_references.py:48`
pub fn _source_field_parts(
    source_field: &ProjectScalarSourceField,
) -> (i64, Arc<ProjectRowField>, ProjectRowFieldNullability) {
    match source_field {
        ProjectScalarSourceField::ProjectIRRowField(item) => (
            item.anchor.identity.field_position,
            item.evidence.clone(),
            item.evidence.nullability,
        ),
        ProjectScalarSourceField::ProjectIRStageRowField(item) => (
            item.field_position,
            item.evidence.clone(),
            item.evidence.nullability,
        ),
        ProjectScalarSourceField::ProjectIRJoinedRowField(item) => (
            item.field_position,
            item.evidence.clone(),
            item.effective_nullability,
        ),
    }
}

/// py: `_project/project_scalar_references.py:71`
///
/// One exact ordered source-field occurrence adapted for scalar typing.
pub struct ProjectScalarEnvironmentField {
    pub source_field: ProjectScalarSourceField,
    pub position: i64,
    pub evidence: Arc<ProjectRowField>,
    pub value_type: Arc<ValueType>,
}
impl ProjectScalarEnvironmentField {
    /// py: line 90 (`__post_init__`)
    pub fn new(source_field: ProjectScalarSourceField) -> Self {
        let (position, evidence, effective_nullability) = _source_field_parts(&source_field);
        let value_type =
            project_row_field_to_semantic_value_type(&evidence, effective_nullability, false);
        Self {
            source_field,
            position,
            evidence,
            value_type,
        }
    }
}

/// py: `_project/project_scalar_references.py:106`
pub fn _ordinary_source_fields(
    row_source: &Arc<ProjectExistingRelationRowSource>,
) -> Vec<ProjectScalarSourceField> {
    match &row_source.output.row_shape {
        ProjectIRCurrentRowShape::ProjectIRRowShape(shape) => shape
            .fields
            .iter()
            .map(|item| ProjectScalarSourceField::ProjectIRRowField(item.clone()))
            .collect(),
        ProjectIRCurrentRowShape::ProjectIRStageRowShape(shape) => shape
            .fields
            .iter()
            .map(|item| ProjectScalarSourceField::ProjectIRStageRowField(item.clone()))
            .collect(),
    }
}

/// py: `_project/project_scalar_references.py:117`
///
/// Occurrence-complete scalar fields for one concrete Slice-2 query block.
pub struct ProjectConcreteScalarEnvironment {
    pub query_block: Arc<ProjectConcreteQueryBlock>,
    pub row_source: ProjectQueryBlockRowSource,
    pub fields: Vec<Arc<ProjectScalarEnvironmentField>>,
}
impl ProjectConcreteScalarEnvironment {
    /// py: line 133 (`__post_init__`)
    pub fn new(query_block: Arc<ProjectConcreteQueryBlock>) -> Self {
        let row_source = query_block.row_source.clone();
        let source_fields = match &row_source {
            ProjectQueryBlockRowSource::ProjectExistingRelationRowSource(source) => {
                _ordinary_source_fields(source)
            }
            ProjectQueryBlockRowSource::ProjectCurrentJoinedRowSource(source) => source
                .fields
                .iter()
                .map(|item| ProjectScalarSourceField::ProjectIRJoinedRowField(item.clone()))
                .collect(),
        };
        let fields: Vec<Arc<ProjectScalarEnvironmentField>> = source_fields
            .into_iter()
            .map(|source_field| Arc::new(ProjectScalarEnvironmentField::new(source_field)))
            .collect();
        if fields
            .iter()
            .enumerate()
            .any(|(position, item)| item.position != position as i64)
        {
            panic!("ValueError: Scalar environment fields must retain occurrence order.");
        }
        Self {
            query_block,
            row_source,
            fields,
        }
    }
}

/// py: `_project/project_scalar_references.py:156`
///
/// One exact Slice-2 terminal with no partial scalar field environment.
pub struct ProjectNonConcreteScalarEnvironment {
    pub query_block: Arc<ProjectNonConcreteQueryBlock>,
    pub state: ProjectIRRelationConstructionState,
    pub fields: Vec<Arc<ProjectScalarEnvironmentField>>,
}
impl ProjectNonConcreteScalarEnvironment {
    /// py: line 171 (`__post_init__`)
    pub fn new(query_block: Arc<ProjectNonConcreteQueryBlock>) -> Self {
        Self {
            state: query_block.state,
            query_block,
            fields: Vec::new(),
        }
    }
}

/// py: `_project/project_scalar_references.py:177`
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectScalarEnvironment {
    ProjectConcreteScalarEnvironment(Arc<ProjectConcreteScalarEnvironment>),
    ProjectNonConcreteScalarEnvironment(Arc<ProjectNonConcreteScalarEnvironment>),
}

/// py: `_project/project_scalar_references.py:182`
///
/// Project one exact Slice-2 construction result into scalar availability.
pub fn build_project_scalar_environment(
    query_block: &ProjectQueryBlockConstructionResult,
) -> ProjectScalarEnvironment {
    match query_block {
        ProjectQueryBlockConstructionResult::ProjectConcreteQueryBlock(block) => {
            ProjectScalarEnvironment::ProjectConcreteScalarEnvironment(Arc::new(
                ProjectConcreteScalarEnvironment::new(block.clone()),
            ))
        }
        ProjectQueryBlockConstructionResult::ProjectNonConcreteQueryBlock(block) => {
            ProjectScalarEnvironment::ProjectNonConcreteScalarEnvironment(Arc::new(
                ProjectNonConcreteScalarEnvironment::new(block.clone()),
            ))
        }
    }
}

/// py: `_project/project_scalar_references.py:194`
///
/// One exact authored scalar field-reference use in one concrete environment.
pub struct ProjectScalarReferenceOccurrence {
    pub environment: Arc<ProjectConcreteScalarEnvironment>,
    pub expression: NameExprOrDottedNameExpr,
    pub query_block: Arc<ProjectConcreteQueryBlock>,
}
impl ProjectScalarReferenceOccurrence {
    /// py: line 215 (`__post_init__`)
    pub fn new(
        environment: Arc<ProjectConcreteScalarEnvironment>,
        expression: NameExprOrDottedNameExpr,
    ) -> Self {
        Self {
            query_block: environment.query_block.clone(),
            environment,
            expression,
        }
    }
}

/// py: `_project/project_scalar_references.py:223`
///
/// One caller-supplied complete candidate bucket without name lookup.
pub struct ProjectScalarReferenceResolution {
    pub reference: Arc<ProjectScalarReferenceOccurrence>,
    pub candidates: Vec<Arc<ProjectScalarEnvironmentField>>,
    pub status: ProjectModuleCandidateBucketStatus,
    pub target: Option<Arc<ProjectScalarEnvironmentField>>,
}
impl ProjectScalarReferenceResolution {
    /// py: line 236 (`__post_init__`)
    pub fn new(
        reference: Arc<ProjectScalarReferenceOccurrence>,
        candidates: Vec<Arc<ProjectScalarEnvironmentField>>,
    ) -> Self {
        let environment_fields = &reference.environment.fields;
        let mut positions: Vec<usize> = Vec::new();
        for candidate in &candidates {
            let matches: Vec<usize> = environment_fields
                .iter()
                .enumerate()
                .filter(|(_, retained)| Arc::ptr_eq(candidate, retained))
                .map(|(position, _)| position)
                .collect();
            if matches.len() != 1 {
                panic!("ValueError: Scalar candidate must belong to its exact environment.");
            }
            positions.push(matches[0]);
        }
        let mut distinct = positions.clone();
        distinct.sort_unstable();
        distinct.dedup();
        if distinct.len() != positions.len() {
            panic!("ValueError: Scalar candidate bucket cannot repeat an occurrence.");
        }
        if !positions.is_sorted() {
            panic!("ValueError: Scalar candidates must retain environment order.");
        }
        let status = match candidates.len() {
            0 => ProjectModuleCandidateBucketStatus::Absent,
            1 => ProjectModuleCandidateBucketStatus::Concrete,
            _ => ProjectModuleCandidateBucketStatus::Ambiguous,
        };
        let target = if candidates.len() == 1 {
            Some(candidates[0].clone())
        } else {
            None
        };
        Self {
            reference,
            candidates,
            status,
            target,
        }
    }
}

/// py: `_project/project_scalar_references.py:281`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectScalarTypeNonConcreteReason {
    /// `REFERENCE_RESOLUTION_NON_CONCRETE`
    ReferenceResolutionNonConcrete,
    /// `TYPE_KERNEL_NON_CONCRETE`
    TypeKernelNonConcrete,
}
impl ProjectScalarTypeNonConcreteReason {
    pub const ALL: &'static [Self] = &[
        Self::ReferenceResolutionNonConcrete,
        Self::TypeKernelNonConcrete,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::ReferenceResolutionNonConcrete => "reference_resolution_non_concrete",
            Self::TypeKernelNonConcrete => "type_kernel_non_concrete",
        }
    }
}
impl PartialOrd for ProjectScalarTypeNonConcreteReason {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectScalarTypeNonConcreteReason {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_scalar_references.py:288`
pub fn _require_resolution_coverage(
    ast: &Ast,
    environment: &Arc<ProjectConcreteScalarEnvironment>,
    expression: Expr,
    resolutions: &[Arc<ProjectScalarReferenceResolution>],
) {
    let leaves = scalar_field_reference_leaves(ast, expression);
    let mut distinct = leaves.clone();
    distinct.sort();
    distinct.dedup();
    if distinct.len() != leaves.len() {
        panic!("ValueError: Scalar reference leaves must be distinct occurrences.");
    }
    let mut ids: Vec<*const ProjectScalarReferenceResolution> =
        resolutions.iter().map(Arc::as_ptr).collect();
    ids.sort_unstable();
    ids.dedup();
    if resolutions.len() != leaves.len() || ids.len() != resolutions.len() {
        panic!("ValueError: Scalar typing requires one fact per reference occurrence.");
    }
    if resolutions.iter().zip(&leaves).any(|(resolution, leaf)| {
        !Arc::ptr_eq(&resolution.reference.environment, environment)
            || resolution.reference.expression != *leaf
    }) {
        panic!("ValueError: Scalar resolution facts must retain exact leaf order and root.");
    }
}

fn _has_error(diagnostics: &[Arc<Diagnostic>]) -> bool {
    diagnostics
        .iter()
        .any(|diagnostic| diagnostic.severity == Severity::Error)
}

/// `value_types.get(expression) is value_type`.
fn _retains(
    value_types: &IndexMap<Expr, Arc<ValueType>>,
    expression: Expr,
    value_type: &Arc<ValueType>,
) -> bool {
    value_types
        .get(&expression)
        .is_some_and(|item| Arc::ptr_eq(item, value_type))
}

/// py: `_project/project_scalar_references.py:318`
///
/// One known root type produced by the existing semantic expression kernel.
pub struct ProjectConcreteScalarTypeResult {
    pub environment: Arc<ProjectConcreteScalarEnvironment>,
    pub expression: Expr,
    pub resolutions: Vec<Arc<ProjectScalarReferenceResolution>>,
    pub value_type: Arc<ValueType>,
    pub value_types: IndexMap<Expr, Arc<ValueType>>,
    pub diagnostics: Vec<Arc<Diagnostic>>,
}
impl ProjectConcreteScalarTypeResult {
    /// py: line 341
    pub fn __post_init__(&self, ast: &Ast) {
        _require_resolution_coverage(ast, &self.environment, self.expression, &self.resolutions);
        if self.resolutions.iter().any(|resolution| {
            resolution.status != ProjectModuleCandidateBucketStatus::Concrete
                || resolution.target.is_none()
        }) {
            panic!("ValueError: Concrete scalar typing requires concrete references.");
        }
        if self.value_type.kind != ValueTypeKind::Known {
            panic!("ValueError: Concrete scalar typing requires one known root type.");
        }
        if !_retains(&self.value_types, self.expression, &self.value_type) {
            panic!("ValueError: Concrete scalar typing must retain its kernel root.");
        }
        if _has_error(&self.diagnostics) {
            panic!("ValueError: Concrete scalar typing forbids blocking diagnostics.");
        }
    }
}

/// py: `_project/project_scalar_references.py:375`
///
/// One typed blocker terminal with no concrete root value type.
pub struct ProjectNonConcreteScalarTypeResult {
    pub environment: Arc<ProjectConcreteScalarEnvironment>,
    pub expression: Expr,
    pub resolutions: Vec<Arc<ProjectScalarReferenceResolution>>,
    pub reason: ProjectScalarTypeNonConcreteReason,
    pub blocking_resolutions: Vec<Arc<ProjectScalarReferenceResolution>>,
    pub kernel_value_type: Option<Arc<ValueType>>,
    pub value_types: IndexMap<Expr, Arc<ValueType>>,
    pub diagnostics: Vec<Arc<Diagnostic>>,
    pub value_type: (),
}
impl ProjectNonConcreteScalarTypeResult {
    /// py: line 403
    pub fn __post_init__(&self, ast: &Ast) {
        _require_resolution_coverage(ast, &self.environment, self.expression, &self.resolutions);
        if self.reason == ProjectScalarTypeNonConcreteReason::ReferenceResolutionNonConcrete {
            let expected: Vec<&Arc<ProjectScalarReferenceResolution>> = self
                .resolutions
                .iter()
                .filter(|resolution| {
                    resolution.status != ProjectModuleCandidateBucketStatus::Concrete
                })
                .collect();
            // `self.blocking_resolutions != expected`: eq=False items compare by identity.
            let same = self.blocking_resolutions.len() == expected.len()
                && self
                    .blocking_resolutions
                    .iter()
                    .zip(&expected)
                    .all(|(a, b)| Arc::ptr_eq(a, b));
            if expected.is_empty()
                || !same
                || self.kernel_value_type.is_some()
                || !self.value_types.is_empty()
                || !self.diagnostics.is_empty()
            {
                panic!("ValueError: Reference blocker terminal must retain exact facts.");
            }
        } else {
            let errors = _has_error(&self.diagnostics);
            let exact = match &self.kernel_value_type {
                Some(kernel) => {
                    self.blocking_resolutions.is_empty()
                        && self.resolutions.iter().all(|resolution| {
                            resolution.status == ProjectModuleCandidateBucketStatus::Concrete
                        })
                        && (_retains(&self.value_types, self.expression, kernel) || errors)
                        && (kernel.kind != ValueTypeKind::Known || errors)
                }
                None => false,
            };
            if !exact {
                panic!("ValueError: Kernel blocker terminal must retain exact evidence.");
            }
        }
    }
}

/// py: `_project/project_scalar_references.py:461`
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectScalarTypeResult {
    ProjectConcreteScalarTypeResult(Arc<ProjectConcreteScalarTypeResult>),
    ProjectNonConcreteScalarTypeResult(Arc<ProjectNonConcreteScalarTypeResult>),
}

/// py: `_project/project_scalar_references.py:466`
///
/// Type one pre-resolved scalar expression through the existing kernel.
pub fn analyze_project_scalar_expression(
    ast: &Ast,
    environment: &Arc<ProjectConcreteScalarEnvironment>,
    expression: Expr,
    resolutions: &[Arc<ProjectScalarReferenceResolution>],
) -> ProjectScalarTypeResult {
    _require_resolution_coverage(ast, environment, expression, resolutions);
    let blockers: Vec<Arc<ProjectScalarReferenceResolution>> = resolutions
        .iter()
        .filter(|resolution| resolution.status != ProjectModuleCandidateBucketStatus::Concrete)
        .cloned()
        .collect();
    if !blockers.is_empty() {
        let result = ProjectNonConcreteScalarTypeResult {
            environment: environment.clone(),
            expression,
            resolutions: resolutions.to_vec(),
            reason: ProjectScalarTypeNonConcreteReason::ReferenceResolutionNonConcrete,
            blocking_resolutions: blockers,
            kernel_value_type: None,
            value_types: IndexMap::new(),
            diagnostics: Vec::new(),
            value_type: (),
        };
        result.__post_init__(ast);
        return ProjectScalarTypeResult::ProjectNonConcreteScalarTypeResult(Arc::new(result));
    }
    let mut value_types: IndexMap<Expr, Arc<ValueType>> = IndexMap::new();
    for resolution in resolutions {
        let Some(target) = &resolution.target else {
            panic!("AssertionError: concrete scalar resolution lost its unique target");
        };
        value_types.insert(
            _name_expr(&resolution.reference.expression),
            target.value_type.clone(),
        );
    }
    let mut diagnostics: Vec<Arc<Diagnostic>> = Vec::new();
    let empty_row = Arc::new(RowSchema {
        fields: IndexMap::new(),
        is_unknown: false,
        joined: false,
    });
    // shortcut: the kernel builds nodes in the arena (`dataclasses.replace`), so it types a
    // copy, whose ids of the original nodes are the same.
    let mut kernel_ast = ast.clone();
    let shadows = pietto_semantic::_builtin_shadows::ShadowScope::current();
    let mut kernel_types =
        pietto_semantic::semantic::expressions::ValueTypes::from_items(value_types);
    let root_value_type = pietto_semantic::semantic::expressions::infer_row_expression_in(
        &mut kernel_ast,
        expression,
        &pietto_semantic::semantic::expressions::Infer::new(&shadows, &empty_row, true),
        &mut kernel_types,
        &mut diagnostics,
        None,
        &[],
    );
    let value_types = kernel_types.items;
    if root_value_type.kind == ValueTypeKind::Unknown || _has_error(&diagnostics) {
        let result = ProjectNonConcreteScalarTypeResult {
            environment: environment.clone(),
            expression,
            resolutions: resolutions.to_vec(),
            reason: ProjectScalarTypeNonConcreteReason::TypeKernelNonConcrete,
            blocking_resolutions: Vec::new(),
            kernel_value_type: Some(root_value_type),
            value_types,
            diagnostics,
            value_type: (),
        };
        result.__post_init__(ast);
        return ProjectScalarTypeResult::ProjectNonConcreteScalarTypeResult(Arc::new(result));
    }
    let result = ProjectConcreteScalarTypeResult {
        environment: environment.clone(),
        expression,
        resolutions: resolutions.to_vec(),
        value_type: root_value_type,
        value_types,
        diagnostics,
    };
    result.__post_init__(ast);
    ProjectScalarTypeResult::ProjectConcreteScalarTypeResult(Arc::new(result))
}
