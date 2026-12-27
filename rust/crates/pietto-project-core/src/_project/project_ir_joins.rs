//! Mirror of `pietto._project.project_ir_joins` (`src/pietto/_project/project_ir_joins.py`, 524 lines; Pietto 191f0eed).
//!
//! Private post-base JOIN region stage and shared JOIN property helpers. No
//! authored JOIN joins by itself, so the stage records every join-bearing
//! owner as a non-concrete region and allocates nothing.
//! `raise ValueError(msg)` on an invariant is `panic!("ValueError: msg")`.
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

use indexmap::{IndexMap, IndexSet};

use crate::_project::model::ProjectRowFieldNullability;
use pietto_project_base::_project::project_compiled_schema::{Address, Value};

use crate::_project::project_grain::{
    CompiledGrainFactorIdentity, ProjectGrainBasisState, ProjectGrainDependencyFact,
    ProjectGrainDomainFactor, ProjectGrainFactorIdentity, ProjectGrainOriginAuthority,
    ProjectJoinGrainFactorIdentity,
};
use crate::_project::project_ir::{ProjectIRPlanNodeRef, ProjectIRUseRef};
use crate::_project::project_ir_composition::ProjectIRProjectPlan;
use crate::_project::project_ir_construction::ProjectIRAllocationState;
use crate::_project::project_ir_properties::{
    ProjectIRJoinRowOutput, ProjectIRPropertyAvailability, ProjectIRProvidedPropertySlot,
};
use crate::_project::project_ir_relational_properties::{
    ProjectGrainFacts, ProjectIRFactProvenance, ProjectIROutputCandidateKey,
    ProjectIROutputFieldOccurrence, ProjectIROutputValueClass, ProjectIROutputValueFD,
    ProjectIRProvidedIntrinsicGrain, ProjectIRRelationalPropertyStage,
    ProjectIRRelationalRowOutput, ProjectIRSupport,
};
use crate::_project::project_relationship_uses::{
    ProjectJoinUseState, ProjectNonConcreteJoinUse, ProjectRelationJoinUseLedger,
    ProjectRelationshipUseSet,
};
use crate::_project::project_row_keys::ProjectRowUniquenessStrength;
use crate::_project::project_value_fds::Mask;
use crate::moved::_project::project_query_block_ir::CompiledIRReference;
use crate::py::ProjectBaseGrainFactorIdentityOrCompiledGrainFactorIdentity as BaseFactor;
use pietto_semantic::semantic::premises::Relied;

type ValueClass = Arc<ProjectIROutputValueClass>;

/// py: `_project/project_ir_joins.py:56`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectIRJoinUnavailableProperty {
    pub output: Arc<ProjectIRJoinRowOutput>,
    pub property_slot: ProjectIRProvidedPropertySlot,
    pub availability: ProjectIRPropertyAvailability,
}
impl ProjectIRJoinUnavailableProperty {
    /// py: line 61 (`__post_init__`)
    pub fn new(
        output: Arc<ProjectIRJoinRowOutput>,
        property_slot: ProjectIRProvidedPropertySlot,
    ) -> Self {
        let availability = match property_slot {
            ProjectIRProvidedPropertySlot::RelationResultOrdering => {
                ProjectIRPropertyAvailability::Unknown
            }
            ProjectIRProvidedPropertySlot::NullExtension => {
                ProjectIRPropertyAvailability::NotApplicable
            }
            _ => panic!("ValueError: JOIN unavailability is limited to ordering and nulling."),
        };
        Self {
            output,
            property_slot,
            availability,
        }
    }
}

/// py: `_project/project_ir_joins.py:85`
///
/// Python compares only `starting_allocation`, `ending_allocation` and `state`.
#[derive(Clone)]
pub struct ProjectIRNonConcreteJoinRegion {
    pub ledger: Arc<ProjectRelationJoinUseLedger>,
    pub starting_allocation: Arc<ProjectIRAllocationState>,
    pub ending_allocation: Arc<ProjectIRAllocationState>,
    pub state: ProjectJoinUseState,
    pub blockers: Vec<Arc<ProjectNonConcreteJoinUse>>,
}
impl ProjectIRNonConcreteJoinRegion {
    /// py: line 93 (`__post_init__`)
    pub fn new(
        ledger: Arc<ProjectRelationJoinUseLedger>,
        starting_allocation: Arc<ProjectIRAllocationState>,
    ) -> Self {
        let expected = ledger.uses.clone();
        if expected.is_empty() {
            panic!("ValueError: Non-concrete JOIN region must consume zero allocation.");
        }
        Self {
            ledger,
            ending_allocation: starting_allocation.clone(),
            starting_allocation,
            state: _dominant_region_state(&expected),
            blockers: expected,
        }
    }
}

/// py: `_project/project_ir_joins.py:110`
pub type ProjectIRJoinRegion = Arc<ProjectIRNonConcreteJoinRegion>;

/// py: `_project/project_ir_joins.py:114`
#[derive(Clone)]
pub struct ProjectIRJoinRegionStage {
    pub base_plan: Arc<ProjectIRProjectPlan>,
    pub base_relational: Arc<ProjectIRRelationalPropertyStage>,
    pub uses: Arc<ProjectRelationshipUseSet>,
    pub starting_allocation: Arc<ProjectIRAllocationState>,
    pub ending_allocation: Arc<ProjectIRAllocationState>,
    pub regions: Vec<ProjectIRJoinRegion>,
}
impl ProjectIRJoinRegionStage {
    /// py: line 124
    pub fn __post_init__(&self) {
        if !_exact_roots(
            &self.base_plan,
            &self.base_relational,
            &self.uses,
            &self.starting_allocation,
        ) {
            panic!("ValueError: JOIN region requires exact base plan/property/use roots.");
        }
        if self.regions.len() != self.uses.ledgers.len()
            || self
                .regions
                .iter()
                .zip(&self.uses.ledgers)
                .any(|(region, ledger)| !Arc::ptr_eq(&region.ledger, ledger))
        {
            panic!("ValueError: JOIN regions must retain declaration order.");
        }
        let mut current = &self.starting_allocation;
        for region in &self.regions {
            if !Arc::ptr_eq(&region.starting_allocation, current) {
                panic!("ValueError: JOIN regions must retain exact allocation continuity.");
            }
            current = &region.ending_allocation;
        }
        if !Arc::ptr_eq(current, &self.ending_allocation) {
            panic!("ValueError: JOIN regions must end at the exact stage allocation.");
        }
    }
}

/// The root checks `ProjectIRJoinRegionStage` and its builder share.
fn _exact_roots(
    base_plan: &Arc<ProjectIRProjectPlan>,
    base_relational: &Arc<ProjectIRRelationalPropertyStage>,
    uses: &Arc<ProjectRelationshipUseSet>,
    allocation: &Arc<ProjectIRAllocationState>,
) -> bool {
    Arc::ptr_eq(&base_relational.stage().project_plan, base_plan)
        && uses
            .semantic_result
            .module_semantic_facts
            .as_ref()
            .is_some_and(|facts| Arc::ptr_eq(facts, &base_plan.semantic_facts))
        && Arc::ptr_eq(allocation, &base_plan.ending_allocation)
}

/// py: `_project/project_ir_joins.py:160`
pub fn _dominant_region_state(blockers: &[Arc<ProjectNonConcreteJoinUse>]) -> ProjectJoinUseState {
    let has = |state| blockers.iter().any(|item| item.state == state);
    if has(ProjectJoinUseState::Ambiguous) {
        return ProjectJoinUseState::Ambiguous;
    }
    if has(ProjectJoinUseState::Blocked) {
        return ProjectJoinUseState::Blocked;
    }
    ProjectJoinUseState::Unknown
}

/// py: `_project/project_ir_joins.py:171`
pub fn _classes_for_output(
    old: &[ValueClass],
    output: &ProjectIRRelationalRowOutput,
    fields: &[Arc<ProjectIROutputFieldOccurrence>],
    offset: i64,
) -> (Vec<ValueClass>, IndexMap<ValueClass, ValueClass>) {
    let mut classes = Vec::new();
    let mut images = IndexMap::new();
    for value_class in old {
        let image = ProjectIROutputValueClass {
            output: output.clone(),
            members: value_class
                .members
                .iter()
                .map(|item| fields[(offset + item.field_position) as usize].clone())
                .collect(),
        };
        image.__post_init__();
        let image = Arc::new(image);
        classes.push(image.clone());
        images.insert(value_class.clone(), image);
    }
    (classes, images)
}

/// py: `_project/project_ir_joins.py:195`
pub fn _ordered_classes(values: &[ValueClass], universe: &[ValueClass]) -> Vec<ValueClass> {
    let selected: IndexSet<&ValueClass> = values.iter().collect();
    universe
        .iter()
        .filter(|item| selected.contains(item))
        .cloned()
        .collect()
}

/// py: `_project/project_ir_joins.py:203`. `single_match`: the JOIN keeps this side's keys
/// alone, as its rows match at most once, by the declared keys it holds.
#[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
pub fn _image_key(
    key: &Arc<ProjectIROutputCandidateKey>,
    images: &IndexMap<ValueClass, ValueClass>,
    universe: &[ValueClass],
    output: &ProjectIRRelationalRowOutput,
    force_lax: bool,
    support: &ProjectIRSupport,
    single_match: Option<&Relied>,
) -> Arc<ProjectIROutputCandidateKey> {
    let mapped: Vec<ValueClass> = key
        .determinants
        .iter()
        .map(|item| images[item].clone())
        .collect();
    let determinants = _ordered_classes(&mapped, universe);
    let strength = if force_lax {
        ProjectRowUniquenessStrength::Lax
    } else if determinants.iter().all(_all_non_null) {
        ProjectRowUniquenessStrength::Strict
    } else {
        key.strength
    };
    let image = ProjectIROutputCandidateKey {
        output: output.clone(),
        determinants,
        strength,
        supports: key.supports.iter().chain([support]).cloned().collect(),
        alternative: key.alternative,
        // shortcut: a key the JOIN keeps alone rests on a single-match proof, which carries no
        // marker before 88B's R2, so it is Unknown, and so is each pair built from this one
        // image; give single-match proofs their marker with R2 in 88B.
        provenance: if single_match.is_some() {
            ProjectIRFactProvenance::Unknown
        } else {
            key.provenance
        },
        relied: single_match.map_or_else(|| key.relied.clone(), |keys| key.relied.and(keys)),
    };
    image.__post_init__();
    Arc::new(image)
}

/// py: `_project/project_ir_joins.py:231`
///
/// Each `_classes_for_output` call allocates a new value class per input
/// class and value classes compare by identity, so no caller's universe
/// repeats one; the ValueError is an internal invariant check.
pub fn _universe_positions(universe: &[ValueClass]) -> IndexMap<ValueClass, i64> {
    let positions: IndexMap<ValueClass, i64> = universe
        .iter()
        .enumerate()
        .map(|(position, item)| (item.clone(), position as i64))
        .collect();
    if positions.len() != universe.len() {
        panic!("ValueError: JOIN FD image requires a distinct value-class universe.");
    }
    positions
}

/// py: `_project/project_ir_joins.py:248`
///
/// `_ordered_classes` over a `_universe_positions` universe, minus
/// `excluded`, by position lookup. A value outside the universe is omitted.
pub fn _positioned_classes(
    values: &[ValueClass],
    positions: &IndexMap<ValueClass, i64>,
    excluded: &[ValueClass],
) -> Vec<ValueClass> {
    let excluded: Mask = excluded
        .iter()
        .filter_map(|value| positions.get(value).map(|position| *position as usize))
        .collect();
    let mut selected: Vec<(i64, &ValueClass)> = values
        .iter()
        .filter_map(|value| positions.get(value).map(|position| (*position, value)))
        .filter(|(position, _)| !excluded.has(*position as usize))
        .collect();
    selected.sort_by_key(|(position, _)| *position);
    selected.dedup_by_key(|(position, _)| *position);
    selected.into_iter().map(|(_, item)| item.clone()).collect()
}

/// py: `_project/project_ir_joins.py:262`
#[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
pub fn _image_fd(
    fact: &Arc<ProjectIROutputValueFD>,
    images: &IndexMap<ValueClass, ValueClass>,
    positions: &IndexMap<ValueClass, i64>,
    output: &ProjectIRRelationalRowOutput,
    strength: ProjectRowUniquenessStrength,
    support: &ProjectIRSupport,
) -> Option<Arc<ProjectIROutputValueFD>> {
    let image = |values: &[ValueClass]| -> Vec<ValueClass> {
        values.iter().map(|item| images[item].clone()).collect()
    };
    let determinants = _positioned_classes(&image(&fact.determinants), positions, &[]);
    let dependents = _positioned_classes(&image(&fact.dependents), positions, &determinants);
    if dependents.is_empty() {
        return None;
    }
    let image = ProjectIROutputValueFD {
        output: output.clone(),
        determinants,
        dependents,
        strength,
        supports: fact.supports.iter().chain([support]).cloned().collect(),
        provenance: fact.provenance,
        relied: fact.relied.clone(),
    };
    image.__post_init__();
    Some(Arc::new(image))
}

/// py: `_project/project_ir_joins.py:288`
pub fn _all_non_null(value_class: &ValueClass) -> bool {
    value_class
        .members
        .iter()
        .all(|member| member.effective_nullability == ProjectRowFieldNullability::NonNull)
}

/// py: `_project/project_ir_joins.py:295`
pub fn _is_join_factor(identity: &ProjectGrainFactorIdentity) -> bool {
    match identity {
        ProjectGrainFactorIdentity::ProjectJoinGrainFactorIdentity(_) => true,
        ProjectGrainFactorIdentity::CompiledGrainFactorIdentity(item) => item.base.is_some(),
        _ => false,
    }
}

/// py: `_project/project_ir_joins.py:328`
pub fn _base_factor(identity: &ProjectGrainFactorIdentity) -> BaseFactor {
    use crate::_project::project_grain::ProjectBaseGrainFactorIdentity as B;
    use ProjectGrainFactorIdentity as G;
    let base = match identity {
        G::ProjectJoinGrainFactorIdentity(item) => item.base.clone(),
        G::CompiledGrainFactorIdentity(item) => {
            return BaseFactor::CompiledGrainFactorIdentity(match &item.base {
                Some(base) => base.clone(),
                None => item.clone(),
            });
        }
        G::ProjectSourceGrainFactorIdentity(item) => {
            B::ProjectSourceGrainFactorIdentity(item.clone())
        }
        G::ProjectGroupedGrainFactorIdentity(item) => {
            B::ProjectGroupedGrainFactorIdentity(item.clone())
        }
        G::ProjectDistinctGrainFactorIdentity(item) => {
            B::ProjectDistinctGrainFactorIdentity(item.clone())
        }
        G::ProjectSetGrainFactorIdentity(item) => B::ProjectSetGrainFactorIdentity(item.clone()),
        G::ProjectRelationGrainFactorIdentity(item) => {
            B::ProjectRelationGrainFactorIdentity(item.clone())
        }
    };
    BaseFactor::ProjectBaseGrainFactorIdentity(base)
}

/// py: `_project/project_ir_joins.py:492`
///
/// Extend one exact base plan with one zero-allocation region per owner.
pub fn build_project_ir_join_region(
    base_plan: &Arc<ProjectIRProjectPlan>,
    base_relational: &Arc<ProjectIRRelationalPropertyStage>,
    uses: &Arc<ProjectRelationshipUseSet>,
    allocation: &Arc<ProjectIRAllocationState>,
) -> Arc<ProjectIRJoinRegionStage> {
    if !_exact_roots(base_plan, base_relational, uses, allocation) {
        panic!("ValueError: JOIN construction requires exact base plan/property/use roots.");
    }
    let stage = ProjectIRJoinRegionStage {
        base_plan: base_plan.clone(),
        base_relational: base_relational.clone(),
        uses: uses.clone(),
        starting_allocation: allocation.clone(),
        ending_allocation: allocation.clone(),
        regions: uses
            .ledgers
            .iter()
            .map(|ledger| {
                Arc::new(ProjectIRNonConcreteJoinRegion::new(
                    ledger.clone(),
                    allocation.clone(),
                ))
            })
            .collect(),
    };
    stage.__post_init__();
    Arc::new(stage)
}

/// A JOIN input use's ref (`left_use.ref`): the current Project IR's, or a
/// compiled record's (`compiled_join_properties`).
#[derive(Clone, Debug)]
pub enum JoinUseRef {
    Project(Arc<ProjectIRUseRef>),
    Compiled(Arc<CompiledIRReference>),
}
impl PartialEq for JoinUseRef {
    /// Python `==`: Project refs are values, compiled references identities.
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Project(a), Self::Project(b)) => a == b,
            (Self::Compiled(a), Self::Compiled(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }
}

/// A JOIN node's ref (a NULL-extending JOIN), as [`JoinUseRef`].
#[derive(Clone, Debug)]
pub enum JoinNodeRef {
    Project(Arc<ProjectIRPlanNodeRef>),
    Compiled(Arc<CompiledIRReference>),
}

/// `identity.introduction_use` of a JOIN factor (`_is_join_factor`).
pub fn _introduction_use(identity: &ProjectGrainFactorIdentity) -> JoinUseRef {
    match identity {
        ProjectGrainFactorIdentity::ProjectJoinGrainFactorIdentity(item) => {
            JoinUseRef::Project(item.introduction_use.clone())
        }
        ProjectGrainFactorIdentity::CompiledGrainFactorIdentity(item) => JoinUseRef::Compiled(
            item.introduction_use
                .clone()
                .expect("AttributeError: base grain factor has no introduction use"),
        ),
        _ => panic!("AttributeError: base grain factor has no introduction use"),
    }
}

/// `identity.nulling_joins` of a JOIN factor (`_is_join_factor`).
fn _nulling_joins(identity: &ProjectGrainFactorIdentity) -> Vec<JoinNodeRef> {
    match identity {
        ProjectGrainFactorIdentity::ProjectJoinGrainFactorIdentity(item) => item
            .nulling_joins
            .iter()
            .cloned()
            .map(JoinNodeRef::Project)
            .collect(),
        ProjectGrainFactorIdentity::CompiledGrainFactorIdentity(item) => item
            .nulling_joins
            .iter()
            .cloned()
            .map(JoinNodeRef::Compiled)
            .collect(),
        _ => panic!("AttributeError: base grain factor has no nulling joins"),
    }
}

/// py: `_project/project_ir_joins.py:303`
///
/// A compiled base takes compiled refs, a Project base Project refs; a mix
/// is a defect (Python fails on the missing attribute or the exact-type check).
pub fn _join_factor(
    base: &BaseFactor,
    introduction_use: &JoinUseRef,
    nulling_joins: &[JoinNodeRef],
    source_factor: Option<&ProjectGrainFactorIdentity>,
) -> ProjectGrainFactorIdentity {
    match base {
        BaseFactor::CompiledGrainFactorIdentity(base) => {
            let JoinUseRef::Compiled(introduction_use) = introduction_use else {
                panic!("AttributeError: compiled grain use requires a compiled reference");
            };
            let origin = &base.origin;
            let record = &origin.root.records
                [&Address::new(&introduction_use.kind, introduction_use.position)];
            let Ok(Value::Address(consumer)) = record.get("consumer") else {
                panic!("KeyError: compiled JOIN use has no consumer");
            };
            let value = CompiledGrainFactorIdentity {
                origin: origin.clone(),
                r#ref: origin.references[consumer].clone(),
                kind: base.kind,
                base: Some(base.clone()),
                introduction_use: Some(introduction_use.clone()),
                nulling_joins: nulling_joins
                    .iter()
                    .map(|item| match item {
                        JoinNodeRef::Compiled(item) => item.clone(),
                        JoinNodeRef::Project(_) => {
                            panic!(
                                "ValueError: Compiled grain NULL provenance requires exact JOINs."
                            )
                        }
                    })
                    .collect(),
                source_factor: source_factor.map(|item| match item {
                    ProjectGrainFactorIdentity::CompiledGrainFactorIdentity(item) => item.clone(),
                    _ => panic!("ValueError: Compiled grain source use belongs to another scope."),
                }),
            };
            value.__post_init__();
            ProjectGrainFactorIdentity::CompiledGrainFactorIdentity(Arc::new(value))
        }
        BaseFactor::ProjectBaseGrainFactorIdentity(base) => {
            let JoinUseRef::Project(introduction_use) = introduction_use else {
                panic!("TypeError: JOIN grain factor requires an exact Project use ref.");
            };
            ProjectGrainFactorIdentity::ProjectJoinGrainFactorIdentity(
                ProjectJoinGrainFactorIdentity::new(
                    base.clone(),
                    introduction_use.clone(),
                    nulling_joins
                        .iter()
                        .map(|item| match item {
                            JoinNodeRef::Project(item) => item.clone(),
                            JoinNodeRef::Compiled(_) => {
                                panic!("TypeError: JOIN grain nulling refs must be Project refs.")
                            }
                        })
                        .collect(),
                    source_factor.map(|item| match item {
                        ProjectGrainFactorIdentity::ProjectJoinGrainFactorIdentity(item) => {
                            item.clone()
                        }
                        _ => panic!(
                            "ValueError: Nested input grain must retain its exact source occurrence."
                        ),
                    }),
                ),
            )
        }
    }
}

/// py: `_project/project_ir_joins.py:337`
pub fn _grain(
    output: &ProjectIRRelationalRowOutput,
    left: &Arc<ProjectIRProvidedIntrinsicGrain>,
    right: &Arc<ProjectIRProvidedIntrinsicGrain>,
    left_use: &JoinUseRef,
    right_use: &JoinUseRef,
    nulling: &[JoinNodeRef],
    left_nulling: &[JoinNodeRef],
    forward_at_most_one: Option<Relied>,
    reverse_at_most_one: Option<Relied>,
    witness: &crate::py::Witness,
    origin_set: Option<&Arc<dyn ProjectGrainOriginAuthority>>,
    named_left_input: bool,
    left_only: bool,
    empty_state: ProjectGrainBasisState,
    local_reverse_sources: &[(Vec<ProjectGrainFactorIdentity>, Relied)],
) -> Arc<ProjectIRProvidedIntrinsicGrain> {
    if !left_only
        && origin_set.is_none()
        && !std::ptr::addr_eq(
            Arc::as_ptr(&left.origin_set),
            Arc::as_ptr(&right.origin_set),
        )
    {
        panic!("ValueError: JOIN grain transfer requires one exact origin set.");
    }
    let has_active = left.has_active() || (!left_only && right.has_active());
    let state = if left_only {
        left.state
    } else if left.state == ProjectGrainBasisState::Unknown
        || right.state == ProjectGrainBasisState::Unknown
    {
        ProjectGrainBasisState::Unknown
    } else if has_active {
        ProjectGrainBasisState::Factorized
    } else if matches!(
        empty_state,
        ProjectGrainBasisState::Global | ProjectGrainBasisState::Unknown
    ) {
        empty_state
    } else {
        panic!("ValueError: Empty JOIN grain requires GLOBAL or UNKNOWN authority.");
    };
    let join = JoinGrain {
        left: left.clone(),
        right: right.clone(),
        left_use: left_use.clone(),
        right_use: right_use.clone(),
        nulling: nulling.to_vec(),
        left_nulling: left_nulling.to_vec(),
        forward_at_most_one,
        reverse_at_most_one,
        named_left_input,
        left_only,
        local_reverse_sources: local_reverse_sources.to_vec(),
        state,
        has_active,
        expanded: Default::default(),
    };
    ProjectIRProvidedIntrinsicGrain::joined(
        output,
        state,
        join,
        origin_set.unwrap_or(&left.origin_set).clone(),
        witness.clone(),
    )
}

/// One immutable node per JOIN. Both paths into the same input retain their
/// own use and NULL provenance. Only the parent's image is shared.
pub(crate) struct JoinGrain {
    left: Arc<ProjectIRProvidedIntrinsicGrain>,
    right: Arc<ProjectIRProvidedIntrinsicGrain>,
    left_use: JoinUseRef,
    right_use: JoinUseRef,
    nulling: Vec<JoinNodeRef>,
    left_nulling: Vec<JoinNodeRef>,
    /// The declared keys by which each left row matches at most one right row, where one does.
    forward_at_most_one: Option<Relied>,
    reverse_at_most_one: Option<Relied>,
    named_left_input: bool,
    left_only: bool,
    local_reverse_sources: Vec<(Vec<ProjectGrainFactorIdentity>, Relied)>,
    state: ProjectGrainBasisState,
    pub(crate) has_active: bool,
    pub(crate) expanded: std::sync::OnceLock<ProjectGrainFacts>,
}

impl JoinGrain {
    /// Build in postorder. No lock is held while resolving another node.
    pub(crate) fn expanded(&self) -> &ProjectGrainFacts {
        if let Some(value) = self.expanded.get() {
            return value;
        }
        let mut pending = vec![self];
        while let Some(&node) = pending.last() {
            if let Some(parent) = [Some(&node.left), (!node.left_only).then_some(&node.right)]
                .into_iter()
                .flatten()
                .filter_map(|parent| parent.join_image())
                .find(|parent| parent.expanded.get().is_none())
            {
                pending.push(parent);
            } else {
                pending.pop();
                node.expanded.get_or_init(|| node.expand());
            }
        }
        self.expanded.get().expect("JOIN image built in postorder")
    }

    pub(crate) fn is_compiled(&self) -> bool {
        matches!(self.left_use, JoinUseRef::Compiled(_))
    }

    pub(crate) fn expand(&self) -> ProjectGrainFacts {
        type G = ProjectGrainFactorIdentity;
        let left = &self.left;
        let right = &self.right;
        let left_use = &self.left_use;
        let right_use = &self.right_use;
        let named = self.named_left_input;
        let left_only = self.left_only;
        let nulling = &self.nulling;
        let left_nulling = &self.left_nulling;
        let forward_at_most_one = &self.forward_at_most_one;
        let reverse_at_most_one = &self.reverse_at_most_one;
        let local_reverse_sources = &self.local_reverse_sources;
        let mut left_images: IndexMap<G, G> = IndexMap::new();
        for factor in &left.factors {
            let identity = &factor.identity;
            let is_join = _is_join_factor(identity);
            let image = if is_join && !named && left_nulling.is_empty() {
                identity.clone()
            } else {
                let carried = is_join && !left_nulling.is_empty() && !named;
                let introduction = if carried {
                    _introduction_use(identity)
                } else {
                    left_use.clone()
                };
                let nulling_joins = if carried {
                    let mut joins = _nulling_joins(identity);
                    joins.extend(left_nulling.iter().cloned());
                    joins
                } else {
                    left_nulling.to_vec()
                };
                let source = is_join.then_some(identity);
                _join_factor(
                    &_base_factor(identity),
                    &introduction,
                    &nulling_joins,
                    source,
                )
            };
            left_images.insert(identity.clone(), image);
        }
        let right_factors: &[Arc<ProjectGrainDomainFactor>] =
            if left_only { &[] } else { &right.factors };
        let right_images: IndexMap<G, G> = right_factors
            .iter()
            .map(|factor| {
                let identity = &factor.identity;
                let source = _is_join_factor(identity).then_some(identity);
                (
                    identity.clone(),
                    _join_factor(&_base_factor(identity), right_use, nulling, source),
                )
            })
            .collect();
        let left_active: Vec<G> = left
            .active
            .iter()
            .map(|item| left_images[item].clone())
            .collect();
        let right_active: Vec<G> = if left_only {
            Vec::new()
        } else {
            right
                .active
                .iter()
                .map(|item| right_images[item].clone())
                .collect()
        };
        let active: Vec<G> = left_active.iter().chain(&right_active).cloned().collect();
        let factors: Vec<Arc<ProjectGrainDomainFactor>> = left
            .factors
            .iter()
            .map(|item| left_images[&item.identity].clone())
            .chain(
                right_factors
                    .iter()
                    .map(|item| right_images[&item.identity].clone()),
            )
            .map(|identity| Arc::new(ProjectGrainDomainFactor { identity }))
            .collect();
        let dependency = |determinants: Vec<G>, dependents: Vec<G>, relied: &Relied| {
            let fact = ProjectGrainDependencyFact {
                determinants,
                dependents,
                relied: relied.clone(),
            };
            fact.__post_init__();
            Arc::new(fact)
        };
        let image = |images: &IndexMap<G, G>, values: &[G]| -> Vec<G> {
            values.iter().map(|item| images[item].clone()).collect()
        };
        let right_dependencies: &[Arc<ProjectGrainDependencyFact>] =
            if left_only { &[] } else { &right.dependencies };
        let mut dependencies: Vec<Arc<ProjectGrainDependencyFact>> = left
            .dependencies
            .iter()
            .map(|fact| (fact, &left_images))
            .chain(right_dependencies.iter().map(|fact| (fact, &right_images)))
            .map(|(fact, images)| {
                dependency(
                    image(images, &fact.determinants),
                    image(images, &fact.dependents),
                    &fact.relied,
                )
            })
            .collect();

        // A JOIN that NULL-extends its left side (RIGHT, FULL) keeps every right row
        // that matches no left row beside one NULL left part, so with NULL as a value
        // the left side determines nothing; an aggregate that never reads such a row
        // gets this dependency back (`project_joined_aggregation`).
        if let Some(relied) = forward_at_most_one
            && left_nulling.is_empty()
            && !left_active.is_empty()
            && !right_active.is_empty()
        {
            dependencies.push(dependency(
                left_active.clone(),
                right_active.clone(),
                relied,
            ));
        }
        if let Some(relied) = reverse_at_most_one
            && nulling.is_empty()
            && !right_active.is_empty()
            && !left_active.is_empty()
        {
            dependencies.push(dependency(
                right_active.clone(),
                left_active.clone(),
                relied,
            ));
        }
        if reverse_at_most_one.is_none() && nulling.is_empty() && !right_active.is_empty() {
            for (source, relied) in local_reverse_sources {
                if !source.is_empty() {
                    dependencies.push(dependency(
                        right_active.clone(),
                        image(&left_images, source),
                        relied,
                    ));
                }
            }
        }

        let facts = ProjectGrainFacts {
            factors,
            active,
            dependencies,
        };
        facts.validate(self.state);
        facts
    }
}
