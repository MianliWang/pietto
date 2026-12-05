//! Mirror of `pietto._project.project_query_block` (`src/pietto/_project/project_query_block.py`, 417 lines; Pietto 191f0eed).
//!
//! Private Phase-63 query-block owner and row-source construction.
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

use pietto_ast::ast_nodes::Ast;
use pietto_ast::ast_nodes::Definition;
use pietto_semantic::semantic::window_semantics::{_query_block_occurrence, QueryBlockOccurrence};

use crate::_project::model::ProjectRelationRowSchemaStatus;
use crate::_project::module_carrier::ProjectCompilationMode;
use crate::_project::module_catalog::ProjectDeclarationOccurrence;
use crate::_project::module_semantic_fact_preservation::ProjectModuleRelationSemanticFacts;
use crate::_project::project_current_joins::ProjectCurrentJoinRegion;
use crate::_project::project_ir::ProjectIRRelationConstructionState;
use crate::_project::project_ir_construction::{
    ProjectIRConcreteSingleRelationFragment, ProjectIRNonConcreteSingleRelationFragment,
    ProjectIRSingleRelationFragment,
};
use crate::_project::project_ir_joins::ProjectIRJoinRegion;
use crate::_project::project_ir_properties::{
    ProjectIRJoinRowOutput, ProjectIRJoinedRowField, ProjectIRRelationRowOutput,
};
use crate::_project::project_ir_relational_properties::ProjectIRRelationalRowOutput;
use crate::_project::project_phase62_verification::{
    ProjectPhase62VerificationResult, ProjectPhase62VerificationStatus,
};
use crate::_project::project_relationship_uses::ProjectJoinUseState;
use crate::py::DefinitionOrValuesRelationDefEtcab6652;

/// py: `_project/project_query_block.py:48`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectQueryBlockNonConcreteReason {
    /// `LEGACY_FLAT_MODE`
    LegacyFlatMode,
    /// `PACKAGE_ROOT_MODE`
    PackageRootMode,
    /// `RELATION_SOURCE_NON_CONCRETE`
    RelationSourceNonConcrete,
    /// `PHASE62_VERIFICATION_INVALID`
    Phase62VerificationInvalid,
    /// `JOIN_REGION_NON_CONCRETE`
    JoinRegionNonConcrete,
}
impl ProjectQueryBlockNonConcreteReason {
    pub const ALL: &'static [Self] = &[
        Self::LegacyFlatMode,
        Self::PackageRootMode,
        Self::RelationSourceNonConcrete,
        Self::Phase62VerificationInvalid,
        Self::JoinRegionNonConcrete,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::LegacyFlatMode => "legacy_flat_mode",
            Self::PackageRootMode => "package_root_mode",
            Self::RelationSourceNonConcrete => "relation_source_non_concrete",
            Self::Phase62VerificationInvalid => "phase62_verification_invalid",
            Self::JoinRegionNonConcrete => "join_region_non_concrete",
        }
    }
}
impl PartialOrd for ProjectQueryBlockNonConcreteReason {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectQueryBlockNonConcreteReason {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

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
    ProjectQueryBlockOwnerBridge,
    ProjectExistingRelationRowSource,
    ProjectCurrentJoinedRowSource,
    ProjectConcreteQueryBlock,
    ProjectNonConcreteQueryBlock
);

/// py: `_project/project_query_block.py:59`
///
/// The exact bridge between existing declaration and query-block occurrences.
#[derive(Debug)]
pub struct ProjectQueryBlockOwnerBridge {
    pub owner: Arc<ProjectDeclarationOccurrence>,
    pub query_block: Arc<QueryBlockOccurrence>,
}
impl ProjectQueryBlockOwnerBridge {
    /// py: line 69 (`__post_init__`)
    pub fn new(ast: &Ast, owner: Arc<ProjectDeclarationOccurrence>) -> Self {
        use pietto_semantic::py::TableDefOrQueryDefOrSetRelationDef as Block;
        let block = match &owner.definition {
            DefinitionOrValuesRelationDefEtcab6652::Definition(Definition::TableDef(id)) => {
                Block::TableDef(*id)
            }
            DefinitionOrValuesRelationDefEtcab6652::Definition(Definition::QueryDef(id)) => {
                Block::QueryDef(*id)
            }
            DefinitionOrValuesRelationDefEtcab6652::Definition(Definition::SetRelationDef(id)) => {
                Block::SetRelationDef(*id)
            }
            _ => panic!("TypeError: Query-block bridge requires a TableDef or QueryDef owner."),
        };
        // Python raises here; the only error is an impossible SetRelationDef kind.
        let query_block = _query_block_occurrence(ast, &block)
            .unwrap_or_else(|error| panic!("{:?}: {}", error.kind, error.message));
        Self { owner, query_block }
    }
}

/// py: `_project/project_query_block.py:87`
///
/// One existing concrete relation output with its exact semantic evidence.
pub struct ProjectExistingRelationRowSource {
    pub fragment: Arc<ProjectIRConcreteSingleRelationFragment>,
    pub semantic_facts: Arc<ProjectModuleRelationSemanticFacts>,
    pub output: Arc<ProjectIRRelationRowOutput>,
}
impl ProjectExistingRelationRowSource {
    /// py: line 103 (`__post_init__`)
    pub fn new(fragment: Arc<ProjectIRConcreteSingleRelationFragment>) -> Self {
        let semantic_facts = fragment.semantic_facts();
        let output = fragment.root_relation_output.clone();
        if semantic_facts.state.status != ProjectRelationRowSchemaStatus::Concrete {
            panic!("ValueError: Existing row source requires exact concrete evidence.");
        }
        Self {
            fragment,
            semantic_facts,
            output,
        }
    }
}

/// py: `_project/project_query_block.py:117`
pub fn _require_join_region_root(
    verification: &Arc<ProjectPhase62VerificationResult>,
    region: &ProjectIRJoinRegion,
) {
    if !verification
        .root
        .join_regions
        .regions
        .iter()
        .any(|retained| Arc::ptr_eq(region, retained))
    {
        panic!("ValueError: JOIN region must belong to the exact verification root.");
    }
}

/// py: `_project/project_query_block.py:130`
pub fn _require_join_owner(
    bridge: &Arc<ProjectQueryBlockOwnerBridge>,
    region: &ProjectIRJoinRegion,
) {
    if !Arc::ptr_eq(&region.ledger.owner, &bridge.owner) {
        panic!("ValueError: JOIN region must retain the exact query-block owner.");
    }
}

/// py: `_project/project_query_block.py:139`
///
/// A checked current JOIN row; the retained verification covers only its base.
pub struct ProjectCurrentJoinedRowSource {
    pub base_verification: Arc<ProjectPhase62VerificationResult>,
    pub region: Arc<ProjectCurrentJoinRegion>,
    pub historical_semantic_facts: Arc<ProjectModuleRelationSemanticFacts>,
    pub final_output: Arc<ProjectIRJoinRowOutput>,
    pub fields: Vec<Arc<ProjectIRJoinedRowField>>,
}
impl ProjectCurrentJoinedRowSource {
    /// py: line 151 (`__post_init__`)
    pub fn new(
        base_verification: Arc<ProjectPhase62VerificationResult>,
        region: Arc<ProjectCurrentJoinRegion>,
    ) -> Self {
        if base_verification.status != ProjectPhase62VerificationStatus::Verified
            || !Arc::ptr_eq(
                &region.conditions.uses,
                &base_verification.root.join_regions.uses,
            )
        {
            panic!("ValueError: Current row source requires exact base and condition roots.");
        }
        let matches = base_verification
            .root
            .evaluation
            .project_plan
            .semantic_facts
            .find_owner(&region.ledger.owner);
        if matches.len() != 1 {
            panic!("ValueError: Current row source requires one exact authored owner.");
        }
        let ProjectIRRelationalRowOutput::ProjectIRJoinRowOutput(output) =
            &region.final_properties.relational.output
        else {
            panic!("TypeError: Current row source requires its exact joined output.");
        };
        Self {
            historical_semantic_facts: matches[0].clone(),
            fields: output.row_shape.fields.clone(),
            final_output: output.clone(),
            base_verification,
            region,
        }
    }
}

/// py: `_project/project_query_block.py:176`
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectQueryBlockRowSource {
    ProjectExistingRelationRowSource(Arc<ProjectExistingRelationRowSource>),
    ProjectCurrentJoinedRowSource(Arc<ProjectCurrentJoinedRowSource>),
}

/// py: `_project/project_query_block.py:182`
///
/// One exact owner bridge with one closed concrete Slice-2 row source.
pub struct ProjectConcreteQueryBlock {
    pub compilation_mode: ProjectCompilationMode,
    pub owner_bridge: Arc<ProjectQueryBlockOwnerBridge>,
    pub row_source: ProjectQueryBlockRowSource,
    pub state: ProjectIRRelationConstructionState,
}
impl ProjectConcreteQueryBlock {
    /// py: line 193 (`__post_init__`); `state` is always CONCRETE.
    pub fn new(
        compilation_mode: ProjectCompilationMode,
        owner_bridge: Arc<ProjectQueryBlockOwnerBridge>,
        row_source: ProjectQueryBlockRowSource,
    ) -> Self {
        if compilation_mode != ProjectCompilationMode::ExplicitModules {
            panic!("ValueError: Concrete query blocks require explicit-module mode.");
        }
        let owner = match &row_source {
            ProjectQueryBlockRowSource::ProjectExistingRelationRowSource(source) => {
                source.semantic_facts.owner.clone()
            }
            ProjectQueryBlockRowSource::ProjectCurrentJoinedRowSource(source) => {
                let owner = source.region.ledger.owner.clone();
                if !Arc::ptr_eq(&source.historical_semantic_facts.owner, &owner) {
                    panic!("ValueError: Joined row source lost its historical owner.");
                }
                owner
            }
        };
        if !Arc::ptr_eq(&owner, &owner_bridge.owner) {
            panic!("ValueError: Concrete row source must retain its exact owner bridge.");
        }
        Self {
            compilation_mode,
            owner_bridge,
            row_source,
            state: ProjectIRRelationConstructionState::Concrete,
        }
    }
}

/// py: `_project/project_query_block.py:213`
///
/// One typed Slice-2 terminal that carries no partial concrete row source.
pub struct ProjectNonConcreteQueryBlock {
    pub compilation_mode: ProjectCompilationMode,
    pub owner_bridge: Arc<ProjectQueryBlockOwnerBridge>,
    pub reason: ProjectQueryBlockNonConcreteReason,
    pub relation_fragment: Option<Arc<ProjectIRNonConcreteSingleRelationFragment>>,
    pub verification: Option<Arc<ProjectPhase62VerificationResult>>,
    pub join_region: Option<ProjectIRJoinRegion>,
    pub state: ProjectIRRelationConstructionState,
    pub row_source: (),
}
impl ProjectNonConcreteQueryBlock {
    /// py: line 239 (`__post_init__`)
    pub fn new(
        compilation_mode: ProjectCompilationMode,
        owner_bridge: Arc<ProjectQueryBlockOwnerBridge>,
        reason: ProjectQueryBlockNonConcreteReason,
        relation_fragment: Option<Arc<ProjectIRNonConcreteSingleRelationFragment>>,
        verification: Option<Arc<ProjectPhase62VerificationResult>>,
        join_region: Option<ProjectIRJoinRegion>,
    ) -> Self {
        use ProjectQueryBlockNonConcreteReason as R;
        let state = match reason {
            R::LegacyFlatMode | R::PackageRootMode => {
                let expected_mode = if reason == R::LegacyFlatMode {
                    ProjectCompilationMode::LegacyFlat
                } else {
                    ProjectCompilationMode::PackageRoot
                };
                if compilation_mode != expected_mode
                    || relation_fragment.is_some()
                    || verification.is_some()
                    || join_region.is_some()
                {
                    panic!("ValueError: Mode terminal must retain only its exact mode.");
                }
                ProjectIRRelationConstructionState::Blocked
            }
            R::RelationSourceNonConcrete => {
                let exact = match &relation_fragment {
                    Some(fragment) => {
                        compilation_mode == ProjectCompilationMode::ExplicitModules
                            && verification.is_none()
                            && join_region.is_none()
                            && Arc::ptr_eq(&fragment.semantic_facts().owner, &owner_bridge.owner)
                    }
                    None => false,
                };
                if !exact {
                    panic!("ValueError: Relation terminal requires one exact fragment root.");
                }
                relation_fragment
                    .as_ref()
                    .map(|fragment| fragment.subject.state)
                    .unwrap_or_else(|| unreachable!("checked above"))
            }
            R::Phase62VerificationInvalid | R::JoinRegionNonConcrete => {
                let (Some(verification), Some(region)) = (&verification, &join_region) else {
                    panic!("ValueError: JOIN terminal requires exact verification roots.");
                };
                if compilation_mode != ProjectCompilationMode::ExplicitModules
                    || relation_fragment.is_some()
                {
                    panic!("ValueError: JOIN terminal requires exact verification roots.");
                }
                _require_join_region_root(verification, region);
                _require_join_owner(&owner_bridge, region);
                if reason == R::Phase62VerificationInvalid {
                    if verification.status != ProjectPhase62VerificationStatus::Invalid {
                        panic!("ValueError: Invalid terminal requires INVALID verification.");
                    }
                    ProjectIRRelationConstructionState::Blocked
                } else {
                    if verification.status != ProjectPhase62VerificationStatus::Verified {
                        panic!(
                            "ValueError: Non-concrete JOIN terminal requires VERIFIED blocker roots."
                        );
                    }
                    match region.state {
                        ProjectJoinUseState::Unknown => ProjectIRRelationConstructionState::Unknown,
                        ProjectJoinUseState::Blocked => ProjectIRRelationConstructionState::Blocked,
                        ProjectJoinUseState::Ambiguous => {
                            ProjectIRRelationConstructionState::Ambiguous
                        }
                        // Python: KeyError; a region's state is never CONCRETE.
                        ProjectJoinUseState::Concrete => {
                            panic!("KeyError: <ProjectJoinUseState.CONCRETE: 'concrete'>")
                        }
                    }
                }
            }
        };
        Self {
            compilation_mode,
            owner_bridge,
            reason,
            relation_fragment,
            verification,
            join_region,
            state,
            row_source: (),
        }
    }
}

/// py: `_project/project_query_block.py:331`
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectQueryBlockConstructionResult {
    ProjectConcreteQueryBlock(Arc<ProjectConcreteQueryBlock>),
    ProjectNonConcreteQueryBlock(Arc<ProjectNonConcreteQueryBlock>),
}

/// py: `_project/project_query_block.py:336`
pub fn _mode_terminal(
    compilation_mode: ProjectCompilationMode,
    bridge: &Arc<ProjectQueryBlockOwnerBridge>,
) -> Option<Arc<ProjectNonConcreteQueryBlock>> {
    if compilation_mode == ProjectCompilationMode::ExplicitModules {
        return None;
    }
    let reason = if compilation_mode == ProjectCompilationMode::LegacyFlat {
        ProjectQueryBlockNonConcreteReason::LegacyFlatMode
    } else {
        ProjectQueryBlockNonConcreteReason::PackageRootMode
    };
    Some(Arc::new(ProjectNonConcreteQueryBlock::new(
        compilation_mode,
        bridge.clone(),
        reason,
        None,
        None,
        None,
    )))
}

/// py: `_project/project_query_block.py:356`
///
/// Build one query block from an existing relation fragment without fallback.
pub fn build_project_query_block_from_relation(
    ast: &Ast,
    compilation_mode: ProjectCompilationMode,
    owner: &Arc<ProjectDeclarationOccurrence>,
    fragment: &ProjectIRSingleRelationFragment,
) -> ProjectQueryBlockConstructionResult {
    let bridge = Arc::new(ProjectQueryBlockOwnerBridge::new(ast, owner.clone()));
    let fragment_owner = match fragment {
        ProjectIRSingleRelationFragment::ProjectIRConcreteSingleRelationFragment(item) => {
            item.semantic_facts().owner.clone()
        }
        ProjectIRSingleRelationFragment::ProjectIRNonConcreteSingleRelationFragment(item) => {
            item.semantic_facts().owner.clone()
        }
    };
    if !Arc::ptr_eq(&fragment_owner, &bridge.owner) {
        panic!("ValueError: Relation fragment must retain the exact query-block owner.");
    }
    if let Some(terminal) = _mode_terminal(compilation_mode, &bridge) {
        return ProjectQueryBlockConstructionResult::ProjectNonConcreteQueryBlock(terminal);
    }
    match fragment {
        ProjectIRSingleRelationFragment::ProjectIRNonConcreteSingleRelationFragment(item) => {
            ProjectQueryBlockConstructionResult::ProjectNonConcreteQueryBlock(Arc::new(
                ProjectNonConcreteQueryBlock::new(
                    compilation_mode,
                    bridge,
                    ProjectQueryBlockNonConcreteReason::RelationSourceNonConcrete,
                    Some(item.clone()),
                    None,
                    None,
                ),
            ))
        }
        ProjectIRSingleRelationFragment::ProjectIRConcreteSingleRelationFragment(item) => {
            ProjectQueryBlockConstructionResult::ProjectConcreteQueryBlock(Arc::new(
                ProjectConcreteQueryBlock::new(
                    compilation_mode,
                    bridge,
                    ProjectQueryBlockRowSource::ProjectExistingRelationRowSource(Arc::new(
                        ProjectExistingRelationRowSource::new(item.clone()),
                    )),
                ),
            ))
        }
    }
}

/// py: `_project/project_query_block.py:389`
///
/// Build one query block only from a retained VERIFIED Phase-62 JOIN region.
pub fn build_project_query_block_from_join_region(
    ast: &Ast,
    compilation_mode: ProjectCompilationMode,
    owner: &Arc<ProjectDeclarationOccurrence>,
    verification: &Arc<ProjectPhase62VerificationResult>,
    region: &ProjectIRJoinRegion,
) -> ProjectQueryBlockConstructionResult {
    let bridge = Arc::new(ProjectQueryBlockOwnerBridge::new(ast, owner.clone()));
    _require_join_region_root(verification, region);
    _require_join_owner(&bridge, region);
    if let Some(terminal) = _mode_terminal(compilation_mode, &bridge) {
        return ProjectQueryBlockConstructionResult::ProjectNonConcreteQueryBlock(terminal);
    }
    // No authored JOIN joins by itself: the region never has a row of its own.
    let reason = if verification.status == ProjectPhase62VerificationStatus::Invalid {
        ProjectQueryBlockNonConcreteReason::Phase62VerificationInvalid
    } else {
        ProjectQueryBlockNonConcreteReason::JoinRegionNonConcrete
    };
    ProjectQueryBlockConstructionResult::ProjectNonConcreteQueryBlock(Arc::new(
        ProjectNonConcreteQueryBlock::new(
            compilation_mode,
            bridge,
            reason,
            None,
            Some(verification.clone()),
            Some(region.clone()),
        ),
    ))
}
