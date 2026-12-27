//! Mirror of `pietto._project.project_completion` (`src/pietto/_project/project_completion.py`, 1436 lines; Pietto 191f0eed).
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

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use pietto_ast::ast_nodes::{Ast, BlockRelationDef, CaptureClause, Definition, Id};
use pietto_diag::errors::Diagnostic;

use crate::_project::model::{ProjectRelationRowSchemaReason, ProjectRelationRowSchemaStatus};
use crate::_project::module_attribution::ProjectModuleAttributionFactSet;
use crate::_project::module_carrier::ProjectCompilationMode;
use crate::_project::module_catalog::{ProjectDeclarationOccurrence, RelationReadExpression};
use crate::_project::module_relation_resolution::{
    ProjectModuleSetOperandReference, ProjectResolvedExpressionBlockRead,
    ProjectResolvedModuleRelationReference, ProjectResolvedSetOperand,
};
use crate::_project::project_ir_composition::ProjectIRProjectPlan;
use crate::_project::project_ir_construction::{
    ProjectIRConcreteSingleRelationFragment, ProjectIRNonConcreteSingleRelationFragment,
    ProjectIRSingleRelationFragment,
};
use crate::_project::project_ir_properties::ProjectIRRelationRowOutput;
use crate::_project::project_ir_relational_properties::{
    ProjectIROutputRelationalProperties, ProjectIRRelationalRowOutput,
};
use crate::_project::project_join_conditions::_diagnostic;
use crate::_project::project_joined_row_semantics::{
    ProjectJoinedRowSemanticsResult, build_project_joined_row_semantics,
};
use crate::_project::project_multifact::_same_arcs;
use crate::_project::project_once::ProjectReads;
use crate::_project::project_phase62_verification::ProjectPhase62VerificationResult;
use crate::_project::project_query_block::{
    ProjectQueryBlockConstructionResult, build_project_query_block_from_join_region,
};
use crate::_project::project_scalar_bindings::build_project_joined_scalar_binding_environment;
use crate::_project::project_scalar_namespaces::build_project_joined_let_namespaces;
use crate::_project::project_scalar_references::{
    ProjectScalarEnvironment, build_project_scalar_environment,
};
use crate::_project::relation_captures::outer_row_bindings;
use crate::py::{
    BlockRelationDefOrLetRelationDef as Block, DefinitionOrValuesRelationDefEtcab6652 as OccDef,
    FromClauseOrJoinClause, ProjectCompletionDependencyOrProjectExpressionBlockUse as ScheduleEdge,
    ProjectResolvedModuleRelationReferenceOrProjectRelationBindingOccurrenceEtc16094c as Evidence,
};

type Occurrence = Arc<ProjectDeclarationOccurrence>;

/// Python `id(owner)`.
fn _id(owner: &Occurrence) -> *const ProjectDeclarationOccurrence {
    Arc::as_ptr(owner)
}

/// Python `type(definition) in {TableDef, QueryDef} and definition.join_clauses`.
fn _joined_definition(ast: &Ast, owner: &ProjectDeclarationOccurrence) -> Option<bool> {
    match &owner.definition {
        OccDef::Definition(Definition::TableDef(id)) => Some(!ast.get(*id).join_clauses.is_empty()),
        OccDef::Definition(Definition::QueryDef(id)) => Some(!ast.get(*id).join_clauses.is_empty()),
        _ => None,
    }
}

/// py: `_project/project_completion.py:82` (`eq=False`: identity)
///
/// One exact retained relation-resolution or JOIN-binding dependency use.
pub struct ProjectCompletionDependency {
    pub consumer: Occurrence,
    pub target: Occurrence,
    pub dependency_ordinal: i64,
    pub evidence: Evidence,
}
impl PartialEq for ProjectCompletionDependency {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectCompletionDependency {}
impl std::hash::Hash for ProjectCompletionDependency {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectCompletionDependency {
    /// Construct and check (`__post_init__`).
    pub fn new(
        consumer: Occurrence,
        target: Occurrence,
        dependency_ordinal: i64,
        evidence: Evidence,
    ) -> Arc<Self> {
        let value = Self {
            consumer,
            target,
            dependency_ordinal,
            evidence,
        };
        value.__post_init__();
        Arc::new(value)
    }
    /// py: line 102
    pub fn __post_init__(&self) {
        if self.dependency_ordinal < 0 {
            panic!("TypeError: Completion dependency requires exact owners and ordinal.");
        }
        match &self.evidence {
            Evidence::ProjectResolvedModuleRelationReference(evidence) => {
                if self.dependency_ordinal != 0
                    || !Arc::ptr_eq(&evidence.reference.owner, &self.consumer)
                    || !Arc::ptr_eq(&evidence.target_symbol.target_occurrence, &self.target)
                {
                    panic!("ValueError: Resolved completion dependency lost exact endpoints.");
                }
            }
            Evidence::ProjectResolvedSetOperand(evidence) => {
                let reference = &evidence.reference;
                if !Arc::ptr_eq(&reference.owner, &self.consumer)
                    || reference.operand_ordinal != self.dependency_ordinal
                    || !evidence
                        .target_symbol()
                        .is_some_and(|target| Arc::ptr_eq(&target.target_occurrence, &self.target))
                {
                    panic!("ValueError: Set dependency requires the exact operand use and target.");
                }
            }
            Evidence::ProjectRelationBindingOccurrence(evidence) => {
                if !Arc::ptr_eq(&evidence.owner, &self.consumer)
                    || evidence.identity.binding_position != self.dependency_ordinal
                    || !evidence
                        .target
                        .as_ref()
                        .is_some_and(|target| Arc::ptr_eq(&target.target_occurrence, &self.target))
                {
                    panic!("ValueError: JOIN completion dependency lost exact endpoints.");
                }
            }
        }
    }
    /// Python `self.evidence is other`.
    pub fn evidence_is(&self, other: &Evidence) -> bool {
        match (&self.evidence, other) {
            (
                Evidence::ProjectResolvedModuleRelationReference(a),
                Evidence::ProjectResolvedModuleRelationReference(b),
            ) => Arc::ptr_eq(a, b),
            (Evidence::ProjectResolvedSetOperand(a), Evidence::ProjectResolvedSetOperand(b)) => {
                Arc::ptr_eq(a, b)
            }
            (
                Evidence::ProjectRelationBindingOccurrence(a),
                Evidence::ProjectRelationBindingOccurrence(b),
            ) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }
}

/// py: `_project/project_completion.py:143` (`eq=False`: identity)
///
/// One resolved expression-to-block edge (ExpressionBlockUseV1, completion). The consumer
/// reads the whole target block from one expression occurrence; the edge orders producer
/// before consumer and propagates failure, but it is never a relation input and never
/// shares an input ordinal.
#[derive(Debug)]
pub struct ProjectExpressionBlockUse {
    pub consumer: Occurrence,
    pub target: Occurrence,
    pub ordinal: i64,
    pub evidence: Arc<ProjectResolvedExpressionBlockRead>,
}
impl PartialEq for ProjectExpressionBlockUse {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectExpressionBlockUse {}
impl std::hash::Hash for ProjectExpressionBlockUse {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectExpressionBlockUse {
    /// py: line 166
    pub fn __post_init__(&self) {
        let evidence = &self.evidence;
        if !Arc::ptr_eq(&evidence.read.owner, &self.consumer)
            || evidence.read.ordinal != self.ordinal
            || !evidence
                .target_symbol
                .as_ref()
                .is_some_and(|symbol| Arc::ptr_eq(&symbol.target_occurrence, &self.target))
        {
            panic!("ValueError: Expression block use lost its exact endpoints.");
        }
    }
    /// py: line 185
    pub fn expression(&self) -> RelationReadExpression {
        self.evidence.read.expression
    }
}

/// py: `_project/project_completion.py:190` (`eq=False`: identity)
///
/// CaptureV1 (completion): one capture line binds one outer row input. `inner` is the let
/// written with the line and `outer` its declaration body; `dependency` is that body's FROM
/// or JOIN dependency whose binding the line names. The edge carries the outer current row
/// into the inner block: it never orders blocks, is never a relation input and shares no
/// ordinal.
pub struct ProjectCaptureUse {
    pub inner: Occurrence,
    pub outer: Occurrence,
    pub ordinal: i64,
    pub dependency: Arc<ProjectCompletionDependency>,
}
impl PartialEq for ProjectCaptureUse {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectCaptureUse {}
impl std::hash::Hash for ProjectCaptureUse {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectCaptureUse {
    /// py: line 207
    pub fn __post_init__(&self, ast: &Ast) {
        let (inner, outer) = (&self.inner, &self.outer);
        let (Some(Block::LetRelationDef(let_)), Some(Block::BlockRelationDef(block))) =
            (&inner.authored_block, &outer.authored_block)
        else {
            panic!("ValueError: Capture use lost its exact let, line or outer input.");
        };
        let captures = &ast.get(*let_).captures;
        let valid = inner.let_position.is_some_and(|position| {
            ast.get(*block).let_relations.get(position as usize) == Some(let_)
        }) && outer.let_position.is_none()
            && inner.identity.module_path == outer.identity.module_path
            && inner.declaration_position == outer.declaration_position
            && (0..captures.len() as i64).contains(&self.ordinal)
            && Arc::ptr_eq(&self.dependency.consumer, outer)
            && _binding_position(ast, *block, &ast.get(captures[self.ordinal as usize]).name)
                == Some(self.dependency.dependency_ordinal);
        if !valid {
            panic!("ValueError: Capture use lost its exact let, line or outer input.");
        }
    }
    /// py: line 233
    pub fn clause(&self, ast: &Ast) -> Id<CaptureClause> {
        match &self.inner.authored_block {
            Some(Block::LetRelationDef(let_)) => ast.get(*let_).captures[self.ordinal as usize],
            _ => panic!("AttributeError: capture use requires its let"),
        }
    }
}

/// `dict(outer_row_bindings(block)).get(name)`: the last binding of that name wins.
fn _binding_position(ast: &Ast, block: Id<BlockRelationDef>, name: &str) -> Option<i64> {
    outer_row_bindings(ast, block)
        .into_iter()
        .rev()
        .find(|(binding, _)| binding == name)
        .map(|(_, position)| position)
}

/// py: `_project/project_completion.py:238` (`eq=False`: identity)
///
/// One exact historically concrete relation-final output ledger entry.
pub struct ProjectExistingEffectiveOutput {
    pub owner: Occurrence,
    pub fragment: Arc<ProjectIRConcreteSingleRelationFragment>,
    pub output: Arc<ProjectIRRelationRowOutput>,
    pub properties: Arc<ProjectIROutputRelationalProperties>,
    pub dependencies: Vec<Arc<ProjectCompletionDependency>>,
}
impl PartialEq for ProjectExistingEffectiveOutput {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectExistingEffectiveOutput {}
impl std::hash::Hash for ProjectExistingEffectiveOutput {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectExistingEffectiveOutput {
    /// py: line 255
    pub fn __post_init__(&self) {
        if !Arc::ptr_eq(&self.fragment.semantic_facts().owner, &self.owner)
            || !Arc::ptr_eq(&self.output, &self.fragment.root_relation_output)
            || !self.properties.output.is(
                &ProjectIRRelationalRowOutput::ProjectIRRelationRowOutput(self.output.clone()),
            )
        {
            panic!("ValueError: Existing effective output requires exact retained roots.");
        }
        if self
            .dependencies
            .iter()
            .any(|item| !Arc::ptr_eq(&item.consumer, &self.owner))
        {
            panic!("TypeError: Existing output dependencies must be exact occurrences.");
        }
    }
}

/// py: `_project/project_completion.py:274`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectEffectiveOutputTerminalReason {
    /// `DEPENDENCY_CYCLE`
    DependencyCycle,
    /// `UPSTREAM_DEPENDENCY_CYCLE`
    UpstreamDependencyCycle,
    /// `JOINED_TAIL_PENDING`
    JoinedTailPending,
    /// `UPSTREAM_EFFECTIVE_OUTPUT_PENDING`
    UpstreamEffectiveOutputPending,
    /// `JOINED_COMPLETION_NON_CONCRETE`
    JoinedCompletionNonConcrete,
    /// `HISTORICAL_NON_CONCRETE`
    HistoricalNonConcrete,
    /// `EFFECTIVE_UPSTREAM_JOIN_UNSUPPORTED`
    EffectiveUpstreamJoinUnsupported,
}
impl ProjectEffectiveOutputTerminalReason {
    pub const ALL: &'static [Self] = &[
        Self::DependencyCycle,
        Self::UpstreamDependencyCycle,
        Self::JoinedTailPending,
        Self::UpstreamEffectiveOutputPending,
        Self::JoinedCompletionNonConcrete,
        Self::HistoricalNonConcrete,
        Self::EffectiveUpstreamJoinUnsupported,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::DependencyCycle => "dependency_cycle",
            Self::UpstreamDependencyCycle => "upstream_dependency_cycle",
            Self::JoinedTailPending => "joined_tail_pending",
            Self::UpstreamEffectiveOutputPending => "upstream_effective_output_pending",
            Self::JoinedCompletionNonConcrete => "joined_completion_non_concrete",
            Self::HistoricalNonConcrete => "historical_non_concrete",
            Self::EffectiveUpstreamJoinUnsupported => "effective_upstream_join_unsupported",
        }
    }
}
impl PartialOrd for ProjectEffectiveOutputTerminalReason {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectEffectiveOutputTerminalReason {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_completion.py:286`
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectJoinedCompletionReadiness {
    ProjectNonConcreteQueryBlock(
        std::sync::Arc<crate::_project::project_query_block::ProjectNonConcreteQueryBlock>,
    ),
    ProjectJoinedRowSemanticsResult(
        crate::_project::project_joined_row_semantics::ProjectJoinedRowSemanticsResult,
    ),
}

/// py: `_project/project_completion.py:291`
pub fn _joined_completion_owner(readiness: &ProjectJoinedCompletionReadiness) -> Occurrence {
    use crate::_project::project_scalar_namespaces::ProjectJoinedLetNamespaceResult as N;
    match readiness {
        ProjectJoinedCompletionReadiness::ProjectNonConcreteQueryBlock(block) => {
            block.owner_bridge.owner.clone()
        }
        ProjectJoinedCompletionReadiness::ProjectJoinedRowSemanticsResult(result) => match result {
            ProjectJoinedRowSemanticsResult::ProjectConcreteJoinedRowSemantics(item) => {
                item.namespaces.binding_environment.ledger.owner.clone()
            }
            ProjectJoinedRowSemanticsResult::ProjectNonConcreteJoinedRowSemantics(item) => {
                match &item.namespaces {
                    N::ProjectConcreteJoinedLetNamespaces(namespaces) => {
                        namespaces.binding_environment.ledger.owner.clone()
                    }
                    N::ProjectNonConcreteJoinedLetNamespaces(namespaces) => {
                        namespaces.binding_environment.ledger.owner.clone()
                    }
                }
            }
        },
    }
}

/// py: `_project/project_completion.py:304` (`eq=False`: identity)
///
/// One exact SCC, all internal uses, and a bounded real-edge witness.
pub struct ProjectCompletionCycle {
    pub members: Vec<Occurrence>,
    pub dependencies: Vec<Arc<ProjectCompletionDependency>>,
    pub witness: Vec<Arc<ProjectCompletionDependency>>,
    pub diagnostics: Vec<Arc<Diagnostic>>,
}
impl PartialEq for ProjectCompletionCycle {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectCompletionCycle {}
impl std::hash::Hash for ProjectCompletionCycle {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

type Dependency = Arc<ProjectCompletionDependency>;

/// One cyclic component: `(canonical members, internal uses, witness)`.
pub type ProjectCompletionComponent = (Vec<Occurrence>, Vec<Dependency>, Vec<Dependency>);

/// py: `_project/project_completion.py:313`
///
/// Iterative Kosaraju on the exact unscheduled relation-use graph.
pub fn _cycle_components(
    owners: &[Occurrence],
    dependencies: &[Dependency],
    schedule: &[Occurrence],
) -> Vec<ProjectCompletionComponent> {
    type Key = *const ProjectDeclarationOccurrence;
    let scheduled: HashSet<Key> = schedule.iter().map(_id).collect();
    let remaining: HashSet<Key> = owners
        .iter()
        .map(_id)
        .filter(|key| !scheduled.contains(key))
        .collect();
    let mut adjacency: HashMap<Key, Vec<&Dependency>> =
        remaining.iter().map(|key| (*key, Vec::new())).collect();
    let mut reverse: HashMap<Key, Vec<Key>> =
        remaining.iter().map(|key| (*key, Vec::new())).collect();
    for edge in dependencies {
        let (source, target) = (_id(&edge.consumer), _id(&edge.target));
        if remaining.contains(&source) && remaining.contains(&target) {
            adjacency.get_mut(&source).expect("remaining").push(edge);
            reverse.get_mut(&target).expect("remaining").push(source);
        }
    }
    let mut seen: HashSet<Key> = HashSet::new();
    let mut finished = Vec::new();
    for owner in owners {
        let root = _id(owner);
        if !remaining.contains(&root) || seen.contains(&root) {
            continue;
        }
        seen.insert(root);
        let mut stack = vec![(root, 0usize)];
        while let Some((node, position)) = stack.last().copied() {
            if position == adjacency[&node].len() {
                finished.push(node);
                stack.pop();
                continue;
            }
            *stack.last_mut().expect("non-empty") = (node, position + 1);
            let target = _id(&adjacency[&node][position].target);
            if seen.insert(target) {
                stack.push((target, 0));
            }
        }
    }
    let mut assigned: HashSet<Key> = HashSet::new();
    let mut components = Vec::new();
    for root in finished.iter().rev() {
        if assigned.contains(root) {
            continue;
        }
        let mut members: HashSet<Key> = HashSet::new();
        let mut pending = vec![*root];
        assigned.insert(*root);
        while let Some(node) = pending.pop() {
            members.insert(node);
            for source in &reverse[&node] {
                if assigned.insert(*source) {
                    pending.push(*source);
                }
            }
        }
        let internal: Vec<Dependency> = dependencies
            .iter()
            .filter(|edge| {
                members.contains(&_id(&edge.consumer)) && members.contains(&_id(&edge.target))
            })
            .cloned()
            .collect();
        if members.len() == 1 && internal.is_empty() {
            continue;
        }
        let mut canonical: Vec<Occurrence> = owners
            .iter()
            .filter(|owner| members.contains(&_id(owner)))
            .cloned()
            .collect();
        canonical.sort_by_key(|owner| owner.source_order());
        // The witness starts with the first internal edge of the member written first. BFS
        // finds one return path, without enumerating all simple cycles.
        let first = internal
            .iter()
            .find(|edge| Arc::ptr_eq(&edge.consumer, &canonical[0]))
            .expect("StopIteration")
            .clone();
        let (start, target) = (_id(&first.consumer), _id(&first.target));
        let mut parents: HashMap<Key, Option<&Dependency>> = HashMap::from([(target, None)]);
        let mut queue = VecDeque::from([target]);
        while !parents.contains_key(&start) {
            let node = queue
                .pop_front()
                .expect("IndexError: pop from an empty deque");
            for edge in &adjacency[&node] {
                let child = _id(&edge.target);
                if members.contains(&child) && !parents.contains_key(&child) {
                    parents.insert(child, Some(*edge));
                    queue.push_back(child);
                }
            }
        }
        let mut suffix = Vec::new();
        let mut node = start;
        while node != target {
            let Some(edge) = parents[&node] else {
                panic!("AssertionError: Cycle witness lost its return path.");
            };
            suffix.push(edge.clone());
            node = _id(&edge.consumer);
        }
        let mut witness = vec![first];
        witness.extend(suffix.into_iter().rev());
        components.push((canonical, internal, witness));
    }
    let order: HashMap<Key, usize> = owners
        .iter()
        .enumerate()
        .map(|(position, owner)| (_id(owner), position))
        .collect();
    components.sort_by_key(|item| order[&_id(&item.0[0])]);
    components
}

/// py: `_project/project_completion.py:411`
pub fn _cycle_diagnostics(
    ast: &Ast,
    verification: &Arc<ProjectPhase62VerificationResult>,
    members: &[Occurrence],
    witness: &[Dependency],
) -> Vec<Arc<Diagnostic>> {
    let semantic = &verification.root.join_regions.uses.semantic_result;
    let Some(resolutions) = &semantic.module_relation_resolutions else {
        panic!("ValueError: Completion cycle requires retained relation resolution.");
    };
    let member_ids: HashSet<_> = members.iter().map(_id).collect();
    let existing: Vec<_> = resolutions
        .issues
        .iter()
        .filter(|issue| {
            !issue.relation_cycle.is_empty()
                && issue
                    .relation_cycle
                    .iter()
                    .all(|owner| member_ids.contains(&_id(owner)))
        })
        .filter_map(|issue| issue.diagnostic.clone())
        .filter(|diagnostic| diagnostic.code == "PIE-S2302")
        .collect();
    if !existing.is_empty() {
        return existing;
    }
    let closing = &witness.last().expect("a witness has an edge").evidence;
    let span = match closing {
        Evidence::ProjectResolvedModuleRelationReference(item) => {
            &ast.get(item.reference.from_clause).span
        }
        Evidence::ProjectRelationBindingOccurrence(item) => match item.site {
            FromClauseOrJoinClause::FromClause(id) => &ast.get(id).span,
            FromClauseOrJoinClause::JoinClause(id) => &ast.get(id).span,
        },
        Evidence::ProjectResolvedSetOperand(item) => &ast.get(item.site()).span,
    };
    let cross_module = members
        .iter()
        .map(|owner| &owner.identity.module_path)
        .collect::<HashSet<_>>()
        .len()
        > 1;
    let names: Vec<pyvalue::PyStr> = witness
        .iter()
        .map(|edge| {
            let identity = &edge.consumer.identity;
            if cross_module {
                pyvalue::pycat!(identity.module_path, ":", identity.declared_name)
            } else {
                pyvalue::PyStr::from(&identity.declared_name)
            }
        })
        .collect();
    let mut path = names.clone();
    path.push(names[0].clone());
    vec![_diagnostic(
        span,
        pyvalue::pycat!(
            "Relation cycle detected: ",
            pyvalue::PyStr::join(" -> ", &path)
        ),
        "PIE-S2302",
    )]
}

fn _fragment_owners(plan: &ProjectIRProjectPlan) -> Vec<Occurrence> {
    plan.fragments
        .iter()
        .map(|fragment| fragment.semantic_facts().owner.clone())
        .collect()
}

/// py: `_project/project_completion.py:461` (`eq=False`: identity)
///
/// Derived relation topology; reporting blocked owners is not evaluation.
pub struct ProjectCompletionTopology {
    pub verification: Arc<ProjectPhase62VerificationResult>,
    pub owners: Vec<Occurrence>,
    pub set_operands: Vec<Arc<ProjectResolvedSetOperand>>,
    pub dependencies: Vec<Dependency>,
    pub expression_uses: Vec<Arc<ProjectExpressionBlockUse>>,
    pub capture_uses: Vec<Arc<ProjectCaptureUse>>,
    pub schedule: Vec<Occurrence>,
    pub cycles: Vec<Arc<ProjectCompletionCycle>>,
    pub blocked_owners: Vec<Occurrence>,
}
impl PartialEq for ProjectCompletionTopology {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectCompletionTopology {}
impl std::hash::Hash for ProjectCompletionTopology {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectCompletionTopology {
    /// py: line 474 (`__post_init__` derives every field from `verification`).
    pub fn new(ast: &Ast, verification: Arc<ProjectPhase62VerificationResult>) -> Self {
        if !verification.verified() {
            panic!("ValueError: Completion topology requires exact VERIFIED roots.");
        }
        let owners = _fragment_owners(&verification.root.evaluation.project_plan);
        let set_operands = _set_operand_resolutions(ast, &verification);
        let dependencies = _dependencies(ast, &verification, &set_operands);
        let expression_uses = _expression_uses(&verification);
        let capture_uses = _capture_uses(ast, &owners, &dependencies);
        let schedule = _schedule(&owners, &dependencies, &expression_uses);
        let cycles = _cycle_components(&owners, &dependencies, &schedule)
            .into_iter()
            .map(|(members, internal, witness)| {
                Arc::new(ProjectCompletionCycle {
                    diagnostics: _cycle_diagnostics(ast, &verification, &members, &witness),
                    members,
                    dependencies: internal,
                    witness,
                })
            })
            .collect();
        let scheduled: HashSet<_> = schedule.iter().map(_id).collect();
        let blocked_owners = owners
            .iter()
            .filter(|owner| !scheduled.contains(&_id(owner)))
            .cloned()
            .collect();
        Self {
            verification,
            owners,
            set_operands,
            dependencies,
            expression_uses,
            capture_uses,
            schedule,
            cycles,
            blocked_owners,
        }
    }
    /// py: line 515
    ///
    /// Read-only integrity check against retained dependency authority.
    pub fn validate(&self, ast: &Ast) {
        if !self.verification.verified() {
            panic!("ValueError: Completion topology requires exact VERIFIED roots.");
        }
        let expected_owners = _fragment_owners(&self.verification.root.evaluation.project_plan);
        let expected_operands = _set_operand_resolutions(ast, &self.verification);
        if self.set_operands.len() != expected_operands.len()
            || self
                .set_operands
                .iter()
                .zip(&expected_operands)
                .any(|(actual, expected)| {
                    !Arc::ptr_eq(&actual.environment, &expected.environment)
                        || !Arc::ptr_eq(&actual.reference.owner, &expected.reference.owner)
                        || actual.reference.operand != expected.reference.operand
                        || actual.reference.operand_ordinal != expected.reference.operand_ordinal
                        || !_same_objects(&actual.candidates, &expected.candidates)
                        || !_same_objects(&actual.blockers, &expected.blockers)
                })
        {
            panic!("ValueError: Completion set operands lost exact resolution authority.");
        }
        let expected_dependencies = _dependencies(ast, &self.verification, &self.set_operands);
        if !_same_objects(&self.owners, &expected_owners)
            || self.dependencies.len() != expected_dependencies.len()
            || self
                .dependencies
                .iter()
                .zip(&expected_dependencies)
                .any(|(edge, expected)| {
                    !Arc::ptr_eq(&edge.consumer, &expected.consumer)
                        || !Arc::ptr_eq(&edge.target, &expected.target)
                        || edge.dependency_ordinal != expected.dependency_ordinal
                        || !edge.evidence_is(&expected.evidence)
                })
        {
            panic!("ValueError: Completion topology lost exact owner/use authority.");
        }
        let expected_uses = _expression_uses(&self.verification);
        if self.expression_uses.len() != expected_uses.len()
            || self
                .expression_uses
                .iter()
                .zip(&expected_uses)
                .any(|(edge, expected)| {
                    !Arc::ptr_eq(&edge.consumer, &expected.consumer)
                        || !Arc::ptr_eq(&edge.target, &expected.target)
                        || edge.ordinal != expected.ordinal
                        || !Arc::ptr_eq(&edge.evidence, &expected.evidence)
                })
        {
            panic!("ValueError: Completion topology lost an exact expression block use.");
        }
        let expected_captures = _capture_uses(ast, &self.owners, &self.dependencies);
        if self.capture_uses.len() != expected_captures.len()
            || self
                .capture_uses
                .iter()
                .zip(&expected_captures)
                .any(|(edge, expected)| {
                    !Arc::ptr_eq(&edge.inner, &expected.inner)
                        || !Arc::ptr_eq(&edge.outer, &expected.outer)
                        || edge.ordinal != expected.ordinal
                        || !Arc::ptr_eq(&edge.dependency, &expected.dependency)
                })
        {
            panic!("ValueError: Completion topology lost an exact capture use.");
        }
        let expected_schedule = _schedule(&self.owners, &self.dependencies, &self.expression_uses);
        let scheduled: HashSet<_> = expected_schedule.iter().map(_id).collect();
        let expected_blocked: Vec<_> = self
            .owners
            .iter()
            .filter(|owner| !scheduled.contains(&_id(owner)))
            .cloned()
            .collect();
        if !_same_objects(&self.schedule, &expected_schedule)
            || !_same_objects(&self.blocked_owners, &expected_blocked)
        {
            panic!("ValueError: Completion topology lost its exact acyclic schedule.");
        }
        let components = _cycle_components(&self.owners, &self.dependencies, &self.schedule);
        if self.cycles.len() != components.len() {
            panic!("ValueError: Completion topology lost a cyclic component.");
        }
        let retained_diagnostics = &self
            .verification
            .root
            .join_regions
            .uses
            .semantic_result
            .diagnostics;
        for (cycle, (members, internal, witness)) in self.cycles.iter().zip(&components) {
            if !(_same_objects(&cycle.members, members)
                && _same_objects(&cycle.dependencies, internal)
                && _same_objects(&cycle.witness, witness))
            {
                panic!("ValueError: Completion cycle lost canonical member/use evidence.");
            }
            let expected = _cycle_diagnostics(ast, &self.verification, members, witness);
            if cycle.diagnostics != expected
                || cycle
                    .diagnostics
                    .iter()
                    .zip(&expected)
                    .filter(|(_, retained)| {
                        retained_diagnostics
                            .iter()
                            .any(|item| Arc::ptr_eq(retained, item))
                    })
                    .any(|(actual, retained)| !Arc::ptr_eq(actual, retained))
            {
                panic!("ValueError: Completion cycle lost its precise diagnostics.");
            }
        }
    }
    /// py: line 628
    pub fn causes(
        &self,
        owner: &Occurrence,
    ) -> (Vec<Arc<ProjectCompletionCycle>>, Vec<Dependency>) {
        if !self
            .blocked_owners
            .iter()
            .any(|retained| Arc::ptr_eq(owner, retained))
        {
            panic!("ValueError: Cycle blocker requires an exact blocked owner.");
        }
        let blocked: HashSet<_> = self.blocked_owners.iter().map(_id).collect();
        let mut outgoing: HashMap<*const ProjectDeclarationOccurrence, Vec<&Dependency>> =
            HashMap::new();
        for edge in &self.dependencies {
            if blocked.contains(&_id(&edge.target)) {
                outgoing.entry(_id(&edge.consumer)).or_default().push(edge);
            }
        }
        let mut reachable = HashSet::from([_id(owner)]);
        let mut queue = VecDeque::from([owner.clone()]);
        while let Some(current) = queue.pop_front() {
            for edge in outgoing.get(&_id(&current)).into_iter().flatten() {
                if reachable.insert(_id(&edge.target)) {
                    queue.push_back(edge.target.clone());
                }
            }
        }
        (
            self.cycles
                .iter()
                .filter(|cycle| reachable.contains(&_id(&cycle.members[0])))
                .cloned()
                .collect(),
            self.dependencies
                .iter()
                .filter(|edge| {
                    reachable.contains(&_id(&edge.consumer)) && blocked.contains(&_id(&edge.target))
                })
                .cloned()
                .collect(),
        )
    }
}

/// py: `_project/project_completion.py:660`
pub fn _same_objects<T: ?Sized>(actual: &[Arc<T>], expected: &[Arc<T>]) -> bool {
    _same_arcs(actual, expected)
}

/// py: `_project/project_completion.py:671` (`eq=False`: identity)
///
/// Non-recursive cause references for a cycle member or affected dependent.
pub struct ProjectCompletionCycleBlocker {
    pub topology: Arc<ProjectCompletionTopology>,
    pub owner: Occurrence,
    pub cycles: Vec<Arc<ProjectCompletionCycle>>,
    pub dependencies: Vec<Dependency>,
    pub is_cycle_member: bool,
}
impl PartialEq for ProjectCompletionCycleBlocker {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectCompletionCycleBlocker {}
impl std::hash::Hash for ProjectCompletionCycleBlocker {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
fn _is_member(owner: &Occurrence, cycles: &[Arc<ProjectCompletionCycle>]) -> bool {
    cycles.iter().any(|cycle| {
        cycle
            .members
            .iter()
            .any(|member| Arc::ptr_eq(owner, member))
    })
}
impl ProjectCompletionCycleBlocker {
    /// py: line 680 (`__post_init__` derives `cycles`, `dependencies`, `is_cycle_member`).
    pub fn new(topology: Arc<ProjectCompletionTopology>, owner: Occurrence) -> Self {
        let (cycles, dependencies) = topology.causes(&owner);
        Self {
            is_cycle_member: _is_member(&owner, &cycles),
            topology,
            owner,
            cycles,
            dependencies,
        }
    }
    /// py: line 692
    pub fn validate(&self) {
        let (cycles, dependencies) = self.topology.causes(&self.owner);
        if !_same_objects(&self.cycles, &cycles)
            || !_same_objects(&self.dependencies, &dependencies)
            || self.is_cycle_member != _is_member(&self.owner, &cycles)
        {
            panic!("ValueError: Cycle blocker lost complete canonical causes.");
        }
    }
}

/// py: `_project/project_completion.py:708` (`eq=False`: identity)
///
/// One exact non-concrete effective-output ledger entry with no output.
pub struct ProjectEffectiveOutputTerminal {
    pub owner: Occurrence,
    pub fragment: Arc<ProjectIRNonConcreteSingleRelationFragment>,
    pub reason: ProjectEffectiveOutputTerminalReason,
    pub dependencies: Vec<Dependency>,
    pub joined_completion: Option<ProjectJoinedCompletionReadiness>,
    pub resolution: Option<Arc<ProjectResolvedModuleRelationReference>>,
    pub pending_dependencies: Vec<Dependency>,
    pub pending_entries: Vec<Arc<ProjectEffectiveOutputTerminal>>,
    pub cycle_blocker: Option<Arc<ProjectCompletionCycleBlocker>>,
    pub output: (),
}
impl PartialEq for ProjectEffectiveOutputTerminal {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectEffectiveOutputTerminal {}
impl std::hash::Hash for ProjectEffectiveOutputTerminal {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectEffectiveOutputTerminal {
    /// A terminal with the Python defaults for every optional field.
    pub fn base(
        owner: Occurrence,
        fragment: Arc<ProjectIRNonConcreteSingleRelationFragment>,
        reason: ProjectEffectiveOutputTerminalReason,
        dependencies: Vec<Dependency>,
    ) -> Self {
        Self {
            owner,
            fragment,
            reason,
            dependencies,
            joined_completion: None,
            resolution: None,
            pending_dependencies: Vec::new(),
            pending_entries: Vec::new(),
            cycle_blocker: None,
            output: (),
        }
    }
    /// py: line 747
    pub fn __post_init__(&self, ast: &Ast) {
        use ProjectEffectiveOutputTerminalReason as R;
        if !Arc::ptr_eq(&self.fragment.semantic_facts().owner, &self.owner) {
            panic!("ValueError: Effective-output terminal requires exact owner roots.");
        }
        if self
            .dependencies
            .iter()
            .any(|item| !Arc::ptr_eq(&item.consumer, &self.owner))
        {
            panic!("TypeError: Terminal dependencies must be exact occurrences.");
        }
        if self.pending_dependencies.len() != self.pending_entries.len()
            || self
                .pending_entries
                .iter()
                .any(|entry| !_RECOVERABLE_PENDING_REASONS.contains(&entry.reason))
            || self
                .pending_dependencies
                .iter()
                .zip(&self.pending_entries)
                .any(|(dependency, entry)| {
                    !self
                        .dependencies
                        .iter()
                        .any(|item| Arc::ptr_eq(item, dependency))
                        || !Arc::ptr_eq(&entry.owner, &dependency.target)
                })
        {
            panic!("ValueError: Pending entries must retain exact dependency evidence.");
        }
        if matches!(self.reason, R::DependencyCycle | R::UpstreamDependencyCycle) {
            let Some(blocker) = self
                .cycle_blocker
                .as_ref()
                .filter(|blocker| Arc::ptr_eq(&blocker.owner, &self.owner))
            else {
                panic!("ValueError: Cycle terminal requires exact owner-local causes.");
            };
            blocker.validate();
            if (self.reason == R::DependencyCycle) != blocker.is_cycle_member
                || self.joined_completion.is_some()
                || self.resolution.is_some()
                || !self.pending_dependencies.is_empty()
                || !self.pending_entries.is_empty()
            {
                panic!("ValueError: Cycle terminal cannot invent evaluation or replay.");
            }
            return;
        }
        if self.cycle_blocker.is_some() {
            panic!("ValueError: Acyclic terminal cannot acquire cycle evidence.");
        }
        let owner_is = |readiness: &ProjectJoinedCompletionReadiness| {
            Arc::ptr_eq(&_joined_completion_owner(readiness), &self.owner)
        };
        match self.reason {
            R::JoinedTailPending => {
                let concrete = matches!(
                    &self.joined_completion,
                    Some(
                        ProjectJoinedCompletionReadiness::ProjectJoinedRowSemanticsResult(
                            ProjectJoinedRowSemanticsResult::ProjectConcreteJoinedRowSemantics(_)
                        )
                    )
                );
                if !concrete
                    || !self.joined_completion.as_ref().is_some_and(owner_is)
                    || self.resolution.is_some()
                    || !self.pending_dependencies.is_empty()
                {
                    panic!("ValueError: Joined-tail terminal requires exact readiness only.");
                }
            }
            R::JoinedCompletionNonConcrete => {
                let non_concrete = matches!(
                    &self.joined_completion,
                    Some(ProjectJoinedCompletionReadiness::ProjectNonConcreteQueryBlock(_))
                        | Some(ProjectJoinedCompletionReadiness::ProjectJoinedRowSemanticsResult(
                            ProjectJoinedRowSemanticsResult::ProjectNonConcreteJoinedRowSemantics(_)
                        ))
                );
                if !non_concrete
                    || self
                        .joined_completion
                        .as_ref()
                        .is_some_and(|readiness| !owner_is(readiness))
                    || self.resolution.is_some()
                    || !self.pending_dependencies.is_empty()
                {
                    panic!("ValueError: Joined completion terminal requires one blocker.");
                }
            }
            R::UpstreamEffectiveOutputPending => {
                let valid = self.resolution.as_ref().is_some_and(|resolution| {
                    self.fragment
                        .semantic_facts()
                        .resolution
                        .as_ref()
                        .is_some_and(|retained| Arc::ptr_eq(retained, resolution))
                        && self.pending_dependencies.len() == 1
                        && self.pending_dependencies[0].evidence_is(
                            &Evidence::ProjectResolvedModuleRelationReference(resolution.clone()),
                        )
                });
                if !valid || self.joined_completion.is_some() {
                    panic!("ValueError: Propagation terminal requires one exact upstream.");
                }
            }
            R::EffectiveUpstreamJoinUnsupported => {
                if _joined_definition(ast, &self.owner) != Some(true)
                    || self.pending_dependencies.is_empty()
                    || self.joined_completion.is_some()
                    || self.resolution.is_some()
                {
                    panic!("ValueError: Unsupported effective JOIN requires pending inputs.");
                }
            }
            _ => {
                if self.joined_completion.is_some()
                    || self.resolution.is_some()
                    || !self.pending_dependencies.is_empty()
                {
                    panic!("ValueError: Historical terminal cannot invent completion evidence.");
                }
            }
        }
    }
}

/// py: `_project/project_completion.py:869`
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectEffectiveOutputEntry {
    ProjectExistingEffectiveOutput(Arc<ProjectExistingEffectiveOutput>),
    ProjectEffectiveOutputTerminal(Arc<ProjectEffectiveOutputTerminal>),
}
/// py: `_project/project_completion.py:875` (`eq=False`: identity)
///
/// Snapshot-local exact owner schedule and canonical effective-output ledger.
pub struct ProjectCompletion {
    pub verification: Arc<ProjectPhase62VerificationResult>,
    pub plan: Arc<ProjectIRProjectPlan>,
    pub owners: Vec<Occurrence>,
    pub dependencies: Vec<Dependency>,
    pub schedule: Vec<Occurrence>,
    pub entries: Vec<ProjectEffectiveOutputEntry>,
    pub topology: Arc<ProjectCompletionTopology>,
    /// What the project's aggregates have asked of its relations.
    pub reads: Arc<Mutex<ProjectReads>>,
}
impl PartialEq for ProjectCompletion {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectCompletion {}
impl std::hash::Hash for ProjectCompletion {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectCompletion {
    /// What the project's aggregates have asked of its relations.
    pub fn reads(&self) -> MutexGuard<'_, ProjectReads> {
        self.reads.lock().unwrap_or_else(PoisonError::into_inner)
    }
    /// py: line 891
    ///
    /// Expression-to-block edges; scheduled with, never inside, dependencies.
    pub fn expression_uses(&self) -> Vec<Arc<ProjectExpressionBlockUse>> {
        self.topology.expression_uses.clone()
    }
    /// py: line 896
    ///
    /// Capture edges; outside the schedule, never relation inputs.
    pub fn capture_uses(&self) -> Vec<Arc<ProjectCaptureUse>> {
        self.topology.capture_uses.clone()
    }
    /// py: line 900
    pub fn __post_init__(&self, ast: &Ast) {
        if !self.verification.verified()
            || !Arc::ptr_eq(&self.verification.root.evaluation.project_plan, &self.plan)
        {
            panic!("ValueError: Completion requires exact VERIFIED Project-plan roots.");
        }
        if !_same_objects(&self.owners, &_fragment_owners(&self.plan)) {
            panic!("ValueError: Completion owners must retain canonical fragment order.");
        }
        let owner_ids: HashSet<_> = self.owners.iter().map(_id).collect();
        if owner_ids.len() != self.owners.len()
            || self.dependencies.iter().any(|item| {
                !owner_ids.contains(&_id(&item.consumer)) || !owner_ids.contains(&_id(&item.target))
            })
        {
            panic!("ValueError: Completion dependencies require exact inventory owners.");
        }
        let owned = |owner: &Occurrence| -> Vec<Dependency> {
            self.dependencies
                .iter()
                .filter(|dependency| Arc::ptr_eq(&dependency.consumer, owner))
                .cloned()
                .collect()
        };
        let expected_dependencies: Vec<_> = self.owners.iter().flat_map(owned).collect();
        if !_same_objects(&self.dependencies, &expected_dependencies)
            || self.owners.iter().any(|owner| {
                owned(owner)
                    .windows(2)
                    .any(|pair| pair[0].dependency_ordinal > pair[1].dependency_ordinal)
            })
        {
            panic!("ValueError: Completion dependencies must retain canonical order.");
        }
        if !Arc::ptr_eq(&self.topology.verification, &self.verification)
            || !_same_objects(&self.owners, &self.topology.owners)
            || !_same_objects(&self.dependencies, &self.topology.dependencies)
            || !_same_objects(&self.schedule, &self.topology.schedule)
        {
            panic!("ValueError: Completion requires exact retained topology authority.");
        }
        self.topology.validate(ast);
        if self.entries.len() != self.owners.len()
            || self.entries.iter().zip(&self.owners).any(|(entry, owner)| {
                !Arc::ptr_eq(&entry.owner(), owner)
                    || !_same_objects(&entry.dependencies(), &owned(owner))
            })
        {
            panic!("ValueError: Completion ledger requires exactly one entry per owner.");
        }
        let blocked: HashSet<_> = self.topology.blocked_owners.iter().map(_id).collect();
        for entry in &self.entries {
            let terminal = match entry {
                ProjectEffectiveOutputEntry::ProjectEffectiveOutputTerminal(terminal) => {
                    Some(terminal)
                }
                ProjectEffectiveOutputEntry::ProjectExistingEffectiveOutput(_) => None,
            };
            if blocked.contains(&_id(&entry.owner())) {
                let Some(terminal) = terminal.filter(|terminal| {
                    terminal
                        .cycle_blocker
                        .as_ref()
                        .is_some_and(|blocker| Arc::ptr_eq(&blocker.topology, &self.topology))
                }) else {
                    panic!("ValueError: Blocked owner must retain its cycle terminal.");
                };
                terminal.__post_init__(ast);
            } else if terminal.is_some_and(|terminal| terminal.cycle_blocker.is_some()) {
                panic!("ValueError: Scheduled owner cannot be cycle-blocked.");
            }
        }
    }
    /// py: line 988
    ///
    /// Return one exact owner entry without retaining a normative name index.
    pub fn find_owner(&self, owner: &Occurrence) -> Vec<ProjectEffectiveOutputEntry> {
        self.entries
            .iter()
            .filter(|entry| Arc::ptr_eq(&entry.owner(), owner))
            .cloned()
            .collect()
    }
}

/// py: `_project/project_completion.py:999`
pub const _RECOVERABLE_PENDING_REASONS: [ProjectEffectiveOutputTerminalReason; 2] = [
    ProjectEffectiveOutputTerminalReason::JoinedTailPending,
    ProjectEffectiveOutputTerminalReason::UpstreamEffectiveOutputPending,
];

/// `plan.attribution._authority.relation_resolutions.find_module_path(path)`, which must be one.
fn _environment(
    plan: &ProjectIRProjectPlan,
    owner: &ProjectDeclarationOccurrence,
    message: &str,
) -> Arc<crate::_project::module_relation_resolution::ProjectModuleRelationResolutionEnvironment> {
    let environments = plan
        .attribution
        ._authority
        .relation_resolutions
        .find_module_path(&owner.identity.module_path);
    if environments.len() != 1 {
        panic!("ValueError: {message}");
    }
    environments[0].clone()
}

fn _set_definition(
    owner: &ProjectDeclarationOccurrence,
) -> Option<Id<pietto_ast::ast_nodes::SetRelationDef>> {
    match owner.definition {
        OccDef::Definition(Definition::SetRelationDef(id)) => Some(id),
        _ => None,
    }
}

/// py: `_project/project_completion.py:1007`
///
/// Bind actual set sites through the existing module-local relation authority.
pub fn _set_operand_resolutions(
    ast: &Ast,
    verification: &Arc<ProjectPhase62VerificationResult>,
) -> Vec<Arc<ProjectResolvedSetOperand>> {
    let plan = &verification.root.evaluation.project_plan;
    let mut result = Vec::new();
    for fragment in &plan.fragments {
        let owner = fragment.semantic_facts().owner.clone();
        let Some(definition) = _set_definition(&owner) else {
            continue;
        };
        let environment = _environment(
            plan,
            &owner,
            "Set references require one exact module environment.",
        );
        for ordinal in 0..ast.get(ast.get(definition).body).operands.len() {
            let reference =
                ProjectModuleSetOperandReference::new(ast, owner.clone(), ordinal as i64)
                    .unwrap_or_else(|error| panic!("{error:?}"));
            let operand =
                ProjectResolvedSetOperand::new(ast, environment.clone(), Arc::new(reference))
                    .unwrap_or_else(|error| panic!("{error:?}"));
            result.push(Arc::new(operand));
        }
    }
    result
}

/// py: `_project/project_completion.py:1033`
pub fn _dependencies(
    ast: &Ast,
    verification: &Arc<ProjectPhase62VerificationResult>,
    set_operands: &[Arc<ProjectResolvedSetOperand>],
) -> Vec<Dependency> {
    let plan = &verification.root.evaluation.project_plan;
    let ledgers = &verification.root.join_regions.uses.ledgers;
    let mut dependencies = Vec::new();
    for fragment in &plan.fragments {
        let semantic = fragment.semantic_facts();
        let owner = &semantic.owner;
        if _set_definition(owner).is_some() {
            _environment(
                plan,
                owner,
                "Set dependencies require the exact relation environment.",
            );
            for operand in set_operands {
                if !Arc::ptr_eq(&operand.reference.owner, owner) {
                    continue;
                }
                if let Some(target) = operand.target_symbol() {
                    dependencies.push(ProjectCompletionDependency::new(
                        owner.clone(),
                        target.target_occurrence.clone(),
                        operand.reference.operand_ordinal,
                        Evidence::ProjectResolvedSetOperand(operand.clone()),
                    ));
                }
            }
            continue;
        }
        if matches!(
            owner.definition,
            OccDef::Definition(Definition::SourceDef(_))
                | OccDef::ValuesRelationDef(_)
                | OccDef::TableFunctionRelationDef(_)
                | OccDef::UnnestRelationDef(_)
        ) {
            // An Unnest reads its source binding laterally, through its declaration's row
            // (D-S05-1), never as a completion input.
            continue;
        }
        let Some(joined) = _joined_definition(ast, owner) else {
            panic!("TypeError: Completion inventory requires relation-producing owners.");
        };
        if joined {
            let matches: Vec<_> = ledgers
                .iter()
                .filter(|ledger| Arc::ptr_eq(&ledger.owner, owner))
                .collect();
            if matches.len() != 1 {
                panic!("ValueError: JOIN owner requires one exact retained use ledger.");
            }
            for binding in &matches[0].bindings {
                let Some(target) = &binding.target else {
                    continue;
                };
                dependencies.push(ProjectCompletionDependency::new(
                    owner.clone(),
                    target.target_occurrence.clone(),
                    binding.identity.binding_position,
                    Evidence::ProjectRelationBindingOccurrence(binding.clone()),
                ));
            }
            continue;
        }
        if let Some(resolution) = &semantic.resolution {
            dependencies.push(ProjectCompletionDependency::new(
                owner.clone(),
                resolution.target_symbol.target_occurrence.clone(),
                0,
                Evidence::ProjectResolvedModuleRelationReference(resolution.clone()),
            ));
        }
    }
    dependencies
}

/// py: `_project/project_completion.py:1105`
///
/// Every resolved expression read of an inventory owner, in owner order.
pub fn _expression_uses(
    verification: &Arc<ProjectPhase62VerificationResult>,
) -> Vec<Arc<ProjectExpressionBlockUse>> {
    let plan = &verification.root.evaluation.project_plan;
    let mut result = Vec::new();
    for fragment in &plan.fragments {
        let owner = fragment.semantic_facts().owner.clone();
        let environment = _environment(
            plan,
            &owner,
            "Expression reads require one exact module environment.",
        );
        for item in &environment.expression_reads {
            let Some(symbol) = &item.target_symbol else {
                continue;
            };
            if Arc::ptr_eq(&item.read.owner, &owner) {
                let edge = ProjectExpressionBlockUse {
                    consumer: owner.clone(),
                    target: symbol.target_occurrence.clone(),
                    ordinal: item.read.ordinal,
                    evidence: item.clone(),
                };
                edge.__post_init__();
                result.push(Arc::new(edge));
            }
        }
    }
    result
}

/// py: `_project/project_completion.py:1131`
///
/// Every capture line of an inventory let whose outer input resolved. Lines follow their let
/// in owner order. A line whose outer FROM or JOIN input did not resolve has no edge; that
/// input's own diagnostic is the root.
pub fn _capture_uses(
    ast: &Ast,
    owners: &[Occurrence],
    dependencies: &[Dependency],
) -> Vec<Arc<ProjectCaptureUse>> {
    let by_use: HashMap<_, &Dependency> = dependencies
        .iter()
        .map(|edge| ((_id(&edge.consumer), edge.dependency_ordinal), edge))
        .collect();
    let outers: HashMap<_, &Occurrence> = owners
        .iter()
        .filter(|owner| owner.let_position.is_none())
        .map(|owner| {
            (
                (&owner.identity.module_path, owner.declaration_position),
                owner,
            )
        })
        .collect();
    let mut result = Vec::new();
    for owner in owners {
        let Some(Block::LetRelationDef(let_)) = &owner.authored_block else {
            continue;
        };
        let captures = &ast.get(*let_).captures;
        if captures.is_empty() {
            continue;
        }
        let Some(outer) = outers.get(&(&owner.identity.module_path, owner.declaration_position))
        else {
            continue;
        };
        let Some(Block::BlockRelationDef(block)) = &outer.authored_block else {
            panic!("AttributeError: a let's outer declaration is a block");
        };
        let positions = outer_row_bindings(ast, *block);
        for (ordinal, clause) in captures.iter().enumerate() {
            let name = &ast.get(*clause).name;
            let Some((_, position)) = positions.iter().rev().find(|(binding, _)| binding == name)
            else {
                panic!("KeyError: {name}");
            };
            if let Some(dependency) = by_use.get(&(_id(outer), *position)) {
                let edge = ProjectCaptureUse {
                    inner: owner.clone(),
                    outer: (*outer).clone(),
                    ordinal: ordinal as i64,
                    dependency: (*dependency).clone(),
                };
                edge.__post_init__(ast);
                result.push(Arc::new(edge));
            }
        }
    }
    result
}

/// py: `_project/project_completion.py:1170`
///
/// Dependency-first order; expression block uses then order read producers. Relation-input
/// dependencies alone decide which owners are cycle-blocked. Among the scheduled owners each
/// expression target also precedes its consumer; relation resolution never admits an
/// expression read that closes a relation cycle, so this second order is total.
pub fn _schedule(
    owners: &[Occurrence],
    dependencies: &[Dependency],
    expression_uses: &[Arc<ProjectExpressionBlockUse>],
) -> Vec<Occurrence> {
    let edges: Vec<_> = dependencies
        .iter()
        .cloned()
        .map(ScheduleEdge::ProjectCompletionDependency)
        .collect();
    let ordered = _kahn(owners, &edges);
    if expression_uses.is_empty() {
        return ordered;
    }
    let scheduled: HashSet<_> = ordered.iter().map(_id).collect();
    let edges: Vec<_> = edges
        .into_iter()
        .chain(
            expression_uses
                .iter()
                .cloned()
                .map(ScheduleEdge::ProjectExpressionBlockUse),
        )
        .filter(|edge| {
            let (consumer, target) = _endpoints(edge);
            scheduled.contains(&_id(consumer)) && scheduled.contains(&_id(target))
        })
        .collect();
    let reordered = _kahn(&ordered, &edges);
    if reordered.len() != ordered.len() {
        panic!("ValueError: Expression block uses must not close a relation cycle.");
    }
    reordered
}

/// `(edge.consumer, edge.target)`.
fn _endpoints(edge: &ScheduleEdge) -> (&Occurrence, &Occurrence) {
    match edge {
        ScheduleEdge::ProjectCompletionDependency(edge) => (&edge.consumer, &edge.target),
        ScheduleEdge::ProjectExpressionBlockUse(edge) => (&edge.consumer, &edge.target),
    }
}

/// py: `_project/project_completion.py:1197`
pub fn _kahn(owners: &[Occurrence], dependencies: &[ScheduleEdge]) -> Vec<Occurrence> {
    let positions: HashMap<_, usize> = owners
        .iter()
        .enumerate()
        .map(|(position, owner)| (_id(owner), position))
        .collect();
    if positions.len() != owners.len() {
        panic!("ValueError: Completion inventory owners must be occurrence-unique.");
    }
    let mut indegree = vec![0usize; owners.len()];
    let mut successors = vec![Vec::new(); owners.len()];
    for dependency in dependencies {
        let (consumer, target) = _endpoints(dependency);
        let (Some(consumer), Some(target)) =
            (positions.get(&_id(consumer)), positions.get(&_id(target)))
        else {
            panic!("ValueError: Completion dependency is outside the owner inventory.");
        };
        indegree[*consumer] += 1;
        successors[*target].push(*consumer);
    }
    let mut ready: VecDeque<usize> = indegree
        .iter()
        .enumerate()
        .filter(|(_, degree)| **degree == 0)
        .map(|(position, _)| position)
        .collect();
    let mut ordered = Vec::new();
    while let Some(position) = ready.pop_front() {
        ordered.push(owners[position].clone());
        for successor in &successors[position] {
            indegree[*successor] -= 1;
            if indegree[*successor] == 0 {
                ready.push_back(*successor);
            }
        }
    }
    ordered
}

/// py: `_project/project_completion.py:1225`
pub fn _existing_entry(
    verification: &Arc<ProjectPhase62VerificationResult>,
    fragment: &Arc<ProjectIRConcreteSingleRelationFragment>,
    dependencies: &[Dependency],
) -> Arc<ProjectExistingEffectiveOutput> {
    let output = ProjectIRRelationalRowOutput::ProjectIRRelationRowOutput(
        fragment.root_relation_output.clone(),
    );
    let matches: Vec<_> = verification
        .root
        .base_relational
        .outputs
        .iter()
        .filter(|item| item.output.is(&output))
        .collect();
    if matches.len() != 1 {
        panic!("ValueError: Existing output requires one exact relational property.");
    }
    let entry = ProjectExistingEffectiveOutput {
        owner: fragment.semantic_facts().owner.clone(),
        fragment: fragment.clone(),
        output: fragment.root_relation_output.clone(),
        properties: matches[0].clone(),
        dependencies: dependencies.to_vec(),
    };
    entry.__post_init__();
    Arc::new(entry)
}

/// py: `_project/project_completion.py:1246`
pub fn _joined_completion(
    ast: &mut Ast,
    verification: &Arc<ProjectPhase62VerificationResult>,
    fragment: &Arc<ProjectIRNonConcreteSingleRelationFragment>,
) -> Result<ProjectJoinedCompletionReadiness, pyvalue::PyError> {
    let owner = fragment.semantic_facts().owner.clone();
    let regions: Vec<_> = verification
        .root
        .join_regions
        .regions
        .iter()
        .filter(|region| Arc::ptr_eq(&region.ledger.owner, &owner))
        .collect();
    if regions.len() != 1 {
        return Err(crate::_project::model::value_error(
            "JOIN completion requires one exact Phase-62 region.",
        ));
    }
    let query_block = build_project_query_block_from_join_region(
        ast,
        ProjectCompilationMode::ExplicitModules,
        &owner,
        verification,
        regions[0],
    );
    build_project_joined_completion(
        ast,
        &query_block,
        &verification.root.evaluation.project_plan.attribution,
    )
}

/// py: `_project/project_completion.py:1269`
///
/// Apply the existing scalar/binding/LET/row bridges to one exact block.
pub fn build_project_joined_completion(
    ast: &mut Ast,
    query_block: &ProjectQueryBlockConstructionResult,
    attribution: &Arc<ProjectModuleAttributionFactSet>,
) -> Result<ProjectJoinedCompletionReadiness, pyvalue::PyError> {
    if let ProjectQueryBlockConstructionResult::ProjectNonConcreteQueryBlock(block) = query_block {
        return Ok(ProjectJoinedCompletionReadiness::ProjectNonConcreteQueryBlock(block.clone()));
    }
    let ProjectScalarEnvironment::ProjectConcreteScalarEnvironment(scalar_environment) =
        build_project_scalar_environment(query_block)
    else {
        return Err(crate::_project::model::value_error(
            "Concrete JOIN lost its scalar environment",
        ));
    };
    let binding_environment = build_project_joined_scalar_binding_environment(&scalar_environment)?;
    let namespaces = build_project_joined_let_namespaces(ast, &binding_environment);
    Ok(
        ProjectJoinedCompletionReadiness::ProjectJoinedRowSemanticsResult(
            build_project_joined_row_semantics(&namespaces, attribution),
        ),
    )
}

/// py: `_project/project_completion.py:1291`
pub fn _terminal_entry(
    ast: &mut Ast,
    verification: &Arc<ProjectPhase62VerificationResult>,
    fragment: &Arc<ProjectIRNonConcreteSingleRelationFragment>,
    dependencies: &[Dependency],
    upstream_entries: &[ProjectEffectiveOutputEntry],
) -> Result<Arc<ProjectEffectiveOutputTerminal>, pyvalue::PyError> {
    use ProjectEffectiveOutputTerminalReason as R;
    let semantic = fragment.semantic_facts();
    let owner = semantic.owner.clone();
    if dependencies.len() != upstream_entries.len() {
        return Err(crate::_project::model::value_error(
            "zip() arguments have different lengths",
        ));
    }
    let (pending_dependencies, pending_entries): (Vec<_>, Vec<_>) = dependencies
        .iter()
        .zip(upstream_entries)
        .filter_map(|(dependency, entry)| match entry {
            ProjectEffectiveOutputEntry::ProjectEffectiveOutputTerminal(terminal)
                if _RECOVERABLE_PENDING_REASONS.contains(&terminal.reason) =>
            {
                Some((dependency.clone(), terminal.clone()))
            }
            _ => None,
        })
        .unzip();
    let mut terminal = ProjectEffectiveOutputTerminal::base(
        owner.clone(),
        fragment.clone(),
        R::HistoricalNonConcrete,
        dependencies.to_vec(),
    );
    let joined = _joined_definition(ast, &owner);
    if joined == Some(true) {
        if !pending_dependencies.is_empty() {
            terminal.reason = R::EffectiveUpstreamJoinUnsupported;
            terminal.pending_dependencies = pending_dependencies;
            terminal.pending_entries = pending_entries;
        } else {
            let completion = _joined_completion(ast, verification, fragment)?;
            terminal.reason = if matches!(
                completion,
                ProjectJoinedCompletionReadiness::ProjectJoinedRowSemanticsResult(
                    ProjectJoinedRowSemanticsResult::ProjectConcreteJoinedRowSemantics(_)
                )
            ) {
                R::JoinedTailPending
            } else {
                R::JoinedCompletionNonConcrete
            };
            terminal.joined_completion = Some(completion);
        }
    } else if joined.is_some()
        && semantic.state.status == ProjectRelationRowSchemaStatus::Deferred
        && semantic.state.reason == ProjectRelationRowSchemaReason::UpstreamDeferred
        && semantic.resolution.is_some()
        && pending_dependencies.len() == 1
        && dependencies.len() == 1
    {
        terminal.reason = R::UpstreamEffectiveOutputPending;
        terminal.resolution = semantic.resolution.clone();
        terminal.pending_dependencies = pending_dependencies;
        terminal.pending_entries = pending_entries;
    }
    terminal.__post_init__(ast);
    Ok(Arc::new(terminal))
}

/// py: `_project/project_completion.py:1365`
///
/// Build one dependency-first schedule and canonical effective-output ledger.
pub fn build_project_completion(
    ast: &mut Ast,
    verification: &Arc<ProjectPhase62VerificationResult>,
) -> Result<Arc<ProjectCompletion>, pyvalue::PyError> {
    use ProjectEffectiveOutputTerminalReason as R;
    if !verification.verified() {
        return Err(crate::_project::model::value_error(
            "Completion requires an exact VERIFIED Phase-62 root.",
        ));
    }
    let plan = verification.root.evaluation.project_plan.clone();
    let topology = Arc::new(ProjectCompletionTopology::new(ast, verification.clone()));
    let owners = topology.owners.clone();
    let dependencies = topology.dependencies.clone();
    let schedule = topology.schedule.clone();
    let fragments: HashMap<_, &ProjectIRSingleRelationFragment> = plan
        .fragments
        .iter()
        .map(|fragment| (Arc::as_ptr(&fragment.semantic_facts().owner), fragment))
        .collect();
    let dependencies_by_owner: HashMap<_, Vec<Dependency>> = owners
        .iter()
        .map(|owner| {
            (
                _id(owner),
                dependencies
                    .iter()
                    .filter(|item| Arc::ptr_eq(&item.consumer, owner))
                    .cloned()
                    .collect(),
            )
        })
        .collect();
    let mut built_by_owner: HashMap<_, ProjectEffectiveOutputEntry> = HashMap::new();
    for owner in &topology.blocked_owners {
        let ProjectIRSingleRelationFragment::ProjectIRNonConcreteSingleRelationFragment(fragment) =
            fragments[&_id(owner)]
        else {
            return Err(crate::_project::model::value_error(
                "Cyclic dependency cannot have a concrete historical root.",
            ));
        };
        let blocker = ProjectCompletionCycleBlocker::new(topology.clone(), owner.clone());
        let mut terminal = ProjectEffectiveOutputTerminal::base(
            owner.clone(),
            fragment.clone(),
            if blocker.is_cycle_member {
                R::DependencyCycle
            } else {
                R::UpstreamDependencyCycle
            },
            dependencies_by_owner[&_id(owner)].clone(),
        );
        terminal.cycle_blocker = Some(Arc::new(blocker));
        terminal.__post_init__(ast);
        built_by_owner.insert(
            _id(owner),
            ProjectEffectiveOutputEntry::ProjectEffectiveOutputTerminal(Arc::new(terminal)),
        );
    }
    for owner in &schedule {
        let owner_dependencies = &dependencies_by_owner[&_id(owner)];
        let upstream_entries: Vec<_> = owner_dependencies
            .iter()
            .map(|dependency| built_by_owner[&_id(&dependency.target)].clone())
            .collect();
        let entry = match fragments[&_id(owner)] {
            ProjectIRSingleRelationFragment::ProjectIRConcreteSingleRelationFragment(fragment) => {
                ProjectEffectiveOutputEntry::ProjectExistingEffectiveOutput(_existing_entry(
                    verification,
                    fragment,
                    owner_dependencies,
                ))
            }
            ProjectIRSingleRelationFragment::ProjectIRNonConcreteSingleRelationFragment(
                fragment,
            ) => ProjectEffectiveOutputEntry::ProjectEffectiveOutputTerminal(_terminal_entry(
                ast,
                verification,
                fragment,
                owner_dependencies,
                &upstream_entries,
            )?),
        };
        built_by_owner.insert(_id(owner), entry);
    }
    let entries = owners
        .iter()
        .map(|owner| built_by_owner[&_id(owner)].clone())
        .collect();
    let completion = ProjectCompletion {
        verification: verification.clone(),
        plan,
        owners,
        dependencies,
        schedule,
        entries,
        topology,
        reads: Arc::default(),
    };
    completion.__post_init__(ast);
    Ok(Arc::new(completion))
}
