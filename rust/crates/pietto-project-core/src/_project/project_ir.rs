//! Mirror of `pietto._project.project_ir` (`src/pietto/_project/project_ir.py`, 720 lines; Pietto 191f0eed).
//!
//! Python's exact-type checks (`type(x) is not T` raising `TypeError`) hold by construction in
//! Rust and are not repeated; the value invariants (`ValueError`) are defects when they fail
//! (nothing catches them), so they panic with the Python message (blueprint 2.5).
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

use crate::_project::model::{
    ProjectDeclarationOccurrenceIdentity, ProjectModuleRowFieldIdentity,
    ProjectRelationRowSchemaStatus, ProjectSymbolKind, ProjectSymbolNamespace,
    project_declaration_occurrence_identity,
};
use crate::_project::module_attribution::{
    ProjectModuleDependencyFact, ProjectModuleDependencyKind,
    ProjectModuleReferenceOccurrenceIdentity, ProjectModuleReferenceRole,
};
use crate::_project::module_catalog::ProjectDeclarationOccurrence;
use crate::_project::module_relation_resolution::{
    ProjectModuleRelationResolutionIssue, ProjectModuleRelationResolutionIssueStatus,
    ProjectResolvedModuleRelationReference,
};
use crate::_project::module_semantic_fact_preservation::{
    ProjectModuleCandidateBucketStatus, ProjectModuleFactOccurrenceRole,
    ProjectModuleRelationSemanticFacts,
};

/// `PartialEq`/`Eq` (and `Hash` after `hash;`) over the listed fields: a dataclass whose other
/// fields are `compare=False`.
macro_rules! py_eq {
    ($ty:ty; hash; $($field:ident),+) => {
        py_eq!($ty; $($field),+);
        impl std::hash::Hash for $ty {
            fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
                $(self.$field.hash(state);)+
            }
        }
    };
    ($ty:ty; $($field:ident),+) => {
        impl PartialEq for $ty {
            fn eq(&self, other: &Self) -> bool {
                $(self.$field == other.$field)&&+
            }
        }
        impl Eq for $ty {}
    };
}
pub(crate) use py_eq;

/// py: `_project/project_ir.py:36`
pub const _RELATION_KINDS: [ProjectSymbolKind; 3] = [
    ProjectSymbolKind::Source,
    ProjectSymbolKind::Table,
    ProjectSymbolKind::Query,
];

/// py: `_project/project_ir.py:42`
#[derive(Debug)]
pub struct ProjectIRSnapshotScope {}
impl PartialEq for ProjectIRSnapshotScope {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectIRSnapshotScope {}
impl std::hash::Hash for ProjectIRSnapshotScope {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectIRSnapshotScope {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {})
    }
    /// py: line 45
    pub fn __repr__(&self) -> String {
        "ProjectIRSnapshotScope()".to_string()
    }
}

/// py: `_project/project_ir.py:51` (the scope's exact type is the Rust type)
pub fn _validate_ref(position: i64, label: &str) {
    if position < 0 {
        panic!("TypeError: {label} position must be a non-negative integer.");
    }
}

macro_rules! snapshot_ref {
    ($name:ident, $label:literal) => {
        #[derive(Debug, Clone, PartialEq, Eq, Hash)]
        pub struct $name {
            pub scope: Arc<ProjectIRSnapshotScope>,
            pub position: i64,
        }
        impl $name {
            pub fn new(scope: &Arc<ProjectIRSnapshotScope>, position: i64) -> Arc<Self> {
                let value = Self {
                    scope: scope.clone(),
                    position,
                };
                value.__post_init__();
                Arc::new(value)
            }
            pub fn __post_init__(&self) {
                _validate_ref(self.position, $label);
            }
        }
    };
}

// py: `_project/project_ir.py:64`
snapshot_ref!(ProjectIRPlanNodeRef, "Plan-node ref");
// py: `_project/project_ir.py:75`
snapshot_ref!(ProjectIROutputValueRef, "Output-value ref");
// py: `_project/project_ir.py:86`
snapshot_ref!(ProjectIRUseRef, "Use ref");
// py: `_project/project_ir.py:97`
snapshot_ref!(ProjectIRInputSlotRef, "Input-slot ref");

/// py: `_project/project_ir.py:107`
pub fn _declaration_identity(
    occurrence: &Arc<ProjectDeclarationOccurrence>,
) -> Arc<ProjectDeclarationOccurrenceIdentity> {
    project_declaration_occurrence_identity(occurrence)
}

/// py: `_project/project_ir.py:115`
pub fn _validate_relation_identity(identity: &ProjectDeclarationOccurrenceIdentity, label: &str) {
    if identity.identity.namespace != ProjectSymbolNamespace::Relation
        || !_RELATION_KINDS.contains(&identity.identity.declaration_kind)
    {
        panic!("ValueError: {label} requires a relation declaration.");
    }
}

/// py: `_project/project_ir.py:126`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectIRRelationAnchor {
    pub identity: Arc<ProjectDeclarationOccurrenceIdentity>,
}
impl ProjectIRRelationAnchor {
    pub fn new(identity: Arc<ProjectDeclarationOccurrenceIdentity>) -> Arc<Self> {
        let value = Self { identity };
        value.__post_init__();
        Arc::new(value)
    }
    /// py: line 131
    pub fn __post_init__(&self) {
        _validate_relation_identity(&self.identity, "Relation anchor");
    }
}

/// py: `_project/project_ir.py:136`; `resolution` and `dependency` are `compare=False`.
#[derive(Debug, Clone)]
pub struct ProjectIRResolvedRelationAnchor {
    pub resolution: Arc<ProjectResolvedModuleRelationReference>,
    pub dependency: Arc<ProjectModuleDependencyFact>,
    pub reference: Arc<ProjectModuleReferenceOccurrenceIdentity>,
    pub target: Arc<ProjectDeclarationOccurrenceIdentity>,
}
impl PartialEq for ProjectIRResolvedRelationAnchor {
    fn eq(&self, other: &Self) -> bool {
        self.reference == other.reference && self.target == other.target
    }
}
impl Eq for ProjectIRResolvedRelationAnchor {}
impl std::hash::Hash for ProjectIRResolvedRelationAnchor {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.reference.hash(state);
        self.target.hash(state);
    }
}
impl ProjectIRResolvedRelationAnchor {
    /// py: line 152 (`__post_init__` derives `reference` and `target`)
    pub fn new(
        resolution: Arc<ProjectResolvedModuleRelationReference>,
        dependency: Arc<ProjectModuleDependencyFact>,
    ) -> Arc<Self> {
        let reference = Arc::new(ProjectModuleReferenceOccurrenceIdentity {
            owner: _declaration_identity(&resolution.reference.owner),
            role: ProjectModuleReferenceRole::RelationFrom,
            member_position: 0,
        });
        reference.__post_init__();
        let target = _declaration_identity(&resolution.target_symbol.target_occurrence);
        _validate_relation_identity(&target, "Resolved relation target");
        if dependency.kind != ProjectModuleDependencyKind::RelationReference
            || dependency.reference != reference
            || dependency.target_declaration.as_ref() != Some(&target)
        {
            panic!("ValueError: Resolved relation anchor requires exact dependency provenance.");
        }
        Arc::new(Self {
            resolution,
            dependency,
            reference,
            target,
        })
    }
}

/// py: `_project/project_ir.py:177`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectIRFieldAnchor {
    pub identity: Arc<ProjectModuleRowFieldIdentity>,
}
impl ProjectIRFieldAnchor {
    pub fn new(identity: Arc<ProjectModuleRowFieldIdentity>) -> Arc<Self> {
        Arc::new(Self { identity })
    }
}

/// py: `_project/project_ir.py:188`; `dependency` is `compare=False`.
#[derive(Debug, Clone)]
pub struct ProjectIRResolvedFieldAnchor {
    pub dependency: Arc<ProjectModuleDependencyFact>,
    pub reference: Arc<ProjectModuleReferenceOccurrenceIdentity>,
    pub target: Arc<ProjectModuleRowFieldIdentity>,
}
impl PartialEq for ProjectIRResolvedFieldAnchor {
    fn eq(&self, other: &Self) -> bool {
        self.reference == other.reference && self.target == other.target
    }
}
impl Eq for ProjectIRResolvedFieldAnchor {}
impl std::hash::Hash for ProjectIRResolvedFieldAnchor {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.reference.hash(state);
        self.target.hash(state);
    }
}
impl ProjectIRResolvedFieldAnchor {
    /// py: line 199
    pub fn new(dependency: Arc<ProjectModuleDependencyFact>) -> Arc<Self> {
        let target = match &dependency.target_row_field {
            Some(target)
                if dependency.kind == ProjectModuleDependencyKind::RowFieldReference
                    && dependency.reference.role == ProjectModuleReferenceRole::RowField =>
            {
                target.clone()
            }
            _ => panic!("ValueError: Resolved field anchor requires exact dependency provenance."),
        };
        Arc::new(Self {
            reference: dependency.reference.clone(),
            target,
            dependency,
        })
    }
}

/// py: `_project/project_ir.py:215`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ProjectIRUseAnchor {
    ProjectIRResolvedRelationAnchor(Arc<ProjectIRResolvedRelationAnchor>),
    ProjectIRResolvedFieldAnchor(Arc<ProjectIRResolvedFieldAnchor>),
}
impl ProjectIRUseAnchor {
    /// The `reference` field both anchor types carry.
    pub fn reference(&self) -> &Arc<ProjectModuleReferenceOccurrenceIdentity> {
        match self {
            Self::ProjectIRResolvedRelationAnchor(anchor) => &anchor.reference,
            Self::ProjectIRResolvedFieldAnchor(anchor) => &anchor.reference,
        }
    }
}

/// py: `_project/project_ir.py:219`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectIRPlanNodeOccurrence {
    pub r#ref: Arc<ProjectIRPlanNodeRef>,
    pub anchor: Arc<ProjectIRRelationAnchor>,
}
impl ProjectIRPlanNodeOccurrence {
    pub fn new(
        r#ref: Arc<ProjectIRPlanNodeRef>,
        anchor: Arc<ProjectIRRelationAnchor>,
    ) -> Arc<Self> {
        Arc::new(Self { r#ref, anchor })
    }
}

/// py: `_project/project_ir.py:233`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectIRStageFieldAnchor {
    pub producer: Arc<ProjectIRPlanNodeOccurrence>,
    pub field_position: i64,
}
impl ProjectIRStageFieldAnchor {
    pub fn new(producer: Arc<ProjectIRPlanNodeOccurrence>, field_position: i64) -> Arc<Self> {
        let value = Self {
            producer,
            field_position,
        };
        value.__post_init__();
        Arc::new(value)
    }
    /// py: line 239
    pub fn __post_init__(&self) {
        if self.field_position < 0 {
            panic!("TypeError: Stage field anchor position must be a non-negative integer.");
        }
    }
}

/// py: `_project/project_ir.py:248`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ProjectIROutputAnchor {
    ProjectIRRelationAnchor(Arc<ProjectIRRelationAnchor>),
    ProjectIRFieldAnchor(Arc<ProjectIRFieldAnchor>),
    ProjectIRStageFieldAnchor(Arc<ProjectIRStageFieldAnchor>),
}

/// py: `_project/project_ir.py:254`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectIROutputValueOccurrence {
    pub r#ref: Arc<ProjectIROutputValueRef>,
    pub producer: Arc<ProjectIRPlanNodeOccurrence>,
    pub anchor: ProjectIROutputAnchor,
}
impl ProjectIROutputValueOccurrence {
    pub fn new(
        r#ref: Arc<ProjectIROutputValueRef>,
        producer: Arc<ProjectIRPlanNodeOccurrence>,
        anchor: ProjectIROutputAnchor,
    ) -> Arc<Self> {
        let value = Self {
            r#ref,
            producer,
            anchor,
        };
        value.__post_init__();
        Arc::new(value)
    }
    /// py: line 261
    pub fn __post_init__(&self) {
        if !Arc::ptr_eq(&self.r#ref.scope, &self.producer.r#ref.scope) {
            panic!("ValueError: Output and producer require the same snapshot scope.");
        }
        match &self.anchor {
            ProjectIROutputAnchor::ProjectIRRelationAnchor(anchor) => {
                if anchor != &self.producer.anchor {
                    panic!("ValueError: Relation output must retain its producer anchor.");
                }
            }
            ProjectIROutputAnchor::ProjectIRFieldAnchor(anchor) => {
                if anchor.identity.owner != self.producer.anchor.identity {
                    panic!("ValueError: Field output must belong to its producer relation.");
                }
            }
            ProjectIROutputAnchor::ProjectIRStageFieldAnchor(anchor) => {
                if !Arc::ptr_eq(&anchor.producer, &self.producer) {
                    panic!("ValueError: Stage field output must retain its exact producer.");
                }
            }
        }
    }
    /// `type(self.anchor) is ProjectIRRelationAnchor`
    pub fn relation_anchor(&self) -> Option<&Arc<ProjectIRRelationAnchor>> {
        match &self.anchor {
            ProjectIROutputAnchor::ProjectIRRelationAnchor(anchor) => Some(anchor),
            _ => None,
        }
    }
}

/// py: `_project/project_ir.py:282`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectIRInputSlotOccurrence {
    pub r#ref: Arc<ProjectIRInputSlotRef>,
    pub consumer: Arc<ProjectIRPlanNodeOccurrence>,
    pub input_ordinal: i64,
}
impl ProjectIRInputSlotOccurrence {
    pub fn new(
        r#ref: Arc<ProjectIRInputSlotRef>,
        consumer: Arc<ProjectIRPlanNodeOccurrence>,
        input_ordinal: i64,
    ) -> Arc<Self> {
        let value = Self {
            r#ref,
            consumer,
            input_ordinal,
        };
        value.__post_init__();
        Arc::new(value)
    }
    /// py: line 289
    pub fn __post_init__(&self) {
        if !Arc::ptr_eq(&self.r#ref.scope, &self.consumer.r#ref.scope) {
            panic!("ValueError: Input slot and consumer require the same snapshot scope.");
        }
        if self.input_ordinal < 0 {
            panic!("ValueError: Input-slot ordinal must be a non-negative integer.");
        }
    }
}

fn same_scope(
    r#ref: &ProjectIRSnapshotScope,
    output: &ProjectIROutputValueOccurrence,
    slot: &ProjectIRInputSlotOccurrence,
) -> bool {
    std::ptr::eq(r#ref, &*output.r#ref.scope)
        && std::ptr::eq(&*output.r#ref.scope, &*slot.r#ref.scope)
}

/// py: `_project/project_ir.py:301`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectIRUseOccurrence {
    pub r#ref: Arc<ProjectIRUseRef>,
    pub output: Arc<ProjectIROutputValueOccurrence>,
    pub slot: Arc<ProjectIRInputSlotOccurrence>,
    pub role: ProjectModuleFactOccurrenceRole,
    pub source_order: i64,
    pub anchor: ProjectIRUseAnchor,
}
impl ProjectIRUseOccurrence {
    pub fn new(
        r#ref: Arc<ProjectIRUseRef>,
        output: Arc<ProjectIROutputValueOccurrence>,
        slot: Arc<ProjectIRInputSlotOccurrence>,
        role: ProjectModuleFactOccurrenceRole,
        source_order: i64,
        anchor: ProjectIRUseAnchor,
    ) -> Arc<Self> {
        let value = Self {
            r#ref,
            output,
            slot,
            role,
            source_order,
            anchor,
        };
        value.__post_init__();
        Arc::new(value)
    }
    /// py: line 311
    pub fn __post_init__(&self) {
        if !same_scope(&self.r#ref.scope, &self.output, &self.slot) {
            panic!("ValueError: Use composition requires the same snapshot scope.");
        }
        if self.source_order < 0 {
            panic!("ValueError: Use source order must be a non-negative integer.");
        }
        let consumer = &self.slot.consumer.anchor.identity;
        match &self.anchor {
            ProjectIRUseAnchor::ProjectIRResolvedRelationAnchor(anchor) => {
                if self.role != ProjectModuleFactOccurrenceRole::RelationInput {
                    panic!("ValueError: Resolved relation use requires RELATION_INPUT role.");
                }
                let exact = match &self.output.anchor {
                    ProjectIROutputAnchor::ProjectIRRelationAnchor(output) => {
                        anchor.target == output.identity && &anchor.reference.owner == consumer
                    }
                    _ => false,
                };
                if !exact {
                    panic!("ValueError: Resolved relation use must retain exact endpoints.");
                }
            }
            ProjectIRUseAnchor::ProjectIRResolvedFieldAnchor(anchor) => {
                if self.role == ProjectModuleFactOccurrenceRole::RelationInput {
                    panic!("ValueError: Field use cannot claim RELATION_INPUT role.");
                }
                let exact = match &self.output.anchor {
                    ProjectIROutputAnchor::ProjectIRFieldAnchor(output) => {
                        anchor.target == output.identity && &anchor.reference.owner == consumer
                    }
                    _ => false,
                };
                if !exact {
                    panic!("ValueError: Field use must retain exact endpoints and provenance.");
                }
            }
        }
    }
    /// py: line 348
    pub fn input_ordinal(&self) -> i64 {
        self.slot.input_ordinal
    }
}

/// py: `_project/project_ir.py:355`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectIROperatorFlowUseOccurrence {
    pub r#ref: Arc<ProjectIRUseRef>,
    pub output: Arc<ProjectIROutputValueOccurrence>,
    pub slot: Arc<ProjectIRInputSlotOccurrence>,
}
impl ProjectIROperatorFlowUseOccurrence {
    pub fn new(
        r#ref: Arc<ProjectIRUseRef>,
        output: Arc<ProjectIROutputValueOccurrence>,
        slot: Arc<ProjectIRInputSlotOccurrence>,
    ) -> Arc<Self> {
        let value = Self {
            r#ref,
            output,
            slot,
        };
        value.__post_init__();
        Arc::new(value)
    }
    /// py: line 362
    pub fn __post_init__(&self) {
        if !same_scope(&self.r#ref.scope, &self.output, &self.slot) {
            panic!("ValueError: Operator-flow composition requires one snapshot scope.");
        }
        if self.output.relation_anchor().is_none() {
            panic!("ValueError: Operator flow requires a relation-row output.");
        }
        if self.output.producer.anchor != self.slot.consumer.anchor
            || Arc::ptr_eq(&self.output.producer, &self.slot.consumer)
        {
            panic!("ValueError: Operator flow must remain within one relation.");
        }
        if self.slot.input_ordinal != 0 {
            panic!("ValueError: Operator-flow input ordinal must be zero.");
        }
    }
}

/// py: `_project/project_ir.py:383`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectIRJoinInputUseOccurrence {
    pub r#ref: Arc<ProjectIRUseRef>,
    pub output: Arc<ProjectIROutputValueOccurrence>,
    pub slot: Arc<ProjectIRInputSlotOccurrence>,
}
impl ProjectIRJoinInputUseOccurrence {
    pub fn new(
        r#ref: Arc<ProjectIRUseRef>,
        output: Arc<ProjectIROutputValueOccurrence>,
        slot: Arc<ProjectIRInputSlotOccurrence>,
    ) -> Arc<Self> {
        let value = Self {
            r#ref,
            output,
            slot,
        };
        value.__post_init__();
        Arc::new(value)
    }
    /// py: line 390
    pub fn __post_init__(&self) {
        if !same_scope(&self.r#ref.scope, &self.output, &self.slot) {
            panic!("ValueError: JOIN-input composition requires one snapshot scope.");
        }
        if self.output.relation_anchor().is_none() {
            panic!("ValueError: JOIN input requires a relation-row output.");
        }
        if !(self.slot.input_ordinal == 0 || self.slot.input_ordinal == 1) {
            panic!("ValueError: JOIN-input ordinal must be zero or one.");
        }
        if self.output.producer.r#ref.position >= self.slot.consumer.r#ref.position {
            panic!("ValueError: JOIN input must flow from an earlier plan node.");
        }
    }
}

/// py: `_project/project_ir.py:408`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectIRSetInputUseOccurrence {
    pub r#ref: Arc<ProjectIRUseRef>,
    pub output: Arc<ProjectIROutputValueOccurrence>,
    pub slot: Arc<ProjectIRInputSlotOccurrence>,
}
impl ProjectIRSetInputUseOccurrence {
    pub fn new(
        r#ref: Arc<ProjectIRUseRef>,
        output: Arc<ProjectIROutputValueOccurrence>,
        slot: Arc<ProjectIRInputSlotOccurrence>,
    ) -> Arc<Self> {
        let value = Self {
            r#ref,
            output,
            slot,
        };
        value.__post_init__();
        Arc::new(value)
    }
    /// py: line 415
    pub fn __post_init__(&self) {
        if !same_scope(&self.r#ref.scope, &self.output, &self.slot)
            || self.output.relation_anchor().is_none()
            || self.output.producer.r#ref.position >= self.slot.consumer.r#ref.position
        {
            panic!("ValueError: Set operand requires exact earlier row/slot/use endpoints.");
        }
    }
}

/// py: `_project/project_ir.py:429`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ProjectIRStructuralUseOccurrence {
    ProjectIRUseOccurrence(Arc<ProjectIRUseOccurrence>),
    ProjectIROperatorFlowUseOccurrence(Arc<ProjectIROperatorFlowUseOccurrence>),
}
impl ProjectIRStructuralUseOccurrence {
    pub fn r#ref(&self) -> &Arc<ProjectIRUseRef> {
        match self {
            Self::ProjectIRUseOccurrence(use_) => &use_.r#ref,
            Self::ProjectIROperatorFlowUseOccurrence(use_) => &use_.r#ref,
        }
    }
    pub fn output(&self) -> &Arc<ProjectIROutputValueOccurrence> {
        match self {
            Self::ProjectIRUseOccurrence(use_) => &use_.output,
            Self::ProjectIROperatorFlowUseOccurrence(use_) => &use_.output,
        }
    }
    pub fn slot(&self) -> &Arc<ProjectIRInputSlotOccurrence> {
        match self {
            Self::ProjectIRUseOccurrence(use_) => &use_.slot,
            Self::ProjectIROperatorFlowUseOccurrence(use_) => &use_.slot,
        }
    }
    /// Python `is` on the carrier object.
    pub fn is(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::ProjectIRUseOccurrence(a), Self::ProjectIRUseOccurrence(b)) => Arc::ptr_eq(a, b),
            (
                Self::ProjectIROperatorFlowUseOccurrence(a),
                Self::ProjectIROperatorFlowUseOccurrence(b),
            ) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }
}

/// py: `_project/project_ir.py:434`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectIRRelationConstructionState {
    Concrete,
    Unknown,
    Deferred,
    Blocked,
    Ambiguous,
}
impl ProjectIRRelationConstructionState {
    pub const ALL: &'static [Self] = &[
        Self::Concrete,
        Self::Unknown,
        Self::Deferred,
        Self::Blocked,
        Self::Ambiguous,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::Concrete => "concrete",
            Self::Unknown => "unknown",
            Self::Deferred => "deferred",
            Self::Blocked => "blocked",
            Self::Ambiguous => "ambiguous",
        }
    }
}
impl PartialOrd for ProjectIRRelationConstructionState {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectIRRelationConstructionState {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_ir.py:444`
#[derive(Clone, PartialEq, Eq)]
pub enum ProjectIRRelationConstructionEvidence {
    ProjectModuleRelationSemanticFacts(Arc<ProjectModuleRelationSemanticFacts>),
    ProjectModuleRelationResolutionIssue(Arc<ProjectModuleRelationResolutionIssue>),
}

/// py: `_project/project_ir.py:449`
pub fn _evidence_matches_anchor(
    anchor: &ProjectIRRelationAnchor,
    evidence: &ProjectIRRelationConstructionEvidence,
) -> bool {
    match evidence {
        ProjectIRRelationConstructionEvidence::ProjectModuleRelationSemanticFacts(evidence) => {
            _declaration_identity(&evidence.owner) == anchor.identity
        }
        ProjectIRRelationConstructionEvidence::ProjectModuleRelationResolutionIssue(evidence) => {
            if let Some(reference) = &evidence.reference
                && _declaration_identity(&reference.owner) == anchor.identity
            {
                return true;
            }
            evidence
                .occurrences
                .iter()
                .any(|occurrence| _declaration_identity(occurrence) == anchor.identity)
        }
    }
}

/// py: `_project/project_ir.py:467`
pub fn _semantic_facts_have_ambiguity(evidence: &ProjectModuleRelationSemanticFacts) -> bool {
    let ambiguous = ProjectModuleCandidateBucketStatus::Ambiguous;
    evidence
        .clause_dependencies
        .iter()
        .any(|item| item.status == ambiguous)
        || evidence
            .let_bindings
            .iter()
            .flat_map(|binding| binding.references.iter())
            .any(|reference| reference.status == ambiguous)
        || evidence
            .select_facts
            .iter()
            .flat_map(|selected| selected.references.iter())
            .any(|reference| reference.status == ambiguous)
}

/// py: `_project/project_ir.py:486`
pub fn _evidence_supports_state(
    evidence: &ProjectIRRelationConstructionEvidence,
    state: ProjectIRRelationConstructionState,
) -> bool {
    match evidence {
        ProjectIRRelationConstructionEvidence::ProjectModuleRelationSemanticFacts(evidence) => {
            if state == ProjectIRRelationConstructionState::Ambiguous {
                return _semantic_facts_have_ambiguity(evidence);
            }
            let expected = match evidence.state.status {
                ProjectRelationRowSchemaStatus::Unknown => {
                    Some(ProjectIRRelationConstructionState::Unknown)
                }
                ProjectRelationRowSchemaStatus::Deferred => {
                    Some(ProjectIRRelationConstructionState::Deferred)
                }
                ProjectRelationRowSchemaStatus::Blocked => {
                    Some(ProjectIRRelationConstructionState::Blocked)
                }
                ProjectRelationRowSchemaStatus::Concrete => None,
            };
            Some(state) == expected
        }
        ProjectIRRelationConstructionEvidence::ProjectModuleRelationResolutionIssue(evidence) => {
            state == ProjectIRRelationConstructionState::Ambiguous
                && evidence.status
                    == ProjectModuleRelationResolutionIssueStatus::AmbiguousLocalRelationName
        }
    }
}

/// py: `_project/project_ir.py:514`; `evidence` is `compare=False`.
#[derive(Clone)]
pub struct ProjectIRConcreteRelationSubject {
    pub anchor: Arc<ProjectIRRelationAnchor>,
    pub evidence: Arc<ProjectModuleRelationSemanticFacts>,
    pub root: Arc<ProjectIRPlanNodeOccurrence>,
}
impl PartialEq for ProjectIRConcreteRelationSubject {
    fn eq(&self, other: &Self) -> bool {
        self.anchor == other.anchor && self.root == other.root
    }
}
impl Eq for ProjectIRConcreteRelationSubject {}
impl ProjectIRConcreteRelationSubject {
    pub fn new(
        anchor: Arc<ProjectIRRelationAnchor>,
        evidence: Arc<ProjectModuleRelationSemanticFacts>,
        root: Arc<ProjectIRPlanNodeOccurrence>,
    ) -> Arc<Self> {
        let value = Self {
            anchor,
            evidence,
            root,
        };
        value.__post_init__();
        Arc::new(value)
    }
    /// py: line 525
    pub fn __post_init__(&self) {
        let evidence = ProjectIRRelationConstructionEvidence::ProjectModuleRelationSemanticFacts(
            self.evidence.clone(),
        );
        if !_evidence_matches_anchor(&self.anchor, &evidence) {
            panic!("ValueError: Concrete evidence does not match its subject anchor.");
        }
        if self.evidence.state.status != ProjectRelationRowSchemaStatus::Concrete {
            panic!("ValueError: Concrete subject requires concrete semantic evidence.");
        }
        if self.root.anchor != self.anchor {
            panic!("ValueError: Concrete root must retain its subject anchor.");
        }
    }
    /// py: line 540
    pub fn state(&self) -> ProjectIRRelationConstructionState {
        ProjectIRRelationConstructionState::Concrete
    }
}

/// py: `_project/project_ir.py:545`; `evidence` is `compare=False`.
#[derive(Clone)]
pub struct ProjectIRNonConcreteRelationSubject {
    pub anchor: Arc<ProjectIRRelationAnchor>,
    pub state: ProjectIRRelationConstructionState,
    pub evidence: ProjectIRRelationConstructionEvidence,
}
impl PartialEq for ProjectIRNonConcreteRelationSubject {
    fn eq(&self, other: &Self) -> bool {
        self.anchor == other.anchor && self.state == other.state
    }
}
impl Eq for ProjectIRNonConcreteRelationSubject {}
impl ProjectIRNonConcreteRelationSubject {
    pub fn new(
        anchor: Arc<ProjectIRRelationAnchor>,
        state: ProjectIRRelationConstructionState,
        evidence: ProjectIRRelationConstructionEvidence,
    ) -> Arc<Self> {
        let value = Self {
            anchor,
            state,
            evidence,
        };
        value.__post_init__();
        Arc::new(value)
    }
    /// py: line 556
    pub fn __post_init__(&self) {
        if self.state == ProjectIRRelationConstructionState::Concrete {
            panic!("ValueError: Terminal requires a non-concrete state.");
        }
        if !_evidence_matches_anchor(&self.anchor, &self.evidence) {
            panic!("ValueError: Terminal evidence does not match its subject anchor.");
        }
        if !_evidence_supports_state(&self.evidence, self.state) {
            panic!("ValueError: Evidence does not support construction state.");
        }
    }
}

/// py: `_project/project_ir.py:574`
#[derive(Clone, PartialEq, Eq)]
pub enum ProjectIRRelationSubject {
    ProjectIRConcreteRelationSubject(Arc<ProjectIRConcreteRelationSubject>),
    ProjectIRNonConcreteRelationSubject(Arc<ProjectIRNonConcreteRelationSubject>),
}
impl ProjectIRRelationSubject {
    /// Python `is` on the carrier object.
    pub fn is(&self, other: &Self) -> bool {
        match (self, other) {
            (
                Self::ProjectIRConcreteRelationSubject(a),
                Self::ProjectIRConcreteRelationSubject(b),
            ) => Arc::ptr_eq(a, b),
            (
                Self::ProjectIRNonConcreteRelationSubject(a),
                Self::ProjectIRNonConcreteRelationSubject(b),
            ) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }
    pub fn anchor(&self) -> &Arc<ProjectIRRelationAnchor> {
        match self {
            Self::ProjectIRConcreteRelationSubject(subject) => &subject.anchor,
            Self::ProjectIRNonConcreteRelationSubject(subject) => &subject.anchor,
        }
    }
    pub fn state(&self) -> ProjectIRRelationConstructionState {
        match self {
            Self::ProjectIRConcreteRelationSubject(subject) => subject.state(),
            Self::ProjectIRNonConcreteRelationSubject(subject) => subject.state,
        }
    }
}

/// py: `_project/project_ir.py:599`; `refs` are the items' `(ref.scope, ref.position)`.
pub fn _validate_occurrence_order(
    refs: &[(&Arc<ProjectIRSnapshotScope>, i64)],
    scope: &Arc<ProjectIRSnapshotScope>,
    label: &str,
) {
    if refs.iter().any(|(item, _)| !Arc::ptr_eq(item, scope)) {
        panic!("ValueError: {label} must use the stage snapshot scope.");
    }
    if let Some((_, first)) = refs.first()
        && refs
            .iter()
            .enumerate()
            .any(|(index, (_, position))| *position != first + index as i64)
    {
        panic!("ValueError: {label} coordinates must be dense and ordered.");
    }
}

/// py: `_project/project_ir.py:616`
#[derive(Clone, PartialEq, Eq)]
pub struct ProjectIRStructuralStage {
    pub scope: Arc<ProjectIRSnapshotScope>,
    pub nodes: Vec<Arc<ProjectIRPlanNodeOccurrence>>,
    pub outputs: Vec<Arc<ProjectIROutputValueOccurrence>>,
    pub input_slots: Vec<Arc<ProjectIRInputSlotOccurrence>>,
    pub uses: Vec<ProjectIRStructuralUseOccurrence>,
    pub subjects: Vec<ProjectIRRelationSubject>,
}
impl ProjectIRStructuralStage {
    pub fn new(
        scope: Arc<ProjectIRSnapshotScope>,
        nodes: Vec<Arc<ProjectIRPlanNodeOccurrence>>,
        outputs: Vec<Arc<ProjectIROutputValueOccurrence>>,
        input_slots: Vec<Arc<ProjectIRInputSlotOccurrence>>,
        uses: Vec<ProjectIRStructuralUseOccurrence>,
        subjects: Vec<ProjectIRRelationSubject>,
    ) -> Arc<Self> {
        let value = Self {
            scope,
            nodes,
            outputs,
            input_slots,
            uses,
            subjects,
        };
        value.__post_init__();
        Arc::new(value)
    }
    /// py: line 626
    pub fn __post_init__(&self) {
        let nodes: Vec<_> = self
            .nodes
            .iter()
            .map(|i| (&i.r#ref.scope, i.r#ref.position))
            .collect();
        _validate_occurrence_order(&nodes, &self.scope, "plan-node");
        let outputs: Vec<_> = self
            .outputs
            .iter()
            .map(|i| (&i.r#ref.scope, i.r#ref.position))
            .collect();
        _validate_occurrence_order(&outputs, &self.scope, "Output-value");
        let slots: Vec<_> = self
            .input_slots
            .iter()
            .map(|i| (&i.r#ref.scope, i.r#ref.position))
            .collect();
        _validate_occurrence_order(&slots, &self.scope, "Input-slot");
        let uses: Vec<_> = self
            .uses
            .iter()
            .map(|i| (&i.r#ref().scope, i.r#ref().position))
            .collect();
        _validate_occurrence_order(&uses, &self.scope, "Use");
        let mut relation_uses_by_owner: indexmap::IndexMap<
            &Arc<ProjectDeclarationOccurrenceIdentity>,
            Vec<&ProjectIRUseOccurrence>,
        > = indexmap::IndexMap::new();
        let mut other_semantic_uses: Vec<&ProjectIRUseOccurrence> = Vec::new();
        for use_ in &self.uses {
            let ProjectIRStructuralUseOccurrence::ProjectIRUseOccurrence(use_) = use_ else {
                continue;
            };
            if use_.role == ProjectModuleFactOccurrenceRole::RelationInput {
                relation_uses_by_owner
                    .entry(&use_.anchor.reference().owner)
                    .or_default()
                    .push(use_);
            } else {
                other_semantic_uses.push(use_);
            }
        }
        let unordered = |uses: &Vec<&ProjectIRUseOccurrence>| {
            uses.iter()
                .enumerate()
                .any(|(index, use_)| use_.source_order != index as i64)
        };
        if relation_uses_by_owner.values().any(unordered) || unordered(&other_semantic_uses) {
            panic!("ValueError: Semantic use source order must be unique and ordered.");
        }
        let retained_node = |node: &Arc<ProjectIRPlanNodeOccurrence>| {
            self.nodes.iter().any(|item| Arc::ptr_eq(item, node))
        };
        if self
            .outputs
            .iter()
            .any(|output| !retained_node(&output.producer))
        {
            panic!("ValueError: Stage outputs require retained producer nodes.");
        }
        if self
            .input_slots
            .iter()
            .any(|slot| !retained_node(&slot.consumer))
        {
            panic!("ValueError: Stage input slots require retained consumer nodes.");
        }
        if self.uses.iter().any(|use_| {
            !self
                .outputs
                .iter()
                .any(|output| Arc::ptr_eq(use_.output(), output))
                || !self
                    .input_slots
                    .iter()
                    .any(|slot| Arc::ptr_eq(use_.slot(), slot))
        }) {
            panic!("ValueError: Stage uses require retained output and slot occurrences.");
        }
        let slot_keys: std::collections::HashSet<(&Arc<ProjectIRPlanNodeRef>, i64)> = self
            .input_slots
            .iter()
            .map(|slot| (&slot.consumer.r#ref, slot.input_ordinal))
            .collect();
        if slot_keys.len() != self.input_slots.len() {
            panic!("ValueError: Consumer input ordinals must be unique per node.");
        }
        let use_slots: std::collections::HashSet<&Arc<ProjectIRInputSlotRef>> =
            self.uses.iter().map(|use_| &use_.slot().r#ref).collect();
        if use_slots.len() != self.uses.len() {
            panic!("ValueError: One input slot cannot select a use winner.");
        }
        let subject_keys: std::collections::HashSet<&Arc<ProjectDeclarationOccurrenceIdentity>> =
            self.subjects
                .iter()
                .map(|subject| &subject.anchor().identity)
                .collect();
        if subject_keys.len() != self.subjects.len() {
            panic!("ValueError: Relation subjects must be unique.");
        }
        if self.subjects.iter().any(|subject| match subject {
            ProjectIRRelationSubject::ProjectIRConcreteRelationSubject(subject) => {
                !retained_node(&subject.root)
            }
            ProjectIRRelationSubject::ProjectIRNonConcreteRelationSubject(_) => false,
        }) {
            panic!("ValueError: Concrete subjects require retained structural roots.");
        }
    }
    /// py: line 717 (the current structural Project IR is closed and project-local)
    pub fn free_outer_bindings(&self) -> Vec<crate::py::Object> {
        Vec::new()
    }
}
