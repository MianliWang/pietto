//! Mirror of `pietto._project.project_grain` (`src/pietto/_project/project_grain.py`, 1255 lines; Pietto 191f0eed).
//!
//! Python's unbounded `int` factor masks are [`Mask`] bit sets. Exact-type checks hold by
//! construction. Dependency indices and closures report inconsistent evidence. Origins own
//! their quotient factors, so a factor's `origin` is a `Weak` back reference.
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
use std::sync::{Arc, Mutex, OnceLock, PoisonError, Weak};

use super::model::value_error;
use indexmap::IndexMap;
use pietto_ast::ast_nodes::{Ast, Definition, GroupByItem, Id, SetOperationKind};
use pietto_project_base::_project::project_compiled_schema::{Address, Record, Value};
use pyvalue::PyError;

use crate::_project::aggregate_grouped_clause_facts::{
    ProjectAggregateGroupedClauseReadiness, ProjectAggregateGroupedClauseReadinessStatus,
};
use crate::_project::model::{
    CompiledProjectInput, ProjectDeclarationOccurrenceIdentity, ProjectRelationRowSchemaStatus,
};
use crate::_project::module_attribution::_declaration_identity;
use crate::_project::module_semantic_fact_preservation::ProjectModuleRelationSemanticFacts;
use crate::_project::project_final_outputs::ProjectDistinct;
use crate::_project::project_ir::{ProjectIRPlanNodeRef, ProjectIRUseRef, py_eq};
use crate::_project::project_ir_evaluation_context::{
    ProjectIRAggregateEvaluationContext, ProjectIREvaluationContextStage,
    ProjectIRGroupedEvaluationContext,
};
use crate::_project::project_ir_properties::{
    ProjectIRCurrentRowShape, ProjectIRStageRowCheckpointKind,
};
use crate::_project::project_set_operations::ProjectSetOperation;
use crate::_project::project_value_fds::{
    Mask, ProjectValueFDBasis, ProjectValueFDBasisSet, rule_incidents,
};
use crate::moved::_project::project_query_block_ir::CompiledIRReference;
use crate::py::DefinitionOrValuesRelationDefEtcab6652 as OccDef;
use pietto_semantic::semantic::premises::Relied;

/// `eq=False` (or a plain class): Python identity, which is the allocation's address.
macro_rules! identity_eq {
    ($ty:ty) => {
        impl PartialEq for $ty {
            fn eq(&self, other: &Self) -> bool {
                std::ptr::eq(self, other)
            }
        }
        impl Eq for $ty {}
        impl std::hash::Hash for $ty {
            fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
                std::ptr::hash(self, state)
            }
        }
    };
}

/// A dataclass whose every field is `compare=False`: all its values are equal.
macro_rules! all_eq {
    ($ty:ty) => {
        impl PartialEq for $ty {
            fn eq(&self, _: &Self) -> bool {
                true
            }
        }
        impl Eq for $ty {}
        impl std::hash::Hash for $ty {
            fn hash<H: std::hash::Hasher>(&self, _: &mut H) {}
        }
    };
}

/// py: `_project/project_grain.py:48`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectGrainBasisState {
    /// `FACTORIZED`
    Factorized,
    /// `GLOBAL`
    Global,
    /// `UNKNOWN`
    Unknown,
    /// `CONFLICT`
    Conflict,
}
impl ProjectGrainBasisState {
    pub const ALL: &'static [Self] = &[
        Self::Factorized,
        Self::Global,
        Self::Unknown,
        Self::Conflict,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::Factorized => "factorized",
            Self::Global => "global",
            Self::Unknown => "unknown",
            Self::Conflict => "conflict",
        }
    }
}
impl PartialOrd for ProjectGrainBasisState {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectGrainBasisState {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_grain.py:57`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectGrainOriginKind {
    /// `SOURCE_ROW_DOMAIN`
    SourceRowDomain,
    /// `GROUPED_RESULT`
    GroupedResult,
    /// `GLOBAL_AGGREGATE`
    GlobalAggregate,
    /// `DISTINCT_QUOTIENT`
    DistinctQuotient,
    /// `SET_ALTERNATIVES`
    SetAlternatives,
    /// `SET_QUOTIENT`
    SetQuotient,
    /// `SET_SUBSET`
    SetSubset,
}
impl ProjectGrainOriginKind {
    pub const ALL: &'static [Self] = &[
        Self::SourceRowDomain,
        Self::GroupedResult,
        Self::GlobalAggregate,
        Self::DistinctQuotient,
        Self::SetAlternatives,
        Self::SetQuotient,
        Self::SetSubset,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::SourceRowDomain => "source_row_domain",
            Self::GroupedResult => "grouped_result",
            Self::GlobalAggregate => "global_aggregate",
            Self::DistinctQuotient => "distinct_quotient",
            Self::SetAlternatives => "set_alternatives",
            Self::SetQuotient => "set_quotient",
            Self::SetSubset => "set_subset",
        }
    }
}
impl PartialOrd for ProjectGrainOriginKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectGrainOriginKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_grain.py:69`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectGrainFactorKind {
    /// `SOURCE_DOMAIN`
    SourceDomain,
    /// `GROUP_DOMAIN`
    GroupDomain,
    /// `DISTINCT_DOMAIN`
    DistinctDomain,
    /// `SET_DOMAIN`
    SetDomain,
    /// The rows of one finished relation that a JOIN makes.
    RelationDomain,
}
impl ProjectGrainFactorKind {
    pub const ALL: &'static [Self] = &[
        Self::SourceDomain,
        Self::GroupDomain,
        Self::DistinctDomain,
        Self::SetDomain,
        Self::RelationDomain,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::SourceDomain => "source_domain",
            Self::GroupDomain => "group_domain",
            Self::DistinctDomain => "distinct_domain",
            Self::SetDomain => "set_domain",
            Self::RelationDomain => "relation_domain",
        }
    }
}
impl PartialOrd for ProjectGrainFactorKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectGrainFactorKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_grain.py:78`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectOptionalGrainFactorReadiness {
    /// `NOT_CONSTRUCTIBLE_BEFORE_LOGICAL_JOIN`
    NotConstructibleBeforeLogicalJoin,
}
impl ProjectOptionalGrainFactorReadiness {
    pub const ALL: &'static [Self] = &[Self::NotConstructibleBeforeLogicalJoin];
    pub fn value(self) -> &'static str {
        match self {
            Self::NotConstructibleBeforeLogicalJoin => "not_constructible_before_logical_join",
        }
    }
}
impl PartialOrd for ProjectOptionalGrainFactorReadiness {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectOptionalGrainFactorReadiness {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_grain.py:85`
#[derive(Clone)]
pub struct ProjectSourceGrainFactorIdentity {
    pub owner: Arc<ProjectDeclarationOccurrenceIdentity>,
    pub semantic: Arc<ProjectModuleRelationSemanticFacts>,
    pub kind: ProjectGrainFactorKind,
}
py_eq!(ProjectSourceGrainFactorIdentity; hash; owner, kind);
impl ProjectSourceGrainFactorIdentity {
    pub fn new(
        owner: Arc<ProjectDeclarationOccurrenceIdentity>,
        semantic: Arc<ProjectModuleRelationSemanticFacts>,
    ) -> Arc<Self> {
        let value = Self {
            owner,
            semantic,
            kind: ProjectGrainFactorKind::SourceDomain,
        };
        value.__post_init__();
        Arc::new(value)
    }
    /// py: line 99
    pub fn __post_init__(&self) {
        if !matches!(
            self.semantic.owner.definition,
            OccDef::Definition(Definition::SourceDef(_))
        ) || self.semantic.state.status != ProjectRelationRowSchemaStatus::Concrete
        {
            panic!("ValueError: Source grain identity requires exact concrete rows.");
        }
        let owner = &self.semantic.owner;
        if owner.identity != self.owner.identity
            || owner.module_position != self.owner.module_position
            || owner.declaration_position != self.owner.declaration_position
        {
            panic!("ValueError: Source grain owner and semantic authority must agree.");
        }
    }
}

/// py: `_project/project_grain.py:116`
#[derive(Clone)]
pub struct ProjectGroupedGrainFactorIdentity {
    pub owner: Arc<ProjectDeclarationOccurrenceIdentity>,
    pub operator: Arc<ProjectIRPlanNodeRef>,
    pub context: Arc<dyn ProjectIRGroupedEvaluationContext>,
    pub kind: ProjectGrainFactorKind,
}
py_eq!(ProjectGroupedGrainFactorIdentity; hash; owner, operator, kind);
impl ProjectGroupedGrainFactorIdentity {
    pub fn new(
        owner: Arc<ProjectDeclarationOccurrenceIdentity>,
        operator: Arc<ProjectIRPlanNodeRef>,
        context: Arc<dyn ProjectIRGroupedEvaluationContext>,
    ) -> Arc<Self> {
        let value = Self {
            owner,
            operator,
            context,
            kind: ProjectGrainFactorKind::GroupDomain,
        };
        value.__post_init__();
        Arc::new(value)
    }
    /// py: line 131
    pub fn __post_init__(&self) {
        if self.context.grouped_keys().is_empty()
            || self.context.grouped_operator_node().r#ref != self.operator
            || self.context.grouped_owner() != self.owner
        {
            panic!("ValueError: Grouped grain identity requires exact group authority.");
        }
    }
}

/// py: `_project/project_grain.py:145` (`eq=False`: identity). The origin owns this factor,
/// so the back reference is weak.
pub struct ProjectDistinctGrainFactorIdentity {
    pub origin: Weak<ProjectDistinctGrainOrigin>,
    pub owner: Arc<ProjectDeclarationOccurrenceIdentity>,
    pub kind: ProjectGrainFactorKind,
}
identity_eq!(ProjectDistinctGrainFactorIdentity);
impl ProjectDistinctGrainFactorIdentity {
    /// `self.origin` (alive while its origin is).
    pub fn origin(&self) -> Arc<ProjectDistinctGrainOrigin> {
        self.origin
            .upgrade()
            .expect("DISTINCT grain factor outlived its origin")
    }
}

/// py: `_project/project_grain.py:166` (`eq=False`: identity; weak back reference as above).
pub struct ProjectSetGrainFactorIdentity {
    pub origin: Weak<ProjectSetGrainOrigin>,
    pub owner: Arc<ProjectDeclarationOccurrenceIdentity>,
    pub kind: ProjectGrainFactorKind,
}
identity_eq!(ProjectSetGrainFactorIdentity);
impl ProjectSetGrainFactorIdentity {
    /// `self.origin` (alive while its origin is).
    pub fn origin(&self) -> Arc<ProjectSetGrainOrigin> {
        self.origin
            .upgrade()
            .expect("set grain factor outlived its origin")
    }
}

/// The rows of one finished relation whose body reads by JOIN, as one unit. Every read of the
/// relation refers to it by its own occurrence, so no reader repeats the JOINs below.
#[derive(Clone)]
pub struct ProjectRelationGrainFactorIdentity {
    pub owner: Arc<ProjectDeclarationOccurrenceIdentity>,
    pub kind: ProjectGrainFactorKind,
}
py_eq!(ProjectRelationGrainFactorIdentity; hash; owner, kind);
impl ProjectRelationGrainFactorIdentity {
    pub fn new(owner: Arc<ProjectDeclarationOccurrenceIdentity>) -> Arc<Self> {
        Arc::new(Self {
            owner,
            kind: ProjectGrainFactorKind::RelationDomain,
        })
    }
}

/// py: `_project/project_grain.py:191` (`eq=False`: identity)
#[derive(Debug)]
pub struct CompiledGrainFactorIdentity {
    pub origin: Arc<CompiledGrainOrigin>,
    pub r#ref: Arc<CompiledIRReference>,
    pub kind: ProjectGrainFactorKind,
    pub base: Option<Arc<CompiledGrainFactorIdentity>>,
    pub introduction_use: Option<Arc<CompiledIRReference>>,
    pub nulling_joins: Vec<Arc<CompiledIRReference>>,
    pub source_factor: Option<Arc<CompiledGrainFactorIdentity>>,
}
identity_eq!(CompiledGrainFactorIdentity);
impl CompiledGrainFactorIdentity {
    /// py: line 202. shortcut: the compiled scope is still `py::Object` (no identity), so the
    /// `ref.scope is origin.scope` checks wait for the compiled lane's scope type.
    pub fn __post_init__(&self) {
        let references = &self.origin.references;
        let owned = |reference: &Arc<CompiledIRReference>| {
            references
                .get(&Address::new(&reference.kind, reference.position))
                .is_some_and(|item| Arc::ptr_eq(item, reference))
        };
        if !owned(&self.r#ref) {
            panic!("ValueError: Compiled grain reference belongs to another scope.");
        }
        let address = Address::new(&self.r#ref.kind, self.r#ref.position);
        if let Some(base) = &self.base {
            let use_ = self
                .introduction_use
                .as_ref()
                .filter(|use_| use_.kind == "use");
            if base.base.is_some()
                || !Arc::ptr_eq(&base.origin, &self.origin)
                || self.kind != base.kind
                || !use_.is_some_and(owned)
            {
                panic!("ValueError: Compiled grain use requires its exact base and use.");
            }
            let use_ = use_.expect("checked above");
            let record = &self.origin.root.records[&Address::new("use", use_.position)];
            let consumer = match record.get("consumer") {
                Ok(Value::Address(consumer)) => references.get(consumer),
                _ => None,
            };
            if !consumer.is_some_and(|consumer| Arc::ptr_eq(consumer, &self.r#ref))
                || self.r#ref.kind != "join"
            {
                panic!("ValueError: Compiled grain introduction must belong to its JOIN.");
            }
        } else {
            let expected = match self.r#ref.kind.as_str() {
                "source" => Some(ProjectGrainFactorKind::SourceDomain),
                "aggregate" => Some(ProjectGrainFactorKind::GroupDomain),
                "result" => Some(ProjectGrainFactorKind::DistinctDomain),
                "set" => Some(ProjectGrainFactorKind::SetDomain),
                "row" => Some(ProjectGrainFactorKind::RelationDomain),
                _ => None,
            };
            if Some(self.kind) != expected
                || self.introduction_use.is_some()
                || !self.nulling_joins.is_empty()
                || self.source_factor.is_some()
            {
                panic!("ValueError: Compiled base grain requires its exact operator.");
            }
            let record = &self.origin.root.records[&address];
            let text = |name: &str| match record.get(name) {
                Ok(Value::Str(text)) => Some(text.as_str()),
                _ => None,
            };
            // Every set operation may establish its domain: a keyless
            // INTERSECT or EXCEPT ALL is its own row domain too.
            let established = match self.r#ref.kind.as_str() {
                "aggregate" => text("mode") == Some("grouped"),
                "result" => matches!(record.get("distinct"), Ok(Value::Bool(true))),
                "row" => text("stage") == Some("projection"),
                _ => true,
            };
            if !established {
                panic!("ValueError: Compiled grain factor is not established by this operator.");
            }
        }
        let distinct: HashSet<*const CompiledIRReference> =
            self.nulling_joins.iter().map(Arc::as_ptr).collect();
        if distinct.len() != self.nulling_joins.len()
            || self
                .nulling_joins
                .iter()
                .any(|item| item.kind != "join" || !owned(item))
        {
            panic!("ValueError: Compiled grain NULL provenance requires exact JOINs.");
        }
        if self
            .source_factor
            .as_ref()
            .is_some_and(|source| !Arc::ptr_eq(&source.origin, &self.origin))
        {
            panic!("ValueError: Compiled grain source use belongs to another scope.");
        }
    }
}

/// py: `_project/project_grain.py:282`
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectBaseGrainFactorIdentity {
    ProjectSourceGrainFactorIdentity(Arc<ProjectSourceGrainFactorIdentity>),
    ProjectGroupedGrainFactorIdentity(Arc<ProjectGroupedGrainFactorIdentity>),
    ProjectDistinctGrainFactorIdentity(Arc<ProjectDistinctGrainFactorIdentity>),
    ProjectSetGrainFactorIdentity(Arc<ProjectSetGrainFactorIdentity>),
    ProjectRelationGrainFactorIdentity(Arc<ProjectRelationGrainFactorIdentity>),
}
impl ProjectBaseGrainFactorIdentity {
    /// `base.kind`.
    pub fn kind(&self) -> ProjectGrainFactorKind {
        match self {
            Self::ProjectSourceGrainFactorIdentity(item) => item.kind,
            Self::ProjectGroupedGrainFactorIdentity(item) => item.kind,
            Self::ProjectDistinctGrainFactorIdentity(item) => item.kind,
            Self::ProjectSetGrainFactorIdentity(item) => item.kind,
            Self::ProjectRelationGrainFactorIdentity(item) => item.kind,
        }
    }
    /// The same factor as a [`ProjectGrainFactorIdentity`].
    pub fn identity(&self) -> ProjectGrainFactorIdentity {
        match self {
            Self::ProjectSourceGrainFactorIdentity(item) => {
                ProjectGrainFactorIdentity::ProjectSourceGrainFactorIdentity(item.clone())
            }
            Self::ProjectGroupedGrainFactorIdentity(item) => {
                ProjectGrainFactorIdentity::ProjectGroupedGrainFactorIdentity(item.clone())
            }
            Self::ProjectDistinctGrainFactorIdentity(item) => {
                ProjectGrainFactorIdentity::ProjectDistinctGrainFactorIdentity(item.clone())
            }
            Self::ProjectSetGrainFactorIdentity(item) => {
                ProjectGrainFactorIdentity::ProjectSetGrainFactorIdentity(item.clone())
            }
            Self::ProjectRelationGrainFactorIdentity(item) => {
                ProjectGrainFactorIdentity::ProjectRelationGrainFactorIdentity(item.clone())
            }
        }
    }
}

/// The hash of a value that many maps ask for, computed once. A copy of the value computes its own.
#[derive(Default)]
pub struct HashOnce(OnceLock<u64>);

impl Clone for HashOnce {
    fn clone(&self) -> Self {
        Self::default()
    }
}

/// py: `_project/project_grain.py:291`
#[derive(Clone)]
pub struct ProjectJoinGrainFactorIdentity {
    pub base: ProjectBaseGrainFactorIdentity,
    pub introduction_use: Arc<ProjectIRUseRef>,
    pub nulling_joins: Vec<Arc<ProjectIRPlanNodeRef>>,
    pub source_factor: Option<Arc<ProjectJoinGrainFactorIdentity>>,
    pub kind: ProjectGrainFactorKind,
    pub hashed: HashOnce,
}
py_eq!(ProjectJoinGrainFactorIdentity; base, introduction_use, nulling_joins, source_factor, kind);
impl std::hash::Hash for ProjectJoinGrainFactorIdentity {
    /// Each JOIN gives a factor another source factor and another name of a JOIN that can null it.
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        #[cfg(feature = "forge-counters")]
        pietto_semantic::forge_counters::hit("ProjectJoinGrainFactorIdentity.hash");
        state.write_u64(*self.hashed.0.get_or_init(|| {
            let mut own = std::hash::DefaultHasher::new();
            self.base.hash(&mut own);
            self.introduction_use.hash(&mut own);
            self.nulling_joins.hash(&mut own);
            self.source_factor.hash(&mut own);
            self.kind.hash(&mut own);
            std::hash::Hasher::finish(&own)
        }));
    }
}
impl ProjectJoinGrainFactorIdentity {
    pub fn new(
        base: ProjectBaseGrainFactorIdentity,
        introduction_use: Arc<ProjectIRUseRef>,
        nulling_joins: Vec<Arc<ProjectIRPlanNodeRef>>,
        source_factor: Option<Arc<ProjectJoinGrainFactorIdentity>>,
    ) -> Arc<Self> {
        let value = Self {
            kind: base.kind(),
            base,
            introduction_use,
            nulling_joins,
            source_factor,
            hashed: HashOnce::default(),
        };
        value.__post_init__();
        Arc::new(value)
    }
    /// py: line 302
    pub fn __post_init__(&self) {
        if self.source_factor.as_ref().is_some_and(|source| {
            source.base != self.base
                || !Arc::ptr_eq(&source.introduction_use.scope, &self.introduction_use.scope)
        }) {
            panic!("ValueError: Nested input grain must retain its exact source occurrence.");
        }
        if self.nulling_joins.iter().collect::<HashSet<_>>().len() != self.nulling_joins.len()
            || self
                .nulling_joins
                .windows(2)
                .any(|pair| pair[0].position >= pair[1].position)
        {
            panic!("ValueError: JOIN grain nulling refs must be unique and ordered.");
        }
        if self
            .nulling_joins
            .iter()
            .any(|item| !Arc::ptr_eq(&item.scope, &self.introduction_use.scope))
        {
            panic!("ValueError: JOIN grain use requires one snapshot scope.");
        }
        if self.kind != self.base.kind() {
            panic!("ValueError: JOIN grain kind is its base kind.");
        }
    }
}

/// py: `_project/project_grain.py:337`
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectGrainFactorIdentity {
    ProjectSourceGrainFactorIdentity(Arc<ProjectSourceGrainFactorIdentity>),
    ProjectGroupedGrainFactorIdentity(Arc<ProjectGroupedGrainFactorIdentity>),
    ProjectDistinctGrainFactorIdentity(Arc<ProjectDistinctGrainFactorIdentity>),
    ProjectSetGrainFactorIdentity(Arc<ProjectSetGrainFactorIdentity>),
    ProjectRelationGrainFactorIdentity(Arc<ProjectRelationGrainFactorIdentity>),
    ProjectJoinGrainFactorIdentity(Arc<ProjectJoinGrainFactorIdentity>),
    CompiledGrainFactorIdentity(Arc<CompiledGrainFactorIdentity>),
}
impl ProjectGrainFactorIdentity {
    /// `identity.kind`.
    pub fn kind(&self) -> ProjectGrainFactorKind {
        match self {
            Self::ProjectSourceGrainFactorIdentity(item) => item.kind,
            Self::ProjectGroupedGrainFactorIdentity(item) => item.kind,
            Self::ProjectDistinctGrainFactorIdentity(item) => item.kind,
            Self::ProjectSetGrainFactorIdentity(item) => item.kind,
            Self::ProjectRelationGrainFactorIdentity(item) => item.kind,
            Self::ProjectJoinGrainFactorIdentity(item) => item.kind,
            Self::CompiledGrainFactorIdentity(item) => item.kind,
        }
    }
}

/// py: `_project/project_grain.py:348`
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct ProjectGrainDomainFactor {
    pub identity: ProjectGrainFactorIdentity,
}

/// py: `_project/project_grain.py:366`
#[derive(Clone)]
pub struct ProjectGrainDependencyFact {
    pub determinants: Vec<ProjectGrainFactorIdentity>,
    pub dependents: Vec<ProjectGrainFactorIdentity>,
    /// The declared keys it rests on. Not compared.
    pub relied: Relied,
}
crate::_project::project_ir::py_eq!(ProjectGrainDependencyFact; hash; determinants, dependents);
impl ProjectGrainDependencyFact {
    /// py: line 372
    pub fn __post_init__(&self) {
        for (values, label) in [
            (&self.determinants, "determinants"),
            (&self.dependents, "dependents"),
        ] {
            if values.is_empty() {
                panic!("TypeError: Grain dependency {label} require exact factors.");
            }
            if values.iter().collect::<HashSet<_>>().len() != values.len() {
                panic!("ValueError: Grain dependency {label} cannot repeat factors.");
            }
        }
        #[allow(clippy::mutable_key_type)]
        // identities hash by value; the lint sees an inner lock it never reads
        let determinants: HashSet<_> = self.determinants.iter().collect();
        if self
            .dependents
            .iter()
            .any(|item| determinants.contains(item))
        {
            panic!("ValueError: Non-trivial grain dependencies forbid self edges.");
        }
    }
}

/// py: `_project/project_grain.py:401`
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct ProjectGrainFactorUniverse {
    pub factors: Vec<Arc<ProjectGrainDomainFactor>>,
}
impl ProjectGrainFactorUniverse {
    pub fn new(factors: Vec<Arc<ProjectGrainDomainFactor>>) -> Result<Arc<Self>, PyError> {
        #[allow(clippy::mutable_key_type)]
        // Identities hash by value. No inner lock is read.
        let identities: HashSet<_> = factors.iter().map(|factor| &factor.identity).collect();
        if identities.len() != factors.len() {
            return Err(value_error(
                "Grain universe factors must remain distinct and ordered.",
            ));
        }
        Ok(Arc::new(Self { factors }))
    }
}

/// py: `_project/project_grain.py:417`
#[derive(Clone)]
pub struct ProjectCompiledGrainDependencyRule {
    pub fact: Arc<ProjectGrainDependencyFact>,
    pub lhs_mask: Mask,
    pub rhs_mask: Mask,
}
py_eq!(ProjectCompiledGrainDependencyRule; hash; lhs_mask, rhs_mask);
/// py: `_project/project_grain.py:441`
pub fn _factor_positions(
    universe: &ProjectGrainFactorUniverse,
) -> IndexMap<ProjectGrainFactorIdentity, i64> {
    universe
        .factors
        .iter()
        .enumerate()
        .map(|(position, factor)| (factor.identity.clone(), position as i64))
        .collect()
}

/// py: `_project/project_grain.py:449`
pub fn _factor_mask(
    positions: &IndexMap<ProjectGrainFactorIdentity, i64>,
    identities: &[ProjectGrainFactorIdentity],
) -> Result<Mask, PyError> {
    let mut mask = Mask::default();
    for identity in identities {
        let Some(&position) = positions.get(identity) else {
            return Err(value_error(
                "Grain factor is outside the exact local universe.",
            ));
        };
        if position < 0 || position as usize >= positions.len() || mask.has(position as usize) {
            return Err(value_error(
                "Grain factor positions must be distinct and in range.",
            ));
        }
        mask.set(position as usize);
    }
    Ok(mask)
}

/// The closures that were asked of an index, by the mask of their seed: each is computed once, for
/// however many JOINs, aggregates and candidates ask. A copy of the index starts without them.
#[derive(Default)]
pub struct GrainClosures(Mutex<HashMap<Mask, Arc<ProjectGrainFactorSet>>>);

impl Clone for GrainClosures {
    fn clone(&self) -> Self {
        Self::default()
    }
}

/// py: `_project/project_grain.py:463`
#[derive(Clone)]
pub struct ProjectGrainDependencyIndex {
    pub universe: Arc<ProjectGrainFactorUniverse>,
    pub facts: Vec<Arc<ProjectGrainDependencyFact>>,
    pub positions: IndexMap<ProjectGrainFactorIdentity, i64>,
    pub rules: Vec<Arc<ProjectCompiledGrainDependencyRule>>,
    pub incidents: Vec<Vec<i64>>,
    pub closures: GrainClosures,
}
py_eq!(ProjectGrainDependencyIndex; universe, facts, rules, incidents);

impl ProjectGrainDependencyIndex {
    // Rebuild once at the verification boundary, before walking either direction.
    pub fn matches_facts(&self) -> bool {
        _compile_grain_dependency_index(&self.universe, &self.facts).is_ok_and(|expected| {
            self.positions.iter().eq(expected.positions.iter())
                && self.incidents == expected.incidents
                && self.rules.len() == expected.rules.len()
                && self
                    .rules
                    .iter()
                    .zip(&expected.rules)
                    .all(|(actual, expected)| {
                        Arc::ptr_eq(&actual.fact, &expected.fact)
                            && actual.lhs_mask == expected.lhs_mask
                            && actual.rhs_mask == expected.rhs_mask
                    })
        })
    }
}

/// py: `_project/project_grain.py:508`. `ProjectGrainDependencyIndex.__post_init__`
/// re-derives exactly this projection.
pub fn _compile_grain_dependency_index(
    universe: &Arc<ProjectGrainFactorUniverse>,
    facts: &[Arc<ProjectGrainDependencyFact>],
) -> Result<Arc<ProjectGrainDependencyIndex>, PyError> {
    let positions = _factor_positions(universe);
    if positions.len() != universe.factors.len() {
        return Err(value_error(
            "Grain universe factors must remain distinct and ordered.",
        ));
    }
    let rules = _dependency_rules(&positions, facts)?;
    let incidents = _rule_incidents(&rules, universe.factors.len() as i64);
    Ok(Arc::new(ProjectGrainDependencyIndex {
        universe: universe.clone(),
        facts: facts.to_vec(),
        positions,
        rules,
        incidents,
        closures: GrainClosures::default(),
    }))
}

impl ProjectGrainDependencyIndex {
    /// The index of `more` facts beside its own, as [`_compile_grain_dependency_index`] gives it.
    ///
    /// # Errors
    /// A new fact names a factor outside the universe, or one twice.
    #[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
    pub fn with_facts(
        &self,
        more: &[Arc<ProjectGrainDependencyFact>],
    ) -> Result<Arc<Self>, PyError> {
        let rules: Vec<_> = self
            .rules
            .iter()
            .cloned()
            .chain(_dependency_rules(&self.positions, more)?)
            .collect();
        Ok(Arc::new(Self {
            universe: self.universe.clone(),
            facts: self.facts.iter().chain(more).cloned().collect(),
            positions: self.positions.clone(),
            incidents: _rule_incidents(&rules, self.universe.factors.len() as i64),
            rules,
            closures: GrainClosures::default(),
        }))
    }
}

fn _dependency_rules(
    positions: &IndexMap<ProjectGrainFactorIdentity, i64>,
    facts: &[Arc<ProjectGrainDependencyFact>],
) -> Result<Vec<Arc<ProjectCompiledGrainDependencyRule>>, PyError> {
    facts
        .iter()
        .map(|fact| {
            let rule = ProjectCompiledGrainDependencyRule {
                fact: fact.clone(),
                lhs_mask: _factor_mask(positions, &fact.determinants)?,
                rhs_mask: _factor_mask(positions, &fact.dependents)?,
            };
            if rule.lhs_mask.is_zero()
                || rule.rhs_mask.is_zero()
                || !rule.lhs_mask.and(&rule.rhs_mask).is_zero()
            {
                return Err(value_error(
                    "Compiled grain masks must be non-trivial and disjoint.",
                ));
            }
            Ok(Arc::new(rule))
        })
        .collect()
}

/// py: `_project/project_grain.py:534`
#[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
pub fn _rule_incidents(
    rules: &[Arc<ProjectCompiledGrainDependencyRule>],
    size: i64,
) -> Vec<Vec<i64>> {
    rule_incidents(size as usize, rules.iter().map(|rule| &rule.lhs_mask))
}

/// py: `_project/project_grain.py:551`
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct ProjectGrainFactorSet {
    pub universe: Arc<ProjectGrainFactorUniverse>,
    pub factors: Vec<ProjectGrainFactorIdentity>,
    pub mask: Mask,
}
impl ProjectGrainFactorSet {
    /// py: line 558 (`mask` is derived, `init=False`)
    pub fn new(
        universe: &Arc<ProjectGrainFactorUniverse>,
        factors: Vec<ProjectGrainFactorIdentity>,
    ) -> Result<Arc<Self>, PyError> {
        let mask = _factor_mask(&_factor_positions(universe), &factors)?;
        let set = Self {
            universe: universe.clone(),
            factors,
            mask,
        };
        if !set.matches_mask() {
            return Err(value_error(
                "Grain factor set must follow exact universe order.",
            ));
        }
        Ok(Arc::new(set))
    }

    /// The factors of the positions in `mask`, in the order of the universe.
    pub fn selected(universe: &Arc<ProjectGrainFactorUniverse>, mask: Mask) -> Arc<Self> {
        let factors = mask
            .selected(&universe.factors)
            .map(|factor| factor.identity.clone())
            .collect();
        Arc::new(Self {
            universe: universe.clone(),
            factors,
            mask,
        })
    }

    pub fn matches_mask(&self) -> bool {
        #[cfg(feature = "forge-counters")]
        pietto_semantic::forge_counters::hit("ProjectGrainFactorSet.matches_mask");
        self.mask.count() as usize == self.factors.len()
            && self.factors.iter().eq(self
                .mask
                .selected(&self.universe.factors)
                .map(|factor| &factor.identity))
    }
}

/// py: `_project/project_grain.py:574`
pub fn grain_dependency_closure(
    index: &Arc<ProjectGrainDependencyIndex>,
    seed: &Arc<ProjectGrainFactorSet>,
) -> Result<Arc<ProjectGrainFactorSet>, PyError> {
    if !Arc::ptr_eq(&seed.universe, &index.universe) {
        return Err(value_error(
            "Grain closure requires one exact local universe.",
        ));
    }
    let size = index.universe.factors.len();
    let invalid = || value_error("Grain closure requires the complete local dependency index.");
    if index.incidents.len() != size || index.positions.len() != size || !seed.matches_mask() {
        return Err(invalid());
    }
    let closures = || (index.closures.0.lock()).unwrap_or_else(PoisonError::into_inner);
    if let Some(closure) = closures().get(&seed.mask) {
        return Ok(closure.clone());
    }
    #[cfg(feature = "forge-counters")]
    pietto_semantic::forge_counters::hit("grain_dependency_closure");
    let mut closure_mask = seed.mask.clone();
    let mut unsatisfied: Vec<u32> = index
        .rules
        .iter()
        .map(|rule| rule.lhs_mask.count())
        .collect();
    let mut fired = vec![false; index.rules.len()];
    let mut pending: VecDeque<usize> = seed
        .factors
        .iter()
        .map(|factor| {
            index
                .positions
                .get(factor)
                .and_then(|&p| usize::try_from(p).ok())
                .ok_or_else(invalid)
        })
        .collect::<Result<_, _>>()?;
    while let Some(position) = pending.pop_front() {
        for rule_position in index.incidents.get(position).ok_or_else(invalid)? {
            let rule_position = *rule_position as usize;
            if *fired.get(rule_position).ok_or_else(invalid)? {
                continue;
            }
            unsatisfied[rule_position] = unsatisfied[rule_position]
                .checked_sub(1)
                .ok_or_else(invalid)?;
            if unsatisfied[rule_position] != 0 {
                continue;
            }
            fired[rule_position] = true;
            let new_mask = index.rules[rule_position].rhs_mask.and_not(&closure_mask);
            closure_mask = closure_mask.or(&new_mask);
            pending.extend(new_mask.positions(size));
        }
    }
    let closure = ProjectGrainFactorSet::selected(&index.universe, closure_mask);
    closures().insert(seed.mask.clone(), closure.clone());
    Ok(closure)
}

/// py: `_project/project_grain.py:615`
#[derive(Clone)]
pub struct ProjectSourceGrainWitness {
    pub semantic: Arc<ProjectModuleRelationSemanticFacts>,
    pub value_fds: Arc<ProjectValueFDBasis>,
}
all_eq!(ProjectSourceGrainWitness);
impl ProjectSourceGrainWitness {
    /// py: line 630
    pub fn __post_init__(&self) {
        if !Arc::ptr_eq(&self.value_fds.universe.scope.relation, &self.semantic) {
            panic!("ValueError: Source grain witness requires exact Slice-5 authority.");
        }
    }
}

/// py: `_project/project_grain.py:638`
#[derive(Clone)]
pub struct ProjectGroupedGrainWitness {
    pub context: Arc<ProjectIRAggregateEvaluationContext>,
    pub group_keys: Vec<Id<GroupByItem>>,
}
py_eq!(ProjectGroupedGrainWitness; hash; group_keys);
impl ProjectGroupedGrainWitness {
    /// py: line 647
    pub fn __post_init__(&self) {
        if self.context.group_keys.is_empty() || self.group_keys != self.context.group_keys {
            panic!("ValueError: Grouped grain witness requires exact group-key authority.");
        }
        let ProjectIRCurrentRowShape::ProjectIRStageRowShape(shape) =
            &self.context.result_row_output.row_shape
        else {
            panic!("ValueError: Grouped grain witness requires exact BASE_RESULT rows.");
        };
        if shape.checkpoint.kind != ProjectIRStageRowCheckpointKind::BaseResult {
            panic!("ValueError: Grouped grain witness requires exact BASE_RESULT rows.");
        }
    }
}

/// py: `_project/project_grain.py:664`
#[derive(Clone)]
pub struct ProjectGlobalGrainWitness {
    pub context: Arc<ProjectIRAggregateEvaluationContext>,
}
all_eq!(ProjectGlobalGrainWitness);
impl ProjectGlobalGrainWitness {
    /// py: line 672
    pub fn __post_init__(&self) {
        if !self.context.group_keys.is_empty() || self.context.aggregate_results.is_empty() {
            panic!("ValueError: GLOBAL grain requires actual ungrouped aggregate authority.");
        }
    }
}

/// py: `_project/project_grain.py:682`
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectGrainDerivationWitness {
    ProjectSourceGrainWitness(Arc<ProjectSourceGrainWitness>),
    ProjectGroupedGrainWitness(Arc<ProjectGroupedGrainWitness>),
    ProjectGlobalGrainWitness(Arc<ProjectGlobalGrainWitness>),
}

/// py: `_project/project_grain.py:688`
#[derive(Clone)]
pub struct ProjectGrainBasis {
    pub state: ProjectGrainBasisState,
    pub universe: Arc<ProjectGrainFactorUniverse>,
    pub dependencies: Vec<Arc<ProjectGrainDependencyFact>>,
    pub dependency_index: Arc<ProjectGrainDependencyIndex>,
    pub witness: ProjectGrainDerivationWitness,
}
py_eq!(ProjectGrainBasis; state, universe, dependencies, dependency_index);
impl ProjectGrainBasis {
    /// py: line 699
    pub fn __post_init__(&self) {
        use ProjectGrainDerivationWitness as W;
        if !Arc::ptr_eq(&self.dependency_index.universe, &self.universe)
            || self.dependency_index.facts != self.dependencies
        {
            panic!("ValueError: GrainBasis requires its exact compiled dependency index.");
        }
        match self.state {
            ProjectGrainBasisState::Global => {
                if !self.universe.factors.is_empty()
                    || !self.dependencies.is_empty()
                    || !matches!(self.witness, W::ProjectGlobalGrainWitness(_))
                {
                    panic!("ValueError: GLOBAL GrainBasis requires zero factors and evidence.");
                }
                return;
            }
            ProjectGrainBasisState::Factorized => {}
            _ => panic!("ValueError: Concrete GrainBasis must be FACTORIZED or GLOBAL."),
        }
        if self.universe.factors.len() != 1
            || matches!(self.witness, W::ProjectGlobalGrainWitness(_))
        {
            panic!("ValueError: Current FACTORIZED basis requires one exact origin factor.");
        }
        let factor_identity = &self.universe.factors[0].identity;
        match (&self.witness, factor_identity) {
            (
                W::ProjectSourceGrainWitness(witness),
                ProjectGrainFactorIdentity::ProjectSourceGrainFactorIdentity(factor),
            ) if Arc::ptr_eq(&factor.semantic, &witness.semantic)
                && witness.value_fds.universe.scope.owner == factor.owner => {}
            (W::ProjectSourceGrainWitness(_), _) => {
                panic!("ValueError: Source GrainBasis factor and witness must agree.")
            }
            (
                W::ProjectGroupedGrainWitness(witness),
                ProjectGrainFactorIdentity::ProjectGroupedGrainFactorIdentity(factor),
            ) if std::ptr::addr_eq(Arc::as_ptr(&factor.context), Arc::as_ptr(&witness.context)) => {
            }
            _ => panic!("ValueError: Grouped GrainBasis factor and witness must agree."),
        }
    }
}

/// py: `_project/project_grain.py:752`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectGrainOriginIdentity {
    pub kind: ProjectGrainOriginKind,
    pub owner: Arc<ProjectDeclarationOccurrenceIdentity>,
    pub operator: Option<Arc<ProjectIRPlanNodeRef>>,
}
impl ProjectGrainOriginIdentity {
    /// py: line 760
    pub fn __post_init__(&self) {
        if self.kind == ProjectGrainOriginKind::SourceRowDomain {
            if self.operator.is_some() {
                panic!("ValueError: Source grain origin forbids a plan operator ref.");
            }
        } else if self.operator.is_none() {
            panic!("TypeError: Aggregate grain origin requires exact operator identity.");
        }
    }
}

/// py: `_project/project_grain.py:772`
#[derive(Clone, PartialEq, Eq)]
pub struct ProjectConcreteGrainOrigin {
    pub identity: Arc<ProjectGrainOriginIdentity>,
    pub basis: Arc<ProjectGrainBasis>,
}
impl ProjectConcreteGrainOrigin {
    /// py: line 778
    pub fn __post_init__(&self) {
        if self.identity.kind == ProjectGrainOriginKind::GlobalAggregate {
            let valid = self.basis.state == ProjectGrainBasisState::Global
                && match &self.basis.witness {
                    ProjectGrainDerivationWitness::ProjectGlobalGrainWitness(witness) => {
                        let node = &witness.context.operator.node;
                        Some(&node.r#ref) == self.identity.operator.as_ref()
                            && node.anchor.identity == self.identity.owner
                    }
                    _ => false,
                };
            if !valid {
                panic!("ValueError: Global origin requires GLOBAL GrainBasis.");
            }
            return;
        }
        if self.basis.state != ProjectGrainBasisState::Factorized {
            panic!("ValueError: Domain origin requires FACTORIZED GrainBasis.");
        }
        match &self.basis.universe.factors[0].identity {
            ProjectGrainFactorIdentity::ProjectSourceGrainFactorIdentity(factor)
                if self.identity.kind == ProjectGrainOriginKind::SourceRowDomain =>
            {
                if factor.owner != self.identity.owner {
                    panic!("ValueError: Source origin requires its exact domain factor.");
                }
            }
            _ if self.identity.kind == ProjectGrainOriginKind::SourceRowDomain => {
                panic!("ValueError: Source origin requires its exact domain factor.")
            }
            ProjectGrainFactorIdentity::ProjectGroupedGrainFactorIdentity(factor)
                if factor.owner == self.identity.owner
                    && Some(&factor.operator) == self.identity.operator.as_ref() => {}
            _ => panic!("ValueError: Grouped origin requires its exact domain factor."),
        }
    }
}

/// py: `_project/project_grain.py:811`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectNonConcreteGrainOriginKind {
    /// `SOURCE_ROW_DOMAIN`
    SourceRowDomain,
    /// `AGGREGATE_CONTEXT`
    AggregateContext,
}
impl ProjectNonConcreteGrainOriginKind {
    pub const ALL: &'static [Self] = &[Self::SourceRowDomain, Self::AggregateContext];
    pub fn value(self) -> &'static str {
        match self {
            Self::SourceRowDomain => "source_row_domain",
            Self::AggregateContext => "aggregate_context",
        }
    }
}
impl PartialOrd for ProjectNonConcreteGrainOriginKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectNonConcreteGrainOriginKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_grain.py:819`
#[derive(Clone)]
pub struct ProjectNonConcreteGrainSubject {
    pub kind: ProjectNonConcreteGrainOriginKind,
    pub semantic: Arc<ProjectModuleRelationSemanticFacts>,
    pub readiness: Option<Arc<ProjectAggregateGroupedClauseReadiness>>,
}
py_eq!(ProjectNonConcreteGrainSubject; hash; kind);
impl ProjectNonConcreteGrainSubject {
    /// py: line 837
    pub fn __post_init__(&self) {
        if self.kind == ProjectNonConcreteGrainOriginKind::SourceRowDomain {
            if !matches!(
                self.semantic.owner.definition,
                OccDef::Definition(Definition::SourceDef(_))
            ) || self.semantic.state.status == ProjectRelationRowSchemaStatus::Concrete
                || self.readiness.is_some()
            {
                panic!("ValueError: Non-concrete source grain must retain source state.");
            }
            return;
        }
        let valid = match (
            &self.readiness,
            &self.semantic.aggregate_grouped_clause_readiness,
        ) {
            (Some(readiness), Some(root)) => {
                Arc::ptr_eq(readiness, root)
                    && readiness.status != ProjectAggregateGroupedClauseReadinessStatus::Concrete
            }
            _ => false,
        };
        if !valid {
            panic!("ValueError: Non-concrete aggregate grain requires readiness roots.");
        }
    }
}

/// py: `_project/project_grain.py:857`
pub trait ProjectGrainOriginAuthority: std::any::Any + Send + Sync {}

/// py: `_project/project_grain.py:864` (`eq=False`: identity)
#[derive(Debug)]
pub struct CompiledGrainOrigin {
    pub root: Arc<CompiledProjectInput>,
    pub scope: crate::py::Object,
    pub references: IndexMap<Arc<Address>, Arc<CompiledIRReference>>,
}
identity_eq!(CompiledGrainOrigin);
impl CompiledGrainOrigin {
    /// py: line 873 (scope identity: see `CompiledGrainFactorIdentity::__post_init__`)
    pub fn __post_init__(&self) {
        if self.references.len() != self.root.records.len()
            || self
                .references
                .keys()
                .any(|address| !self.root.records.contains_key(address))
        {
            panic!("ValueError: Compiled grain requires the complete compiled root.");
        }
        if self.references.iter().any(|(address, reference)| {
            reference.kind != address.kind || reference.position != address.position
        }) {
            panic!("ValueError: Compiled grain requires exact scoped addresses.");
        }
    }
}
impl ProjectGrainOriginAuthority for CompiledGrainOrigin {}

/// py: `_project/project_grain.py:890` (`eq=False`: identity)
#[derive(Debug)]
pub struct CompiledGrainChange {
    pub origin: Arc<CompiledGrainOrigin>,
    pub witness: Arc<Record>,
    pub factor: Option<Arc<CompiledGrainFactorIdentity>>,
}
identity_eq!(CompiledGrainChange);
impl CompiledGrainChange {
    /// py: line 898
    pub fn __post_init__(&self) {
        let owned = self
            .origin
            .root
            .records
            .get(&self.witness.address)
            .is_some_and(|record| Arc::ptr_eq(record, &self.witness));
        if !owned
            || !matches!(self.witness.address.kind.as_str(), "result" | "set")
            || self
                .factor
                .as_ref()
                .is_some_and(|factor| !Arc::ptr_eq(&factor.origin, &self.origin))
        {
            panic!("ValueError: Compiled grain change requires exact resolved ownership.");
        }
    }
}
impl ProjectGrainOriginAuthority for CompiledGrainChange {}

/// py: `_project/project_grain.py:915` (`eq=False`: identity). The DISTINCT owns this origin
/// (`ProjectDistinct.origin`), so the witness reference is weak.
pub struct ProjectDistinctGrainOrigin {
    pub witness: Weak<ProjectDistinct>,
    pub kind: ProjectGrainOriginKind,
    pub factor: Option<Arc<ProjectDistinctGrainFactorIdentity>>,
}
identity_eq!(ProjectDistinctGrainOrigin);
impl ProjectDistinctGrainOrigin {
    /// py: line 924. `supported`, `global_input` and `owner` are the witness's
    /// `equivalence.supported`, `global_input` and `fields[0].identity.owner` (the witness is
    /// still being built when its `ProjectDistinct::new` calls this).
    pub fn new(
        witness: Weak<ProjectDistinct>,
        supported: bool,
        global_input: bool,
        owner: impl FnOnce() -> Arc<ProjectDeclarationOccurrenceIdentity>,
    ) -> Arc<Self> {
        if !supported {
            panic!("ValueError: Unsupported row equivalence cannot establish quotient grain.");
        }
        Arc::new_cyclic(|origin| Self {
            witness,
            kind: ProjectGrainOriginKind::DistinctQuotient,
            factor: (!global_input).then(|| {
                Arc::new(ProjectDistinctGrainFactorIdentity {
                    origin: origin.clone(),
                    owner: owner(),
                    kind: ProjectGrainFactorKind::DistinctDomain,
                })
            }),
        })
    }
    /// `self.witness` (alive while the DISTINCT is).
    pub fn witness(&self) -> Arc<ProjectDistinct> {
        self.witness
            .upgrade()
            .expect("DISTINCT grain origin outlived its DISTINCT")
    }
}
impl ProjectGrainOriginAuthority for ProjectDistinctGrainOrigin {}

/// py: `_project/project_grain.py:939` (`eq=False`: identity)
pub struct ProjectSetGrainOrigin {
    pub witness: Arc<ProjectSetOperation>,
    pub input_domains:
        Vec<crate::_project::project_final_outputs::ProjectPreservedRowDomainAuthority>,
    pub kind: ProjectGrainOriginKind,
    pub factor: Option<Arc<ProjectSetGrainFactorIdentity>>,
}
identity_eq!(ProjectSetGrainOrigin);
impl ProjectSetGrainOrigin {
    /// py: line 947
    pub fn new(
        ast: &Ast,
        witness: Arc<ProjectSetOperation>,
        input_domains: Vec<
            crate::_project::project_final_outputs::ProjectPreservedRowDomainAuthority,
        >,
    ) -> Arc<Self> {
        let OccDef::Definition(Definition::SetRelationDef(definition)) = witness.owner.definition
        else {
            panic!("TypeError: Set grain requires an exact set declaration.");
        };
        let kind = if witness.full_row_unique {
            ProjectGrainOriginKind::SetQuotient
        } else if ast.get(ast.get(definition).body).kind == SetOperationKind::Union {
            ProjectGrainOriginKind::SetAlternatives
        } else {
            ProjectGrainOriginKind::SetSubset
        };
        if input_domains.len() != witness.uses.len() {
            panic!("ValueError: Set origin must retain every operand domain/use.");
        }
        let owner = _declaration_identity(&witness.owner);
        Arc::new_cyclic(|origin| Self {
            witness,
            input_domains,
            kind,
            factor: (kind != ProjectGrainOriginKind::SetSubset).then(|| {
                Arc::new(ProjectSetGrainFactorIdentity {
                    origin: origin.clone(),
                    owner,
                    kind: ProjectGrainFactorKind::SetDomain,
                })
            }),
        })
    }
}
impl ProjectGrainOriginAuthority for ProjectSetGrainOrigin {}

/// py: `_project/project_grain.py:973` (`eq=False`: identity)
pub struct ProjectCompositeGrainOriginAuthority {
    pub left: Arc<dyn ProjectGrainOriginAuthority>,
    pub right: Arc<dyn ProjectGrainOriginAuthority>,
    pub witness: crate::py::Witness,
}
identity_eq!(ProjectCompositeGrainOriginAuthority);
impl ProjectGrainOriginAuthority for ProjectCompositeGrainOriginAuthority {}

/// py: `_project/project_grain.py:989`
pub fn _aggregate_origin_matches_context(
    origin: &ProjectConcreteGrainOrigin,
    context: &Arc<ProjectIRAggregateEvaluationContext>,
) -> bool {
    let expected_kind = if context.group_keys.is_empty() {
        ProjectGrainOriginKind::GlobalAggregate
    } else {
        ProjectGrainOriginKind::GroupedResult
    };
    let node = &context.operator.node;
    let identity_matches = origin.identity.operator.as_ref() == Some(&node.r#ref)
        && origin.identity.owner == node.anchor.identity
        && origin.identity.kind == expected_kind;
    match &origin.basis.witness {
        ProjectGrainDerivationWitness::ProjectGroupedGrainWitness(witness) => {
            identity_matches && Arc::ptr_eq(&witness.context, context)
        }
        ProjectGrainDerivationWitness::ProjectGlobalGrainWitness(witness) => {
            identity_matches && Arc::ptr_eq(&witness.context, context)
        }
        ProjectGrainDerivationWitness::ProjectSourceGrainWitness(_) => false,
    }
}

/// py: `_project/project_grain.py:1012`
#[derive(Clone)]
pub struct ProjectGrainOriginSet {
    pub value_fds: Arc<ProjectValueFDBasisSet>,
    pub evaluation: Arc<ProjectIREvaluationContextStage>,
    pub source_origins: Vec<Arc<ProjectConcreteGrainOrigin>>,
    pub aggregate_origins: Vec<Arc<ProjectConcreteGrainOrigin>>,
    pub non_concrete: Vec<Arc<ProjectNonConcreteGrainSubject>>,
}
py_eq!(ProjectGrainOriginSet; source_origins, aggregate_origins, non_concrete);
impl ProjectGrainOriginSet {
    /// py: line 1031, its snapshot and non-concrete checks (Python's re-derivation of the
    /// concrete origins from the same inputs is not repeated: `build_project_grain_origins` is
    /// their only constructor).
    pub fn __post_init__(&self) {
        let semantic_facts = self
            .value_fds
            .row_keys
            .semantic_result
            .module_semantic_facts
            .as_ref();
        if !semantic_facts
            .is_some_and(|facts| Arc::ptr_eq(facts, &self.evaluation.project_plan.semantic_facts))
        {
            panic!("ValueError: Grain origins require one exact semantic snapshot.");
        }
        let expected = _expected_non_concrete(&self.evaluation);
        if self.non_concrete.len() != expected.len()
            || self
                .non_concrete
                .iter()
                .zip(&expected)
                .any(|(subject, expected)| {
                    subject.kind != expected.kind
                        || !Arc::ptr_eq(&subject.semantic, &expected.semantic)
                        || match (&subject.readiness, &expected.readiness) {
                            (Some(actual), Some(expected)) => !Arc::ptr_eq(actual, expected),
                            (None, None) => false,
                            _ => true,
                        }
                })
        {
            panic!("ValueError: Non-concrete grain subjects must be complete and exact.");
        }
    }

    /// py: line 1121
    pub fn origins(&self) -> Vec<Arc<ProjectConcreteGrainOrigin>> {
        self.source_origins
            .iter()
            .chain(&self.aggregate_origins)
            .cloned()
            .collect()
    }
}
impl ProjectGrainOriginAuthority for ProjectGrainOriginSet {}

/// py: `_project/project_grain.py:1124`
// An origin has zero or one factor and no dependencies. No collision or
// foreign dependency is possible before the first join.
fn _empty_dependency_index(
    factor: Option<ProjectGrainFactorIdentity>,
) -> Arc<ProjectGrainDependencyIndex> {
    let universe = Arc::new(ProjectGrainFactorUniverse {
        factors: factor
            .into_iter()
            .map(|identity| Arc::new(ProjectGrainDomainFactor { identity }))
            .collect(),
    });
    Arc::new(ProjectGrainDependencyIndex {
        positions: _factor_positions(&universe),
        incidents: vec![Vec::new(); universe.factors.len()],
        universe,
        facts: Vec::new(),
        rules: Vec::new(),
        closures: GrainClosures::default(),
    })
}

fn _concrete_origin(
    kind: ProjectGrainOriginKind,
    owner: Arc<ProjectDeclarationOccurrenceIdentity>,
    operator: Option<Arc<ProjectIRPlanNodeRef>>,
    state: ProjectGrainBasisState,
    factor: Option<ProjectGrainFactorIdentity>,
    witness: ProjectGrainDerivationWitness,
) -> Arc<ProjectConcreteGrainOrigin> {
    let identity = ProjectGrainOriginIdentity {
        kind,
        owner,
        operator,
    };
    identity.__post_init__();
    let dependency_index = _empty_dependency_index(factor);
    let basis = ProjectGrainBasis {
        state,
        universe: dependency_index.universe.clone(),
        dependencies: Vec::new(),
        dependency_index,
        witness,
    };
    basis.__post_init__();
    let origin = ProjectConcreteGrainOrigin {
        identity: Arc::new(identity),
        basis: Arc::new(basis),
    };
    origin.__post_init__();
    Arc::new(origin)
}

/// py: `_project/project_grain.py:1131`
pub fn _source_origin(basis: &Arc<ProjectValueFDBasis>) -> Arc<ProjectConcreteGrainOrigin> {
    let semantic = basis.universe.scope.relation.clone();
    let owner = basis.universe.scope.owner.clone();
    let factor = ProjectSourceGrainFactorIdentity::new(owner.clone(), semantic.clone());
    let witness = ProjectSourceGrainWitness {
        semantic,
        value_fds: basis.clone(),
    };
    witness.__post_init__();
    _concrete_origin(
        ProjectGrainOriginKind::SourceRowDomain,
        owner,
        None,
        ProjectGrainBasisState::Factorized,
        Some(ProjectGrainFactorIdentity::ProjectSourceGrainFactorIdentity(factor)),
        ProjectGrainDerivationWitness::ProjectSourceGrainWitness(Arc::new(witness)),
    )
}

/// py: `_project/project_grain.py:1156`
pub fn _aggregate_origin(
    context: &Arc<ProjectIRAggregateEvaluationContext>,
) -> Option<Arc<ProjectConcreteGrainOrigin>> {
    let owner = context.operator.node.anchor.identity.clone();
    let operator = context.operator.node.r#ref.clone();
    if !context.group_keys.is_empty() {
        let factor = ProjectGroupedGrainFactorIdentity::new(
            owner.clone(),
            operator.clone(),
            context.clone(),
        );
        let witness = ProjectGroupedGrainWitness {
            context: context.clone(),
            group_keys: context.group_keys.clone(),
        };
        witness.__post_init__();
        return Some(_concrete_origin(
            ProjectGrainOriginKind::GroupedResult,
            owner,
            Some(operator),
            ProjectGrainBasisState::Factorized,
            Some(ProjectGrainFactorIdentity::ProjectGroupedGrainFactorIdentity(factor)),
            ProjectGrainDerivationWitness::ProjectGroupedGrainWitness(Arc::new(witness)),
        ));
    }
    if context.aggregate_results.is_empty() {
        return None;
    }
    let witness = ProjectGlobalGrainWitness {
        context: context.clone(),
    };
    witness.__post_init__();
    Some(_concrete_origin(
        ProjectGrainOriginKind::GlobalAggregate,
        owner,
        Some(operator),
        ProjectGrainBasisState::Global,
        None,
        ProjectGrainDerivationWitness::ProjectGlobalGrainWitness(Arc::new(witness)),
    ))
}

/// py: `_project/project_grain.py:1206`
pub fn build_project_grain_origins(
    value_fds: &Arc<ProjectValueFDBasisSet>,
    evaluation: &Arc<ProjectIREvaluationContextStage>,
) -> Arc<ProjectGrainOriginSet> {
    let semantic_facts = value_fds
        .row_keys
        .semantic_result
        .module_semantic_facts
        .as_ref();
    if !semantic_facts
        .is_some_and(|facts| Arc::ptr_eq(facts, &evaluation.project_plan.semantic_facts))
    {
        panic!("ValueError: Grain construction requires one exact semantic snapshot.");
    }
    let source_origins = value_fds.bases.iter().map(_source_origin).collect();
    let aggregate_origins = evaluation
        .aggregate_contexts
        .iter()
        .filter_map(_aggregate_origin)
        .collect();
    let non_concrete = _expected_non_concrete(evaluation)
        .into_iter()
        .map(Arc::new)
        .collect();
    let origins = ProjectGrainOriginSet {
        value_fds: value_fds.clone(),
        evaluation: evaluation.clone(),
        source_origins,
        aggregate_origins,
        non_concrete,
    };
    origins.__post_init__();
    Arc::new(origins)
}

/// py: `_project/project_grain.py:1072`: the non-concrete subjects of the plan's fragments, in
/// fragment order (a non-concrete source's row domain, then a non-concrete aggregate context).
fn _expected_non_concrete(
    evaluation: &ProjectIREvaluationContextStage,
) -> Vec<ProjectNonConcreteGrainSubject> {
    let mut non_concrete = Vec::new();
    for fragment in &evaluation.project_plan.fragments {
        let semantic = fragment.semantic_facts();
        if matches!(
            semantic.owner.definition,
            OccDef::Definition(Definition::SourceDef(_))
        ) && semantic.state.status != ProjectRelationRowSchemaStatus::Concrete
        {
            let subject = ProjectNonConcreteGrainSubject {
                kind: ProjectNonConcreteGrainOriginKind::SourceRowDomain,
                semantic: semantic.clone(),
                readiness: None,
            };
            subject.__post_init__();
            non_concrete.push(subject);
        }
        if let Some(readiness) = &semantic.aggregate_grouped_clause_readiness
            && readiness.status != ProjectAggregateGroupedClauseReadinessStatus::Concrete
        {
            let subject = ProjectNonConcreteGrainSubject {
                kind: ProjectNonConcreteGrainOriginKind::AggregateContext,
                semantic: semantic.clone(),
                readiness: Some(readiness.clone()),
            };
            subject.__post_init__();
            non_concrete.push(subject);
        }
    }
    non_concrete
}
