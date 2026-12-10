//! Mirror of `pietto._project.project_single_match` (`src/pietto/_project/project_single_match.py`, 595 lines; Pietto 191f0eed).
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
use pietto_project_base::_project::project_compiled_schema::{Address, Record, SchemaError, Value};

use pietto_ast::ast_nodes::{Ast, AuthoredJoinKind, Definition};
use pietto_diag::errors::Severity;

use crate::_project::project_current_join_inputs::materialized_input;
use crate::_project::project_final_outputs::{
    _relation_limit, ProjectConcreteEffectiveOutputEntry, ProjectConcreteNoJoinReplay,
    ProjectEffectiveOutputCompletion, ProjectEffectiveOutputCompletionEntry,
    ProjectFinalOutputRoot, ProjectRelationLimit, ProjectRelationLimitResult,
};
use crate::_project::project_ir::ProjectIRJoinInputUseOccurrence;
use crate::_project::project_ir_operators::{
    ProjectIRLogicalOperatorKind, ProjectIRLogicalOperatorOccurrence,
};
use crate::_project::project_ir_relational_properties::ProjectIROutputCandidateKey;
use crate::_project::project_join_conditions::{
    _diagnostic, ProjectJoinCondition, ProjectJoinConditionEquality, ProjectJoinConditionKeyMatch,
};
use crate::_project::project_joined_aggregation::{
    ProjectConcreteJoinedAggregation, ProjectJoinedAggregationMode,
};
use crate::py::{
    DefinitionOrValuesRelationDefEtcab6652, ProjectJoinConditionSetOrProjectJoinConditionCompletion,
};

/// py: `_project/project_single_match.py:33`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectSingleMatchScope {
    /// `DIRECT_BINARY`
    DirectBinary,
    /// `PATH_HOP`
    PathHop,
    /// `WHOLE_PATH`
    WholePath,
}
impl ProjectSingleMatchScope {
    pub const ALL: &'static [Self] = &[Self::DirectBinary, Self::PathHop, Self::WholePath];
    pub fn value(self) -> &'static str {
        match self {
            Self::DirectBinary => "direct_binary",
            Self::PathHop => "path_hop",
            Self::WholePath => "whole_path",
        }
    }
}
impl PartialOrd for ProjectSingleMatchScope {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectSingleMatchScope {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_single_match.py:39`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectSingleMatchUnit {
    /// `ACTUAL_MATCHED_BAG_OCCURRENCE`
    ActualMatchedBagOccurrence,
}
impl ProjectSingleMatchUnit {
    pub const ALL: &'static [Self] = &[Self::ActualMatchedBagOccurrence];
    pub fn value(self) -> &'static str {
        match self {
            Self::ActualMatchedBagOccurrence => "actual_matched_bag_occurrence",
        }
    }
}
impl PartialOrd for ProjectSingleMatchUnit {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectSingleMatchUnit {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_single_match.py:43`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectSingleMatchState {
    /// `PROVED`
    Proved,
    /// `LEGAL_UNPROVED`
    LegalUnproved,
    /// `INVALID`
    Invalid,
}
impl ProjectSingleMatchState {
    pub const ALL: &'static [Self] = &[Self::Proved, Self::LegalUnproved, Self::Invalid];
    pub fn value(self) -> &'static str {
        match self {
            Self::Proved => "proved",
            Self::LegalUnproved => "legal_unproved",
            Self::Invalid => "invalid",
        }
    }
}
impl PartialOrd for ProjectSingleMatchState {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectSingleMatchState {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_single_match.py:49`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectSingleMatchProofKind {
    /// `RELATIONSHIP`
    Relationship,
    /// `REFINEMENT`
    Refinement,
    /// `MATCHED_KEY`
    MatchedKey,
    /// `WHOLE_PATH`
    WholePath,
    /// `RIGHT_LIMIT`
    RightLimit,
    /// `RIGHT_GLOBAL`
    RightGlobal,
}
impl ProjectSingleMatchProofKind {
    pub const ALL: &'static [Self] = &[
        Self::Relationship,
        Self::Refinement,
        Self::MatchedKey,
        Self::WholePath,
        Self::RightLimit,
        Self::RightGlobal,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::Relationship => "relationship",
            Self::Refinement => "refinement",
            Self::MatchedKey => "matched_key",
            Self::WholePath => "whole_path",
            Self::RightLimit => "right_limit",
            Self::RightGlobal => "right_global",
        }
    }
}
impl PartialOrd for ProjectSingleMatchProofKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectSingleMatchProofKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_single_match.py:58`
pub type _Join = std::sync::Arc<crate::_project::project_current_joins::ProjectCurrentBinaryJoin>;

/// py: `_project/project_single_match.py:59`
pub type _InputPair = (
    std::sync::Arc<crate::_project::project_ir::ProjectIRJoinInputUseOccurrence>,
    std::sync::Arc<crate::_project::project_ir::ProjectIRJoinInputUseOccurrence>,
);

/// py: `_project/project_single_match.py:65`
pub struct ProjectSingleMatchRequest {
    pub owner: std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
    pub r#use:
        std::sync::Arc<crate::_project::project_relationship_uses::ProjectNonConcreteJoinUse>,
    pub scope: crate::_project::project_single_match::ProjectSingleMatchScope,
    pub unit: crate::_project::project_single_match::ProjectSingleMatchUnit,
    pub condition:
        Option<std::sync::Arc<crate::_project::project_join_conditions::ProjectJoinCondition>>,
    pub input_pairs: Option<Vec<crate::_project::project_single_match::_InputPair>>,
}
impl PartialEq for ProjectSingleMatchRequest {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSingleMatchRequest {}
impl std::hash::Hash for ProjectSingleMatchRequest {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// One retained root of a single-match proof (Python `roots: tuple[object, ...]`, compared by
/// `is`): every object type `_right_proofs` and `_single_boundary_proofs` retain.
#[derive(Clone)]
pub enum ProjectSingleMatchRoot {
    Entry(ProjectConcreteEffectiveOutputEntry),
    JoinInputUse(Arc<ProjectIRJoinInputUseOccurrence>),
    JoinedAggregation(Arc<ProjectConcreteJoinedAggregation>),
    NoJoinReplay(Arc<ProjectConcreteNoJoinReplay>),
    LogicalOperator(Arc<ProjectIRLogicalOperatorOccurrence>),
    RelationLimit(Arc<ProjectRelationLimit>),
    Condition(Arc<ProjectJoinCondition>),
    KeyMatch(Arc<ProjectJoinConditionKeyMatch>),
    Key(Arc<ProjectIROutputCandidateKey>),
    Equality(Arc<ProjectJoinConditionEquality>),
}
impl PartialEq for ProjectSingleMatchRoot {
    /// Python `is`.
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Entry(a), Self::Entry(b)) => a == b,
            (Self::JoinInputUse(a), Self::JoinInputUse(b)) => Arc::ptr_eq(a, b),
            (Self::JoinedAggregation(a), Self::JoinedAggregation(b)) => Arc::ptr_eq(a, b),
            (Self::NoJoinReplay(a), Self::NoJoinReplay(b)) => Arc::ptr_eq(a, b),
            (Self::LogicalOperator(a), Self::LogicalOperator(b)) => Arc::ptr_eq(a, b),
            (Self::RelationLimit(a), Self::RelationLimit(b)) => Arc::ptr_eq(a, b),
            (Self::Condition(a), Self::Condition(b)) => Arc::ptr_eq(a, b),
            (Self::KeyMatch(a), Self::KeyMatch(b)) => Arc::ptr_eq(a, b),
            (Self::Key(a), Self::Key(b)) => Arc::ptr_eq(a, b),
            (Self::Equality(a), Self::Equality(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }
}
impl Eq for ProjectSingleMatchRoot {}

/// py: `_project/project_single_match.py:75`
pub struct ProjectSingleMatchProof {
    pub kind: crate::_project::project_single_match::ProjectSingleMatchProofKind,
    pub roots: Vec<ProjectSingleMatchRoot>,
}
impl PartialEq for ProjectSingleMatchProof {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSingleMatchProof {}
impl std::hash::Hash for ProjectSingleMatchProof {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectSingleMatchProof {
    /// py: line 75 (with the `__post_init__` check of line 79)
    pub fn new(kind: ProjectSingleMatchProofKind, roots: Vec<ProjectSingleMatchRoot>) -> Arc<Self> {
        assert!(
            !roots.is_empty(),
            "ValueError: Single-match proof requires typed retained evidence."
        );
        Arc::new(Self { kind, roots })
    }
}

/// py: `_project/project_single_match.py:84`
pub fn _same_pairs(
    left: &[crate::_project::project_single_match::_InputPair],
    right: &[crate::_project::project_single_match::_InputPair],
) -> bool {
    left.len() == right.len()
        && left
            .iter()
            .zip(right)
            .all(|(a, b)| Arc::ptr_eq(&a.0, &b.0) && Arc::ptr_eq(&a.1, &b.1))
}

/// py: `_project/project_single_match.py:97`
pub fn _boundaries(
    root: &std::sync::Arc<crate::_project::project_final_outputs::ProjectEffectiveOutputCompletion>,
    condition: &std::sync::Arc<crate::_project::project_join_conditions::ProjectJoinCondition>,
) -> Vec<crate::_project::project_single_match::_Join> {
    let regions: Vec<_> = root
        .current_regions
        .iter()
        .filter(|region| Arc::ptr_eq(&region.ledger, &condition.ledger))
        .collect();
    // A JOIN's matching boundary is its current region's JOIN: no authored
    // JOIN joins by itself, so there is no historical region to fall back to.
    if regions.len() != 1 {
        return Vec::new();
    }
    regions[0]
        .joins
        .iter()
        .filter(|join| Arc::ptr_eq(&join.r#use, &condition.r#use))
        .cloned()
        .collect()
}

fn _in_entries(
    root: &ProjectEffectiveOutputCompletion,
    entry: &ProjectConcreteEffectiveOutputEntry,
) -> bool {
    root.entries
        .iter()
        .any(|item| entry.is_completion_entry(item))
}

/// py: `_project/project_single_match.py:110`
pub fn _right_proofs(
    ast: &Ast,
    root: &std::sync::Arc<crate::_project::project_final_outputs::ProjectEffectiveOutputCompletion>,
    join: &crate::_project::project_single_match::_Join,
) -> Vec<std::sync::Arc<crate::_project::project_single_match::ProjectSingleMatchProof>> {
    use ProjectConcreteEffectiveOutputEntry as C;
    #[cfg(feature = "forge-counters")]
    pietto_semantic::forge_counters::hit("project_single_match._right_proofs");
    let mut entry =
        if let Some(output) = materialized_input(&join.right_input.output) {
            if !Arc::ptr_eq(output.properties(), &join.right_input) {
                return Vec::new();
            }
            output.authority.entry()
        } else {
            let entries: Vec<_> =
                root.entries
                    .iter()
                    .filter_map(|entry| match entry {
                        ProjectEffectiveOutputCompletionEntry::ProjectExistingEffectiveOutput(
                            item,
                        ) if Arc::ptr_eq(&item.properties, &join.right_input) => Some(item),
                        _ => None,
                    })
                    .collect();
            if entries.len() != 1 {
                return Vec::new();
            }
            C::ProjectExistingEffectiveOutput(Arc::clone(entries[0]))
        };
    if !_in_entries(root, &entry) {
        return Vec::new();
    }
    let mut retained = vec![
        ProjectSingleMatchRoot::Entry(entry.clone()),
        ProjectSingleMatchRoot::JoinInputUse(Arc::clone(&join.input_uses[1])),
    ];
    let mut proofs = Vec::new();
    let with = |retained: &[ProjectSingleMatchRoot], last: ProjectSingleMatchRoot| {
        let mut roots = retained.to_vec();
        roots.push(last);
        roots
    };
    // Only exact no-JOIN replay carries an upstream bound to this right input.
    loop {
        let limit = match &entry {
            // A generic set/grain label is not a Slice-7 cardinality proof.
            C::ProjectCompletedSetOutput(_) | C::ProjectCompletedValuesOutput(_) => break,
            C::ProjectCompletedEffectiveOutput(completed) => {
                let (mode, aggregation) = match &completed.root {
                    ProjectFinalOutputRoot::ProjectConcreteJoinedQualify(producer) => {
                        let aggregation = &producer.window_stage.input_aggregation;
                        (
                            aggregation.mode,
                            ProjectSingleMatchRoot::JoinedAggregation(Arc::clone(aggregation)),
                        )
                    }
                    ProjectFinalOutputRoot::ProjectConcreteNoJoinReplay(producer) => (
                        producer.mode,
                        ProjectSingleMatchRoot::NoJoinReplay(Arc::clone(producer)),
                    ),
                };
                if mode == ProjectJoinedAggregationMode::Global {
                    proofs.push(ProjectSingleMatchProof::new(
                        ProjectSingleMatchProofKind::RightGlobal,
                        with(&retained, aggregation),
                    ));
                }
                completed.limit.clone()
            }
            C::ProjectExistingEffectiveOutput(existing) => {
                // `None` unless the definition is a TableDef or QueryDef.
                let ungrouped = match &existing.owner.definition {
                    DefinitionOrValuesRelationDefEtcab6652::Definition(Definition::TableDef(
                        def,
                    )) => Some(ast.get(*def).group_by_clause.is_none()),
                    DefinitionOrValuesRelationDefEtcab6652::Definition(Definition::QueryDef(
                        def,
                    )) => Some(ast.get(*def).group_by_clause.is_none()),
                    _ => None,
                };
                let limit = match ungrouped {
                    Some(_) => match _relation_limit(ast, &existing.owner) {
                        ProjectRelationLimitResult::ProjectRelationLimit(limit) => Some(limit),
                        _ => None,
                    },
                    None => None,
                };
                let limit = limit.and_then(|limit| {
                    let operators: Vec<_> = existing
                        .fragment
                        .logical_stage
                        .operators
                        .iter()
                        .filter(|operator| {
                            operator.kind == ProjectIRLogicalOperatorKind::Limit
                                && Arc::ptr_eq(&operator.node, &existing.fragment.root)
                        })
                        .collect();
                    (operators.len() == 1).then(|| {
                        retained.push(ProjectSingleMatchRoot::LogicalOperator(Arc::clone(
                            operators[0],
                        )));
                        limit
                    })
                });
                // A historical global aggregate has at most one row, as a
                // completed one does.
                let aggregates: Vec<_> = existing
                    .fragment
                    .logical_stage
                    .operators
                    .iter()
                    .filter(|operator| {
                        operator.kind == ProjectIRLogicalOperatorKind::GroupAggregate
                    })
                    .collect();
                if aggregates.len() == 1 && ungrouped == Some(true) {
                    proofs.push(ProjectSingleMatchProof::new(
                        ProjectSingleMatchProofKind::RightGlobal,
                        with(
                            &retained,
                            ProjectSingleMatchRoot::LogicalOperator(Arc::clone(aggregates[0])),
                        ),
                    ));
                }
                limit
            }
        };
        if let Some(limit) = limit
            && limit.row_count_upper_bound <= 1
        {
            proofs.push(ProjectSingleMatchProof::new(
                ProjectSingleMatchProofKind::RightLimit,
                with(&retained, ProjectSingleMatchRoot::RelationLimit(limit)),
            ));
        }
        if let C::ProjectExistingEffectiveOutput(existing) = &entry {
            // A historical relation without an aggregate reads the rows of
            // its one FROM relation, as a no-JOIN replay does.
            let upstream: Vec<_> = if existing.dependencies.len() != 1
                || existing
                    .fragment
                    .logical_stage
                    .operators
                    .iter()
                    .any(|operator| operator.kind == ProjectIRLogicalOperatorKind::GroupAggregate)
            {
                Vec::new()
            } else {
                root.entries
                    .iter()
                    .filter(|item| Arc::ptr_eq(&item.owner(), &existing.dependencies[0].target))
                    .collect()
            };
            if upstream.len() != 1 {
                break;
            }
            // py: the next pass's `assert isinstance(entry, ProjectExistingEffectiveOutput)`.
            entry = upstream[0]
                .concrete()
                .expect("AssertionError: a historical relation reads a concrete entry");
            retained.push(ProjectSingleMatchRoot::Entry(entry.clone()));
            continue;
        }
        let C::ProjectCompletedEffectiveOutput(completed) = &entry else {
            break;
        };
        let ProjectFinalOutputRoot::ProjectConcreteNoJoinReplay(replay) = &completed.root else {
            break;
        };
        if replay.mode != ProjectJoinedAggregationMode::Absent {
            break;
        }
        let replay = Arc::clone(replay);
        entry = replay.upstream_entry.clone();
        if !_in_entries(root, &entry) {
            break;
        }
        retained.push(ProjectSingleMatchRoot::NoJoinReplay(replay));
        retained.push(ProjectSingleMatchRoot::Entry(entry.clone()));
    }
    proofs
}

/// py: `_project/project_single_match.py:191`
pub fn _single_boundary_proofs(
    ast: &Ast,
    root: &std::sync::Arc<crate::_project::project_final_outputs::ProjectEffectiveOutputCompletion>,
    condition: &std::sync::Arc<crate::_project::project_join_conditions::ProjectJoinCondition>,
    join: &crate::_project::project_single_match::_Join,
) -> Vec<std::sync::Arc<crate::_project::project_single_match::ProjectSingleMatchProof>> {
    #[cfg(feature = "forge-counters")]
    pietto_semantic::forge_counters::hit("project_single_match._single_boundary_proofs");
    let mut proofs: Vec<_> = condition
        .key_matches
        .iter()
        .filter(|item| Arc::ptr_eq(&item.binding, &condition.r#use.target_binding))
        .map(|item| {
            let mut roots = vec![
                ProjectSingleMatchRoot::Condition(Arc::clone(condition)),
                ProjectSingleMatchRoot::KeyMatch(Arc::clone(item)),
                ProjectSingleMatchRoot::Key(Arc::clone(&item.key)),
            ];
            roots.extend(
                item.equalities
                    .iter()
                    .map(|equality| ProjectSingleMatchRoot::Equality(Arc::clone(equality))),
            );
            ProjectSingleMatchProof::new(ProjectSingleMatchProofKind::MatchedKey, roots)
        })
        .collect();
    proofs.extend(_right_proofs(ast, root, join));
    proofs
}

/// py: `_project/project_single_match.py:206`
pub struct ProjectSingleMatchAssessment {
    pub root:
        std::sync::Arc<crate::_project::project_final_outputs::ProjectEffectiveOutputCompletion>,
    pub request: std::sync::Arc<crate::_project::project_single_match::ProjectSingleMatchRequest>,
    pub state: crate::_project::project_single_match::ProjectSingleMatchState,
    pub condition:
        Option<std::sync::Arc<crate::_project::project_join_conditions::ProjectJoinCondition>>,
    pub joins: Vec<crate::_project::project_single_match::_Join>,
    pub input_pairs: Vec<crate::_project::project_single_match::_InputPair>,
    pub proofs: Vec<std::sync::Arc<crate::_project::project_single_match::ProjectSingleMatchProof>>,
    pub problems: Vec<String>,
    pub diagnostic: Option<std::sync::Arc<pietto_diag::errors::Diagnostic>>,
    pub downstream_enforcement_required: bool,
}
impl PartialEq for ProjectSingleMatchAssessment {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSingleMatchAssessment {}
impl std::hash::Hash for ProjectSingleMatchAssessment {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectSingleMatchAssessment {
    /// py: line 206 (the `__post_init__` of line 218 computes the `init=False` fields)
    pub fn new(
        ast: &Ast,
        root: &Arc<ProjectEffectiveOutputCompletion>,
        request: &Arc<ProjectSingleMatchRequest>,
    ) -> Arc<Self> {
        let authority = root
            .operative_conditions
            .as_ref()
            .expect("ValueError: Single-match root requires operative conditions.");
        let mut problems: Vec<String> = Vec::new();
        let mut problem = |text: &str| problems.push(text.to_owned());
        if !root
            .owners
            .iter()
            .any(|owner| Arc::ptr_eq(&request.owner, owner))
        {
            problem("foreign owner");
        }
        if request.unit != ProjectSingleMatchUnit::ActualMatchedBagOccurrence {
            problem("unsupported counting unit");
        }
        let candidates: Vec<_> = operative_entries(authority)
            .iter()
            .filter(|condition| Arc::ptr_eq(&condition.r#use, &request.r#use))
            .cloned()
            .collect();
        let condition = if candidates.len() == 1 {
            Some(Arc::clone(&candidates[0]))
        } else {
            None
        };
        let mut joins: Vec<_Join> = Vec::new();
        match &condition {
            None => problem("foreign JOIN use"),
            Some(condition) if !Arc::ptr_eq(&condition.r#use.owner, &request.owner) => {
                problem("owner/use mismatch");
            }
            Some(condition)
                if request
                    .condition
                    .as_ref()
                    .is_some_and(|stale| !Arc::ptr_eq(stale, condition)) =>
            {
                problem("foreign or stale condition");
            }
            Some(condition)
                if !condition.ready
                    || !root
                        .schedule
                        .iter()
                        .any(|owner| Arc::ptr_eq(&request.owner, owner)) =>
            {
                problem("matching operation unavailable");
            }
            Some(condition) if condition.r#use.kind(ast) == AuthoredJoinKind::Cross => {
                problem("CROSS has no matching boundary");
            }
            Some(condition) => {
                joins = _boundaries(root, condition);
                if joins.is_empty() {
                    problem("no completed matching boundary");
                }
            }
        }
        if !joins.is_empty() && condition.is_some() {
            // No authored JOIN is a relationship path, so a path or hop scope
            // never has its path.
            match request.scope {
                ProjectSingleMatchScope::DirectBinary => {
                    if joins.len() != 1 {
                        problem("direct-binary scope requires one exact boundary");
                    }
                }
                ProjectSingleMatchScope::WholePath => {
                    problem("whole-path scope requires the complete exact path/use");
                }
                ProjectSingleMatchScope::PathHop => {
                    problem("foreign or missing path hop");
                    joins = Vec::new();
                }
            }
        }
        let pairs: Vec<_InputPair> = joins
            .iter()
            .map(|join| {
                (
                    Arc::clone(&join.input_uses[0]),
                    Arc::clone(&join.input_uses[1]),
                )
            })
            .collect();
        if let Some(requested) = &request.input_pairs
            && !_same_pairs(requested, &pairs)
        {
            problem("foreign or reversed input roles");
        }
        let mut proofs = Vec::new();
        if let Some(condition) = &condition
            && problems.is_empty()
        {
            // Only a direct-binary request with its one boundary is valid.
            proofs = joins
                .iter()
                .flat_map(|join| _single_boundary_proofs(ast, root, condition, join))
                .collect();
        }
        let state = if !problems.is_empty() {
            ProjectSingleMatchState::Invalid
        } else if !proofs.is_empty() {
            ProjectSingleMatchState::Proved
        } else {
            ProjectSingleMatchState::LegalUnproved
        };
        let diagnostic = (state != ProjectSingleMatchState::Proved).then(|| {
            let (message, code, severity) = if problems.is_empty() {
                (
                    "Single-match requirement is not statically proved; downstream enforcement remains required."
                        .to_owned(),
                    "PIE-S2337",
                    Severity::Warning,
                )
            } else {
                (
                    format!("Invalid single-match request: {}.", problems.join("; ")),
                    "PIE-S2338",
                    Severity::Error,
                )
            };
            let span = ast.get(request.r#use.clause).span.clone();
            let mut diagnostic = (*_diagnostic(&span, &message, code)).clone();
            diagnostic.severity = severity;
            Arc::new(diagnostic)
        });
        Arc::new(Self {
            root: Arc::clone(root),
            request: Arc::clone(request),
            state,
            condition,
            joins,
            input_pairs: pairs,
            proofs,
            problems,
            diagnostic,
            downstream_enforcement_required: state == ProjectSingleMatchState::LegalUnproved,
        })
    }
}

/// `authority.entries` of the operative condition union.
fn operative_entries(
    authority: &ProjectJoinConditionSetOrProjectJoinConditionCompletion,
) -> &[Arc<ProjectJoinCondition>] {
    match authority {
        ProjectJoinConditionSetOrProjectJoinConditionCompletion::ProjectJoinConditionSet(set) => {
            &set.entries
        }
        ProjectJoinConditionSetOrProjectJoinConditionCompletion::ProjectJoinConditionCompletion(
            completion,
        ) => &completion.entries,
    }
}

/// py: `_project/project_single_match.py:328`
pub struct ProjectSingleMatchSet {
    pub root:
        std::sync::Arc<crate::_project::project_final_outputs::ProjectEffectiveOutputCompletion>,
    pub requests:
        Vec<std::sync::Arc<crate::_project::project_single_match::ProjectSingleMatchRequest>>,
    pub entries:
        Vec<std::sync::Arc<crate::_project::project_single_match::ProjectSingleMatchAssessment>>,
    pub obligations:
        Vec<std::sync::Arc<crate::_project::project_single_match::ProjectSingleMatchAssessment>>,
    pub diagnostics: Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>>,
}
impl PartialEq for ProjectSingleMatchSet {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSingleMatchSet {}
impl std::hash::Hash for ProjectSingleMatchSet {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectSingleMatchSet {
    /// py: line 328 (the `__post_init__` of line 335 computes the `init=False` fields)
    pub fn new(
        ast: &Ast,
        root: &Arc<ProjectEffectiveOutputCompletion>,
        requests: Vec<Arc<ProjectSingleMatchRequest>>,
    ) -> Arc<Self> {
        let authority = root
            .operative_conditions
            .as_ref()
            .expect("ValueError: Single-match set requires operative conditions.");
        let conditions = operative_entries(authority);
        // Source/use authority order; same-use requests retain caller order.
        let mut ordered: Vec<&Arc<ProjectSingleMatchRequest>> = conditions
            .iter()
            .flat_map(|condition| {
                requests
                    .iter()
                    .filter(|request| Arc::ptr_eq(&request.r#use, &condition.r#use))
            })
            .collect();
        ordered.extend(requests.iter().filter(|request| {
            !conditions
                .iter()
                .any(|condition| Arc::ptr_eq(&request.r#use, &condition.r#use))
        }));
        let mut assessments: indexmap::IndexMap<
            *const ProjectSingleMatchRequest,
            Arc<ProjectSingleMatchAssessment>,
        > = indexmap::IndexMap::new();
        let mut entries = Vec::new();
        let mut diagnostics = Vec::new();
        for request in ordered {
            let entry = assessments
                .entry(Arc::as_ptr(request))
                .or_insert_with(|| {
                    let entry = ProjectSingleMatchAssessment::new(ast, root, request);
                    diagnostics.extend(entry.diagnostic.clone());
                    entry
                })
                .clone();
            entries.push(entry);
        }
        let obligations = entries
            .iter()
            .filter(|entry| entry.state != ProjectSingleMatchState::Invalid)
            .cloned()
            .collect();
        Arc::new(Self {
            root: Arc::clone(root),
            requests,
            entries,
            obligations,
            diagnostics,
        })
    }
}

/// py: `_project/project_single_match.py:387`. One resolved request identity owned by a
/// compiled input, with no AST.
#[derive(Debug)]
pub struct CompiledSingleMatchRequest {
    pub root: Arc<crate::_project::model::CompiledProjectInput>,
    pub address: Address,
    pub owner: Arc<crate::_project::module_attribution::CompiledDeclarationOccurrence>,
    pub r#use: Arc<Record>,
    pub scope: ProjectSingleMatchScope,
    pub unit: ProjectSingleMatchUnit,
    pub path: Option<Arc<Record>>,
    /// `record.get("hop")`: a tuple, or `None`.
    pub hop: Option<Value>,
    /// `record.get("pairs")`: each boundary's `inputs` pair.
    pub input_pairs: Value,
}
impl PartialEq for CompiledSingleMatchRequest {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for CompiledSingleMatchRequest {}
impl std::hash::Hash for CompiledSingleMatchRequest {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// A retained root of a [`CompiledSingleMatchProof`]: a compiled record or a candidate key of
/// the right input (`==` is Python `is`).
#[derive(Clone)]
pub enum CompiledSingleMatchRoot {
    Record(Arc<Record>),
    Key(Arc<ProjectIROutputCandidateKey>),
}
impl std::fmt::Debug for CompiledSingleMatchRoot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Record(record) => record.fmt(f),
            Self::Key(_) => f.write_str("ProjectIROutputCandidateKey"),
        }
    }
}
impl PartialEq for CompiledSingleMatchRoot {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Record(left), Self::Record(right)) => Arc::ptr_eq(left, right),
            (Self::Key(left), Self::Key(right)) => Arc::ptr_eq(left, right),
            _ => false,
        }
    }
}
impl Eq for CompiledSingleMatchRoot {}

/// py: `_project/project_single_match.py:402`
#[derive(Debug)]
pub struct CompiledSingleMatchProof {
    pub kind: ProjectSingleMatchProofKind,
    pub boundaries: Vec<Address>,
    pub roots: Vec<CompiledSingleMatchRoot>,
    pub children: Vec<Arc<CompiledSingleMatchProof>>,
}
impl PartialEq for CompiledSingleMatchProof {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for CompiledSingleMatchProof {}
impl std::hash::Hash for CompiledSingleMatchProof {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_single_match.py:410`
#[derive(Debug)]
pub struct CompiledSingleMatchAssessment {
    pub request: Arc<CompiledSingleMatchRequest>,
    pub joins: Vec<Address>,
    /// Each boundary's `inputs` pair.
    pub input_pairs: Vec<Value>,
    pub proofs: Vec<Arc<CompiledSingleMatchProof>>,
    pub state: ProjectSingleMatchState,
}
impl PartialEq for CompiledSingleMatchAssessment {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for CompiledSingleMatchAssessment {}
impl std::hash::Hash for CompiledSingleMatchAssessment {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl CompiledSingleMatchAssessment {
    /// py: line 418
    #[must_use]
    pub fn downstream_enforcement_required(&self) -> bool {
        self.state == ProjectSingleMatchState::LegalUnproved
    }
}

/// `records[value]`: the record a field's address names (`KeyError` if none).
fn _record<'a>(
    records: &'a IndexMap<Arc<Address>, Arc<Record>>,
    value: &Value,
) -> Result<&'a Arc<Record>, SchemaError> {
    value
        .address()
        .and_then(|address| records.get(address))
        .ok_or(SchemaError::Python("KeyError"))
}

/// `tuple(...)` of a record field that holds one.
fn _items(value: &Value) -> Result<&[Value], SchemaError> {
    value.tuple().ok_or(SchemaError::Python("TypeError"))
}

/// A StrEnum member by its value (`ValueError` if none).
fn _member<T: Copy>(
    all: &[T],
    value: fn(T) -> &'static str,
    field: &Value,
) -> Result<T, SchemaError> {
    match field {
        Value::Str(text) => all
            .iter()
            .copied()
            .find(|member| value(*member) == text)
            .ok_or(SchemaError::Python("ValueError")),
        _ => Err(SchemaError::Python("ValueError")),
    }
}

/// py: `_project/project_single_match.py:422`. Python's `ValueError`, `KeyError` and
/// `CompiledError` are `Err` (the compiled route's callers catch them).
pub fn compiled_requests(
    root: &Arc<crate::_project::model::CompiledProjectInput>,
    declarations: &[Arc<crate::_project::module_attribution::CompiledDeclarationOccurrence>],
) -> Result<Vec<Arc<CompiledSingleMatchRequest>>, SchemaError> {
    let owners: std::collections::HashMap<&Address, &Arc<_>> = declarations
        .iter()
        .map(|declaration| (&*declaration.address, declaration))
        .collect();
    let records = &root.records;
    let query = records
        .get(&root.description.query)
        .ok_or(SchemaError::Python("KeyError"))?;
    let requested = _items(query.get("requests")?)?;
    let mut unique: IndexMap<Address, Arc<CompiledSingleMatchRequest>> = IndexMap::new();
    for value in requested {
        let address = value.address().ok_or(SchemaError::Python("KeyError"))?;
        if unique.contains_key(address) {
            continue;
        }
        let record = _record(records, value)?;
        let owner = record
            .get("owner")?
            .address()
            .and_then(|owner| owners.get(owner))
            .ok_or(SchemaError::Python("KeyError"))?;
        let path = match record.get("path")? {
            Value::None => None,
            path => Some(Arc::clone(_record(records, path)?)),
        };
        let hop = match record.get("hop")? {
            Value::None => None,
            hop => Some(hop.clone()),
        };
        let request = CompiledSingleMatchRequest {
            root: Arc::clone(root),
            address: address.clone(),
            owner: Arc::clone(owner),
            r#use: Arc::clone(_record(records, record.get("use")?)?),
            scope: _member(
                ProjectSingleMatchScope::ALL,
                ProjectSingleMatchScope::value,
                record.get("scope")?,
            )?,
            unit: _member(
                ProjectSingleMatchUnit::ALL,
                ProjectSingleMatchUnit::value,
                record.get("unit")?,
            )?,
            path,
            hop,
            input_pairs: record.get("pairs")?.clone(),
        };
        unique.insert(address.clone(), Arc::new(request));
    }
    requested
        .iter()
        .map(|value| {
            value
                .address()
                .and_then(|address| unique.get(address))
                .cloned()
                .ok_or(SchemaError::Python("KeyError"))
        })
        .collect()
}

/// py: `_project/project_single_match.py:448`. Original RIGHT_GLOBAL/RIGHT_LIMIT
/// applicability, over resolved stages.
pub fn _compiled_right_bounds(
    ir: &dyn crate::ports::CompiledIrBlock,
    address: &Address,
) -> Result<Vec<(ProjectSingleMatchProofKind, Vec<Arc<Record>>)>, SchemaError> {
    let records = &ir.completed().root.records;
    let mut address = address.clone();
    let mut retained: Vec<Arc<Record>> = Vec::new();
    let mut proofs = Vec::new();
    let mut seen: std::collections::HashSet<Address> = std::collections::HashSet::new();
    let at = |address: &Address| records.get(address).ok_or(SchemaError::Python("KeyError"));
    while address.kind != "source" {
        if seen.contains(&address) {
            return Err(SchemaError::Python("ValueError"));
        }
        let owner = at(&address)?.get("owner")?.clone();
        let mut limits: Vec<Arc<Record>> = Vec::new();
        let mut global_stage = None;
        let mut stop = false;
        while address.kind != "source" && *at(&address)?.get("owner")? == owner {
            if !seen.insert(address.clone()) {
                return Err(SchemaError::Python("ValueError"));
            }
            let record = Arc::clone(at(&address)?);
            retained.push(Arc::clone(&record));
            if address.kind == "result"
                && let Value::Int(limit) = record.get("limit")?
                && *limit <= 1
            {
                limits.push(Arc::clone(&record));
            }
            if address.kind == "aggregate" {
                global_stage = matches!(record.get("mode")?, Value::Str(mode) if mode == "global")
                    .then(|| Arc::clone(&record));
                stop = true;
                break;
            }
            if address.kind == "join" || address.kind == "set" {
                stop = true;
                break;
            }
            address = record
                .get("input")?
                .address()
                .ok_or(SchemaError::Python("AttributeError"))?
                .clone();
        }
        if global_stage.is_some() {
            proofs.push((ProjectSingleMatchProofKind::RightGlobal, retained.clone()));
        }
        for limit in limits {
            let mut roots = retained.clone();
            roots.push(Arc::clone(_record(records, limit.get("limit_literal")?)?));
            proofs.push((ProjectSingleMatchProofKind::RightLimit, roots));
        }
        if stop {
            break;
        }
    }
    Ok(proofs)
}

/// py: `_project/project_single_match.py:489`
pub fn compiled_boundary_proofs(
    ir: &dyn crate::ports::CompiledIrBlock,
    address: &Address,
) -> Result<Vec<Arc<CompiledSingleMatchProof>>, SchemaError> {
    use crate::_project::project_join_conditions::resolved_matching_keys;
    use pietto_project_base::_project::project_compiled_schema::{
        predicate_calls, predicate_equalities,
    };
    let records = &ir.completed().root.records;
    let operators = ir.operators();
    let join = records
        .get(address)
        .ok_or(SchemaError::Python("KeyError"))?;
    let right_use = _record(records, &_items(join.get("inputs")?)?[1])?;
    let producer = right_use
        .get("producer")?
        .address()
        .ok_or(SchemaError::Python("KeyError"))?;
    // `by_address[...]`: the last operator of that record address, as a dict keeps it.
    let right = operators
        .iter()
        .rev()
        .find(|operator| operator.record().address == *producer)
        .ok_or(SchemaError::Python("KeyError"))?
        .relational();
    // The schema helpers read the records by value and name records of the same map.
    let schema: pietto_project_base::_project::project_compiled_schema::Records = records
        .iter()
        .map(|(address, record)| ((**address).clone(), (**record).clone()))
        .collect();
    // The keys of the right input, as `key_matches` reaches them (PL.61 (1)).
    let right_keys = right.keys.clone();
    let proof = |kind, roots: Vec<CompiledSingleMatchRoot>| {
        Arc::new(CompiledSingleMatchProof {
            kind,
            boundaries: vec![address.clone()],
            roots,
            children: Vec::new(),
        })
    };
    let mut proofs = Vec::new();
    let equalities = _items(join.get("equalities")?)?;
    if !equalities.is_empty() {
        let positions = equalities
            .iter()
            .map(|equality| {
                let right = _record(records, _record(records, equality)?.get("right")?)?;
                match _record(records, right.get("port")?)?.get("ordinal")? {
                    Value::Int(ordinal) => Ok(*ordinal),
                    _ => Err(SchemaError::Python("TypeError")),
                }
            })
            .collect::<Result<Vec<i64>, SchemaError>>()?;
        let matched: Vec<_> = right
            .value_classes
            .iter()
            .filter(|class| {
                class
                    .members
                    .iter()
                    .any(|member| positions.contains(&member.field_position))
            })
            .cloned()
            .collect();
        let keys = resolved_matching_keys(&right_keys, &matched);
        if !keys.is_empty() {
            let kind = if matches!(join.get("predicate")?, Value::None) {
                ProjectSingleMatchProofKind::Relationship
            } else {
                ProjectSingleMatchProofKind::Refinement
            };
            let mut roots = vec![
                CompiledSingleMatchRoot::Record(Arc::clone(join)),
                CompiledSingleMatchRoot::Record(Arc::clone(right_use)),
            ];
            roots.extend(keys.into_iter().map(CompiledSingleMatchRoot::Key));
            for equality in equalities {
                roots.push(CompiledSingleMatchRoot::Record(Arc::clone(_record(
                    records, equality,
                )?)));
            }
            proofs.push(proof(kind, roots));
        }
    }
    let shared = |record: &Record| {
        records
            .get(&record.address)
            .cloned()
            .ok_or(SchemaError::Python("KeyError"))
    };
    let predicate_matches =
        crate::_project::project_current_joins::_compiled_predicate_matched_classes(
            &schema, join, right, 1,
        );
    let mut calls = Vec::new();
    for call in predicate_calls(&schema, join)? {
        if matches!(call.get("role")?, Value::Str(role) if role == "on") {
            calls.push(CompiledSingleMatchRoot::Record(shared(call)?));
        }
    }
    let equalities = predicate_equalities(&schema, join)?
        .into_iter()
        .map(|equality| shared(equality).map(CompiledSingleMatchRoot::Record))
        .collect::<Result<Vec<_>, _>>()?;
    for key in resolved_matching_keys(&right_keys, &predicate_matches) {
        let mut roots = vec![
            CompiledSingleMatchRoot::Record(Arc::clone(join)),
            CompiledSingleMatchRoot::Record(Arc::clone(right_use)),
            CompiledSingleMatchRoot::Key(key),
        ];
        roots.extend(calls.iter().cloned());
        roots.extend(equalities.iter().cloned());
        proofs.push(proof(ProjectSingleMatchProofKind::MatchedKey, roots));
    }
    for (kind, bounds) in _compiled_right_bounds(ir, producer)? {
        let mut roots = vec![CompiledSingleMatchRoot::Record(Arc::clone(right_use))];
        roots.extend(bounds.into_iter().map(CompiledSingleMatchRoot::Record));
        proofs.push(proof(kind, roots));
    }
    Ok(proofs)
}

/// py: `_project/project_single_match.py:550`. Derive fresh proof state from complete current
/// typed properties.
pub fn assess_compiled_requests(
    ir: &dyn crate::ports::CompiledIrBlock,
) -> Result<Vec<Arc<CompiledSingleMatchAssessment>>, SchemaError> {
    let completed = ir.completed();
    let records = &completed.root.records;
    let mut ordered = completed
        .single_match_requests
        .iter()
        .enumerate()
        .map(|(position, request)| match request.r#use.get("position")? {
            Value::Int(key) => Ok((*key, position, request)),
            _ => Err(SchemaError::Python("TypeError")),
        })
        .collect::<Result<Vec<_>, SchemaError>>()?;
    ordered.sort_by_key(|(key, position, _)| (*key, *position));
    let mut assessments: IndexMap<Address, Arc<CompiledSingleMatchAssessment>> = IndexMap::new();
    for (_, _, request) in &ordered {
        if assessments.contains_key(&request.address) {
            continue;
        }
        let all = _items(request.r#use.get("boundaries")?)?;
        let boundaries: Vec<Address> = if request.scope == ProjectSingleMatchScope::PathHop {
            let hop = request
                .hop
                .as_ref()
                .and_then(Value::tuple)
                .ok_or(SchemaError::Python("TypeError"))?;
            let Some(Value::Int(index)) = hop.get(1) else {
                return Err(SchemaError::Python("IndexError"));
            };
            let boundary = usize::try_from(*index)
                .ok()
                .and_then(|index| all.get(index))
                .ok_or(SchemaError::Python("IndexError"))?;
            vec![
                boundary
                    .address()
                    .ok_or(SchemaError::Python("KeyError"))?
                    .clone(),
            ]
        } else {
            all.iter()
                .map(|value| {
                    value
                        .address()
                        .cloned()
                        .ok_or(SchemaError::Python("KeyError"))
                })
                .collect::<Result<_, _>>()?
        };
        let pairs = boundaries
            .iter()
            .map(|address| {
                let record = records
                    .get(address)
                    .ok_or(SchemaError::Python("KeyError"))?;
                Ok(record.get("inputs")?.clone())
            })
            .collect::<Result<Vec<Value>, SchemaError>>()?;
        if Value::Tuple(pairs.clone()) != request.input_pairs {
            return Err(SchemaError::Python("ValueError"));
        }
        let per_boundary = boundaries
            .iter()
            .map(|address| compiled_boundary_proofs(ir, address))
            .collect::<Result<Vec<_>, _>>()?;
        let proofs = if request.scope == ProjectSingleMatchScope::WholePath {
            if per_boundary.iter().all(|group| !group.is_empty()) {
                let mut roots: Vec<CompiledSingleMatchRoot> = request
                    .path
                    .iter()
                    .cloned()
                    .map(CompiledSingleMatchRoot::Record)
                    .collect();
                for address in &boundaries {
                    let record = records
                        .get(address)
                        .ok_or(SchemaError::Python("KeyError"))?;
                    roots.push(CompiledSingleMatchRoot::Record(Arc::clone(record)));
                }
                vec![Arc::new(CompiledSingleMatchProof {
                    kind: ProjectSingleMatchProofKind::WholePath,
                    boundaries: boundaries.clone(),
                    roots,
                    children: per_boundary.into_iter().flatten().collect(),
                })]
            } else {
                Vec::new()
            }
        } else {
            per_boundary.into_iter().next().unwrap_or_default()
        };
        let state = if proofs.is_empty() {
            ProjectSingleMatchState::LegalUnproved
        } else {
            ProjectSingleMatchState::Proved
        };
        assessments.insert(
            request.address.clone(),
            Arc::new(CompiledSingleMatchAssessment {
                request: Arc::clone(request),
                joins: boundaries,
                input_pairs: pairs,
                proofs,
                state,
            }),
        );
    }
    Ok(ordered
        .iter()
        .map(|(_, _, request)| Arc::clone(&assessments[&request.address]))
        .collect())
}
