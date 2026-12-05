//! Mirror of `pietto._project.project_relationship_uses` (`src/pietto/_project/project_relationship_uses.py`, 745 lines; Pietto 191f0eed).
//!
//! Private authored JOIN uses over exact Project authority. A use records each
//! authored JOIN occurrence of a join-bearing owner with its exact relation
//! bindings; no relationship joins by itself, so a use is never concrete.
//! Python's `raise ValueError(msg)` on an invariant is `panic!("ValueError: msg")`
//! here (no caller catches these); `type(x) is C` checks the Rust types make
//! impossible are dropped.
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

use pietto_ast::ast_nodes::{Ast, AuthoredJoinKind, Definition, FromClause, Id, JoinClause};

use crate::_project::model::{ProjectDeclarationOccurrenceIdentity, ProjectSemanticResult};
use crate::_project::module_carrier::ProjectCompilationMode;
use crate::_project::module_catalog::{ProjectDeclarationOccurrence, ProjectModuleCatalog};
use crate::_project::module_relation_resolution::{
    ProjectModuleRelationResolutionEnvironment, ProjectModuleRelationResolutionIssue,
    ProjectModuleRelationResolutionIssueStatus, ProjectResolvedModuleRelationSymbol,
};
use crate::_project::project_ir_properties::ProjectIRCurrentRowShape;
use crate::_project::project_ir_relational_properties::{
    ProjectIROutputRelationalProperties, ProjectIRRelationalPropertyStage,
    ProjectIRRelationalRowOutput,
};
use crate::py::{
    DefinitionOrValuesRelationDefEtcab6652, FromClauseOrJoinClause, TableDefOrQueryDef,
};

/// py: `_project/project_relationship_uses.py:51`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectJoinUseState {
    /// `CONCRETE`
    Concrete,
    /// `UNKNOWN`
    Unknown,
    /// `BLOCKED`
    Blocked,
    /// `AMBIGUOUS`
    Ambiguous,
}
impl ProjectJoinUseState {
    pub const ALL: &'static [Self] = &[
        Self::Concrete,
        Self::Unknown,
        Self::Blocked,
        Self::Ambiguous,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::Concrete => "concrete",
            Self::Unknown => "unknown",
            Self::Blocked => "blocked",
            Self::Ambiguous => "ambiguous",
        }
    }
}
impl PartialOrd for ProjectJoinUseState {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectJoinUseState {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_relationship_uses.py:60`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectJoinUseIssueKind {
    /// `SYNTAX_UNSUPPORTED`
    SyntaxUnsupported,
    /// `UNKNOWN_SOURCE_BINDING`
    UnknownSourceBinding,
    /// `BLOCKED_SOURCE_BINDING`
    BlockedSourceBinding,
    /// `UNKNOWN_TARGET_RELATION`
    UnknownTargetRelation,
    /// `AMBIGUOUS_TARGET_RELATION`
    AmbiguousTargetRelation,
    /// `BLOCKED_TARGET_RELATION`
    BlockedTargetRelation,
}
impl ProjectJoinUseIssueKind {
    pub const ALL: &'static [Self] = &[
        Self::SyntaxUnsupported,
        Self::UnknownSourceBinding,
        Self::BlockedSourceBinding,
        Self::UnknownTargetRelation,
        Self::AmbiguousTargetRelation,
        Self::BlockedTargetRelation,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::SyntaxUnsupported => "syntax_unsupported",
            Self::UnknownSourceBinding => "unknown_source_binding",
            Self::BlockedSourceBinding => "blocked_source_binding",
            Self::UnknownTargetRelation => "unknown_target_relation",
            Self::AmbiguousTargetRelation => "ambiguous_target_relation",
            Self::BlockedTargetRelation => "blocked_target_relation",
        }
    }
}
impl PartialOrd for ProjectJoinUseIssueKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectJoinUseIssueKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_relationship_uses.py:71` (`_ISSUE_STATES[kind]`)
pub fn _issue_state(kind: ProjectJoinUseIssueKind) -> ProjectJoinUseState {
    use ProjectJoinUseIssueKind as K;
    match kind {
        K::SyntaxUnsupported | K::BlockedSourceBinding | K::BlockedTargetRelation => {
            ProjectJoinUseState::Blocked
        }
        K::UnknownSourceBinding | K::UnknownTargetRelation => ProjectJoinUseState::Unknown,
        K::AmbiguousTargetRelation => ProjectJoinUseState::Ambiguous,
    }
}

/// py: `_project/project_relationship_uses.py:80`
pub const _AMBIGUOUS_RELATION_ISSUES: &[ProjectModuleRelationResolutionIssueStatus] = &[
    ProjectModuleRelationResolutionIssueStatus::AmbiguousLocalRelationName,
    ProjectModuleRelationResolutionIssueStatus::LetRelationNameCollision,
];

/// py: `_project/project_relationship_uses.py:86`
pub const _BLOCKED_RELATION_ISSUES: &[ProjectModuleRelationResolutionIssueStatus] = &[
    ProjectModuleRelationResolutionIssueStatus::LocalRelationCycle,
    ProjectModuleRelationResolutionIssueStatus::ModuleGraphCycleBlocked,
    ProjectModuleRelationResolutionIssueStatus::ModuleDiagnosticBlocked,
    ProjectModuleRelationResolutionIssueStatus::TypeSourceDiagnosticBlocked,
];

/// py: `_project/project_relationship_uses.py:96`
pub fn _require_position(value: i64, label: &str) {
    if value < 0 {
        panic!("ValueError: {label} must be an exact non-negative position.");
    }
}

/// py: `_project/project_relationship_uses.py:101`
pub fn _owner_identity(
    owner: &Arc<ProjectDeclarationOccurrence>,
) -> Arc<ProjectDeclarationOccurrenceIdentity> {
    crate::_project::model::project_declaration_occurrence_identity(owner)
}

/// py: `_project/project_relationship_uses.py:107`
pub fn _derived_definition(owner: &Arc<ProjectDeclarationOccurrence>) -> TableDefOrQueryDef {
    match &owner.definition {
        DefinitionOrValuesRelationDefEtcab6652::Definition(Definition::TableDef(id)) => {
            TableDefOrQueryDef::TableDef(*id)
        }
        DefinitionOrValuesRelationDefEtcab6652::Definition(Definition::QueryDef(id)) => {
            TableDefOrQueryDef::QueryDef(*id)
        }
        _ => panic!("ValueError: JOIN authority requires a table or query owner."),
    }
}

/// The `from_clause` and `join_clauses` a `TableDef` or `QueryDef` shares.
pub fn _from_and_joins(
    ast: &Ast,
    definition: &TableDefOrQueryDef,
) -> (Id<FromClause>, Vec<Id<JoinClause>>) {
    match definition {
        TableDefOrQueryDef::TableDef(id) => {
            let node = ast.get(*id);
            (node.from_clause, node.join_clauses.clone())
        }
        TableDefOrQueryDef::QueryDef(id) => {
            let node = ast.get(*id);
            (node.from_clause, node.join_clauses.clone())
        }
    }
}

/// `binding_name or source_name` of a FROM clause.
pub fn _from_binding_name(ast: &Ast, from_clause: Id<FromClause>) -> String {
    let site = ast.get(from_clause);
    match &site.binding_name {
        Some(name) if !name.is_empty() => name.clone(),
        _ => site.source_name.clone(),
    }
}

/// py: `_project/project_relationship_uses.py:116`
pub fn _is_join_bearing(ast: &Ast, owner: &Arc<ProjectDeclarationOccurrence>) -> bool {
    match &owner.definition {
        DefinitionOrValuesRelationDefEtcab6652::Definition(Definition::TableDef(id)) => {
            !ast.get(*id).join_clauses.is_empty()
        }
        DefinitionOrValuesRelationDefEtcab6652::Definition(Definition::QueryDef(id)) => {
            !ast.get(*id).join_clauses.is_empty()
        }
        _ => false,
    }
}

/// py: `_project/project_relationship_uses.py:124`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectRelationBindingIdentity {
    pub owner: Arc<ProjectDeclarationOccurrenceIdentity>,
    pub binding_position: i64,
}
impl ProjectRelationBindingIdentity {
    /// py: line 130
    pub fn __post_init__(&self) {
        _require_position(self.binding_position, "Relation binding");
    }
}

/// py: `_project/project_relationship_uses.py:137`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectJoinUseIdentity {
    pub owner: Arc<ProjectDeclarationOccurrenceIdentity>,
    pub join_position: i64,
}
impl ProjectJoinUseIdentity {
    /// py: line 143
    pub fn __post_init__(&self) {
        _require_position(self.join_position, "JOIN use");
    }
}

/// py: `_project/project_relationship_uses.py:150`
#[derive(Clone)]
pub struct ProjectRelationBindingOccurrence {
    pub identity: Arc<ProjectRelationBindingIdentity>,
    pub owner: Arc<ProjectDeclarationOccurrence>,
    pub site: FromClauseOrJoinClause,
    pub name: String,
    pub relation_name: String,
    pub state: ProjectJoinUseState,
    pub target: Option<Arc<ProjectResolvedModuleRelationSymbol>>,
    pub output: Option<Arc<ProjectIROutputRelationalProperties>>,
    pub relation_issues: Vec<Arc<ProjectModuleRelationResolutionIssue>>,
}
impl ProjectRelationBindingOccurrence {
    /// py: line 169
    pub fn __post_init__(&self, ast: &Ast) {
        if self.identity.owner != _owner_identity(&self.owner) {
            panic!("ValueError: Relation binding must retain its exact owner.");
        }
        let (from_clause, join_clauses) = _from_and_joins(ast, &_derived_definition(&self.owner));
        let (expected_site, expected_name, expected_relation) =
            if self.identity.binding_position == 0 {
                (
                    FromClauseOrJoinClause::FromClause(from_clause),
                    _from_binding_name(ast, from_clause),
                    ast.get(from_clause).source_name.clone(),
                )
            } else {
                let position = (self.identity.binding_position - 1) as usize;
                if position >= join_clauses.len() {
                    panic!("ValueError: JOIN binding position is outside its owner.");
                }
                let site = ast.get(join_clauses[position]);
                (
                    FromClauseOrJoinClause::JoinClause(join_clauses[position]),
                    site.target_binding_name.clone(),
                    site.target_relation_name.clone(),
                )
            };
        if self.site != expected_site
            || self.name != expected_name
            || self.relation_name != expected_relation
        {
            panic!("ValueError: Relation binding must retain exact source order and names.");
        }
        if let Some(target) = &self.target
            && target.local_name != self.relation_name
        {
            panic!("ValueError: Relation binding target must use the authored lookup.");
        }
        if self.state == ProjectJoinUseState::Concrete {
            let (Some(target), Some(output)) = (&self.target, &self.output) else {
                panic!("ValueError: Concrete relation binding requires target and output.");
            };
            let exact = match &output.output {
                ProjectIRRelationalRowOutput::ProjectIRRelationRowOutput(row) => {
                    match &row.row_shape {
                        ProjectIRCurrentRowShape::ProjectIRRowShape(shape) => {
                            Arc::ptr_eq(&shape.evidence.owner, &target.target_occurrence)
                        }
                        _ => false,
                    }
                }
                _ => false,
            };
            if !exact {
                panic!("ValueError: Concrete relation binding output must match its exact target.");
            }
        } else if self.output.is_some() {
            panic!("ValueError: Non-concrete relation binding cannot expose an output.");
        }
    }
}

/// py: `_project/project_relationship_uses.py:229`
///
/// Python compares and hashes only `kind` and `state` (`site` and `causes`
/// are `compare=False`). Every cause is a relation binding occurrence.
#[derive(Clone)]
pub struct ProjectJoinUseIssue {
    pub kind: ProjectJoinUseIssueKind,
    pub state: ProjectJoinUseState,
    pub site: Id<JoinClause>,
    pub causes: Vec<Arc<ProjectRelationBindingOccurrence>>,
}
impl PartialEq for ProjectJoinUseIssue {
    fn eq(&self, other: &Self) -> bool {
        self.kind == other.kind && self.state == other.state
    }
}
impl Eq for ProjectJoinUseIssue {}
impl std::hash::Hash for ProjectJoinUseIssue {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.kind.hash(state);
        self.state.hash(state);
    }
}
impl ProjectJoinUseIssue {
    /// py: line 239
    pub fn __post_init__(&self) {
        if self.state != _issue_state(self.kind) {
            panic!("ValueError: JOIN-use issue kind and state disagree.");
        }
    }
}

/// py: `_project/project_relationship_uses.py:250`
pub fn _dominant_state(issues: &[Arc<ProjectJoinUseIssue>]) -> ProjectJoinUseState {
    let has = |state| issues.iter().any(|issue| issue.state == state);
    if has(ProjectJoinUseState::Ambiguous) {
        return ProjectJoinUseState::Ambiguous;
    }
    if has(ProjectJoinUseState::Blocked) {
        return ProjectJoinUseState::Blocked;
    }
    if has(ProjectJoinUseState::Unknown) {
        return ProjectJoinUseState::Unknown;
    }
    panic!("ValueError: Non-concrete JOIN use requires typed issues.");
}

/// py: `_project/project_relationship_uses.py:262`
#[derive(Clone)]
pub struct ProjectNonConcreteJoinUse {
    pub identity: Arc<ProjectJoinUseIdentity>,
    pub owner: Arc<ProjectDeclarationOccurrence>,
    pub clause: Id<JoinClause>,
    pub target_binding: Arc<ProjectRelationBindingOccurrence>,
    pub state: ProjectJoinUseState,
    pub issues: Vec<Arc<ProjectJoinUseIssue>>,
}
impl ProjectNonConcreteJoinUse {
    /// py: line 272
    pub fn __post_init__(&self, ast: &Ast) {
        _validate_use_site(ast, &self.identity, &self.owner, self.clause);
        if !Arc::ptr_eq(&self.target_binding.owner, &self.owner)
            || self.target_binding.identity.binding_position != self.identity.join_position + 1
        {
            panic!("ValueError: Non-concrete JOIN bindings must match authored order.");
        }
        if self.issues.is_empty()
            || self.state == ProjectJoinUseState::Concrete
            || self.state != _dominant_state(&self.issues)
        {
            panic!("ValueError: Non-concrete JOIN use requires exact causal state.");
        }
        if self.issues.iter().any(|issue| issue.site != self.clause) {
            panic!("ValueError: Non-concrete JOIN issues must retain exact authored sites.");
        }
    }
    /// py: line 296
    pub fn kind(&self, ast: &Ast) -> AuthoredJoinKind {
        ast.get(self.clause).kind
    }
}

/// py: `_project/project_relationship_uses.py:300`
pub fn _validate_use_site(
    ast: &Ast,
    identity: &Arc<ProjectJoinUseIdentity>,
    owner: &Arc<ProjectDeclarationOccurrence>,
    clause: Id<JoinClause>,
) {
    if identity.owner != _owner_identity(owner) {
        panic!("ValueError: JOIN use must retain its exact owner.");
    }
    let (_, join_clauses) = _from_and_joins(ast, &_derived_definition(owner));
    let position = identity.join_position as usize;
    if position >= join_clauses.len() || join_clauses[position] != clause {
        panic!("ValueError: JOIN use must retain exact authored order.");
    }
}

/// py: `_project/project_relationship_uses.py:320`
#[derive(Clone)]
pub struct ProjectRelationJoinUseLedger {
    pub owner: Arc<ProjectDeclarationOccurrence>,
    pub bindings: Vec<Arc<ProjectRelationBindingOccurrence>>,
    pub uses: Vec<Arc<ProjectNonConcreteJoinUse>>,
}
impl ProjectRelationJoinUseLedger {
    /// py: line 327
    pub fn __post_init__(&self, ast: &Ast) {
        let (_, join_clauses) = _from_and_joins(ast, &_derived_definition(&self.owner));
        if join_clauses.is_empty() {
            panic!("ValueError: JOIN-use ledger requires a join-bearing relation owner.");
        }
        if self.bindings.len() != join_clauses.len() + 1
            || self.bindings.iter().enumerate().any(|(position, binding)| {
                !Arc::ptr_eq(&binding.owner, &self.owner)
                    || binding.identity.binding_position != position as i64
            })
        {
            panic!("ValueError: JOIN-use ledger must retain every binding in order.");
        }
        if self.uses.len() != join_clauses.len()
            || self
                .uses
                .iter()
                .zip(&join_clauses)
                .enumerate()
                .any(|(position, (r#use, clause))| {
                    !Arc::ptr_eq(&r#use.owner, &self.owner)
                        || r#use.identity.join_position != position as i64
                        || r#use.clause != *clause
                })
        {
            panic!("ValueError: JOIN-use ledger must retain every authored JOIN in order.");
        }
        for (position, r#use) in self.uses.iter().enumerate() {
            if !Arc::ptr_eq(&r#use.target_binding, &self.bindings[position + 1]) {
                panic!("ValueError: JOIN use must retain its exact target binding.");
            }
        }
    }
}

/// py: `_project/project_relationship_uses.py:354`
#[derive(Clone)]
pub struct ProjectRelationshipUseSet {
    pub semantic_result: Arc<ProjectSemanticResult>,
    pub relational: Arc<ProjectIRRelationalPropertyStage>,
    pub ledgers: Vec<Arc<ProjectRelationJoinUseLedger>>,
}
impl ProjectRelationshipUseSet {
    /// py: line 365
    pub fn __post_init__(&self, ast: &Ast) {
        let semantic = &self.semantic_result;
        let same_facts = match &semantic.module_semantic_facts {
            Some(facts) => Arc::ptr_eq(&self.relational.stage().project_plan.semantic_facts, facts),
            None => false,
        };
        if semantic.compilation_mode != ProjectCompilationMode::ExplicitModules
            || semantic.module_relation_resolutions.is_none()
            || !same_facts
        {
            panic!("ValueError: JOIN uses require one exact semantic snapshot.");
        }
        let Some(catalogs) = &semantic.module_catalogs else {
            panic!("ValueError: JOIN uses require exact module catalog authority.");
        };
        let expected: Vec<Arc<ProjectDeclarationOccurrence>> = catalogs
            .catalogs
            .iter()
            .flat_map(|catalog| catalog.relation_owners())
            .filter(|occurrence| _is_join_bearing(ast, occurrence))
            .collect();
        if self.ledgers.len() != expected.len()
            || self
                .ledgers
                .iter()
                .zip(&expected)
                .any(|(ledger, owner)| !Arc::ptr_eq(&ledger.owner, owner))
        {
            panic!("ValueError: JOIN-use ledgers must retain module/declaration order.");
        }
    }
    /// py: line 393
    pub fn uses(&self) -> Vec<Arc<ProjectNonConcreteJoinUse>> {
        self.ledgers
            .iter()
            .flat_map(|ledger| ledger.uses.iter().cloned())
            .collect()
    }
}

/// py: `_project/project_relationship_uses.py:397`
pub fn _relation_issues(
    environment: &Arc<ProjectModuleRelationResolutionEnvironment>,
    owner: &Arc<ProjectDeclarationOccurrence>,
    name: &str,
    site: Option<Id<FromClause>>,
) -> Vec<Arc<ProjectModuleRelationResolutionIssue>> {
    let scoped: Vec<Arc<ProjectModuleRelationResolutionIssue>> = environment
        .find_scoped_issues(owner, name)
        .into_iter()
        .filter(|issue| {
            issue.status != ProjectModuleRelationResolutionIssueStatus::UnknownDirectField
        })
        .collect();
    environment
        .issues
        .iter()
        .filter(|issue| {
            let at_site = match (site, &issue.reference) {
                (Some(site), Some(reference)) => reference.from_clause == site,
                _ => false,
            };
            at_site || scoped.iter().any(|item| Arc::ptr_eq(item, issue))
        })
        .cloned()
        .collect()
}

/// py: `_project/project_relationship_uses.py:421`
pub fn _state_from_relation_issues(
    issues: &[Arc<ProjectModuleRelationResolutionIssue>],
) -> ProjectJoinUseState {
    let any_in = |set: &[ProjectModuleRelationResolutionIssueStatus]| {
        issues.iter().any(|issue| set.contains(&issue.status))
    };
    if any_in(_AMBIGUOUS_RELATION_ISSUES) {
        return ProjectJoinUseState::Ambiguous;
    }
    if any_in(_BLOCKED_RELATION_ISSUES) {
        return ProjectJoinUseState::Blocked;
    }
    ProjectJoinUseState::Unknown
}

/// py: `_project/project_relationship_uses.py:432`
pub fn _final_output(
    relational: &Arc<ProjectIRRelationalPropertyStage>,
    target: &Arc<ProjectResolvedModuleRelationSymbol>,
) -> Option<Arc<ProjectIROutputRelationalProperties>> {
    let fragments: Vec<_> = relational
        .stage()
        .project_plan
        .concrete_fragments()
        .into_iter()
        .filter(|fragment| Arc::ptr_eq(&fragment.semantic_facts().owner, &target.target_occurrence))
        .collect();
    if fragments.is_empty() {
        return None;
    }
    if fragments.len() != 1 {
        panic!("ValueError: Relation binding has multiple concrete Project IR roots.");
    }
    let matches: Vec<_> = relational
        .outputs
        .iter()
        .filter(|output| match &output.output {
            ProjectIRRelationalRowOutput::ProjectIRRelationRowOutput(row) => {
                Arc::ptr_eq(row, &fragments[0].root_relation_output)
            }
            _ => false,
        })
        .cloned()
        .collect();
    if matches.len() != 1 {
        panic!("ValueError: Relation binding requires one exact final output.");
    }
    matches.into_iter().next()
}

/// py: `_project/project_relationship_uses.py:455`
pub fn _binding(
    ast: &Ast,
    owner: &Arc<ProjectDeclarationOccurrence>,
    position: i64,
    environment: &Arc<ProjectModuleRelationResolutionEnvironment>,
    relational: &Arc<ProjectIRRelationalPropertyStage>,
    duplicate: bool,
    catalog: Option<&Arc<ProjectModuleCatalog>>,
) -> Arc<ProjectRelationBindingOccurrence> {
    let (from_clause, join_clauses) = _from_and_joins(ast, &_derived_definition(owner));
    let (site, name, relation_name, targets, issues);
    if position == 0 {
        site = FromClauseOrJoinClause::FromClause(from_clause);
        name = _from_binding_name(ast, from_clause);
        relation_name = ast.get(from_clause).source_name.clone();
        targets = environment
            .find_from_clause(ast, from_clause)
            .into_iter()
            .map(|item| item.target_symbol.clone())
            .collect::<Vec<_>>();
        issues = _relation_issues(environment, owner, &relation_name, Some(from_clause));
    } else {
        let join = join_clauses[(position - 1) as usize];
        site = FromClauseOrJoinClause::JoinClause(join);
        name = ast.get(join).target_binding_name.clone();
        relation_name = ast.get(join).target_relation_name.clone();
        // An Unnest JOIN reads its occurrence by identity (D-S05-1); no
        // scoped name lookup reaches it, nor its name another relation.
        let unnest = catalog.and_then(|catalog| catalog.find_unnest(ast, owner, join));
        if let Some(unnest) = unnest {
            targets = environment.find_unnest_symbol(&unnest);
            issues = Vec::new();
        } else {
            targets = environment.find_scoped_relation_name(owner, &relation_name);
            issues = _relation_issues(environment, owner, &relation_name, None);
        }
    }
    let target = if targets.len() == 1 {
        Some(targets[0].clone())
    } else {
        None
    };
    let output = target
        .as_ref()
        .and_then(|target| _final_output(relational, target));
    let state = if duplicate || targets.len() > 1 {
        ProjectJoinUseState::Ambiguous
    } else if target.is_none() {
        _state_from_relation_issues(&issues)
    } else if output.is_none() {
        ProjectJoinUseState::Blocked
    } else {
        ProjectJoinUseState::Concrete
    };
    let identity = ProjectRelationBindingIdentity {
        owner: _owner_identity(owner),
        binding_position: position,
    };
    identity.__post_init__();
    let binding = ProjectRelationBindingOccurrence {
        identity: Arc::new(identity),
        owner: owner.clone(),
        site,
        name,
        relation_name,
        state,
        target,
        output: if state == ProjectJoinUseState::Concrete {
            output
        } else {
            None
        },
        relation_issues: issues,
    };
    binding.__post_init__(ast);
    Arc::new(binding)
}

/// py: `_project/project_relationship_uses.py:511`
pub fn _issue(
    kind: ProjectJoinUseIssueKind,
    site: Id<JoinClause>,
    causes: &[Arc<ProjectRelationBindingOccurrence>],
) -> Arc<ProjectJoinUseIssue> {
    let issue = ProjectJoinUseIssue {
        kind,
        state: _issue_state(kind),
        site,
        causes: causes.to_vec(),
    };
    issue.__post_init__();
    Arc::new(issue)
}

/// py: `_project/project_relationship_uses.py:524`
pub fn _target_issue(
    binding: &Arc<ProjectRelationBindingOccurrence>,
    clause: Id<JoinClause>,
) -> Arc<ProjectJoinUseIssue> {
    let kind = match binding.state {
        ProjectJoinUseState::Unknown => ProjectJoinUseIssueKind::UnknownTargetRelation,
        ProjectJoinUseState::Blocked => ProjectJoinUseIssueKind::BlockedTargetRelation,
        ProjectJoinUseState::Ambiguous => ProjectJoinUseIssueKind::AmbiguousTargetRelation,
        // Python's `kinds[binding.state]` raises KeyError; callers never pass a concrete target.
        ProjectJoinUseState::Concrete => {
            panic!("KeyError: <ProjectJoinUseState.CONCRETE: 'concrete'>")
        }
    };
    _issue(kind, clause, std::slice::from_ref(binding))
}

/// py: `_project/project_relationship_uses.py:537`
///
/// Classify the authored JOIN: CROSS is M5, a JOIN with `on` M3, and a JOIN
/// without `on` M1, which no relationship joins by itself.
pub fn project_join_mode(ast: &Ast, clause: Id<JoinClause>) -> String {
    let clause = ast.get(clause);
    let mode = if clause.kind == AuthoredJoinKind::Cross {
        "M5"
    } else if clause.on_clause.is_none() {
        "M1"
    } else {
        "M3"
    };
    mode.to_owned()
}

/// py: `_project/project_relationship_uses.py:545`
pub fn project_join_combination_error(ast: &Ast, clause: Id<JoinClause>) -> Option<String> {
    let clause = ast.get(clause);
    // `ASOF_KINDS` is `(AuthoredJoinKind.LEFT, AuthoredJoinKind.INNER)` (`_asof_join.py:42`).
    if clause.asof
        && !matches!(
            clause.kind,
            AuthoredJoinKind::Left | AuthoredJoinKind::Inner
        )
    {
        return Some(pietto_semantic::_asof_join::ASOF_KIND_MESSAGE.to_owned());
    }
    if clause.kind == AuthoredJoinKind::Cross && clause.on_clause.is_some() {
        return Some("CROSS JOIN cannot have ON or VIA.".to_owned());
    }
    None
}

/// py: `_project/project_relationship_uses.py:553`
///
/// Keep structural dependencies distinct from accumulated-row visibility.
pub fn project_join_binding_visible(
    ast: &Ast,
    binding: &Arc<ProjectRelationBindingOccurrence>,
    prior_uses: &[Arc<ProjectNonConcreteJoinUse>],
) -> bool {
    !prior_uses.iter().any(|r#use| {
        Arc::ptr_eq(&r#use.target_binding, binding)
            && matches!(
                r#use.kind(ast),
                AuthoredJoinKind::Semi | AuthoredJoinKind::Anti
            )
    })
}

/// py: `_project/project_relationship_uses.py:565`
///
/// The earlier bindings a JOIN may read its source rows from.
pub fn project_join_visible_bindings(
    ast: &Ast,
    ledger: &Arc<ProjectRelationJoinUseLedger>,
    r#use: &Arc<ProjectNonConcreteJoinUse>,
) -> Vec<Arc<ProjectRelationBindingOccurrence>> {
    if !ledger
        .uses
        .iter()
        .any(|retained| Arc::ptr_eq(r#use, retained))
    {
        panic!("ValueError: Pre-match source requires its exact JOIN ledger.");
    }
    let position = r#use.identity.join_position as usize;
    let prior = &ledger.uses[..position.min(ledger.uses.len())];
    ledger.bindings[..(position + 1).min(ledger.bindings.len())]
        .iter()
        .filter(|binding| project_join_binding_visible(ast, binding, prior))
        .cloned()
        .collect()
}

/// py: `_project/project_relationship_uses.py:580`
///
/// Every visible earlier binding whose relation is not resolved, in binding
/// order, while the JOIN's target is concrete: such a binding keeps a JOIN
/// without `on` from naming the inputs it would match. Empty while the
/// target is not concrete.
pub fn project_join_blocking_bindings(
    ast: &Ast,
    ledger: &Arc<ProjectRelationJoinUseLedger>,
    r#use: &Arc<ProjectNonConcreteJoinUse>,
) -> Vec<Arc<ProjectRelationBindingOccurrence>> {
    if r#use.target_binding.output.is_none() {
        return Vec::new();
    }
    project_join_visible_bindings(ast, ledger, r#use)
        .into_iter()
        .filter(|binding| binding.output.is_none() && binding.target.is_none())
        .collect()
}

/// `a is b` over two optional references.
fn _same<T>(a: &Option<Arc<T>>, b: &Option<Arc<T>>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
        _ => false,
    }
}

/// py: `_project/project_relationship_uses.py:596`
///
/// Rebind pre-match inputs to existing exact resolution/output authority.
pub fn validate_project_join_input_bindings(
    ast: &Ast,
    roots: &Arc<ProjectRelationshipUseSet>,
    ledger: &Arc<ProjectRelationJoinUseLedger>,
) {
    if !roots
        .ledgers
        .iter()
        .any(|retained| Arc::ptr_eq(ledger, retained))
    {
        panic!("ValueError: Pre-match bindings require their exact ledger.");
    }
    let Some(resolutions) = &roots.semantic_result.module_relation_resolutions else {
        panic!("ValueError: Pre-match bindings require exact module resolutions.");
    };
    let module_path = &ledger.owner.identity.module_path;
    let environments = resolutions.find_module_path(module_path);
    if environments.len() != 1 {
        panic!("ValueError: Pre-match bindings require one exact module environment.");
    }
    let names: Vec<&str> = ledger
        .bindings
        .iter()
        .map(|binding| binding.name.as_str())
        .collect();
    let local = match &roots.semantic_result.module_catalogs {
        None => Vec::new(),
        Some(catalogs) => catalogs.find_module_path(module_path),
    };
    for (position, binding) in ledger.bindings.iter().enumerate() {
        let expected = _binding(
            ast,
            &ledger.owner,
            position as i64,
            &environments[0],
            &roots.relational,
            names.iter().filter(|name| **name == binding.name).count() > 1,
            if local.len() == 1 {
                Some(&local[0])
            } else {
                None
            },
        );
        if !_same(&binding.target, &expected.target)
            || !_same(&binding.output, &expected.output)
            || binding.state != expected.state
            || binding.relation_issues.len() != expected.relation_issues.len()
            || binding
                .relation_issues
                .iter()
                .zip(&expected.relation_issues)
                .any(|(actual, retained)| !Arc::ptr_eq(actual, retained))
        {
            panic!("ValueError: Pre-match binding must retain exact resolved input authority.");
        }
    }
}

/// py: `_project/project_relationship_uses.py:641`
pub fn _build_use(
    ast: &Ast,
    owner: &Arc<ProjectDeclarationOccurrence>,
    position: i64,
    bindings: &[Arc<ProjectRelationBindingOccurrence>],
    prior_uses: &[Arc<ProjectNonConcreteJoinUse>],
) -> Arc<ProjectNonConcreteJoinUse> {
    let (_, join_clauses) = _from_and_joins(ast, &_derived_definition(owner));
    let index = position as usize;
    let clause = join_clauses[index];
    let identity = ProjectJoinUseIdentity {
        owner: _owner_identity(owner),
        join_position: position,
    };
    identity.__post_init__();
    let target = &bindings[index + 1];
    let issues = if pietto_semantic::_flat_relational_admission::unsupported_join(ast, clause) {
        vec![_issue(
            ProjectJoinUseIssueKind::SyntaxUnsupported,
            clause,
            &[],
        )]
    } else if target.state != ProjectJoinUseState::Concrete {
        vec![_target_issue(target, clause)]
    } else {
        // An INNER or LEFT JOIN without `on`: it retains every earlier binding
        // it could have read, or every one whose relation is not resolved.
        let visible: Vec<_> = bindings[..index + 1]
            .iter()
            .filter(|binding| project_join_binding_visible(ast, binding, prior_uses))
            .cloned()
            .collect();
        let blocking: Vec<_> = visible
            .iter()
            .filter(|binding| binding.output.is_none() && binding.target.is_none())
            .cloned()
            .collect();
        vec![if blocking.is_empty() {
            _issue(
                ProjectJoinUseIssueKind::UnknownSourceBinding,
                clause,
                &visible,
            )
        } else {
            _issue(
                ProjectJoinUseIssueKind::BlockedSourceBinding,
                clause,
                &blocking,
            )
        }]
    };
    let r#use = ProjectNonConcreteJoinUse {
        identity: Arc::new(identity),
        owner: owner.clone(),
        clause,
        target_binding: target.clone(),
        state: _dominant_state(&issues),
        issues,
    };
    r#use.__post_init__(ast);
    Arc::new(r#use)
}

/// py: `_project/project_relationship_uses.py:689`
///
/// Build complete authored JOIN uses without constructing joined row outputs.
pub fn build_project_relationship_uses(
    ast: &Ast,
    semantic_result: &Arc<ProjectSemanticResult>,
    relational: &Arc<ProjectIRRelationalPropertyStage>,
) -> Arc<ProjectRelationshipUseSet> {
    let (Some(catalogs), Some(resolutions)) = (
        &semantic_result.module_catalogs,
        &semantic_result.module_relation_resolutions,
    ) else {
        panic!("ValueError: JOIN-use construction requires module resolution authority.");
    };
    let mut ledgers = Vec::new();
    for catalog in &catalogs.catalogs {
        let relation_environments = resolutions.find_module_path(&catalog.module_path());
        if relation_environments.len() != 1 {
            panic!("ValueError: JOIN-use module roots must be exact and complete.");
        }
        let relation_environment = &relation_environments[0];
        for owner in catalog.relation_owners() {
            if !_is_join_bearing(ast, &owner) {
                continue;
            }
            let (from_clause, join_clauses) = _from_and_joins(ast, &_derived_definition(&owner));
            let mut names = vec![_from_binding_name(ast, from_clause)];
            names.extend(
                join_clauses
                    .iter()
                    .map(|clause| ast.get(*clause).target_binding_name.clone()),
            );
            let bindings: Vec<_> = names
                .iter()
                .enumerate()
                .map(|(position, name)| {
                    _binding(
                        ast,
                        &owner,
                        position as i64,
                        relation_environment,
                        relational,
                        names.iter().filter(|other| *other == name).count() > 1,
                        Some(catalog),
                    )
                })
                .collect();
            let mut uses: Vec<Arc<ProjectNonConcreteJoinUse>> = Vec::new();
            for position in 0..join_clauses.len() {
                let r#use = _build_use(ast, &owner, position as i64, &bindings, &uses);
                uses.push(r#use);
            }
            let ledger = ProjectRelationJoinUseLedger {
                owner: owner.clone(),
                bindings,
                uses,
            };
            ledger.__post_init__(ast);
            ledgers.push(Arc::new(ledger));
        }
    }
    let set = ProjectRelationshipUseSet {
        semantic_result: semantic_result.clone(),
        relational: relational.clone(),
        ledgers,
    };
    set.__post_init__(ast);
    Arc::new(set)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pietto_ast::ast_nodes::Span;

    fn join(ast: &mut Ast, kind: AuthoredJoinKind, asof: bool) -> Id<JoinClause> {
        ast.push(JoinClause {
            kind,
            target_relation_name: "t".to_owned(),
            target_binding_name: "t".to_owned(),
            source_binding_name: None,
            traversal_steps: Vec::new(),
            on_clause: None,
            target_binding_span: None,
            uses_named_input: true,
            asof,
            span: Span {
                path: None,
                line: 1,
                column: 1,
                end_line: 1,
                end_column: 2,
                occurrence: 0,
            },
        })
    }

    #[test]
    fn issue_states_follow_the_python_table() {
        use ProjectJoinUseIssueKind as K;
        let table = [
            (K::SyntaxUnsupported, "blocked"),
            (K::UnknownSourceBinding, "unknown"),
            (K::BlockedSourceBinding, "blocked"),
            (K::UnknownTargetRelation, "unknown"),
            (K::AmbiguousTargetRelation, "ambiguous"),
            (K::BlockedTargetRelation, "blocked"),
        ];
        for (kind, state) in table {
            assert_eq!(_issue_state(kind).value(), state);
        }
    }

    #[test]
    fn dominant_state_prefers_ambiguous_then_blocked_then_unknown() {
        use ProjectJoinUseIssueKind as K;
        let mut ast = Ast::new();
        let site = join(&mut ast, AuthoredJoinKind::Inner, false);
        let unknown = _issue(K::UnknownSourceBinding, site, &[]);
        let blocked = _issue(K::SyntaxUnsupported, site, &[]);
        let ambiguous = _issue(K::AmbiguousTargetRelation, site, &[]);
        assert_eq!(
            _dominant_state(std::slice::from_ref(&unknown)),
            ProjectJoinUseState::Unknown
        );
        assert_eq!(
            _dominant_state(&[unknown.clone(), blocked.clone()]),
            ProjectJoinUseState::Blocked
        );
        assert_eq!(
            _dominant_state(&[blocked, unknown, ambiguous]),
            ProjectJoinUseState::Ambiguous
        );
    }

    #[test]
    #[should_panic(expected = "ValueError: Non-concrete JOIN use requires typed issues.")]
    fn dominant_state_of_nothing_raises() {
        _dominant_state(&[]);
    }

    #[test]
    fn join_modes_and_combination_errors() {
        let mut ast = Ast::new();
        let cross = join(&mut ast, AuthoredJoinKind::Cross, false);
        let inner = join(&mut ast, AuthoredJoinKind::Inner, false);
        let asof_full = join(&mut ast, AuthoredJoinKind::Full, true);
        let asof_left = join(&mut ast, AuthoredJoinKind::Left, true);
        assert_eq!(project_join_mode(&ast, cross), "M5");
        assert_eq!(project_join_mode(&ast, inner), "M1");
        assert_eq!(
            project_join_combination_error(&ast, asof_full).as_deref(),
            Some("ASOF JOIN is `asof left join` or `asof inner join`.")
        );
        assert_eq!(project_join_combination_error(&ast, asof_left), None);
        assert_eq!(project_join_combination_error(&ast, cross), None);
    }
}
