//! Mirror of `pietto._project.project_ir_properties` (`src/pietto/_project/project_ir_properties.py`, 992 lines; Pietto 191f0eed).
//!
//! As in `project_ir`: exact-type checks hold by construction; value invariants panic with the
//! Python message (defects; nothing catches them). `_validate_current_output`,
//! `_CURRENT_OUTPUT_TYPES` and `_PROVIDED_PROPERTY_TYPES` only checked types and are gone.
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

use pietto_ast::ast_nodes::{Ast, Definition, GroupByItem, Id, LiteralValue, OrderItem};

use crate::_project::model::{
    ProjectRelationRowSchemaState, ProjectRelationRowSchemaStatus, ProjectRowField,
    ProjectRowFieldNullability,
};
use crate::_project::module_semantic_fact_preservation::{
    ProjectModuleCandidateBucketStatus, ProjectModuleClauseDependencyFact,
    ProjectModuleFactOccurrenceRole, ProjectModuleRelationSemanticFacts,
    ProjectModuleWindowOutputFact,
};
use crate::_project::project_ir::{
    _declaration_identity, ProjectIRFieldAnchor, ProjectIRInputSlotOccurrence,
    ProjectIRJoinInputUseOccurrence, ProjectIROutputAnchor, ProjectIROutputValueOccurrence,
    ProjectIRPlanNodeOccurrence, ProjectIRPlanNodeRef, ProjectIRRelationAnchor,
    ProjectIRRelationSubject, ProjectIRResolvedRelationAnchor, ProjectIRSnapshotScope,
    ProjectIRStructuralStage, ProjectIRStructuralUseOccurrence, ProjectIRUseAnchor, py_eq,
};
use crate::_project::window_semantics::WindowAnalysis;
use crate::py::{
    DefinitionOrValuesRelationDefEtcab6652, GroupByItemOrOrderItemOrNameExprOrCallExpr,
    ProjectIRScalarFieldOutputOrProjectIRStageScalarFieldOutput,
};
use pietto_semantic::semantic::relation_limits::MAX_RELATION_LIMIT;
use pietto_semantic::semantic::window_semantics::WindowFunctionFramePolicy;

/// The schema's fields in order (`tuple(schema.fields.values())`) of a concrete state.
fn concrete_fields(state: &ProjectRelationRowSchemaState) -> Option<Vec<&Arc<ProjectRowField>>> {
    match &state.schema {
        Some(schema) if state.status == ProjectRelationRowSchemaStatus::Concrete => {
            Some(schema.fields.values().collect())
        }
        _ => None,
    }
}

/// py: `_project/project_ir_properties.py:47`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectIRRowField {
    pub anchor: Arc<ProjectIRFieldAnchor>,
    pub evidence: Arc<ProjectRowField>,
}
impl ProjectIRRowField {
    pub fn new(anchor: Arc<ProjectIRFieldAnchor>, evidence: Arc<ProjectRowField>) -> Arc<Self> {
        let value = Self { anchor, evidence };
        value.__post_init__();
        Arc::new(value)
    }
    /// py: line 53
    pub fn __post_init__(&self) {
        if self.anchor.identity.name != self.evidence.name {
            panic!("ValueError: Project IR row field identity and evidence must match.");
        }
    }
}

/// py: `_project/project_ir_properties.py:63`; `evidence` is `compare=False`.
#[derive(Clone)]
pub struct ProjectIRRowShape {
    pub relation: Arc<ProjectIRRelationAnchor>,
    pub evidence: Arc<ProjectModuleRelationSemanticFacts>,
    pub fields: Vec<Arc<ProjectIRRowField>>,
}
py_eq!(ProjectIRRowShape; relation, fields);
impl ProjectIRRowShape {
    pub fn new(
        relation: Arc<ProjectIRRelationAnchor>,
        evidence: Arc<ProjectModuleRelationSemanticFacts>,
        fields: Vec<Arc<ProjectIRRowField>>,
    ) -> Arc<Self> {
        let value = Self {
            relation,
            evidence,
            fields,
        };
        value.__post_init__();
        Arc::new(value)
    }
    /// py: line 74
    pub fn __post_init__(&self) {
        let schema_fields = match concrete_fields(&self.evidence.state) {
            Some(fields)
                if _declaration_identity(&self.evidence.owner) == self.relation.identity =>
            {
                fields
            }
            _ => panic!("ValueError: Project IR row shape requires matching concrete evidence."),
        };
        if self
            .fields
            .iter()
            .any(|item| item.anchor.identity.owner != self.relation.identity)
        {
            panic!("ValueError: Project IR row fields must belong to their relation.");
        }
        if self
            .fields
            .iter()
            .enumerate()
            .any(|(index, item)| item.anchor.identity.field_position != index as i64)
        {
            panic!("ValueError: Project IR row fields must retain exact source order.");
        }
        if self.fields.len() != schema_fields.len()
            || self
                .fields
                .iter()
                .zip(&schema_fields)
                .any(|(item, expected)| !Arc::ptr_eq(&item.evidence, expected))
        {
            panic!("ValueError: Project IR row shape must retain complete field evidence.");
        }
    }
}

/// py: `_project/project_ir_properties.py:105`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectIRStageRowCheckpointKind {
    Input,
    BaseResult,
    Final,
}
impl ProjectIRStageRowCheckpointKind {
    pub const ALL: &'static [Self] = &[Self::Input, Self::BaseResult, Self::Final];
    pub fn value(self) -> &'static str {
        match self {
            Self::Input => "input",
            Self::BaseResult => "base_result",
            Self::Final => "final",
        }
    }
}
impl PartialOrd for ProjectIRStageRowCheckpointKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectIRStageRowCheckpointKind {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_ir_properties.py:114`; `evidence` is `compare=False`.
#[derive(Clone)]
pub struct ProjectIRStageRowCheckpoint {
    pub relation: Arc<ProjectIRRelationAnchor>,
    pub evidence: Arc<ProjectModuleRelationSemanticFacts>,
    pub kind: ProjectIRStageRowCheckpointKind,
    pub state: Arc<ProjectRelationRowSchemaState>,
}
py_eq!(ProjectIRStageRowCheckpoint; relation, kind, state);
impl ProjectIRStageRowCheckpoint {
    /// py: line 127 (`__post_init__` derives `state`)
    pub fn new(
        relation: Arc<ProjectIRRelationAnchor>,
        evidence: Arc<ProjectModuleRelationSemanticFacts>,
        kind: ProjectIRStageRowCheckpointKind,
    ) -> Arc<Self> {
        if _declaration_identity(&evidence.owner) != relation.identity {
            panic!("ValueError: Stage row checkpoint must match its relation owner.");
        }
        let state = match kind {
            ProjectIRStageRowCheckpointKind::Input => evidence.input_state.clone(),
            ProjectIRStageRowCheckpointKind::BaseResult => evidence.base_result_state.clone(),
            ProjectIRStageRowCheckpointKind::Final => Some(evidence.state.clone()),
        };
        let Some(state) = state else {
            panic!("ValueError: Stage row checkpoint is unavailable for this relation.");
        };
        Arc::new(Self {
            relation,
            evidence,
            kind,
            state,
        })
    }
}

/// py: `_project/project_ir_properties.py:149`
#[derive(Clone, PartialEq, Eq)]
pub struct ProjectIRStageRowField {
    pub checkpoint: Arc<ProjectIRStageRowCheckpoint>,
    pub field_position: i64,
    pub evidence: Arc<ProjectRowField>,
}
impl ProjectIRStageRowField {
    pub fn new(
        checkpoint: Arc<ProjectIRStageRowCheckpoint>,
        field_position: i64,
        evidence: Arc<ProjectRowField>,
    ) -> Arc<Self> {
        let value = Self {
            checkpoint,
            field_position,
            evidence,
        };
        value.__post_init__();
        Arc::new(value)
    }
    /// py: line 156
    pub fn __post_init__(&self) {
        if self.field_position < 0 {
            panic!("TypeError: Stage row field position must be non-negative.");
        }
        let Some(fields) = concrete_fields(&self.checkpoint.state) else {
            panic!("ValueError: Stage row field requires a concrete checkpoint.");
        };
        match fields.get(self.field_position as usize) {
            Some(field) if Arc::ptr_eq(field, &self.evidence) => {}
            _ => panic!("ValueError: Stage row field must retain exact checkpoint order."),
        }
    }
}

/// py: `_project/project_ir_properties.py:179`
#[derive(Clone, PartialEq, Eq)]
pub struct ProjectIRStageRowShape {
    pub checkpoint: Arc<ProjectIRStageRowCheckpoint>,
    pub fields: Vec<Arc<ProjectIRStageRowField>>,
}
impl ProjectIRStageRowShape {
    pub fn new(
        checkpoint: Arc<ProjectIRStageRowCheckpoint>,
        fields: Vec<Arc<ProjectIRStageRowField>>,
    ) -> Arc<Self> {
        let value = Self { checkpoint, fields };
        value.__post_init__();
        Arc::new(value)
    }
    /// py: line 185
    pub fn __post_init__(&self) {
        if self
            .fields
            .iter()
            .any(|item| !Arc::ptr_eq(&item.checkpoint, &self.checkpoint))
        {
            panic!("ValueError: Stage row fields must retain the exact checkpoint.");
        }
        if self
            .fields
            .iter()
            .enumerate()
            .any(|(index, item)| item.field_position != index as i64)
        {
            panic!("ValueError: Stage row fields must retain exact position order.");
        }
        let Some(schema_fields) = concrete_fields(&self.checkpoint.state) else {
            panic!("ValueError: Stage row shape requires a concrete checkpoint.");
        };
        if self.fields.len() != schema_fields.len()
            || self
                .fields
                .iter()
                .zip(&schema_fields)
                .any(|(item, expected)| !Arc::ptr_eq(&item.evidence, expected))
        {
            panic!("ValueError: Stage row shape must retain complete field evidence.");
        }
    }
    /// py: line 209
    pub fn relation(&self) -> Arc<ProjectIRRelationAnchor> {
        self.checkpoint.relation.clone()
    }
    /// py: line 213
    pub fn evidence(&self) -> Arc<ProjectModuleRelationSemanticFacts> {
        self.checkpoint.evidence.clone()
    }
}

/// py: `_project/project_ir_properties.py:218`; `introduction_use` is `compare=False`.
#[derive(Debug, Clone)]
pub struct ProjectIRJoinedRowField {
    pub field_position: i64,
    pub evidence: Arc<ProjectRowField>,
    pub introduction_use: Arc<ProjectIRJoinInputUseOccurrence>,
    pub nulling_joins: Vec<Arc<ProjectIRPlanNodeRef>>,
    pub effective_nullability: ProjectRowFieldNullability,
}
py_eq!(ProjectIRJoinedRowField; hash; field_position, evidence, nulling_joins, effective_nullability);
impl ProjectIRJoinedRowField {
    pub fn new(
        field_position: i64,
        evidence: Arc<ProjectRowField>,
        introduction_use: Arc<ProjectIRJoinInputUseOccurrence>,
        nulling_joins: Vec<Arc<ProjectIRPlanNodeRef>>,
        effective_nullability: ProjectRowFieldNullability,
    ) -> Arc<Self> {
        let value = Self {
            field_position,
            evidence,
            introduction_use,
            nulling_joins,
            effective_nullability,
        };
        value.__post_init__();
        Arc::new(value)
    }
    /// py: line 230
    pub fn __post_init__(&self) {
        if self.field_position < 0 {
            panic!("ValueError: Joined field position must be non-negative.");
        }
        let unique: std::collections::HashSet<&Arc<ProjectIRPlanNodeRef>> =
            self.nulling_joins.iter().collect();
        if unique.len() != self.nulling_joins.len()
            || self
                .nulling_joins
                .windows(2)
                .any(|pair| pair[0].position >= pair[1].position)
        {
            panic!("ValueError: Joined field nulling refs must be unique and ordered.");
        }
        if self
            .nulling_joins
            .iter()
            .any(|item| !Arc::ptr_eq(&item.scope, &self.introduction_use.r#ref.scope))
        {
            panic!("ValueError: Joined field provenance requires one snapshot scope.");
        }
        if !self.nulling_joins.is_empty()
            && self.effective_nullability != ProjectRowFieldNullability::Nullable
        {
            panic!("ValueError: Null-generated joined fields must be nullable.");
        }
    }
}

/// py: `_project/project_ir_properties.py:258`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectIRJoinedRowShape {
    pub relation: Arc<ProjectIRRelationAnchor>,
    pub producer: Arc<ProjectIRPlanNodeOccurrence>,
    pub fields: Vec<Arc<ProjectIRJoinedRowField>>,
}
impl ProjectIRJoinedRowShape {
    pub fn new(
        relation: Arc<ProjectIRRelationAnchor>,
        producer: Arc<ProjectIRPlanNodeOccurrence>,
        fields: Vec<Arc<ProjectIRJoinedRowField>>,
    ) -> Arc<Self> {
        let value = Self {
            relation,
            producer,
            fields,
        };
        value.__post_init__();
        Arc::new(value)
    }
    /// py: line 265
    pub fn __post_init__(&self) {
        if self.producer.anchor != self.relation {
            panic!("ValueError: Joined row shape requires its exact producer node.");
        }
        if self
            .fields
            .iter()
            .enumerate()
            .any(|(index, item)| item.field_position != index as i64)
        {
            panic!("ValueError: Joined row fields must retain exact output order.");
        }
        if self.fields.iter().any(|item| {
            !Arc::ptr_eq(
                &item.introduction_use.r#ref.scope,
                &self.producer.r#ref.scope,
            )
        }) {
            panic!("ValueError: Joined row fields require one snapshot scope.");
        }
        let position = self.producer.r#ref.position;
        if self.fields.iter().any(|item| {
            item.introduction_use.slot.consumer.r#ref.position > position
                || item.nulling_joins.iter().any(|r| r.position > position)
        }) {
            panic!("ValueError: Joined row provenance cannot refer to a later JOIN.");
        }
    }
}

/// py: `_project/project_ir_properties.py:296`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectIRJoinRowOutput {
    pub occurrence: Arc<ProjectIROutputValueOccurrence>,
    pub row_shape: Arc<ProjectIRJoinedRowShape>,
}
impl ProjectIRJoinRowOutput {
    pub fn new(
        occurrence: Arc<ProjectIROutputValueOccurrence>,
        row_shape: Arc<ProjectIRJoinedRowShape>,
    ) -> Arc<Self> {
        let value = Self {
            occurrence,
            row_shape,
        };
        value.__post_init__();
        Arc::new(value)
    }
    /// py: line 302
    pub fn __post_init__(&self) {
        if self.occurrence.relation_anchor() != Some(&self.row_shape.relation)
            || !Arc::ptr_eq(&self.occurrence.producer, &self.row_shape.producer)
        {
            panic!("ValueError: JOIN row output must retain its exact producer and row.");
        }
    }
}

/// py: `_project/project_ir_properties.py:315`
#[derive(Clone, PartialEq, Eq)]
pub enum ProjectIRCurrentRowShape {
    ProjectIRRowShape(Arc<ProjectIRRowShape>),
    ProjectIRStageRowShape(Arc<ProjectIRStageRowShape>),
}
impl ProjectIRCurrentRowShape {
    pub fn relation(&self) -> Arc<ProjectIRRelationAnchor> {
        match self {
            Self::ProjectIRRowShape(shape) => shape.relation.clone(),
            Self::ProjectIRStageRowShape(shape) => shape.relation(),
        }
    }
    pub fn evidence(&self) -> Arc<ProjectModuleRelationSemanticFacts> {
        match self {
            Self::ProjectIRRowShape(shape) => shape.evidence.clone(),
            Self::ProjectIRStageRowShape(shape) => shape.evidence(),
        }
    }
}

/// py: `_project/project_ir_properties.py:319`
#[derive(Clone, PartialEq, Eq)]
pub struct ProjectIRScalarFieldOutput {
    pub occurrence: Arc<ProjectIROutputValueOccurrence>,
    pub row_shape: Arc<ProjectIRRowShape>,
    pub field: Arc<ProjectIRRowField>,
}
impl ProjectIRScalarFieldOutput {
    pub fn new(
        occurrence: Arc<ProjectIROutputValueOccurrence>,
        row_shape: Arc<ProjectIRRowShape>,
        field: Arc<ProjectIRRowField>,
    ) -> Arc<Self> {
        let value = Self {
            occurrence,
            row_shape,
            field,
        };
        value.__post_init__();
        Arc::new(value)
    }
    /// py: line 326
    pub fn __post_init__(&self) {
        let field_anchor = match &self.occurrence.anchor {
            ProjectIROutputAnchor::ProjectIRFieldAnchor(anchor) => Some(anchor),
            _ => None,
        };
        if field_anchor != Some(&self.field.anchor)
            || self.occurrence.producer.anchor != self.row_shape.relation
            || !self
                .row_shape
                .fields
                .iter()
                .any(|item| Arc::ptr_eq(item, &self.field))
        {
            panic!("ValueError: Scalar output must retain its exact row and field.");
        }
    }
}

/// py: `_project/project_ir_properties.py:343`
#[derive(Clone, PartialEq, Eq)]
pub struct ProjectIRStageScalarFieldOutput {
    pub occurrence: Arc<ProjectIROutputValueOccurrence>,
    pub row_shape: Arc<ProjectIRStageRowShape>,
    pub field: Arc<ProjectIRStageRowField>,
}
impl ProjectIRStageScalarFieldOutput {
    pub fn new(
        occurrence: Arc<ProjectIROutputValueOccurrence>,
        row_shape: Arc<ProjectIRStageRowShape>,
        field: Arc<ProjectIRStageRowField>,
    ) -> Arc<Self> {
        let value = Self {
            occurrence,
            row_shape,
            field,
        };
        value.__post_init__();
        Arc::new(value)
    }
    /// py: line 350
    pub fn __post_init__(&self) {
        let exact = match &self.occurrence.anchor {
            ProjectIROutputAnchor::ProjectIRStageFieldAnchor(anchor) => {
                Arc::ptr_eq(&anchor.producer, &self.occurrence.producer)
                    && anchor.field_position == self.field.field_position
                    && Arc::ptr_eq(&self.field.checkpoint, &self.row_shape.checkpoint)
                    && self.occurrence.producer.anchor == self.row_shape.relation()
            }
            _ => false,
        };
        if !exact {
            panic!("ValueError: Stage scalar output must retain its exact stage field.");
        }
    }
}

/// py: `_project/project_ir_properties.py:369`
#[derive(Clone, PartialEq, Eq)]
pub struct ProjectIRRelationRowOutput {
    pub occurrence: Arc<ProjectIROutputValueOccurrence>,
    pub row_shape: ProjectIRCurrentRowShape,
}
impl ProjectIRRelationRowOutput {
    pub fn new(
        occurrence: Arc<ProjectIROutputValueOccurrence>,
        row_shape: ProjectIRCurrentRowShape,
    ) -> Arc<Self> {
        let value = Self {
            occurrence,
            row_shape,
        };
        value.__post_init__();
        Arc::new(value)
    }
    /// py: line 375
    pub fn __post_init__(&self) {
        if self.occurrence.relation_anchor() != Some(&self.row_shape.relation()) {
            panic!("ValueError: Relation output must retain its exact relation anchor.");
        }
    }
}

/// py: `_project/project_ir_properties.py:386`
#[derive(Clone, PartialEq, Eq)]
pub enum ProjectIRCurrentOutput {
    ProjectIRScalarFieldOutput(Arc<ProjectIRScalarFieldOutput>),
    ProjectIRStageScalarFieldOutput(Arc<ProjectIRStageScalarFieldOutput>),
    ProjectIRRelationRowOutput(Arc<ProjectIRRelationRowOutput>),
}
impl ProjectIRCurrentOutput {
    pub fn occurrence(&self) -> &Arc<ProjectIROutputValueOccurrence> {
        match self {
            Self::ProjectIRScalarFieldOutput(output) => &output.occurrence,
            Self::ProjectIRStageScalarFieldOutput(output) => &output.occurrence,
            Self::ProjectIRRelationRowOutput(output) => &output.occurrence,
        }
    }
    /// `output.row_shape.relation`
    pub fn relation(&self) -> Arc<ProjectIRRelationAnchor> {
        match self {
            Self::ProjectIRScalarFieldOutput(output) => output.row_shape.relation.clone(),
            Self::ProjectIRStageScalarFieldOutput(output) => output.row_shape.relation(),
            Self::ProjectIRRelationRowOutput(output) => output.row_shape.relation(),
        }
    }
    /// `output.row_shape.evidence`
    pub fn evidence(&self) -> Arc<ProjectModuleRelationSemanticFacts> {
        match self {
            Self::ProjectIRScalarFieldOutput(output) => output.row_shape.evidence.clone(),
            Self::ProjectIRStageScalarFieldOutput(output) => output.row_shape.evidence(),
            Self::ProjectIRRelationRowOutput(output) => output.row_shape.evidence(),
        }
    }
    /// The carrier object's address, for Python `is`.
    pub fn addr(&self) -> *const () {
        match self {
            Self::ProjectIRScalarFieldOutput(output) => Arc::as_ptr(output).cast(),
            Self::ProjectIRStageScalarFieldOutput(output) => Arc::as_ptr(output).cast(),
            Self::ProjectIRRelationRowOutput(output) => Arc::as_ptr(output).cast(),
        }
    }
}

impl ProjectIRScalarFieldOutputOrProjectIRStageScalarFieldOutput {
    pub fn occurrence(&self) -> &Arc<ProjectIROutputValueOccurrence> {
        match self {
            Self::ProjectIRScalarFieldOutput(output) => &output.occurrence,
            Self::ProjectIRStageScalarFieldOutput(output) => &output.occurrence,
        }
    }
    pub fn addr(&self) -> *const () {
        match self {
            Self::ProjectIRScalarFieldOutput(output) => Arc::as_ptr(output).cast(),
            Self::ProjectIRStageScalarFieldOutput(output) => Arc::as_ptr(output).cast(),
        }
    }
}

/// py: `_project/project_ir_properties.py:393`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ProjectIRProvidedPropertySlot {
    OutputShape,
    CardinalityBounds,
    Multiplicity,
    RelationResultOrdering,
    LocalGrainEvidence,
    FactDomains,
    FreeBindings,
    NullExtension,
    PolicyEvaluation,
}
impl ProjectIRProvidedPropertySlot {
    pub const ALL: &'static [Self] = &[
        Self::OutputShape,
        Self::CardinalityBounds,
        Self::Multiplicity,
        Self::RelationResultOrdering,
        Self::LocalGrainEvidence,
        Self::FactDomains,
        Self::FreeBindings,
        Self::NullExtension,
        Self::PolicyEvaluation,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::OutputShape => "output_shape",
            Self::CardinalityBounds => "cardinality_bounds",
            Self::Multiplicity => "multiplicity",
            Self::RelationResultOrdering => "relation_result_ordering",
            Self::LocalGrainEvidence => "local_grain_evidence",
            Self::FactDomains => "fact_domains",
            Self::FreeBindings => "free_bindings",
            Self::NullExtension => "null_extension",
            Self::PolicyEvaluation => "policy_evaluation",
        }
    }
    /// `tuple(ProjectIRProvidedPropertySlot).index(self)`
    pub fn index(self) -> usize {
        Self::ALL
            .iter()
            .position(|item| *item == self)
            .unwrap_or_default()
    }
}

/// py: `_project/project_ir_properties.py:407`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectIRPropertyAvailability {
    Unknown,
    NotApplicable,
}
impl ProjectIRPropertyAvailability {
    pub const ALL: &'static [Self] = &[Self::Unknown, Self::NotApplicable];
    pub fn value(self) -> &'static str {
        match self {
            Self::Unknown => "unknown",
            Self::NotApplicable => "not_applicable",
        }
    }
}

/// py: `_project/project_ir_properties.py:415`
#[derive(Clone, PartialEq, Eq)]
pub struct ProjectIRProvidedOutputShape {
    pub output: ProjectIRCurrentOutput,
}
impl ProjectIRProvidedOutputShape {
    pub fn property_slot(&self) -> ProjectIRProvidedPropertySlot {
        ProjectIRProvidedPropertySlot::OutputShape
    }
}

/// py: `_project/project_ir_properties.py:429`
#[derive(Clone, PartialEq, Eq)]
pub struct ProjectIRProvidedBagMultiplicity {
    pub output: Arc<ProjectIRRelationRowOutput>,
}
impl ProjectIRProvidedBagMultiplicity {
    pub fn property_slot(&self) -> ProjectIRProvidedPropertySlot {
        ProjectIRProvidedPropertySlot::Multiplicity
    }
}

/// py: `_project/project_ir_properties.py:444`
#[derive(Clone, PartialEq, Eq)]
pub struct ProjectIRProvidedClosedBindings {
    pub output: Arc<ProjectIRRelationRowOutput>,
}
impl ProjectIRProvidedClosedBindings {
    pub fn property_slot(&self) -> ProjectIRProvidedPropertySlot {
        ProjectIRProvidedPropertySlot::FreeBindings
    }
    pub fn bindings(&self) -> Vec<crate::py::Object> {
        Vec::new()
    }
}

/// py: `_project/project_ir_properties.py:462`
pub fn _validate_clause_evidence(
    output: &ProjectIRRelationRowOutput,
    evidence: &Arc<ProjectModuleRelationSemanticFacts>,
    role: ProjectModuleFactOccurrenceRole,
    label: &str,
) -> Vec<Arc<ProjectModuleClauseDependencyFact>> {
    _validate_relation_evidence(output, evidence, label);
    let facts: Vec<_> = evidence
        .clause_dependencies
        .iter()
        .filter(|item| item.role == role)
        .cloned()
        .collect();
    if facts.is_empty() {
        panic!("ValueError: {label} requires non-empty exact evidence.");
    }
    if facts
        .iter()
        .any(|item| item.status != ProjectModuleCandidateBucketStatus::Concrete)
    {
        panic!("ValueError: {label} requires matching concrete semantic evidence.");
    }
    if facts
        .iter()
        .enumerate()
        .any(|(index, item)| item.source_ordinal != index as i64)
    {
        panic!("ValueError: {label} must retain exact source order.");
    }
    facts
}

/// py: `_project/project_ir_properties.py:482`
pub fn _validate_relation_evidence(
    output: &ProjectIRRelationRowOutput,
    evidence: &Arc<ProjectModuleRelationSemanticFacts>,
    label: &str,
) {
    if !Arc::ptr_eq(evidence, &output.row_shape.evidence()) {
        panic!("ValueError: {label} must reuse the output's exact semantic authority.");
    }
}

/// The `TableDef`/`QueryDef` clauses `(order_by, limit, group_by)` of a derived relation.
fn derived_clauses(
    ast: &Ast,
    definition: &DefinitionOrValuesRelationDefEtcab6652,
    label: &str,
) -> (
    Option<Id<pietto_ast::ast_nodes::OrderByClause>>,
    Option<Id<pietto_ast::ast_nodes::LimitClause>>,
    Option<Id<pietto_ast::ast_nodes::GroupByClause>>,
) {
    match definition {
        DefinitionOrValuesRelationDefEtcab6652::Definition(Definition::TableDef(id)) => {
            let node = ast.get(*id);
            (
                node.order_by_clause,
                node.limit_clause,
                node.group_by_clause,
            )
        }
        DefinitionOrValuesRelationDefEtcab6652::Definition(Definition::QueryDef(id)) => {
            let node = ast.get(*id);
            (
                node.order_by_clause,
                node.limit_clause,
                node.group_by_clause,
            )
        }
        _ => panic!("TypeError: {label} requires a derived relation."),
    }
}

/// py: `_project/project_ir_properties.py:495`; `evidence` is `compare=False`.
#[derive(Clone)]
pub struct ProjectIRProvidedRelationOrdering {
    pub output: Arc<ProjectIRRelationRowOutput>,
    pub evidence: Arc<ProjectModuleRelationSemanticFacts>,
    pub items: Vec<Id<OrderItem>>,
}
py_eq!(ProjectIRProvidedRelationOrdering; output, items);
impl ProjectIRProvidedRelationOrdering {
    /// py: line 506 (`__post_init__` derives `items`)
    pub fn new(
        ast: &Ast,
        output: Arc<ProjectIRRelationRowOutput>,
        evidence: Arc<ProjectModuleRelationSemanticFacts>,
    ) -> Arc<Self> {
        let label = "Relation-result ordering";
        _validate_relation_evidence(&output, &evidence, label);
        let (order_by, _, group_by) = derived_clauses(ast, &evidence.owner.definition, label);
        let Some(clause) = order_by else {
            panic!("ValueError: Relation-result ordering requires an exact order clause.");
        };
        let items = ast.get(clause).items.clone();
        if group_by.is_some() {
            let facts = _validate_clause_evidence(
                &output,
                &evidence,
                ProjectModuleFactOccurrenceRole::GroupedOrder,
                label,
            );
            if facts.len() != items.len()
                || facts.iter().zip(&items).any(|(fact, item)| {
                    fact.source_occurrence
                        != GroupByItemOrOrderItemOrNameExprOrCallExpr::OrderItem(*item)
                })
            {
                panic!("ValueError: Relation-result ordering requires complete grouped evidence.");
            }
        }
        Arc::new(Self {
            output,
            evidence,
            items,
        })
    }
    pub fn property_slot(&self) -> ProjectIRProvidedPropertySlot {
        ProjectIRProvidedPropertySlot::RelationResultOrdering
    }
}

/// py: `_project/project_ir_properties.py:544`; `evidence` is `compare=False`.
#[derive(Clone)]
pub struct ProjectIRProvidedLocalGrainEvidence {
    pub output: Arc<ProjectIRRelationRowOutput>,
    pub evidence: Arc<ProjectModuleRelationSemanticFacts>,
    pub occurrences: Vec<Id<GroupByItem>>,
}
py_eq!(ProjectIRProvidedLocalGrainEvidence; output, occurrences);
impl ProjectIRProvidedLocalGrainEvidence {
    /// py: line 555 (`__post_init__` derives `occurrences`)
    pub fn new(
        output: Arc<ProjectIRRelationRowOutput>,
        evidence: Arc<ProjectModuleRelationSemanticFacts>,
    ) -> Arc<Self> {
        let facts = _validate_clause_evidence(
            &output,
            &evidence,
            ProjectModuleFactOccurrenceRole::GroupKey,
            "Local grain evidence",
        );
        let occurrences = facts
            .iter()
            .map(|item| match item.source_occurrence {
                GroupByItemOrOrderItemOrNameExprOrCallExpr::GroupByItem(id) => id,
                _ => panic!("TypeError: Local grain evidence requires exact group-key items."),
            })
            .collect();
        Arc::new(Self {
            output,
            evidence,
            occurrences,
        })
    }
    pub fn property_slot(&self) -> ProjectIRProvidedPropertySlot {
        ProjectIRProvidedPropertySlot::LocalGrainEvidence
    }
}

/// py: `_project/project_ir_properties.py:576`; `evidence` is `compare=False`.
#[derive(Clone)]
pub struct ProjectIRProvidedCardinalityUpperBound {
    pub output: Arc<ProjectIRRelationRowOutput>,
    pub evidence: Arc<ProjectModuleRelationSemanticFacts>,
    pub upper_bound: i64,
}
py_eq!(ProjectIRProvidedCardinalityUpperBound; output, upper_bound);
impl ProjectIRProvidedCardinalityUpperBound {
    /// py: line 587 (`__post_init__` derives `upper_bound`)
    pub fn new(
        ast: &Ast,
        output: Arc<ProjectIRRelationRowOutput>,
        evidence: Arc<ProjectModuleRelationSemanticFacts>,
    ) -> Arc<Self> {
        _validate_relation_evidence(&output, &evidence, "Cardinality bound");
        let (_, limit, _) = derived_clauses(ast, &evidence.owner.definition, "Cardinality bound");
        let literal = match limit.map(|clause| ast.get(clause).expression) {
            Some(pietto_ast::ast_nodes::Expr::LiteralExpr(id)) => &ast.get(id).value,
            _ => panic!("ValueError: Cardinality bound requires an exact static integer LIMIT."),
        };
        let upper_bound = match literal {
            LiteralValue::Int(value) => value
                .decimal_unlimited()
                .parse::<i64>()
                .ok()
                .filter(|value| (0..=MAX_RELATION_LIMIT).contains(value)),
            _ => None,
        };
        let Some(upper_bound) = upper_bound else {
            panic!("ValueError: Cardinality bound requires a valid static LIMIT.");
        };
        Arc::new(Self {
            output,
            evidence,
            upper_bound,
        })
    }
    pub fn property_slot(&self) -> ProjectIRProvidedPropertySlot {
        ProjectIRProvidedPropertySlot::CardinalityBounds
    }
}

/// py: `_project/project_ir_properties.py:619`; `evidence` is `compare=False`.
#[derive(Clone)]
pub struct ProjectIRProvidedEvaluationPolicy {
    pub output: ProjectIRScalarFieldOutputOrProjectIRStageScalarFieldOutput,
    pub evidence: Arc<ProjectModuleWindowOutputFact>,
    pub policy: Arc<WindowFunctionFramePolicy>,
}
py_eq!(ProjectIRProvidedEvaluationPolicy; output, policy);
impl ProjectIRProvidedEvaluationPolicy {
    /// py: line 630 (`__post_init__` derives `policy`)
    pub fn new(
        output: ProjectIRScalarFieldOutputOrProjectIRStageScalarFieldOutput,
        evidence: Arc<ProjectModuleWindowOutputFact>,
    ) -> Arc<Self> {
        let (field_owner, field_position, field_name, row_evidence) = match &output {
            ProjectIRScalarFieldOutputOrProjectIRStageScalarFieldOutput::ProjectIRScalarFieldOutput(
                output,
            ) => {
                let identity = &output.field.anchor.identity;
                (
                    identity.owner.clone(),
                    identity.field_position,
                    identity.name.clone(),
                    output.row_shape.evidence.clone(),
                )
            }
            ProjectIRScalarFieldOutputOrProjectIRStageScalarFieldOutput::ProjectIRStageScalarFieldOutput(
                output,
            ) => (
                output.row_shape.relation().identity.clone(),
                output.field.field_position,
                output.field.evidence.name.clone(),
                output.row_shape.evidence(),
            ),
        };
        let project_fact = match &evidence.project_fact {
            Some(project_fact)
                if evidence.status == ProjectModuleCandidateBucketStatus::Concrete
                    && row_evidence
                        .window_outputs
                        .iter()
                        .any(|item| Arc::ptr_eq(item, &evidence))
                    && _declaration_identity(&evidence.owner) == field_owner
                    && evidence.selected_output_ordinal == field_position
                    && evidence.output_name.as_deref() == Some(field_name.as_str()) =>
            {
                project_fact
            }
            _ => panic!("ValueError: Evaluation policy must match exact concrete output evidence."),
        };
        let policy = match &project_fact.analysis {
            WindowAnalysis::WindowExpressionAnalysis(analysis) => {
                analysis.validated_specification.function_policy.clone()
            }
            WindowAnalysis::AggregateWindowAnalysis(analysis) => {
                analysis.validated_specification.function_policy.clone()
            }
        };
        Arc::new(Self {
            output,
            evidence,
            policy,
        })
    }
    pub fn property_slot(&self) -> ProjectIRProvidedPropertySlot {
        ProjectIRProvidedPropertySlot::PolicyEvaluation
    }
}

/// py: `_project/project_ir_properties.py:671`
#[derive(Clone, PartialEq, Eq)]
pub struct ProjectIRUnavailableProvidedProperty {
    pub output: ProjectIRCurrentOutput,
    pub property_slot: ProjectIRProvidedPropertySlot,
    pub availability: ProjectIRPropertyAvailability,
}
impl ProjectIRUnavailableProvidedProperty {
    pub fn new(
        output: ProjectIRCurrentOutput,
        property_slot: ProjectIRProvidedPropertySlot,
        availability: ProjectIRPropertyAvailability,
    ) -> Arc<Self> {
        let value = Self {
            output,
            property_slot,
            availability,
        };
        value.__post_init__();
        Arc::new(value)
    }
    /// py: line 678
    pub fn __post_init__(&self) {
        if self.property_slot == ProjectIRProvidedPropertySlot::OutputShape {
            panic!("ValueError: Current typed outputs always establish output shape.");
        }
    }
}

/// py: `_project/project_ir_properties.py:689`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectIRProvidedNullExtension {
    pub output: Arc<ProjectIRJoinRowOutput>,
    pub fields: Vec<Arc<ProjectIRJoinedRowField>>,
}
impl ProjectIRProvidedNullExtension {
    /// py: line 695 (`__post_init__` derives `fields`)
    pub fn new(output: Arc<ProjectIRJoinRowOutput>) -> Arc<Self> {
        let fields = output.row_shape.fields.clone();
        if !fields.iter().any(|item| !item.nulling_joins.is_empty()) {
            panic!("ValueError: Positive NULL_EXTENSION requires exact nulling evidence.");
        }
        Arc::new(Self { output, fields })
    }
    pub fn property_slot(&self) -> ProjectIRProvidedPropertySlot {
        ProjectIRProvidedPropertySlot::NullExtension
    }
}

/// py: `_project/project_ir_properties.py:707`
#[derive(Clone, PartialEq, Eq)]
pub enum ProjectIRProvidedProperty {
    ProjectIRProvidedOutputShape(Arc<ProjectIRProvidedOutputShape>),
    ProjectIRProvidedBagMultiplicity(Arc<ProjectIRProvidedBagMultiplicity>),
    ProjectIRProvidedClosedBindings(Arc<ProjectIRProvidedClosedBindings>),
    ProjectIRProvidedRelationOrdering(Arc<ProjectIRProvidedRelationOrdering>),
    ProjectIRProvidedLocalGrainEvidence(Arc<ProjectIRProvidedLocalGrainEvidence>),
    ProjectIRProvidedCardinalityUpperBound(Arc<ProjectIRProvidedCardinalityUpperBound>),
    ProjectIRProvidedEvaluationPolicy(Arc<ProjectIRProvidedEvaluationPolicy>),
    ProjectIRUnavailableProvidedProperty(Arc<ProjectIRUnavailableProvidedProperty>),
}
impl ProjectIRProvidedProperty {
    pub fn property_slot(&self) -> ProjectIRProvidedPropertySlot {
        match self {
            Self::ProjectIRProvidedOutputShape(item) => item.property_slot(),
            Self::ProjectIRProvidedBagMultiplicity(item) => item.property_slot(),
            Self::ProjectIRProvidedClosedBindings(item) => item.property_slot(),
            Self::ProjectIRProvidedRelationOrdering(item) => item.property_slot(),
            Self::ProjectIRProvidedLocalGrainEvidence(item) => item.property_slot(),
            Self::ProjectIRProvidedCardinalityUpperBound(item) => item.property_slot(),
            Self::ProjectIRProvidedEvaluationPolicy(item) => item.property_slot(),
            Self::ProjectIRUnavailableProvidedProperty(item) => item.property_slot,
        }
    }
    /// `item.output.occurrence`
    pub fn occurrence(&self) -> &Arc<ProjectIROutputValueOccurrence> {
        match self {
            Self::ProjectIRProvidedOutputShape(item) => item.output.occurrence(),
            Self::ProjectIRProvidedBagMultiplicity(item) => &item.output.occurrence,
            Self::ProjectIRProvidedClosedBindings(item) => &item.output.occurrence,
            Self::ProjectIRProvidedRelationOrdering(item) => &item.output.occurrence,
            Self::ProjectIRProvidedLocalGrainEvidence(item) => &item.output.occurrence,
            Self::ProjectIRProvidedCardinalityUpperBound(item) => &item.output.occurrence,
            Self::ProjectIRProvidedEvaluationPolicy(item) => item.output.occurrence(),
            Self::ProjectIRUnavailableProvidedProperty(item) => item.output.occurrence(),
        }
    }
    /// `item.output`, as the current output it is (the same carrier object).
    pub fn output(&self) -> ProjectIRCurrentOutput {
        use ProjectIRScalarFieldOutputOrProjectIRStageScalarFieldOutput as Scalar;
        let scalar = |output: &Scalar| match output {
            Scalar::ProjectIRScalarFieldOutput(output) => {
                ProjectIRCurrentOutput::ProjectIRScalarFieldOutput(output.clone())
            }
            Scalar::ProjectIRStageScalarFieldOutput(output) => {
                ProjectIRCurrentOutput::ProjectIRStageScalarFieldOutput(output.clone())
            }
        };
        let row = |output: &Arc<ProjectIRRelationRowOutput>| {
            ProjectIRCurrentOutput::ProjectIRRelationRowOutput(output.clone())
        };
        match self {
            Self::ProjectIRProvidedOutputShape(item) => item.output.clone(),
            Self::ProjectIRProvidedBagMultiplicity(item) => row(&item.output),
            Self::ProjectIRProvidedClosedBindings(item) => row(&item.output),
            Self::ProjectIRProvidedRelationOrdering(item) => row(&item.output),
            Self::ProjectIRProvidedLocalGrainEvidence(item) => row(&item.output),
            Self::ProjectIRProvidedCardinalityUpperBound(item) => row(&item.output),
            Self::ProjectIRProvidedEvaluationPolicy(item) => scalar(&item.output),
            Self::ProjectIRUnavailableProvidedProperty(item) => item.output.clone(),
        }
    }
    /// The carrier object's address, for Python `is`.
    pub fn addr(&self) -> *const () {
        match self {
            Self::ProjectIRProvidedOutputShape(item) => Arc::as_ptr(item).cast(),
            Self::ProjectIRProvidedBagMultiplicity(item) => Arc::as_ptr(item).cast(),
            Self::ProjectIRProvidedClosedBindings(item) => Arc::as_ptr(item).cast(),
            Self::ProjectIRProvidedRelationOrdering(item) => Arc::as_ptr(item).cast(),
            Self::ProjectIRProvidedLocalGrainEvidence(item) => Arc::as_ptr(item).cast(),
            Self::ProjectIRProvidedCardinalityUpperBound(item) => Arc::as_ptr(item).cast(),
            Self::ProjectIRProvidedEvaluationPolicy(item) => Arc::as_ptr(item).cast(),
            Self::ProjectIRUnavailableProvidedProperty(item) => Arc::as_ptr(item).cast(),
        }
    }
    /// Python `self is other`.
    pub fn is(&self, other: &Self) -> bool {
        self.addr() == other.addr()
    }
    /// The address of `item.output`, for Python `is`.
    pub fn output_addr(&self) -> *const () {
        match self {
            Self::ProjectIRProvidedOutputShape(item) => item.output.addr(),
            Self::ProjectIRProvidedBagMultiplicity(item) => Arc::as_ptr(&item.output).cast(),
            Self::ProjectIRProvidedClosedBindings(item) => Arc::as_ptr(&item.output).cast(),
            Self::ProjectIRProvidedRelationOrdering(item) => Arc::as_ptr(&item.output).cast(),
            Self::ProjectIRProvidedLocalGrainEvidence(item) => Arc::as_ptr(&item.output).cast(),
            Self::ProjectIRProvidedCardinalityUpperBound(item) => Arc::as_ptr(&item.output).cast(),
            Self::ProjectIRProvidedEvaluationPolicy(item) => item.output.addr(),
            Self::ProjectIRUnavailableProvidedProperty(item) => item.output.addr(),
        }
    }
}

/// py: `_project/project_ir_properties.py:719`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ProjectIRRequiredPropertySlot {
    RowShape,
    Ordering,
    LocalGrainEvidence,
}
impl ProjectIRRequiredPropertySlot {
    pub const ALL: &'static [Self] = &[Self::RowShape, Self::Ordering, Self::LocalGrainEvidence];
    pub fn value(self) -> &'static str {
        match self {
            Self::RowShape => "row_shape",
            Self::Ordering => "ordering",
            Self::LocalGrainEvidence => "local_grain_evidence",
        }
    }
    /// `tuple(ProjectIRRequiredPropertySlot).index(self)`
    pub fn index(self) -> usize {
        Self::ALL
            .iter()
            .position(|item| *item == self)
            .unwrap_or_default()
    }
}

/// py: `_project/project_ir_properties.py:728`
#[derive(Clone, PartialEq, Eq)]
pub struct ProjectIRRequiredRowShape {
    pub input_slot: Arc<ProjectIRInputSlotOccurrence>,
    pub row_shape: Arc<ProjectIRRowShape>,
    pub authority: Arc<ProjectIRResolvedRelationAnchor>,
}
impl ProjectIRRequiredRowShape {
    pub fn new(
        input_slot: Arc<ProjectIRInputSlotOccurrence>,
        row_shape: Arc<ProjectIRRowShape>,
        authority: Arc<ProjectIRResolvedRelationAnchor>,
    ) -> Arc<Self> {
        let value = Self {
            input_slot,
            row_shape,
            authority,
        };
        value.__post_init__();
        Arc::new(value)
    }
    /// py: line 735
    pub fn __post_init__(&self) {
        if self.authority.reference.owner != self.input_slot.consumer.anchor.identity
            || self.authority.target != self.row_shape.relation.identity
        {
            panic!("ValueError: Required row shape must retain consumer-side authority.");
        }
    }
    pub fn property_slot(&self) -> ProjectIRRequiredPropertySlot {
        ProjectIRRequiredPropertySlot::RowShape
    }
}

/// py: `_project/project_ir_properties.py:754`
pub type ProjectIRRequiredInputProperty = Arc<ProjectIRRequiredRowShape>;

macro_rules! evidence_enum {
    ($(#[$m:meta])* $name:ident { $($variant:ident = $value:literal),+ $(,)? }) => {
        $(#[$m])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum $name { $($variant),+ }
        impl $name {
            pub const ALL: &'static [Self] = &[$(Self::$variant),+];
            pub fn value(self) -> &'static str {
                match self { $(Self::$variant => $value),+ }
            }
        }
        impl PartialOrd for $name {
            fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
                Some(self.cmp(other))
            }
        }
        impl Ord for $name {
            fn cmp(&self, other: &Self) -> std::cmp::Ordering {
                self.value().cmp(other.value())
            }
        }
    };
}

evidence_enum!(
    /// py: `_project/project_ir_properties.py:757`
    ProjectIRDeterminismEvidence {
        Unknown = "unknown",
        Deterministic = "deterministic",
        Volatile = "volatile",
    }
);
evidence_enum!(
    /// py: `_project/project_ir_properties.py:765`
    ProjectIRErrorBehaviorEvidence {
        Unknown = "unknown",
        MayError = "may_error",
        CannotError = "cannot_error",
    }
);
evidence_enum!(
    /// py: `_project/project_ir_properties.py:773`
    ProjectIRSideEffectEvidence {
        Unknown = "unknown",
        HasSideEffects = "has_side_effects",
        SideEffectFree = "side_effect_free",
    }
);
evidence_enum!(
    /// py: `_project/project_ir_properties.py:781`
    ProjectIREvaluationCountEvidence {
        Unknown = "unknown",
        Sensitive = "sensitive",
        Insensitive = "insensitive",
    }
);

/// py: `_project/project_ir_properties.py:790`
#[derive(Clone, PartialEq, Eq)]
pub struct ProjectIREffectEvidence {
    pub output: ProjectIRCurrentOutput,
    pub determinism: ProjectIRDeterminismEvidence,
    pub error_behavior: ProjectIRErrorBehaviorEvidence,
    pub side_effects: ProjectIRSideEffectEvidence,
    pub evaluation_count: ProjectIREvaluationCountEvidence,
}
impl ProjectIREffectEvidence {
    pub fn new(
        output: ProjectIRCurrentOutput,
        determinism: ProjectIRDeterminismEvidence,
        error_behavior: ProjectIRErrorBehaviorEvidence,
        side_effects: ProjectIRSideEffectEvidence,
        evaluation_count: ProjectIREvaluationCountEvidence,
    ) -> Arc<Self> {
        let value = Self {
            output,
            determinism,
            error_behavior,
            side_effects,
            evaluation_count,
        };
        value.__post_init__();
        Arc::new(value)
    }
    /// py: line 799
    pub fn __post_init__(&self) {
        if self.determinism != ProjectIRDeterminismEvidence::Unknown
            || self.error_behavior != ProjectIRErrorBehaviorEvidence::Unknown
            || self.side_effects != ProjectIRSideEffectEvidence::Unknown
            || self.evaluation_count != ProjectIREvaluationCountEvidence::Unknown
        {
            panic!("ValueError: Current Project authority supports only unknown effect evidence.");
        }
    }
}

/// An operation that effect catalog v1 holds (Phase88 88A, D12): a read of an input row's
/// field, or a literal written inline. A placeholder (a header parameter or a bind-safe
/// literal) is never one, so a rule never duplicates it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectIREffectCatalogOperation {
    FieldRead,
    InlineLiteral,
}

impl ProjectIREffectCatalogOperation {
    /// Its name in the plan observation's rewrite evidence.
    pub fn value(self) -> &'static str {
        match self {
            Self::FieldRead => "field_read",
            Self::InlineLiteral => "inline_literal",
        }
    }
}

/// One row of effect catalog v1: an operation and its effects in every database state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ProjectIREffectCatalogEntry {
    pub operation: ProjectIREffectCatalogOperation,
    pub determinism: ProjectIRDeterminismEvidence,
    pub error_behavior: ProjectIRErrorBehaviorEvidence,
    pub side_effects: ProjectIRSideEffectEvidence,
    pub evaluation_count: ProjectIREvaluationCountEvidence,
}

/// Effect catalog v1 (internal): only what rewrite rule set v1's lemmas read. Only the rewriter
/// and its check consult it, and only with `--rewrite-rules v1`; the IR's effect evidence above
/// stays Unknown, so IR, inspection and observation bytes do not move.
pub const PROJECT_IR_EFFECT_CATALOG_V1: &[ProjectIREffectCatalogEntry] = &[
    ProjectIREffectCatalogEntry {
        operation: ProjectIREffectCatalogOperation::FieldRead,
        determinism: ProjectIRDeterminismEvidence::Deterministic,
        error_behavior: ProjectIRErrorBehaviorEvidence::CannotError,
        side_effects: ProjectIRSideEffectEvidence::SideEffectFree,
        evaluation_count: ProjectIREvaluationCountEvidence::Insensitive,
    },
    ProjectIREffectCatalogEntry {
        operation: ProjectIREffectCatalogOperation::InlineLiteral,
        determinism: ProjectIRDeterminismEvidence::Deterministic,
        error_behavior: ProjectIRErrorBehaviorEvidence::CannotError,
        side_effects: ProjectIRSideEffectEvidence::SideEffectFree,
        evaluation_count: ProjectIREvaluationCountEvidence::Insensitive,
    },
];

/// The catalog v1 row of `operation`.
pub fn effect_catalog_v1(
    operation: ProjectIREffectCatalogOperation,
) -> Option<&'static ProjectIREffectCatalogEntry> {
    #[cfg(feature = "forge-counters")]
    pietto_semantic::forge_counters::hit("project_ir_properties.effect_catalog_v1");
    PROJECT_IR_EFFECT_CATALOG_V1
        .iter()
        .find(|entry| entry.operation == operation)
}

/// py: `_project/project_ir_properties.py:818`; `statistics` is always empty (`tuple[Never, ...]`).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectIREstimateBoundary {
    pub scope: Arc<ProjectIRSnapshotScope>,
    pub statistics: Vec<crate::py::Never>,
}
impl ProjectIREstimateBoundary {
    pub fn new(scope: Arc<ProjectIRSnapshotScope>) -> Arc<Self> {
        Arc::new(Self {
            scope,
            statistics: Vec::new(),
        })
    }
    /// py: line 829
    pub fn __post_init__(&self) {
        if !self.statistics.is_empty() {
            panic!("ValueError: Current Project IR has no legitimate estimate producer.");
        }
    }
}

/// py: `_project/project_ir_properties.py:859`; `estimates` is `compare=False`.
#[derive(Clone)]
pub struct ProjectIRPropertyStage {
    pub structural: Arc<ProjectIRStructuralStage>,
    pub estimates: Arc<ProjectIREstimateBoundary>,
    pub outputs: Vec<ProjectIRCurrentOutput>,
    pub provided: Vec<ProjectIRProvidedProperty>,
    pub required: Vec<ProjectIRRequiredInputProperty>,
    pub effects: Vec<Arc<ProjectIREffectEvidence>>,
}
py_eq!(ProjectIRPropertyStage; structural, outputs, provided, required, effects);
impl ProjectIRPropertyStage {
    pub fn new(
        structural: Arc<ProjectIRStructuralStage>,
        estimates: Arc<ProjectIREstimateBoundary>,
        outputs: Vec<ProjectIRCurrentOutput>,
        provided: Vec<ProjectIRProvidedProperty>,
        required: Vec<ProjectIRRequiredInputProperty>,
        effects: Vec<Arc<ProjectIREffectEvidence>>,
    ) -> Arc<Self> {
        let value = Self {
            structural,
            estimates,
            outputs,
            provided,
            required,
            effects,
        };
        value.__post_init__();
        Arc::new(value)
    }
    /// py: line 870
    pub fn __post_init__(&self) {
        if !Arc::ptr_eq(&self.estimates.scope, &self.structural.scope) {
            panic!("ValueError: Property and estimate stages require one snapshot scope.");
        }
        if self.outputs.len() != self.structural.outputs.len()
            || self
                .outputs
                .iter()
                .zip(&self.structural.outputs)
                .any(|(model, occurrence)| !Arc::ptr_eq(model.occurrence(), occurrence))
        {
            panic!("ValueError: Property outputs must retain exact structural output coordinates.");
        }
        for output in &self.outputs {
            let relation = output.relation();
            let matches: Vec<_> = self
                .structural
                .subjects
                .iter()
                .filter_map(|item| match item {
                    ProjectIRRelationSubject::ProjectIRConcreteRelationSubject(subject)
                        if subject.anchor == relation =>
                    {
                        Some(subject)
                    }
                    _ => None,
                })
                .collect();
            if matches.len() != 1 || !Arc::ptr_eq(&matches[0].evidence, &output.evidence()) {
                panic!(
                    "ValueError: Property outputs require exact retained concrete subject authority."
                );
            }
        }
        let retained = |addr: *const ()| self.outputs.iter().any(|output| output.addr() == addr);
        if self
            .provided
            .iter()
            .any(|item| !retained(item.output_addr()))
        {
            panic!("ValueError: Provided properties require retained output occurrences.");
        }
        let provided_keys: Vec<(i64, usize)> = self
            .provided
            .iter()
            .map(|item| {
                (
                    item.occurrence().r#ref.position,
                    item.property_slot().index(),
                )
            })
            .collect();
        check_unique_sorted(
            &provided_keys,
            "Provided property slots require unique authority.",
            "Provided properties must retain structural order.",
        );
        if self.required.iter().any(|item| {
            !self
                .structural
                .input_slots
                .iter()
                .any(|slot| Arc::ptr_eq(&item.input_slot, slot))
        }) {
            panic!("ValueError: Required properties require retained consumer slots.");
        }
        if self.required.iter().any(|item| {
            !self.structural.uses.iter().any(|use_| match use_ {
                ProjectIRStructuralUseOccurrence::ProjectIRUseOccurrence(use_) => {
                    Arc::ptr_eq(&use_.slot, &item.input_slot)
                        && matches!(
                            &use_.anchor,
                            ProjectIRUseAnchor::ProjectIRResolvedRelationAnchor(anchor)
                                if Arc::ptr_eq(anchor, &item.authority)
                        )
                }
                ProjectIRStructuralUseOccurrence::ProjectIROperatorFlowUseOccurrence(_) => false,
            })
        }) {
            panic!("ValueError: Required properties require exact structural use authority.");
        }
        let required_keys: Vec<(i64, usize)> = self
            .required
            .iter()
            .map(|item| (item.input_slot.r#ref.position, item.property_slot().index()))
            .collect();
        check_unique_sorted(
            &required_keys,
            "Required property slots require unique authority.",
            "Required properties must retain structural order.",
        );
        if self
            .effects
            .iter()
            .any(|item| !retained(item.output.addr()))
        {
            panic!("ValueError: Effect evidence requires retained output occurrences.");
        }
        let effect_positions: Vec<i64> = self
            .effects
            .iter()
            .map(|item| item.output.occurrence().r#ref.position)
            .collect();
        check_unique_sorted(
            &effect_positions,
            "One output cannot select an effect-evidence winner.",
            "Effect evidence must retain structural order.",
        );
    }
    pub fn scope(&self) -> Arc<ProjectIRSnapshotScope> {
        self.structural.scope.clone()
    }
    pub fn free_outer_bindings(&self) -> Vec<crate::py::Object> {
        self.structural.free_outer_bindings()
    }
}

/// `len(set(keys)) != len(keys)` then `keys != tuple(sorted(keys))`, each a `ValueError`.
fn check_unique_sorted<T: Ord + std::hash::Hash>(keys: &[T], duplicate: &str, unordered: &str) {
    let unique: std::collections::HashSet<&T> = keys.iter().collect();
    if unique.len() != keys.len() {
        panic!("ValueError: {duplicate}");
    }
    if keys.windows(2).any(|pair| pair[0] > pair[1]) {
        panic!("ValueError: {unordered}");
    }
}
