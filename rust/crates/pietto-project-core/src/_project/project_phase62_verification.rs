//! Mirror of `pietto._project.project_phase62_verification` (`src/pietto/_project/project_phase62_verification.py`, 957 lines; Pietto 191f0eed).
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

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, HashSet};
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::Ast;

use crate::_project::project_grain::grain_dependency_closure;
use crate::_project::project_ir::{
    ProjectIRInputSlotRef, ProjectIROutputValueOccurrence, ProjectIROutputValueRef,
    ProjectIRPlanNodeOccurrence, ProjectIRPlanNodeRef, ProjectIRStructuralUseOccurrence,
    ProjectIRUseRef,
};
use crate::_project::project_ir_relational_properties::{
    ProjectIRGrainComparisonStatus, ProjectIROutputRelationalProperties,
};
use crate::_project::project_ir_verification::{
    ProjectIRVerificationCoordinate, ProjectIRVerificationResult, ProjectIRVerificationStatus,
    verify_project_ir_stage,
};
use crate::_project::project_multifact::{
    _binding_identifies_fact, _comparison_status, _leaves, _same_arcs, _same_object_index,
    ProjectAggregateFactIdentity, ProjectAggregateFactLocality, ProjectAggregateFactOccurrence,
    ProjectFactGrainComparison, ProjectFactGrainDetermination, ProjectFactGrainDirectionStatus,
    ProjectMultiFactAlignment, ProjectMultiFactAnalysis, ProjectMultiFactStructuralAlignment,
    project_aggregate_stage_field, same_analysis_fact, selects_result,
};
use crate::_project::project_relationship_uses::ProjectJoinUseState;

/// py: `_project/project_phase62_verification.py:64`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectPhase62VerificationStatus {
    /// `VERIFIED`
    Verified,
    /// `INVALID`
    Invalid,
}
impl ProjectPhase62VerificationStatus {
    pub const ALL: &'static [Self] = &[Self::Verified, Self::Invalid];
    pub fn value(self) -> &'static str {
        match self {
            Self::Verified => "verified",
            Self::Invalid => "invalid",
        }
    }
}
impl PartialOrd for ProjectPhase62VerificationStatus {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectPhase62VerificationStatus {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_phase62_verification.py:69`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectPhase62VerificationIssueKind {
    /// `ROOT_COHERENCE`
    RootCoherence,
    /// `BASE_PROJECT_IR`
    BaseProjectIr,
    /// `JOIN_REGION_COMPLETENESS`
    JoinRegionCompleteness,
    /// `MULTIFACT_CATALOG`
    MultifactCatalog,
    /// `MULTIFACT_LOCALITY`
    MultifactLocality,
    /// `MULTIFACT_ALIGNMENT`
    MultifactAlignment,
    /// `COMBINED_ACTUAL_USE_CYCLE`
    CombinedActualUseCycle,
}
impl ProjectPhase62VerificationIssueKind {
    pub const ALL: &'static [Self] = &[
        Self::RootCoherence,
        Self::BaseProjectIr,
        Self::JoinRegionCompleteness,
        Self::MultifactCatalog,
        Self::MultifactLocality,
        Self::MultifactAlignment,
        Self::CombinedActualUseCycle,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::RootCoherence => "root_coherence",
            Self::BaseProjectIr => "base_project_ir",
            Self::JoinRegionCompleteness => "join_region_completeness",
            Self::MultifactCatalog => "multifact_catalog",
            Self::MultifactLocality => "multifact_locality",
            Self::MultifactAlignment => "multifact_alignment",
            Self::CombinedActualUseCycle => "combined_actual_use_cycle",
        }
    }
}
impl PartialOrd for ProjectPhase62VerificationIssueKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectPhase62VerificationIssueKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_phase62_verification.py:79`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ProjectPhase62VerificationCoordinate {
    ProjectIRPlanNodeRef(Arc<ProjectIRPlanNodeRef>),
    ProjectIROutputValueRef(Arc<ProjectIROutputValueRef>),
    ProjectIRUseRef(Arc<ProjectIRUseRef>),
    ProjectIRInputSlotRef(Arc<ProjectIRInputSlotRef>),
    ProjectAggregateFactIdentity(Arc<ProjectAggregateFactIdentity>),
}
impl From<&ProjectIRVerificationCoordinate> for ProjectPhase62VerificationCoordinate {
    fn from(coordinate: &ProjectIRVerificationCoordinate) -> Self {
        use ProjectIRVerificationCoordinate as C;
        match coordinate {
            C::ProjectIRPlanNodeRef(item) => Self::ProjectIRPlanNodeRef(item.clone()),
            C::ProjectIROutputValueRef(item) => Self::ProjectIROutputValueRef(item.clone()),
            C::ProjectIRUseRef(item) => Self::ProjectIRUseRef(item.clone()),
            C::ProjectIRInputSlotRef(item) => Self::ProjectIRInputSlotRef(item.clone()),
        }
    }
}

/// py: `_project/project_phase62_verification.py:89` (its `__post_init__` only checks types).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectPhase62VerificationIssue {
    pub kind: ProjectPhase62VerificationIssueKind,
    pub coordinate: Option<ProjectPhase62VerificationCoordinate>,
}

fn _kind_position(kind: ProjectPhase62VerificationIssueKind) -> usize {
    ProjectPhase62VerificationIssueKind::ALL
        .iter()
        .position(|item| *item == kind)
        .expect("every kind is listed")
}

/// py: `_project/project_phase62_verification.py:107`
#[derive(Clone)]
pub struct ProjectPhase62VerificationResult {
    pub root: Arc<ProjectMultiFactAnalysis>,
    pub base_verification: Arc<ProjectIRVerificationResult>,
    pub status: ProjectPhase62VerificationStatus,
    pub issues: Vec<Arc<ProjectPhase62VerificationIssue>>,
}
impl ProjectPhase62VerificationResult {
    /// py: line 113
    pub fn __post_init__(&self) {
        let positions: Vec<usize> = self
            .issues
            .iter()
            .map(|issue| _kind_position(issue.kind))
            .collect();
        if positions.windows(2).any(|pair| pair[0] >= pair[1]) {
            panic!("ValueError: Phase-62 issues must retain one fixed ordered pass.");
        }
        if (self.status == ProjectPhase62VerificationStatus::Verified) == !self.issues.is_empty() {
            panic!("ValueError: Phase-62 verification status and issues disagree.");
        }
        if !Arc::ptr_eq(&self.base_verification.stage, &self.root.evaluation)
            || (self.base_verification.status == ProjectIRVerificationStatus::Invalid
                && self.status == ProjectPhase62VerificationStatus::Verified)
        {
            panic!("ValueError: Phase-62 result must retain fresh base verification.");
        }
    }
    /// py: line 141
    pub fn verified(&self) -> bool {
        self.status == ProjectPhase62VerificationStatus::Verified
    }
}

/// py: `_project/project_phase62_verification.py:145`
pub fn _same_objects<T: ?Sized>(actual: &[Arc<T>], expected: &[Arc<T>]) -> bool {
    _same_arcs(actual, expected)
}

/// py: `_project/project_phase62_verification.py:179`. Callers pass the coordinate
/// `_coordinate(subject)` derives (py: line 151): a fact's identity, a base issue's ref.
pub fn _record(
    issues: &mut Vec<Arc<ProjectPhase62VerificationIssue>>,
    kind: ProjectPhase62VerificationIssueKind,
    coordinate: Option<ProjectPhase62VerificationCoordinate>,
) {
    if issues.iter().any(|issue| issue.kind == kind) {
        return;
    }
    issues.push(Arc::new(ProjectPhase62VerificationIssue {
        kind,
        coordinate,
    }));
}

fn _fact_coordinate(
    fact: &ProjectAggregateFactOccurrence,
) -> Option<ProjectPhase62VerificationCoordinate> {
    Some(ProjectPhase62VerificationCoordinate::ProjectAggregateFactIdentity(fact.identity.clone()))
}

/// py: `_project/project_phase62_verification.py:194`
pub fn _root_is_coherent(
    root: &Arc<ProjectMultiFactAnalysis>,
    issues: &mut Vec<Arc<ProjectPhase62VerificationIssue>>,
) -> bool {
    let valid = Arc::ptr_eq(&root.base_relational.origins.evaluation, &root.evaluation)
        && Arc::ptr_eq(&root.join_regions.base_plan, &root.evaluation.project_plan)
        && Arc::ptr_eq(&root.join_regions.base_relational, &root.base_relational)
        && root
            .join_regions
            .uses
            .semantic_result
            .module_semantic_facts
            .as_ref()
            .is_some_and(|facts| Arc::ptr_eq(facts, &root.evaluation.project_plan.semantic_facts));
    if !valid {
        _record(
            issues,
            ProjectPhase62VerificationIssueKind::RootCoherence,
            None,
        );
    }
    valid
}

/// py: `_project/project_phase62_verification.py:213`
///
/// Every join-bearing owner has one zero-allocation non-concrete region: no authored JOIN
/// joins by itself.
pub fn _verify_join_region_completeness(
    root: &Arc<ProjectMultiFactAnalysis>,
    issues: &mut Vec<Arc<ProjectPhase62VerificationIssue>>,
) {
    let stage = &root.join_regions;
    let mut current = &stage.starting_allocation;
    let mut valid = Arc::ptr_eq(current, &root.evaluation.project_plan.ending_allocation)
        && stage.regions.len() == stage.uses.ledgers.len()
        && stage
            .regions
            .iter()
            .zip(&stage.uses.ledgers)
            .all(|(region, ledger)| Arc::ptr_eq(&region.ledger, ledger));
    for region in &stage.regions {
        let blockers = &region.ledger.uses;
        valid = valid
            && Arc::ptr_eq(&region.starting_allocation, current)
            && Arc::ptr_eq(&region.ending_allocation, &region.starting_allocation)
            && !blockers.is_empty()
            && _same_arcs(&region.blockers, blockers)
            && matches!(
                region.state,
                ProjectJoinUseState::Unknown
                    | ProjectJoinUseState::Blocked
                    | ProjectJoinUseState::Ambiguous
            );
        if !valid {
            _record(
                issues,
                ProjectPhase62VerificationIssueKind::JoinRegionCompleteness,
                None,
            );
            return;
        }
        current = &region.ending_allocation;
    }
    if !valid || !Arc::ptr_eq(current, &stage.ending_allocation) {
        _record(
            issues,
            ProjectPhase62VerificationIssueKind::JoinRegionCompleteness,
            None,
        );
    }
}

/// py: `_project/project_phase62_verification.py:257`
pub fn _base_properties(
    root: &Arc<ProjectMultiFactAnalysis>,
) -> IndexMap<Arc<ProjectIROutputValueRef>, Arc<ProjectIROutputRelationalProperties>> {
    root.base_relational
        .outputs
        .iter()
        .map(|item| (item.output.occurrence().r#ref.clone(), item.clone()))
        .collect()
}

/// py: `_project/project_phase62_verification.py:263`
pub fn _verify_multifact_catalog(
    root: &Arc<ProjectMultiFactAnalysis>,
    issues: &mut Vec<Arc<ProjectPhase62VerificationIssue>>,
) {
    let catalog = ProjectPhase62VerificationIssueKind::MultifactCatalog;
    let properties = _base_properties(root);
    let mut expected = Vec::new();
    for context in &root.evaluation.aggregate_contexts {
        let analyses_all = &context.readiness.finalization.analyses;
        let mut current = Vec::new();
        for outer in &context.aggregate_results {
            let selected: Vec<_> = context
                .semantic_facts
                .select_facts
                .iter()
                .filter(|item| selects_result(item, outer))
                .collect();
            for leaf in _leaves(outer) {
                let analyses: Vec<_> = analyses_all
                    .iter()
                    .filter(|analysis| {
                        same_analysis_fact(&analysis.fact, &leaf)
                            && selected.len() == 1
                            && analysis.item == selected[0].item
                    })
                    .collect();
                if analyses.len() != 1 {
                    _record(issues, catalog, None);
                    return;
                }
                current.push((context, current.len() as i64, outer, analyses[0].clone()));
            }
        }
        let inventory: Vec<_> = current.iter().map(|item| item.3.clone()).collect();
        if !_same_arcs(&inventory, analyses_all) {
            _record(issues, catalog, None);
            return;
        }
        expected.extend(current);
    }
    if root.facts.len() != expected.len() {
        _record(issues, catalog, None);
        return;
    }
    let mut valid = true;
    let expected_by_context: IndexMap<_, Vec<_>> = root
        .evaluation
        .aggregate_contexts
        .iter()
        .map(|context| {
            (
                context.operator.node.r#ref.clone(),
                root.facts
                    .iter()
                    .filter(|fact| Arc::ptr_eq(&fact.context, context))
                    .cloned()
                    .collect(),
            )
        })
        .collect();
    let mut expected_by_home: IndexMap<Arc<ProjectIROutputValueRef>, Vec<_>> = IndexMap::new();
    for (fact, (context, position, aggregate_result, aggregate)) in root.facts.iter().zip(&expected)
    {
        let select_matches: Vec<_> = context
            .semantic_facts
            .select_facts
            .iter()
            .filter(|item| selects_result(item, aggregate_result))
            .collect();
        let input_properties = properties.get(&context.input_row_output.occurrence.r#ref);
        let result_properties = properties.get(&context.result_row_output.occurrence.r#ref);
        let home_properties =
            properties.get(&context.fragment.root_relation_output.occurrence.r#ref);
        valid = valid
            && *fact.identity.aggregate_node == *context.operator.node.r#ref
            && fact.identity.aggregate_result_position == *position
            && Arc::ptr_eq(&fact.context, context)
            && crate::_project::project_multifact::same_aggregate_result(
                &fact.aggregate_result,
                aggregate_result,
            )
            && Arc::ptr_eq(&fact.aggregate, aggregate)
            && select_matches.len() == 1
            && Arc::ptr_eq(&fact.select_fact, select_matches[0])
            && fact.selected_output_ordinal == select_matches[0].selected_output_ordinal
            && input_properties.is_some_and(|item| Arc::ptr_eq(&fact.input_row_properties, item))
            && result_properties.is_some_and(|item| Arc::ptr_eq(&fact.result_row_properties, item))
            && home_properties
                .is_some_and(|item| Arc::ptr_eq(&fact.home_relation_properties, item));
        let (true, Some(input_properties), Some(result_properties), Some(home_properties)) =
            (valid, input_properties, result_properties, home_properties)
        else {
            _record(issues, catalog, _fact_coordinate(fact));
            return;
        };
        let ordinal = fact.selected_output_ordinal;
        let final_matches: Vec<_> = context
            .fragment
            .final_scalar_outputs
            .iter()
            .filter(|output| output.field.anchor.identity.field_position == ordinal)
            .collect();
        let class_matches: Vec<_> = home_properties
            .value_classes
            .iter()
            .filter(|value_class| {
                value_class
                    .members
                    .iter()
                    .any(|member| Arc::ptr_eq(member, &fact.home_field))
            })
            .collect();
        valid = project_aggregate_stage_field(result_properties, &fact.select_fact)
            .is_some_and(|field| Arc::ptr_eq(&fact.stage_scalar_output, &field))
            && (ordinal as usize) < home_properties.fields.len()
            && Arc::ptr_eq(&fact.home_field, &home_properties.fields[ordinal as usize])
            && Arc::ptr_eq(
                &fact.stage_scalar_output.evidence,
                &fact.home_field.evidence,
            )
            && final_matches.len() == 1
            && Arc::ptr_eq(&fact.final_scalar_output, final_matches[0])
            && Arc::ptr_eq(
                &fact.final_scalar_output.field.evidence,
                &fact.home_field.evidence,
            )
            && class_matches.len() == 1
            && Arc::ptr_eq(&fact.home_value_class, class_matches[0])
            && Arc::ptr_eq(&fact.source_intrinsic_grain, &input_properties.grain)
            && Arc::ptr_eq(&fact.result_intrinsic_grain, &result_properties.grain);
        expected_by_home
            .entry(home_properties.output.occurrence().r#ref.clone())
            .or_default()
            .push(fact.clone());
        if !valid {
            _record(issues, catalog, _fact_coordinate(fact));
            return;
        }
    }
    valid = valid
        && _same_object_index(&root.facts_by_context, &expected_by_context)
        && _same_object_index(&root.facts_by_home_output, &expected_by_home);
    if !valid {
        _record(issues, catalog, None);
    }
}

/// py: `_project/project_phase62_verification.py:418`
pub fn _determination_valid(determination: &Arc<ProjectFactGrainDetermination>) -> bool {
    if !(Arc::ptr_eq(
        &determination.seed.universe,
        &determination.requested.universe,
    ) && Arc::ptr_eq(
        &determination.requested.universe,
        &determination.closure.universe,
    ) && Arc::ptr_eq(
        &determination.closure.universe,
        &determination.index.universe,
    )) {
        return false;
    }
    let Ok(expected) = grain_dependency_closure(&determination.index, &determination.seed) else {
        return false;
    };
    let proven = expected.mask.covers(&determination.requested.mask);
    determination.requested.matches_mask()
        && determination.closure.mask == expected.mask
        && determination.closure.factors == expected.factors
        && determination.status
            == if proven {
                ProjectFactGrainDirectionStatus::Proven
            } else {
                ProjectFactGrainDirectionStatus::NotProven
            }
}

/// py: `_project/project_phase62_verification.py:435`
fn _comparison_valid(comparison: &Arc<ProjectFactGrainComparison>) -> bool {
    if !(Arc::ptr_eq(&comparison.left_to_right.index, &comparison.index)
        && Arc::ptr_eq(&comparison.right_to_left.index, &comparison.index)
        && _determination_valid(&comparison.left_to_right)
        && _determination_valid(&comparison.right_to_left)
        && comparison.left_to_right.seed.factors == comparison.left.factors
        && comparison.left_to_right.requested.factors == comparison.right.factors
        && comparison.right_to_left.seed.factors == comparison.right.factors
        && comparison.right_to_left.requested.factors == comparison.left.factors)
    {
        return false;
    }
    let expected: ProjectIRGrainComparisonStatus = _comparison_status(
        comparison.left_to_right.status,
        comparison.right_to_left.status,
    );
    comparison.status == expected
}

/// py: `_project/project_phase62_verification.py:460`
pub fn _verify_multifact_localities(
    root: &Arc<ProjectMultiFactAnalysis>,
    issues: &mut Vec<Arc<ProjectPhase62VerificationIssue>>,
) {
    let locality_kind = ProjectPhase62VerificationIssueKind::MultifactLocality;
    let valid = root.home_localities.len() == root.facts.len()
        && root
            .home_localities
            .iter()
            .zip(&root.facts)
            .all(|(locality, fact)| {
                let grain = &fact.result_intrinsic_grain;
                Arc::ptr_eq(&locality.fact, fact)
                    && Arc::ptr_eq(
                        &locality.home_relation_properties,
                        &fact.home_relation_properties,
                    )
                    && Arc::ptr_eq(&locality.home_field, &fact.home_field)
                    && Arc::ptr_eq(&locality.contextual_grain.authority, grain)
                    && locality.contextual_grain.state == grain.state
                    && locality.contextual_grain.factors == grain.active
            });
    if !valid {
        _record(issues, locality_kind, None);
        return;
    }
    let regions = &root.join_regions.regions;
    let mut valid = root.non_concrete_regions.len() == regions.len();
    if !valid {
        _record(issues, locality_kind, None);
        return;
    }
    for (subject, region) in root.non_concrete_regions.iter().zip(regions) {
        let identifiable: Vec<_> = root
            .facts
            .iter()
            .filter(|fact| {
                region
                    .ledger
                    .bindings
                    .iter()
                    .any(|binding| _binding_identifies_fact(binding, fact))
            })
            .cloned()
            .collect();
        valid = valid
            && Arc::ptr_eq(&subject.region, region)
            && _same_arcs(&subject.blockers, &region.blockers)
            && _same_arcs(&subject.identifiable_facts, &identifiable)
            && subject.structural == ProjectMultiFactStructuralAlignment::InsufficientEvidence;
    }
    if !valid {
        _record(issues, locality_kind, None);
    }
}

/// The `i < j` same-context home locality pairs of a root.
fn _expected_home_pairs(
    root: &ProjectMultiFactAnalysis,
) -> Vec<(ProjectAggregateFactLocality, ProjectAggregateFactLocality)> {
    let localities = &root.home_localities;
    let mut pairs = Vec::new();
    for left in 0..localities.len() {
        for right in left + 1..localities.len() {
            if Arc::ptr_eq(&root.facts[left].context, &root.facts[right].context) {
                pairs.push((localities[left].clone(), localities[right].clone()));
            }
        }
    }
    pairs
}

/// py: `_project/project_phase62_verification.py:505`
pub fn _verify_multifact_alignments(
    root: &Arc<ProjectMultiFactAnalysis>,
    issues: &mut Vec<Arc<ProjectPhase62VerificationIssue>>,
) {
    if root.home_localities.len() != root.facts.len() {
        _record(
            issues,
            ProjectPhase62VerificationIssueKind::MultifactAlignment,
            None,
        );
        return;
    }
    let expected_home_pairs = _expected_home_pairs(root);
    // All pairs in a context share the index. Check each index against
    // its authority once, and the actual two endpoints on every pair.
    let mut verified = HashSet::new();
    let valid = root.home_alignments.len() == expected_home_pairs.len()
        && root.home_alignments.iter().zip(&expected_home_pairs).all(
            |(alignment, (left, right))| {
                let Some(comparison) = alignment.grain_comparison.as_ref() else {
                    return false;
                };
                let authority = &left.contextual_grain.authority;
                let index = &comparison.index;
                Arc::ptr_eq(&alignment.left, left)
                    && Arc::ptr_eq(&alignment.right, right)
                    && Arc::ptr_eq(&comparison.left, &left.contextual_grain)
                    && Arc::ptr_eq(&comparison.right, &right.contextual_grain)
                    && Arc::ptr_eq(authority, &right.contextual_grain.authority)
                    && (!verified.insert((Arc::as_ptr(authority), Arc::as_ptr(index)))
                        || (_same_arcs(&index.universe.factors, &authority.factors)
                            && _same_arcs(&index.facts, &authority.dependencies)
                            && index.matches_facts()))
                    && _comparison_valid(comparison)
                    && alignment.structural == ProjectMultiFactStructuralAlignment::ExactlyAligned
                    && alignment.multiplicity_risks.is_empty()
                    && alignment.requirements.is_empty()
            },
        );
    if !valid {
        _record(
            issues,
            ProjectPhase62VerificationIssueKind::MultifactAlignment,
            None,
        );
    }
}

/// py: `_project/project_phase62_verification.py:532`. The JOIN regions allocate nothing, so
/// the combined uses are the base plan's structural uses (no JOIN input use is among them).
pub type ProjectPhase62CombinedUse = ProjectIRStructuralUseOccurrence;

/// py: `_project/project_phase62_verification.py:540`
///
/// The JOIN regions allocate nothing, so the combined graph is the base plan's.
pub fn _combined_nodes(
    root: &Arc<ProjectMultiFactAnalysis>,
) -> Vec<Arc<ProjectIRPlanNodeOccurrence>> {
    root.evaluation.project_plan.structural_stage.nodes.clone()
}

/// py: `_project/project_phase62_verification.py:546`
pub fn _combined_outputs(
    root: &Arc<ProjectMultiFactAnalysis>,
) -> Vec<Arc<ProjectIROutputValueOccurrence>> {
    root.evaluation
        .project_plan
        .structural_stage
        .outputs
        .clone()
}

/// py: `_project/project_phase62_verification.py:552`
pub fn _combined_uses(root: &Arc<ProjectMultiFactAnalysis>) -> Vec<ProjectPhase62CombinedUse> {
    root.evaluation.project_plan.structural_stage.uses.clone()
}

/// py: `_project/project_phase62_verification.py:558`
pub fn _combined_successors(root: &Arc<ProjectMultiFactAnalysis>) -> Option<Vec<Vec<usize>>> {
    let nodes = _combined_nodes(root);
    let positions: HashMap<&Arc<ProjectIRPlanNodeRef>, usize> = nodes
        .iter()
        .enumerate()
        .map(|(position, node)| (&node.r#ref, position))
        .collect();
    if positions.len() != nodes.len() {
        return None;
    }
    let mut successors = vec![Vec::new(); nodes.len()];
    for use_ in _combined_uses(root) {
        let producer = positions.get(&use_.output().producer.r#ref).copied();
        let consumer = positions.get(&use_.slot().consumer.r#ref).copied();
        match (producer, consumer) {
            (Some(producer), Some(consumer))
                if Arc::ptr_eq(&nodes[producer], &use_.output().producer)
                    && Arc::ptr_eq(&nodes[consumer], &use_.slot().consumer) =>
            {
                successors[producer].push(consumer);
            }
            _ => return None,
        }
    }
    Some(successors)
}

/// py: `_project/project_phase62_verification.py:580`
pub fn _combined_topological_order(
    root: &Arc<ProjectMultiFactAnalysis>,
) -> Option<Vec<Arc<ProjectIRPlanNodeOccurrence>>> {
    let nodes = _combined_nodes(root);
    let successors = _combined_successors(root)?;
    let mut indegree = vec![0usize; nodes.len()];
    for values in &successors {
        for consumer in values {
            indegree[*consumer] += 1;
        }
    }
    let mut ready = BinaryHeap::new();
    for (position, (node, degree)) in nodes.iter().zip(&indegree).enumerate() {
        if *degree == 0 {
            ready.push(Reverse((node.r#ref.position, position)));
        }
    }
    let mut order = Vec::new();
    while let Some(Reverse((_, position))) = ready.pop() {
        order.push(nodes[position].clone());
        for consumer in &successors[position] {
            indegree[*consumer] -= 1;
            if indegree[*consumer] == 0 {
                ready.push(Reverse((nodes[*consumer].r#ref.position, *consumer)));
            }
        }
    }
    (order.len() == nodes.len()).then_some(order)
}

/// py: `_project/project_phase62_verification.py:606`
pub fn _verify_combined_cycle(
    root: &Arc<ProjectMultiFactAnalysis>,
    issues: &mut Vec<Arc<ProjectPhase62VerificationIssue>>,
) {
    if _combined_successors(root).is_some() && _combined_topological_order(root).is_none() {
        _record(
            issues,
            ProjectPhase62VerificationIssueKind::CombinedActualUseCycle,
            None,
        );
    }
}

/// py: `_project/project_phase62_verification.py:617`
///
/// Freshly verify one exact Phase-62 root without invoking builders.
pub fn verify_project_phase62(
    ast: &Ast,
    root: &Arc<ProjectMultiFactAnalysis>,
) -> Arc<ProjectPhase62VerificationResult> {
    use ProjectPhase62VerificationIssueKind as K;
    let mut issues = Vec::new();
    let coherent = _root_is_coherent(root, &mut issues);
    let base_verification = verify_project_ir_stage(ast, &root.evaluation);
    if !base_verification.verified() {
        _record(
            &mut issues,
            K::BaseProjectIr,
            base_verification
                .issues
                .first()
                .and_then(|issue| issue.coordinate.as_ref())
                .map(ProjectPhase62VerificationCoordinate::from),
        );
    }
    if coherent {
        _verify_join_region_completeness(root, &mut issues);
        _verify_multifact_catalog(root, &mut issues);
        if !issues.iter().any(|issue| issue.kind == K::MultifactCatalog) {
            _verify_multifact_localities(root, &mut issues);
        }
        if !issues
            .iter()
            .any(|issue| matches!(issue.kind, K::MultifactCatalog | K::MultifactLocality))
        {
            _verify_multifact_alignments(root, &mut issues);
        }
        _verify_combined_cycle(root, &mut issues);
    }
    let result = ProjectPhase62VerificationResult {
        root: root.clone(),
        base_verification,
        status: if issues.is_empty() {
            ProjectPhase62VerificationStatus::Verified
        } else {
            ProjectPhase62VerificationStatus::Invalid
        },
        issues,
    };
    result.__post_init__();
    Arc::new(result)
}

/// py: `_project/project_phase62_verification.py:666`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectPhase62AnalysisKind {
    /// `COMBINED_REVERSE_USE_INDEX`
    CombinedReverseUseIndex,
    /// `COMBINED_TOPOLOGICAL_ORDER`
    CombinedTopologicalOrder,
    /// `FACT_LOCALITY_INDEX`
    FactLocalityIndex,
    /// `MULTIFACT_ALIGNMENT_INDEX`
    MultifactAlignmentIndex,
}
impl ProjectPhase62AnalysisKind {
    pub const ALL: &'static [Self] = &[
        Self::CombinedReverseUseIndex,
        Self::CombinedTopologicalOrder,
        Self::FactLocalityIndex,
        Self::MultifactAlignmentIndex,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::CombinedReverseUseIndex => "combined_reverse_use_index",
            Self::CombinedTopologicalOrder => "combined_topological_order",
            Self::FactLocalityIndex => "fact_locality_index",
            Self::MultifactAlignmentIndex => "multifact_alignment_index",
        }
    }
}
impl PartialOrd for ProjectPhase62AnalysisKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectPhase62AnalysisKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_phase62_verification.py:673`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectPhase62ChangeDomain {
    /// `BASE_TOPOLOGY`
    BaseTopology,
    /// `BASE_SEMANTICS`
    BaseSemantics,
    /// `RELATIONSHIP_USE_AUTHORITY`
    RelationshipUseAuthority,
    /// `JOIN_TOPOLOGY`
    JoinTopology,
    /// `JOIN_SEMANTICS`
    JoinSemantics,
    /// `JOIN_PROPERTIES`
    JoinProperties,
    /// `MULTIFACT_LOCALITY`
    MultifactLocality,
    /// `MULTIFACT_ALIGNMENT`
    MultifactAlignment,
    /// `ESTIMATES`
    Estimates,
}
impl ProjectPhase62ChangeDomain {
    pub const ALL: &'static [Self] = &[
        Self::BaseTopology,
        Self::BaseSemantics,
        Self::RelationshipUseAuthority,
        Self::JoinTopology,
        Self::JoinSemantics,
        Self::JoinProperties,
        Self::MultifactLocality,
        Self::MultifactAlignment,
        Self::Estimates,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::BaseTopology => "base_topology",
            Self::BaseSemantics => "base_semantics",
            Self::RelationshipUseAuthority => "relationship_use_authority",
            Self::JoinTopology => "join_topology",
            Self::JoinSemantics => "join_semantics",
            Self::JoinProperties => "join_properties",
            Self::MultifactLocality => "multifact_locality",
            Self::MultifactAlignment => "multifact_alignment",
            Self::Estimates => "estimates",
        }
    }
}
impl PartialOrd for ProjectPhase62ChangeDomain {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectPhase62ChangeDomain {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_phase62_verification.py:685`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectPhase62VerificationRequirement {
    /// `RERUN_REQUIRED`
    RerunRequired,
}
impl ProjectPhase62VerificationRequirement {
    pub const ALL: &'static [Self] = &[Self::RerunRequired];
    pub fn value(self) -> &'static str {
        match self {
            Self::RerunRequired => "rerun_required",
        }
    }
}
impl PartialOrd for ProjectPhase62VerificationRequirement {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectPhase62VerificationRequirement {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_phase62_verification.py:690`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectPhase62CombinedReverseUseEntry {
    pub output: Arc<ProjectIROutputValueOccurrence>,
    pub uses: Vec<ProjectPhase62CombinedUse>,
}
impl ProjectPhase62CombinedReverseUseEntry {
    /// py: line 694
    pub fn __post_init__(&self) {
        if self
            .uses
            .iter()
            .any(|use_| !Arc::ptr_eq(use_.output(), &self.output))
        {
            panic!("ValueError: Combined reverse-use entry requires exact direct uses.");
        }
    }
}

/// py: `_project/project_phase62_verification.py:711`
#[derive(Clone)]
pub struct ProjectPhase62FactLocalityEntry {
    pub fact: Arc<ProjectAggregateFactOccurrence>,
    pub identity: Arc<ProjectAggregateFactIdentity>,
    pub localities: Vec<ProjectAggregateFactLocality>,
}
impl ProjectPhase62FactLocalityEntry {
    /// py: line 716
    pub fn __post_init__(&self) {
        if self.identity != self.fact.identity
            || self.localities.is_empty()
            || self
                .localities
                .iter()
                .any(|locality| !Arc::ptr_eq(&locality.fact, &self.fact))
        {
            panic!("ValueError: Fact-locality entry requires exact canonical localities.");
        }
    }
}

/// py: `_project/project_phase62_verification.py:729` (its `__post_init__` only checks types).
#[derive(Clone)]
pub struct ProjectPhase62MultiFactAlignmentIndex {
    pub alignments: Vec<Arc<ProjectMultiFactAlignment>>,
}

/// py: `_project/project_phase62_verification.py:739`
pub fn _derive_reverse_uses(
    root: &Arc<ProjectMultiFactAnalysis>,
) -> Vec<Arc<ProjectPhase62CombinedReverseUseEntry>> {
    let uses = _combined_uses(root);
    _combined_outputs(root)
        .into_iter()
        .map(|output| {
            let entry = ProjectPhase62CombinedReverseUseEntry {
                uses: uses
                    .iter()
                    .filter(|use_| Arc::ptr_eq(use_.output(), &output))
                    .cloned()
                    .collect(),
                output,
            };
            entry.__post_init__();
            Arc::new(entry)
        })
        .collect()
}

/// py: `_project/project_phase62_verification.py:752`
pub fn _derive_fact_locality_index(
    root: &Arc<ProjectMultiFactAnalysis>,
) -> Vec<Arc<ProjectPhase62FactLocalityEntry>> {
    root.facts
        .iter()
        .enumerate()
        .map(|(position, fact)| {
            let entry = ProjectPhase62FactLocalityEntry {
                fact: fact.clone(),
                identity: fact.identity.clone(),
                localities: vec![root.home_localities[position].clone()],
            };
            entry.__post_init__();
            Arc::new(entry)
        })
        .collect()
}

/// py: `_project/project_phase62_verification.py:765`
pub fn _derive_alignment_index(
    root: &Arc<ProjectMultiFactAnalysis>,
) -> Arc<ProjectPhase62MultiFactAlignmentIndex> {
    Arc::new(ProjectPhase62MultiFactAlignmentIndex {
        alignments: root.home_alignments.clone(),
    })
}

/// py: `_project/project_phase62_verification.py:772`
#[derive(Clone)]
pub struct ProjectPhase62AnalysisBundle {
    pub verification: Arc<ProjectPhase62VerificationResult>,
    pub combined_reverse_uses: Vec<Arc<ProjectPhase62CombinedReverseUseEntry>>,
    pub combined_topological_order: Vec<Arc<ProjectIRPlanNodeOccurrence>>,
    pub fact_localities: Vec<Arc<ProjectPhase62FactLocalityEntry>>,
    pub multifact_alignments: Arc<ProjectPhase62MultiFactAlignmentIndex>,
}
impl ProjectPhase62AnalysisBundle {
    /// py: line 779
    pub fn __post_init__(&self) {
        if !self.verification.verified() || !self.verification.issues.is_empty() {
            panic!("ValueError: Phase-62 analyses require one VERIFIED result.");
        }
        let root = &self.verification.root;
        let expected_topological = _combined_topological_order(root);
        let expected_alignment = _derive_alignment_index(root);
        let valid = _same_reverse_uses(&self.combined_reverse_uses, &_derive_reverse_uses(root))
            && expected_topological
                .as_ref()
                .is_some_and(|order| _same_objects(&self.combined_topological_order, order))
            && _same_fact_localities(&self.fact_localities, &_derive_fact_locality_index(root))
            && _same_objects(
                &self.multifact_alignments.alignments,
                &expected_alignment.alignments,
            );
        if !valid {
            panic!("ValueError: Phase-62 bundle must retain fresh canonical products.");
        }
    }
    /// py: line 808
    pub fn root(&self) -> Arc<ProjectMultiFactAnalysis> {
        self.verification.root.clone()
    }
}

/// py: `_project/project_phase62_verification.py:812`
pub fn _same_reverse_uses(
    actual: &[Arc<ProjectPhase62CombinedReverseUseEntry>],
    expected: &[Arc<ProjectPhase62CombinedReverseUseEntry>],
) -> bool {
    actual.len() == expected.len()
        && actual.iter().zip(expected).all(|(item, retained)| {
            Arc::ptr_eq(&item.output, &retained.output)
                && item.uses.len() == retained.uses.len()
                && item.uses.iter().zip(&retained.uses).all(|(a, b)| a.is(b))
        })
}

/// py: `_project/project_phase62_verification.py:826`
pub fn _same_fact_localities(
    actual: &[Arc<ProjectPhase62FactLocalityEntry>],
    expected: &[Arc<ProjectPhase62FactLocalityEntry>],
) -> bool {
    actual.len() == expected.len()
        && actual.iter().zip(expected).all(|(item, retained)| {
            Arc::ptr_eq(&item.fact, &retained.fact)
                && item.identity == retained.identity
                && _same_objects(&item.localities, &retained.localities)
        })
}

/// py: `_project/project_phase62_verification.py:841`
///
/// Rederive all four detachable analyses from the verified current root.
pub fn build_project_phase62_analysis_bundle(
    verification: &Arc<ProjectPhase62VerificationResult>,
) -> Arc<ProjectPhase62AnalysisBundle> {
    if !verification.verified() {
        panic!("ValueError: Only VERIFIED Phase-62 roots may produce analyses.");
    }
    let root = &verification.root;
    let Some(topological) = _combined_topological_order(root) else {
        panic!("ValueError: Verified combined actual-use graph must remain acyclic.");
    };
    let bundle = ProjectPhase62AnalysisBundle {
        verification: verification.clone(),
        combined_reverse_uses: _derive_reverse_uses(root),
        combined_topological_order: topological,
        fact_localities: _derive_fact_locality_index(root),
        multifact_alignments: _derive_alignment_index(root),
    };
    bundle.__post_init__();
    Arc::new(bundle)
}

/// py: `_project/project_phase62_verification.py:864`
pub fn _analysis_dependencies(kind: ProjectPhase62AnalysisKind) -> Vec<ProjectPhase62ChangeDomain> {
    use ProjectPhase62AnalysisKind as A;
    use ProjectPhase62ChangeDomain as D;
    match kind {
        A::CombinedReverseUseIndex | A::CombinedTopologicalOrder => {
            vec![D::BaseTopology, D::JoinTopology]
        }
        A::FactLocalityIndex => vec![
            D::BaseTopology,
            D::JoinTopology,
            D::RelationshipUseAuthority,
            D::JoinSemantics,
            D::JoinProperties,
            D::BaseSemantics,
            D::MultifactLocality,
        ],
        A::MultifactAlignmentIndex => vec![
            D::BaseTopology,
            D::JoinTopology,
            D::RelationshipUseAuthority,
            D::JoinSemantics,
            D::JoinProperties,
            D::BaseSemantics,
            D::MultifactLocality,
            D::MultifactAlignment,
        ],
    }
}

fn _invalidated(changed_domains: &[ProjectPhase62ChangeDomain]) -> Vec<ProjectPhase62AnalysisKind> {
    ProjectPhase62AnalysisKind::ALL
        .iter()
        .copied()
        .filter(|kind| {
            _analysis_dependencies(*kind)
                .iter()
                .any(|domain| changed_domains.contains(domain))
        })
        .collect()
}

/// py: `_project/project_phase62_verification.py:898`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectPhase62AnalysisInvalidation {
    pub changed_domains: Vec<ProjectPhase62ChangeDomain>,
    pub invalidated: Vec<ProjectPhase62AnalysisKind>,
    pub preserved: Vec<ProjectPhase62AnalysisKind>,
    pub verification: ProjectPhase62VerificationRequirement,
}
impl ProjectPhase62AnalysisInvalidation {
    /// py: line 907
    pub fn __post_init__(&self) {
        let position = |domain: &ProjectPhase62ChangeDomain| {
            ProjectPhase62ChangeDomain::ALL
                .iter()
                .position(|item| item == domain)
        };
        if self.changed_domains.is_empty()
            || self
                .changed_domains
                .windows(2)
                .any(|pair| position(&pair[0]) >= position(&pair[1]))
        {
            panic!("ValueError: Phase-62 change domains must be unique and canonical.");
        }
        let expected_invalidated = _invalidated(&self.changed_domains);
        let expected_preserved: Vec<_> = ProjectPhase62AnalysisKind::ALL
            .iter()
            .copied()
            .filter(|kind| !expected_invalidated.contains(kind))
            .collect();
        if self.invalidated != expected_invalidated || self.preserved != expected_preserved {
            panic!("ValueError: Phase-62 invalidation disagrees with dependencies.");
        }
    }
}

/// py: `_project/project_phase62_verification.py:941`
///
/// Derive conservative preservation without ever preserving verification.
pub fn assess_project_phase62_analysis_invalidation(
    changed_domains: &[ProjectPhase62ChangeDomain],
) -> Arc<ProjectPhase62AnalysisInvalidation> {
    let invalidated = _invalidated(changed_domains);
    let value = ProjectPhase62AnalysisInvalidation {
        changed_domains: changed_domains.to_vec(),
        preserved: ProjectPhase62AnalysisKind::ALL
            .iter()
            .copied()
            .filter(|kind| !invalidated.contains(kind))
            .collect(),
        invalidated,
        verification: ProjectPhase62VerificationRequirement::RerunRequired,
    };
    value.__post_init__();
    Arc::new(value)
}
