//! Mirror of `pietto._project.project_ir_relational_properties` (`src/pietto/_project/project_ir_relational_properties.py`, 1468 lines; Pietto 191f0eed).
//!
//! Python's `sum(1 << position ...)` masks are [`Mask`] sums (`Mask::add`). `supports` items
//! are [`ProjectIRSupport`]; the grain `witness` is a [`Witness`].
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
use std::collections::{BinaryHeap, HashMap, HashSet, VecDeque};
use std::sync::Arc;

use indexmap::map::Entry;
use indexmap::{IndexMap, IndexSet};
use pietto_ast::ast_nodes::{Ast, Expr, SetOperationKind};

use crate::_project::model::{
    ProjectResolvedTypeKind, ProjectRowField, ProjectRowFieldNullability,
};
use crate::_project::module_catalog::ProjectDeclarationOccurrence;
use crate::_project::project_current_joins::JoinDependencies;
use crate::_project::project_grain::{
    ProjectGrainBasisState, ProjectGrainDependencyFact, ProjectGrainDomainFactor,
    ProjectGrainFactorIdentity, ProjectGrainOriginAuthority, ProjectGrainOriginSet,
    ProjectSetGrainOrigin,
};
use crate::_project::project_ir::{
    ProjectIROutputValueOccurrence, ProjectIRPlanNodeOccurrence, ProjectIRRelationAnchor,
    ProjectIRStructuralUseOccurrence,
};
use crate::_project::project_ir_evaluation_context::ProjectIREvaluationContextStage;
use crate::_project::project_ir_evaluation_context::ProjectIRGroupedEvaluationContext;
use crate::_project::project_ir_joins::JoinGrain;
use crate::_project::project_ir_operators::{
    ProjectIRLogicalOperatorKind, ProjectIRLogicalOperatorOccurrence,
};
use crate::_project::project_ir_properties::{
    ProjectIRCurrentOutput, ProjectIRCurrentRowShape, ProjectIRJoinRowOutput,
    ProjectIRRelationRowOutput,
};
use crate::_project::project_ir_verification::{
    ProjectIRVerificationResult, derive_project_ir_topological_order,
};
use crate::_project::project_reliances::{declared, least};
use crate::_project::project_row_keys::ProjectCandidateKeyFact;
use crate::_project::project_row_keys::ProjectRowUniquenessStrength;
use crate::_project::project_value_fds::{Mask, rule_incidents};
use crate::py::Witness;
use pietto_semantic::semantic::premises::Relied;

/// One item of a key's or FD's `supports` (Python keeps the supporting objects). The kinds a
/// reader inspects are typed: `_key_shape` walks keys, FDs and key facts to a UNIQUE's shape,
/// `current_grouped_key_match` looks for a grouped context, compiled builds read key facts.
/// Other supports (JOIN witnesses, grain origins, authorities) are `Opaque`.
#[derive(Clone)]
pub enum ProjectIRSupport {
    Key(Arc<ProjectIROutputCandidateKey>),
    Fd(Arc<ProjectIROutputValueFD>),
    CandidateKeyFact(Arc<ProjectCandidateKeyFact>),
    GroupedContext(Arc<dyn ProjectIRGroupedEvaluationContext>),
    Opaque(Witness),
}
impl ProjectIRSupport {
    /// The supporting object as a [`Witness`].
    pub fn witness(&self) -> Witness {
        match self {
            Self::Key(item) => Witness::of(item),
            Self::Fd(item) => Witness::of(item),
            Self::CandidateKeyFact(item) => Witness::of(item),
            Self::GroupedContext(item) => Witness::Record(item.clone()),
            Self::Opaque(item) => item.clone(),
        }
    }
}
/// Where an output key's or value FD's claim, at its own `strength`, comes from, weakest first
/// (Phase88 88A, PL.161 P88-2 A). A fact that two derivations give takes the stronger; one that
/// rests on two facts, the weaker. Not compared (`py_eq!` leaves it out, as `alternative`) and
/// printed nowhere: no record, inspection or output reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ProjectIRFactProvenance {
    /// Untraced, e.g. a compiled uniqueness declaration or a key kept by a single match.
    Unknown,
    /// Rests on an authored `unique(...)`, which the data may violate.
    Declared,
    /// Holds in every database state: a GROUP BY key, a DISTINCT output, an output of at most
    /// one row (`limit` 0 or 1, `X except X`), and their images.
    EveryState,
}
/// The methods of [`ProjectIRRelationalRowOutputExtension`], apart from its `Send + Sync` (engineering lesson BT-1).
pub trait ProjectIRRelationalRowOutputExtensionMethods {
    /// `output.occurrence`.
    fn occurrence(&self) -> Arc<ProjectIROutputValueOccurrence> {
        panic!("NotImplementedError: ProjectIRRelationalRowOutputExtension.occurrence")
    }
    /// `(field.evidence, field.effective_nullability)` of `output.row_shape.fields`.
    fn row_fields(&self) -> Vec<(Arc<ProjectRowField>, ProjectRowFieldNullability)> {
        panic!("NotImplementedError: ProjectIRRelationalRowOutputExtension.row_shape")
    }
    /// `output.row_shape.relation`.
    fn relation(&self) -> Arc<ProjectIRRelationAnchor> {
        panic!("NotImplementedError: ProjectIRRelationalRowOutputExtension.row_shape")
    }
    /// `output.node.kind` of a `CompiledIRRowOutput`; `None` for every other extension
    /// (py: `project_multifact._localized_input_factors`).
    fn compiled_node_kind(&self) -> Option<String> {
        None
    }
}
/// py: `_project/project_ir_relational_properties.py:54`. An additive private row output
/// (a materialized JOIN input, a query-block or compiled row output) gives the algebra its
/// occurrence and row fields.
pub trait ProjectIRRelationalRowOutputExtension:
    ProjectIRRelationalRowOutputExtensionMethods + std::any::Any + Send + Sync
{
}

/// py: `_project/project_ir_relational_properties.py:63`
#[derive(Clone)]
pub enum ProjectIRRelationalRowOutput {
    ProjectIRRelationRowOutput(Arc<ProjectIRRelationRowOutput>),
    ProjectIRJoinRowOutput(Arc<ProjectIRJoinRowOutput>),
    ProjectIRRelationalRowOutputExtension(Arc<dyn ProjectIRRelationalRowOutputExtension>),
}
impl PartialEq for ProjectIRRelationalRowOutput {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::ProjectIRRelationRowOutput(a), Self::ProjectIRRelationRowOutput(b)) => a == b,
            (Self::ProjectIRJoinRowOutput(a), Self::ProjectIRJoinRowOutput(b)) => a == b,
            _ => self.is(other),
        }
    }
}
impl Eq for ProjectIRRelationalRowOutput {}
impl ProjectIRRelationalRowOutput {
    /// Python `self is other`.
    pub fn is(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::ProjectIRRelationRowOutput(a), Self::ProjectIRRelationRowOutput(b)) => {
                Arc::ptr_eq(a, b)
            }
            (Self::ProjectIRJoinRowOutput(a), Self::ProjectIRJoinRowOutput(b)) => Arc::ptr_eq(a, b),
            (
                Self::ProjectIRRelationalRowOutputExtension(a),
                Self::ProjectIRRelationalRowOutputExtension(b),
            ) => std::ptr::addr_eq(Arc::as_ptr(a), Arc::as_ptr(b)),
            _ => false,
        }
    }
    /// `output.occurrence`.
    pub fn occurrence(&self) -> Arc<ProjectIROutputValueOccurrence> {
        match self {
            Self::ProjectIRRelationRowOutput(output) => output.occurrence.clone(),
            Self::ProjectIRJoinRowOutput(output) => output.occurrence.clone(),
            Self::ProjectIRRelationalRowOutputExtension(output) => output.occurrence(),
        }
    }
    /// `(evidence, effective nullability)` of each `output.row_shape.fields` member
    /// (py: `ProjectIROutputFieldOccurrence.__post_init__`).
    pub fn row_fields(&self) -> Vec<(Arc<ProjectRowField>, ProjectRowFieldNullability)> {
        match self {
            Self::ProjectIRRelationRowOutput(output) => {
                let evidence: Vec<_> = match &output.row_shape {
                    ProjectIRCurrentRowShape::ProjectIRRowShape(shape) => shape
                        .fields
                        .iter()
                        .map(|field| field.evidence.clone())
                        .collect(),
                    ProjectIRCurrentRowShape::ProjectIRStageRowShape(shape) => shape
                        .fields
                        .iter()
                        .map(|field| field.evidence.clone())
                        .collect(),
                };
                evidence
                    .into_iter()
                    .map(|field| (field.clone(), field.nullability))
                    .collect()
            }
            Self::ProjectIRJoinRowOutput(output) => output
                .row_shape
                .fields
                .iter()
                .map(|field| (field.evidence.clone(), field.effective_nullability))
                .collect(),
            Self::ProjectIRRelationalRowOutputExtension(output) => output.row_fields(),
        }
    }
    /// `output.row_shape.relation`.
    pub fn relation(&self) -> Arc<ProjectIRRelationAnchor> {
        match self {
            Self::ProjectIRRelationRowOutput(output) => output.row_shape.relation(),
            Self::ProjectIRJoinRowOutput(output) => output.row_shape.relation.clone(),
            Self::ProjectIRRelationalRowOutputExtension(output) => output.relation(),
        }
    }
}

/// py: `_project/project_ir_relational_properties.py:78`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectIRGrainComparisonStatus {
    /// `EQUAL`
    Equal,
    /// `LEFT_FINER`
    LeftFiner,
    /// `RIGHT_FINER`
    RightFiner,
    /// `INCOMPARABLE`
    Incomparable,
    /// `UNKNOWN`
    Unknown,
    /// `CONFLICT`
    Conflict,
}
impl ProjectIRGrainComparisonStatus {
    pub const ALL: &'static [Self] = &[
        Self::Equal,
        Self::LeftFiner,
        Self::RightFiner,
        Self::Incomparable,
        Self::Unknown,
        Self::Conflict,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::Equal => "equal",
            Self::LeftFiner => "left_finer",
            Self::RightFiner => "right_finer",
            Self::Incomparable => "incomparable",
            Self::Unknown => "unknown",
            Self::Conflict => "conflict",
        }
    }
}
impl PartialOrd for ProjectIRGrainComparisonStatus {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectIRGrainComparisonStatus {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_ir_relational_properties.py:87`
#[derive(Clone, PartialEq, Eq)]
pub struct ProjectIROutputFieldOccurrence {
    pub output: ProjectIRRelationalRowOutput,
    pub field_position: i64,
    pub evidence: Arc<ProjectRowField>,
    pub effective_nullability: ProjectRowFieldNullability,
}

/// py: `_project/project_ir_relational_properties.py:117` (`eq=False`: identity)
pub struct ProjectIROutputValueClass {
    pub output: ProjectIRRelationalRowOutput,
    pub members: Vec<Arc<ProjectIROutputFieldOccurrence>>,
}
impl PartialEq for ProjectIROutputValueClass {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectIROutputValueClass {}
impl std::hash::Hash for ProjectIROutputValueClass {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectIROutputValueClass {
    pub fn new(
        output: &ProjectIRRelationalRowOutput,
        members: Vec<Arc<ProjectIROutputFieldOccurrence>>,
    ) -> Arc<Self> {
        let value = Self {
            output: output.clone(),
            members,
        };
        value.__post_init__();
        Arc::new(value)
    }
    /// py: line 122
    pub fn __post_init__(&self) {
        if self.members.is_empty() {
            panic!("ValueError: Value class requires one exact output and members.");
        }
        if self
            .members
            .iter()
            .any(|member| !member.output.is(&self.output))
        {
            panic!("ValueError: Value-class members must share one output occurrence.");
        }
    }
    fn first_position(&self) -> i64 {
        self.members
            .iter()
            .map(|member| member.field_position)
            .min()
            .unwrap_or(i64::MAX)
    }
}

type ValueClass = Arc<ProjectIROutputValueClass>;

/// py: `_project/project_ir_relational_properties.py:130`
#[derive(Clone)]
pub struct ProjectIROutputCandidateKey {
    pub output: ProjectIRRelationalRowOutput,
    pub determinants: Vec<ValueClass>,
    pub strength: ProjectRowUniquenessStrength,
    pub supports: Vec<ProjectIRSupport>,
    /// True where it stands for no key that `main` gave (`grouped_key_classes`,
    /// `_frontier`): past `JOIN_ALTERNATIVE_PAIRS` a JOIN does not pair it, and
    /// past `GROUPED_KEY_CHOICES` a grouping does not image it. Not compared.
    pub alternative: bool,
    /// Where the key comes from. Not compared.
    pub provenance: ProjectIRFactProvenance,
    /// The declared keys it rests on. Not compared.
    pub relied: Relied,
}
crate::_project::project_ir::py_eq!(ProjectIROutputCandidateKey; output, determinants, strength);
impl ProjectIROutputCandidateKey {
    /// py: line 137
    pub fn __post_init__(&self) {
        #[cfg(feature = "forge-counters")]
        pietto_semantic::forge_counters::hit("ProjectIROutputCandidateKey.__post_init__");
        // No determinant at all is the key of at most one row.
        if self
            .determinants
            .iter()
            .any(|item| !item.output.is(&self.output))
            || self.supports.is_empty()
        {
            panic!("ValueError: Output key requires exact determinants and support.");
        }
    }
    pub(crate) fn make(
        output: &ProjectIRRelationalRowOutput,
        determinants: Vec<ValueClass>,
        strength: ProjectRowUniquenessStrength,
        supports: Vec<ProjectIRSupport>,
        provenance: ProjectIRFactProvenance,
        relied: Relied,
    ) -> Arc<Self> {
        Self::make_alt(
            output,
            determinants,
            strength,
            supports,
            false,
            provenance,
            relied,
        )
    }
    pub(crate) fn make_alt(
        output: &ProjectIRRelationalRowOutput,
        determinants: Vec<ValueClass>,
        strength: ProjectRowUniquenessStrength,
        supports: Vec<ProjectIRSupport>,
        alternative: bool,
        provenance: ProjectIRFactProvenance,
        relied: Relied,
    ) -> Arc<Self> {
        let value = Self {
            output: output.clone(),
            determinants,
            strength,
            supports,
            alternative,
            provenance,
            relied,
        };
        value.__post_init__();
        Arc::new(value)
    }
}

/// py: `_project/project_ir_relational_properties.py:148`
#[derive(Clone)]
pub struct ProjectIROutputValueFD {
    pub output: ProjectIRRelationalRowOutput,
    pub determinants: Vec<ValueClass>,
    pub dependents: Vec<ValueClass>,
    pub strength: ProjectRowUniquenessStrength,
    pub supports: Vec<ProjectIRSupport>,
    /// Where the dependency comes from. Not compared.
    pub provenance: ProjectIRFactProvenance,
    /// The declared keys it rests on. Not compared.
    pub relied: Relied,
}
crate::_project::project_ir::py_eq!(
    ProjectIROutputValueFD; output, determinants, dependents, strength
);
impl ProjectIROutputValueFD {
    /// py: line 156
    pub fn __post_init__(&self) {
        #[cfg(feature = "forge-counters")]
        pietto_semantic::forge_counters::hit("ProjectIROutputValueFD.__post_init__");
        #[allow(clippy::mutable_key_type)] // value classes hash by identity; no lock is read
        let determinants: HashSet<_> = self.determinants.iter().collect();
        if self.dependents.is_empty()
            || self
                .determinants
                .iter()
                .chain(&self.dependents)
                .any(|item| !item.output.is(&self.output))
            || self
                .dependents
                .iter()
                .any(|item| determinants.contains(item))
            || self.supports.is_empty()
        {
            panic!("ValueError: Output FD requires exact non-trivial local classes.");
        }
    }
    pub(crate) fn make(
        output: &ProjectIRRelationalRowOutput,
        determinants: Vec<ValueClass>,
        dependents: Vec<ValueClass>,
        strength: ProjectRowUniquenessStrength,
        supports: Vec<ProjectIRSupport>,
        provenance: ProjectIRFactProvenance,
        relied: Relied,
    ) -> Arc<Self> {
        let value = Self {
            output: output.clone(),
            determinants,
            dependents,
            strength,
            supports,
            provenance,
            relied,
        };
        value.__post_init__();
        Arc::new(value)
    }
}

/// py: `_project/project_ir_relational_properties.py:172`
#[derive(Clone)]
pub struct ProjectIRCompiledOutputFDRule {
    pub fact: Arc<ProjectIROutputValueFD>,
    pub lhs_mask: Mask,
    pub rhs_mask: Mask,
}
crate::_project::project_ir::py_eq!(ProjectIRCompiledOutputFDRule; lhs_mask, rhs_mask);

/// py: `_project/project_ir_relational_properties.py:179`
#[derive(Clone)]
pub struct ProjectIROutputFDIndex {
    pub output: ProjectIRRelationalRowOutput,
    pub universe: Vec<ValueClass>,
    pub facts: Vec<Arc<ProjectIROutputValueFD>>,
    pub positions: IndexMap<ValueClass, i64>,
    pub strict_rules: Vec<Arc<ProjectIRCompiledOutputFDRule>>,
    pub lax_rules: Vec<Arc<ProjectIRCompiledOutputFDRule>>,
    pub incidents: Vec<Vec<i64>>,
}
crate::_project::project_ir::py_eq!(
    ProjectIROutputFDIndex; output, universe, facts, strict_rules, lax_rules, incidents
);

/// `sum(1 << positions[item] for item in items)`.
fn _sum_mask(positions: &IndexMap<ValueClass, i64>, items: &[ValueClass]) -> Mask {
    Mask::sum(items.iter().map(|item| positions[item] as usize))
}

/// py: `_project/project_ir_relational_properties.py:199`
#[derive(Clone, PartialEq, Eq)]
pub struct ProjectIROutputValueClassSet {
    pub index: Arc<ProjectIROutputFDIndex>,
    pub classes: Vec<ValueClass>,
    pub mask: Mask,
}
impl ProjectIROutputValueClassSet {
    /// py: line 205 (`mask` is derived, `init=False`)
    pub fn new(index: &Arc<ProjectIROutputFDIndex>, classes: Vec<ValueClass>) -> Arc<Self> {
        if classes
            .iter()
            .any(|item| !index.positions.contains_key(item))
        {
            panic!("ValueError: Value-class set requires the exact FD universe.");
        }
        let mask = _sum_mask(&index.positions, &classes);
        if !mask.selected(&index.universe).eq(classes.iter()) {
            panic!("ValueError: Value-class set must retain exact universe order.");
        }
        Arc::new(Self {
            index: index.clone(),
            classes,
            mask,
        })
    }
}

/// py: `_project/project_ir_relational_properties.py:222`
#[derive(Clone)]
pub struct ProjectIROutputFDProofStep {
    pub fact: Arc<ProjectIROutputValueFD>,
    pub derived: Vec<ValueClass>,
}
crate::_project::project_ir::py_eq!(ProjectIROutputFDProofStep; derived);

/// py: `_project/project_ir_relational_properties.py:228`
#[derive(Clone, PartialEq, Eq)]
pub struct ProjectIROutputStrictClosure {
    pub seed: Arc<ProjectIROutputValueClassSet>,
    pub classes: Arc<ProjectIROutputValueClassSet>,
    pub witness: Vec<Arc<ProjectIROutputFDProofStep>>,
}

/// py: `_project/project_ir_relational_properties.py:232`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectIROutputDeterminationStatus {
    /// `PROVEN`
    Proven,
    /// `NOT_PROVEN`
    NotProven,
}
impl ProjectIROutputDeterminationStatus {
    pub const ALL: &'static [Self] = &[Self::Proven, Self::NotProven];
    pub fn value(self) -> &'static str {
        match self {
            Self::Proven => "proven",
            Self::NotProven => "not_proven",
        }
    }
}
impl PartialOrd for ProjectIROutputDeterminationStatus {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectIROutputDeterminationStatus {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_ir_relational_properties.py:241`
#[derive(Clone, PartialEq, Eq)]
pub struct ProjectIROutputDeterminationResult {
    pub seed: Arc<ProjectIROutputValueClassSet>,
    pub requested: Arc<ProjectIROutputValueClassSet>,
    pub closure: Arc<ProjectIROutputStrictClosure>,
    pub status: ProjectIROutputDeterminationStatus,
}

/// py: `_project/project_ir_relational_properties.py:249`
#[derive(Clone)]
pub struct ProjectIRProvidedIntrinsicGrain {
    pub output: ProjectIRRelationalRowOutput,
    pub state: ProjectGrainBasisState,
    pub origin_set: Arc<dyn ProjectGrainOriginAuthority>,
    pub witness: Witness,
    image: GrainImage,
}

/// The ordered image includes every occurrence, even when several paths
/// introduce the same underlying source. Compiled and base images are eager.
#[derive(Clone)]
pub struct ProjectGrainFacts {
    pub factors: Vec<Arc<ProjectGrainDomainFactor>>,
    pub active: Vec<ProjectGrainFactorIdentity>,
    pub dependencies: Vec<Arc<ProjectGrainDependencyFact>>,
}

#[derive(Clone)]
enum GrainImage {
    Ready(Arc<ProjectGrainFacts>),
    Join(Arc<JoinGrain>),
}

impl std::ops::Deref for ProjectIRProvidedIntrinsicGrain {
    type Target = ProjectGrainFacts;

    fn deref(&self) -> &Self::Target {
        match &self.image {
            GrainImage::Ready(value) => value,
            GrainImage::Join(join) => join.expanded(),
        }
    }
}

// A detached copy may be altered by a forge test or a compiled replay.
// Never alter the original graph or its memoized evidence.
impl std::ops::DerefMut for ProjectIRProvidedIntrinsicGrain {
    fn deref_mut(&mut self) -> &mut Self::Target {
        if let GrainImage::Join(join) = &self.image {
            self.image = GrainImage::Ready(Arc::new(join.expanded().clone()));
        }
        let GrainImage::Ready(facts) = &mut self.image else {
            unreachable!()
        };
        Arc::make_mut(facts)
    }
}

crate::_project::project_ir::py_eq!(
    ProjectIRProvidedIntrinsicGrain; output, state, factors, active, dependencies
);
impl ProjectIRProvidedIntrinsicGrain {
    pub(crate) fn joined(
        output: &ProjectIRRelationalRowOutput,
        state: ProjectGrainBasisState,
        join: JoinGrain,
        origin_set: Arc<dyn ProjectGrainOriginAuthority>,
        witness: Witness,
    ) -> Arc<Self> {
        // Compiled replay validates the entire JOIN at construction.
        let image = if join.is_compiled() {
            GrainImage::Ready(Arc::new(join.expand()))
        } else {
            GrainImage::Join(Arc::new(join))
        };
        Arc::new(Self {
            output: output.clone(),
            state,
            image,
            origin_set,
            witness,
        })
    }

    pub(crate) fn join_image(&self) -> Option<&JoinGrain> {
        match &self.image {
            GrainImage::Ready(_) => None,
            GrainImage::Join(join) => Some(join),
        }
    }

    /// Whether reading this grain's factors would still require expansion.
    #[must_use]
    pub fn is_deferred(&self) -> bool {
        self.join_image()
            .is_some_and(|join| join.expanded.get().is_none())
    }

    pub(crate) fn has_active(&self) -> bool {
        match &self.image {
            GrainImage::Ready(facts) => !facts.active.is_empty(),
            GrainImage::Join(join) => join.has_active,
        }
    }

    pub(crate) fn preserving(
        &self,
        output: &ProjectIRRelationalRowOutput,
        origin_set: Arc<dyn ProjectGrainOriginAuthority>,
        witness: Witness,
    ) -> Arc<Self> {
        // A detached copy can carry a changed state or an altered list.
        // Check every available fact without forcing a new path expansion.
        let facts = match &self.image {
            GrainImage::Ready(value) => Some(value.as_ref()),
            GrainImage::Join(join) => join.expanded.get(),
        };
        ProjectGrainFacts::validate_available(self.state, self.has_active(), facts);
        Arc::new(Self {
            output: output.clone(),
            state: self.state,
            image: self.image.clone(),
            origin_set,
            witness,
        })
    }

    /// This grain at the output of the finished relation whose rows it describes, `relation`
    /// naming them. Each proof about a JOIN uses an input's active factors all together, so what
    /// the relation's own JOINs introduce ends here: a joined row is the one factor `relation`, a
    /// grouped row is its group and a global row is none. A read then adds one factor, whatever
    /// the relation reads. A grain without a JOIN factor stays as it is.
    #[must_use]
    pub fn finished(
        self: &Arc<Self>,
        relation: impl FnOnce() -> ProjectGrainFactorIdentity,
    ) -> Arc<Self> {
        use crate::_project::project_ir_joins::_is_join_factor;
        let active = match &self.image {
            // Its active factors are JOIN factors; a deferred image stays unexpanded.
            GrainImage::Join(join) if join.has_active => vec![relation()],
            GrainImage::Join(_) => Vec::new(),
            GrainImage::Ready(facts) => {
                if !(facts.factors.iter()).any(|factor| _is_join_factor(&factor.identity)) {
                    return Arc::clone(self);
                }
                if facts.active.iter().any(_is_join_factor) {
                    vec![relation()]
                } else {
                    facts.active.clone()
                }
            }
        };
        Self::make(
            &self.output,
            self.state,
            active
                .iter()
                .map(|identity| {
                    Arc::new(ProjectGrainDomainFactor {
                        identity: identity.clone(),
                    })
                })
                .collect(),
            active,
            Vec::new(),
            self.origin_set.clone(),
            self.witness.clone(),
        )
    }

    /// py: line 263
    pub fn __post_init__(&self) {
        self.validate(self.state);
    }

    pub fn make(
        output: &ProjectIRRelationalRowOutput,
        state: ProjectGrainBasisState,
        factors: Vec<Arc<ProjectGrainDomainFactor>>,
        active: Vec<ProjectGrainFactorIdentity>,
        dependencies: Vec<Arc<ProjectGrainDependencyFact>>,
        origin_set: Arc<dyn ProjectGrainOriginAuthority>,
        witness: Witness,
    ) -> Arc<Self> {
        let value = Self {
            output: output.clone(),
            state,
            image: GrainImage::Ready(Arc::new(ProjectGrainFacts {
                factors,
                active,
                dependencies,
            })),
            origin_set,
            witness,
        };
        value.__post_init__();
        Arc::new(value)
    }
}

impl ProjectGrainFacts {
    pub(crate) fn validate(&self, state: ProjectGrainBasisState) {
        Self::validate_available(state, !self.active.is_empty(), Some(self));
    }

    fn validate_available(state: ProjectGrainBasisState, has_active: bool, facts: Option<&Self>) {
        if !matches!(
            state,
            ProjectGrainBasisState::Factorized
                | ProjectGrainBasisState::Global
                | ProjectGrainBasisState::Unknown
        ) {
            panic!("ValueError: Provided grain requires one exact output state.");
        }
        if let Some(facts) = facts {
            #[allow(clippy::mutable_key_type)]
            // identities hash by value; the lint sees an inner lock it never reads
            let identities: HashSet<_> = facts
                .factors
                .iter()
                .map(|factor| &factor.identity)
                .collect();
            if facts.active.iter().any(|item| !identities.contains(item)) {
                panic!("ValueError: Active grain factors require the exact local universe.");
            }
        }
        if state == ProjectGrainBasisState::Global && has_active {
            panic!("ValueError: GLOBAL provided grain has no active factors.");
        }
    }
}

/// py: `_project/project_ir_relational_properties.py:285`
#[derive(Clone)]
pub struct ProjectIROutputRelationalProperties {
    pub output: ProjectIRRelationalRowOutput,
    pub fields: Vec<Arc<ProjectIROutputFieldOccurrence>>,
    pub value_classes: Vec<ValueClass>,
    pub keys: Vec<Arc<ProjectIROutputCandidateKey>>,
    pub grain: Arc<ProjectIRProvidedIntrinsicGrain>,
    pub(crate) dependencies: OutputDependencies,
}

#[derive(Clone)]
pub struct ProjectOutputFDs {
    pub fds: Vec<Arc<ProjectIROutputValueFD>>,
    pub fd_index: Arc<ProjectIROutputFDIndex>,
}

#[derive(Clone)]
pub(crate) enum OutputDependencies {
    Ready(Arc<ProjectOutputFDs>),
    Join(Arc<JoinDependencies>),
}

impl std::ops::Deref for ProjectIROutputRelationalProperties {
    type Target = ProjectOutputFDs;

    fn deref(&self) -> &Self::Target {
        match &self.dependencies {
            OutputDependencies::Ready(value) => value,
            OutputDependencies::Join(join) => join.indexed(),
        }
    }
}

impl std::ops::DerefMut for ProjectIROutputRelationalProperties {
    fn deref_mut(&mut self) -> &mut Self::Target {
        if let OutputDependencies::Join(join) = &self.dependencies {
            self.dependencies = OutputDependencies::Ready(Arc::new(join.indexed().clone()));
        }
        let OutputDependencies::Ready(value) = &mut self.dependencies else {
            unreachable!()
        };
        Arc::make_mut(value)
    }
}

crate::_project::project_ir::py_eq!(
    ProjectIROutputRelationalProperties; output, fields, value_classes, keys, fds, fd_index, grain
);

impl ProjectIROutputRelationalProperties {
    /// A consumer can request a later JOIN's dependencies without compiling
    /// indexes for all of its inputs.
    #[must_use]
    pub fn fd_index_deferred(&self) -> bool {
        matches!(&self.dependencies, OutputDependencies::Join(join) if join.indexed.get().is_none())
    }

    pub(crate) fn validate_row(&self) {
        if !self.grain.output.is(&self.output)
            || self.fields.iter().any(|item| !item.output.is(&self.output))
            || self
                .value_classes
                .iter()
                .any(|item| !item.output.is(&self.output))
            || self.keys.iter().any(|item| !item.output.is(&self.output))
        {
            panic!("ValueError: Relational properties require one output occurrence.");
        }
    }

    /// py: line 294
    pub fn __post_init__(&self) {
        self.validate_row();
        // `indexed` checks deferred dependencies once something reads them.
        if !self.fd_index_deferred() {
            self.validate(&self.output);
        }
    }

    pub fn make(
        output: &ProjectIRRelationalRowOutput,
        fields: Vec<Arc<ProjectIROutputFieldOccurrence>>,
        value_classes: Vec<ValueClass>,
        keys: Vec<Arc<ProjectIROutputCandidateKey>>,
        fds: Vec<Arc<ProjectIROutputValueFD>>,
        grain: Arc<ProjectIRProvidedIntrinsicGrain>,
    ) -> Arc<Self> {
        let fd_index = _compile_output_fd_index(output, &value_classes, &fds);
        Self::indexed(output, fields, value_classes, keys, fds, fd_index, grain)
    }

    pub fn indexed(
        output: &ProjectIRRelationalRowOutput,
        fields: Vec<Arc<ProjectIROutputFieldOccurrence>>,
        value_classes: Vec<ValueClass>,
        keys: Vec<Arc<ProjectIROutputCandidateKey>>,
        fds: Vec<Arc<ProjectIROutputValueFD>>,
        fd_index: Arc<ProjectIROutputFDIndex>,
        grain: Arc<ProjectIRProvidedIntrinsicGrain>,
    ) -> Arc<Self> {
        let value = Self {
            output: output.clone(),
            fields,
            value_classes,
            keys,
            dependencies: OutputDependencies::Ready(Arc::new(ProjectOutputFDs { fds, fd_index })),
            grain,
        };
        value.__post_init__();
        Arc::new(value)
    }
}

impl ProjectOutputFDs {
    pub(crate) fn validate(&self, output: &ProjectIRRelationalRowOutput) {
        if !self.fd_index.output.is(output) || self.fds.iter().any(|item| !item.output.is(output)) {
            panic!("ValueError: Relational properties require one output occurrence.");
        }
    }
}

/// py: `_project/project_ir_relational_properties.py:307`
#[derive(Clone)]
pub struct ProjectIRRelationalPropertyStage {
    pub origins: Arc<ProjectGrainOriginSet>,
    pub verification: Arc<ProjectIRVerificationResult>,
    pub outputs: Vec<Arc<ProjectIROutputRelationalProperties>>,
}
crate::_project::project_ir::py_eq!(ProjectIRRelationalPropertyStage; outputs);
impl ProjectIRRelationalPropertyStage {
    /// py: line 326: the exact VERIFIED roots, shared with the grain origins, and one output per
    /// topological row output.
    pub fn __post_init__(&self) {
        let order = derive_project_ir_topological_order(&self.verification);
        let stage = self.stage();
        if !Arc::ptr_eq(&self.origins.evaluation, &stage) {
            panic!("ValueError: Relational stage requires exact shared snapshot roots.");
        }
        let plan = &stage.project_plan;
        let fragments = plan.concrete_fragments();
        let rows = || {
            (fragments.iter())
                .flat_map(|fragment| fragment.property_stage.outputs.iter())
                .filter_map(|output| match output {
                    crate::_project::project_ir_properties::ProjectIRCurrentOutput::ProjectIRRelationRowOutput(row) => Some(row),
                    _ => None,
                })
        };
        // Indexed by producer and by occurrence, in plan order (X1: a scan per node was quadratic).
        let mut produced: HashMap<usize, Vec<usize>> = HashMap::new();
        for output in &plan.structural_stage.outputs {
            let output_key = Arc::as_ptr(output) as usize;
            produced
                .entry(node_key(&output.producer))
                .or_default()
                .push(output_key);
        }
        let mut occurring: HashMap<usize, Vec<&Arc<ProjectIRRelationRowOutput>>> = HashMap::new();
        for row in rows() {
            occurring
                .entry(Arc::as_ptr(&row.occurrence) as usize)
                .or_default()
                .push(row);
        }
        #[cfg(feature = "forge-counters")]
        read_entries(plan.structural_stage.outputs.len() + rows().count());
        let expected: Vec<_> = (order.iter())
            .flat_map(|node| produced.get(&node_key(node)).into_iter().flatten())
            .flat_map(|output| occurring.get(output).into_iter().flatten().copied())
            .collect();
        if self.outputs.len() != expected.len()
            || self.outputs.iter().zip(&expected).any(|(item, output)| {
                !matches!(&item.output,
                    ProjectIRRelationalRowOutput::ProjectIRRelationRowOutput(row)
                        if Arc::ptr_eq(row, output))
            })
        {
            panic!("ValueError: Relational stage must cover topological row outputs once.");
        }
    }

    /// py: line 330
    pub fn stage(&self) -> Arc<ProjectIREvaluationContextStage> {
        self.verification.stage.clone()
    }
}

#[cfg(feature = "forge-counters")]
thread_local! {
    static ENTRIES_READ: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The plan entries relational stages have read on this thread so far to find each node's own:
/// the work count that tests compare at two project sizes (X1).
#[cfg(feature = "forge-counters")]
#[must_use]
pub fn plan_entries_read() -> usize {
    ENTRIES_READ.get()
}

#[cfg(feature = "forge-counters")]
fn read_entries(entries: usize) {
    ENTRIES_READ.set(ENTRIES_READ.get() + entries);
}

fn node_key(node: &Arc<ProjectIRPlanNodeOccurrence>) -> usize {
    Arc::as_ptr(node) as usize
}

type OutputRef = Arc<crate::_project::project_ir::ProjectIROutputValueRef>;

/// Each plan node's row outputs, logical operators and incoming flow and cross-edge outputs,
/// gathered in one pass per stage (X1: a scan of the whole plan per node made the stage
/// quadratic). Each list keeps plan order, so every "exactly one" check sees what a scan saw.
#[derive(Default)]
struct NodeEntries {
    rows: HashMap<usize, Vec<Arc<ProjectIRRelationRowOutput>>>,
    operators: HashMap<usize, Vec<Arc<ProjectIRLogicalOperatorOccurrence>>>,
    flows: HashMap<usize, Vec<OutputRef>>,
    edges: HashMap<usize, Vec<OutputRef>>,
}

impl NodeEntries {
    fn of(verification: &ProjectIRVerificationResult) -> Self {
        let plan = &verification.stage.project_plan;
        let mut entries = Self::default();
        for fragment in plan.concrete_fragments() {
            let outputs = &fragment.property_stage.outputs;
            let operators = &fragment.logical_stage.operators;
            #[cfg(feature = "forge-counters")]
            read_entries(outputs.len() + operators.len());
            for output in outputs {
                if let ProjectIRCurrentOutput::ProjectIRRelationRowOutput(output) = output {
                    let node = node_key(&output.occurrence.producer);
                    entries.rows.entry(node).or_default().push(output.clone());
                }
            }
            for operator in operators {
                let node = node_key(&operator.node);
                entries
                    .operators
                    .entry(node)
                    .or_default()
                    .push(operator.clone());
            }
        }
        #[cfg(feature = "forge-counters")]
        read_entries(plan.structural_stage.uses.len() + plan.cross_relation_edges.len());
        for use_ in &plan.structural_stage.uses {
            if let ProjectIRStructuralUseOccurrence::ProjectIROperatorFlowUseOccurrence(flow) = use_
            {
                let node = node_key(&flow.slot.consumer);
                entries
                    .flows
                    .entry(node)
                    .or_default()
                    .push(flow.output.r#ref.clone());
            }
        }
        for edge in &plan.cross_relation_edges {
            let node = node_key(&edge.input_slot.consumer);
            entries
                .edges
                .entry(node)
                .or_default()
                .push(edge.r#use.output.r#ref.clone());
        }
        entries
    }
}

/// py: `_project/project_ir_relational_properties.py:335`
fn _row_output(
    entries: &NodeEntries,
    node: &Arc<ProjectIRPlanNodeOccurrence>,
) -> Arc<ProjectIRRelationRowOutput> {
    match entries.rows.get(&node_key(node)).map(Vec::as_slice) {
        Some([output]) => output.clone(),
        _ => panic!("ValueError: Concrete operator requires one exact row output."),
    }
}

/// py: `_project/project_ir_relational_properties.py:350`
fn _operator(
    entries: &NodeEntries,
    node: &Arc<ProjectIRPlanNodeOccurrence>,
) -> Arc<ProjectIRLogicalOperatorOccurrence> {
    match entries.operators.get(&node_key(node)).map(Vec::as_slice) {
        Some([operator]) => operator.clone(),
        _ => panic!("ValueError: Concrete output requires one exact logical operator."),
    }
}

/// py: `_project/project_ir_relational_properties.py:364` (`built` is keyed by output ref)
fn _incoming(
    entries: &NodeEntries,
    node: &Arc<ProjectIRPlanNodeOccurrence>,
    built: &HashMap<OutputRef, Arc<ProjectIROutputRelationalProperties>>,
) -> Option<Arc<ProjectIROutputRelationalProperties>> {
    let node = node_key(node);
    if let Some(flows) = entries.flows.get(&node) {
        if flows.len() != 1 {
            panic!("ValueError: Unary operator requires one exact incoming flow.");
        }
        return built.get(&flows[0]).cloned();
    }
    if let Some(edges) = entries.edges.get(&node) {
        if edges.len() != 1 {
            panic!("ValueError: Derived input requires one exact cross edge.");
        }
        return built.get(&edges[0]).cloned();
    }
    None
}

/// py: `_project/project_ir_relational_properties.py:394`
pub fn _field_occurrences(
    output: &ProjectIRRelationalRowOutput,
) -> Vec<Arc<ProjectIROutputFieldOccurrence>> {
    output
        .row_fields()
        .into_iter()
        .enumerate()
        .map(|(position, (evidence, effective_nullability))| {
            Arc::new(ProjectIROutputFieldOccurrence {
                output: output.clone(),
                field_position: position as i64,
                evidence,
                effective_nullability,
            })
        })
        .collect()
}

/// py: `_project/project_ir_relational_properties.py:405`. A nested relation has no
/// equality, so it is in no value class and no key or FD names it (D-S04-3, AC-10).
pub fn _singleton_classes(
    output: &ProjectIRRelationalRowOutput,
    fields: &[Arc<ProjectIROutputFieldOccurrence>],
) -> Vec<ValueClass> {
    fields
        .iter()
        .filter(|item| item.evidence.resolved_type.kind != ProjectResolvedTypeKind::NestedRelation)
        .map(|item| ProjectIROutputValueClass::new(output, vec![item.clone()]))
        .collect()
}

pub(crate) type Images = IndexMap<ValueClass, Option<ValueClass>>;

/// py: `_project/project_ir_relational_properties.py:415`
pub fn _preserving_classes(
    incoming: &ProjectIROutputRelationalProperties,
    output: &ProjectIRRelationalRowOutput,
    fields: &[Arc<ProjectIROutputFieldOccurrence>],
) -> (Vec<ValueClass>, Images) {
    let mut classes = Vec::new();
    let mut images = IndexMap::new();
    let mut used = HashSet::new();
    for old in &incoming.value_classes {
        let members: Vec<_> = old
            .members
            .iter()
            .filter_map(|member| fields.get(member.field_position as usize).cloned())
            .collect();
        if members.is_empty() {
            images.insert(old.clone(), None);
            continue;
        }
        used.extend(members.iter().map(|item| item.field_position));
        let image = ProjectIROutputValueClass::new(output, members);
        classes.push(image.clone());
        images.insert(old.clone(), Some(image));
    }
    let rest: Vec<_> = fields
        .iter()
        .filter(|item| !used.contains(&item.field_position))
        .cloned()
        .collect();
    classes.extend(_singleton_classes(output, &rest));
    classes.sort_by_key(|item| item.first_position());
    (classes, images)
}

/// py: `_project/project_ir_relational_properties.py:449`
///
/// The incoming field evidence a historical select item reads unchanged: its
/// own field when the input already carries it (a grouped output), the field a
/// name or dotted name reads, or the field a `let` name renames, as the
/// current-input image reads it.
pub fn historical_select_source(
    ast: &Ast,
    fact: &crate::_project::module_semantic_fact_preservation::ProjectModuleSelectFact,
    semantic_facts: &crate::_project::module_semantic_fact_preservation::ProjectModuleRelationSemanticFacts,
) -> Vec<Arc<ProjectRowField>> {
    use crate::py::NameExprOrDottedNameExpr as Effective;
    let mut sources: Vec<Arc<ProjectRowField>> = fact.field.iter().cloned().collect();
    let expression = ast.get(fact.item).expression;
    if !matches!(expression, Expr::NameExpr(_) | Expr::DottedNameExpr(_))
        || fact.references.len() != 1
    {
        return sources;
    }
    if let Some(input_field) = &fact.references[0].input_field {
        sources.push(input_field.clone());
        return sources;
    }
    let (Expr::NameExpr(name), Some(scope)) = (expression, &semantic_facts.let_scope_facts) else {
        return sources;
    };
    let Some(schema) = &scope.input_schema else {
        return sources;
    };
    let effective =
        crate::_project::aggregate_grouped_clause_facts::_effective_field_let_expression(
            ast,
            name,
            &scope.binding_expressions,
            &Default::default(),
        );
    let target = match effective {
        None => return sources,
        Some(Effective::NameExpr(id)) if id == name => return sources,
        Some(Effective::NameExpr(id)) => ast.get(id).name.clone(),
        Some(Effective::DottedNameExpr(id)) => {
            ast.get(id).parts.last().cloned().unwrap_or_default()
        }
    };
    if let Some(target) = schema.fields.get(&target) {
        sources.push(target.clone());
    }
    sources
}

/// py: `_project/project_ir_relational_properties.py:463`
pub fn _projection_images(
    ast: &Ast,
    incoming: &ProjectIROutputRelationalProperties,
    operator: &ProjectIRLogicalOperatorOccurrence,
    output: &ProjectIRRelationalRowOutput,
    fields: &[Arc<ProjectIROutputFieldOccurrence>],
) -> (Vec<ValueClass>, Images) {
    let mut source_classes: Vec<Option<ValueClass>> = vec![None; fields.len()];
    for fact in &operator.evidence.select_facts {
        let ordinal = fact.selected_output_ordinal as usize;
        if ordinal >= fields.len() {
            continue;
        }
        let sources = historical_select_source(ast, fact, &operator.evidence);
        let matches: Vec<_> = incoming
            .value_classes
            .iter()
            .filter(|old| {
                old.members.iter().any(|member| {
                    sources
                        .iter()
                        .any(|source| Arc::ptr_eq(source, &member.evidence))
                })
            })
            .collect();
        if matches.len() == 1 {
            source_classes[ordinal] = Some(matches[0].clone());
        }
    }
    _projection_classes_from_sources(incoming, output, fields, &source_classes)
}

/// py: `_project/project_ir_relational_properties.py:476`. Image exact direct sources;
/// unassigned outputs remain singleton classes.
pub fn _projection_classes_from_sources(
    incoming: &ProjectIROutputRelationalProperties,
    output: &ProjectIRRelationalRowOutput,
    fields: &[Arc<ProjectIROutputFieldOccurrence>],
    source_classes: &[Option<ValueClass>],
) -> (Vec<ValueClass>, Images) {
    if source_classes.len() != fields.len()
        || source_classes
            .iter()
            .flatten()
            .any(|source| !incoming.value_classes.contains(source))
    {
        panic!("ValueError: Projection sources require exact incoming value classes.");
    }
    let mut members_by_old: IndexMap<ValueClass, Vec<Arc<ProjectIROutputFieldOccurrence>>> =
        incoming
            .value_classes
            .iter()
            .map(|item| (item.clone(), Vec::new()))
            .collect();
    let mut assigned = HashSet::new();
    for (member, source) in fields.iter().zip(source_classes) {
        if let Some(source) = source {
            members_by_old[source].push(member.clone());
            assigned.insert(member.field_position);
        }
    }
    let mut classes = Vec::new();
    let mut images = IndexMap::new();
    for old in &incoming.value_classes {
        let members = members_by_old[old].clone();
        if members.is_empty() {
            images.insert(old.clone(), None);
        } else {
            let image = ProjectIROutputValueClass::new(output, members);
            classes.push(image.clone());
            images.insert(old.clone(), Some(image));
        }
    }
    let rest: Vec<_> = fields
        .iter()
        .filter(|item| !assigned.contains(&item.field_position))
        .cloned()
        .collect();
    classes.extend(_singleton_classes(output, &rest));
    classes.sort_by_key(|item| item.first_position());
    (classes, images)
}

/// py: `_project/project_ir_relational_properties.py:557`
///
/// The value classes and candidate keys of one grouped output. `members[i]`
/// holds the outputs that select the i-th GROUP BY key, read from the GROUP BY
/// items, never from the select list's order; None when an output selects no
/// exact key. `key_inputs[i]` is the input value class that key is a
/// one-to-one image of, or None, and `compared[i]` the one it compares itself,
/// not through a closed form. `links` (`group_key_links`) gives, for each key,
/// the first key that WHERE or HAVING makes it equal to and whether they fix
/// its value. The outputs of equal keys are one value class; keys that are
/// equal or images of one input class determine each other, and a fixed key
/// needs no output: the groups are keyed by one selected class of each other
/// such set, every choice a key up to 16, and by none when all are fixed, then
/// first by all its GROUP BY keys too. An input key whose every class a
/// selected GROUP BY key images is a key too, of its own strength. Each key is
/// an alternative but those that stand for the keys `main` gave; past
/// `GROUPED_KEY_CHOICES` choices only the first of the groups' and of each
/// input key that is no alternative are keys.
pub fn grouped_key_classes(
    output: &ProjectIRRelationalRowOutput,
    fields: &[Arc<ProjectIROutputFieldOccurrence>],
    members: Option<&[Vec<Arc<ProjectIROutputFieldOccurrence>>]>,
    key_inputs: &[Option<ValueClass>],
    incoming: &ProjectIROutputRelationalProperties,
    supports: &[ProjectIRSupport],
    links: Option<(&[usize], &[bool])>,
    compared: Option<&[Option<ValueClass>]>,
) -> (Vec<ValueClass>, Vec<Arc<ProjectIROutputCandidateKey>>) {
    let Some(members) = members else {
        return (_singleton_classes(output, fields), Vec::new());
    };
    let all: Vec<_> = members.iter().flatten().collect();
    let distinct: HashSet<*const ProjectIROutputFieldOccurrence> =
        all.iter().map(|item| Arc::as_ptr(item)).collect();
    if distinct.len() != all.len() {
        return (_singleton_classes(output, fields), Vec::new());
    }
    let count = members.len();
    let identity: Vec<usize> = (0..count).collect();
    let unfixed = vec![false; count];
    let (equal, constant) = links.unwrap_or((&identity, &unfixed));
    let mut merged: IndexMap<usize, Vec<Arc<ProjectIROutputFieldOccurrence>>> = IndexMap::new();
    for (index, group) in members.iter().enumerate() {
        merged
            .entry(equal[index])
            .or_default()
            .extend(group.iter().cloned());
    }
    let component: IndexMap<usize, Option<ValueClass>> = merged
        .into_iter()
        .map(|(index, group)| {
            let class = (!group.is_empty()
                && group[0].evidence.resolved_type.kind != ProjectResolvedTypeKind::NestedRelation)
                .then(|| {
                    let mut sorted = group.clone();
                    sorted.sort_by_key(|item| item.field_position);
                    ProjectIROutputValueClass::new(output, sorted)
                });
            (index, class)
        })
        .collect();
    let key_classes: Vec<Option<ValueClass>> = (0..count)
        .map(|index| component[&equal[index]].clone())
        .collect();
    let rest: Vec<_> = fields
        .iter()
        .filter(|item| !distinct.contains(&Arc::as_ptr(item)))
        .cloned()
        .collect();
    let mut classes: Vec<ValueClass> = component.values().flatten().cloned().collect();
    classes.extend(_singleton_classes(output, &rest));
    classes.sort_by_key(|item| item.members[0].field_position);
    let ordered = |chosen: &[ValueClass]| -> Vec<ValueClass> {
        classes
            .iter()
            .filter(|item| chosen.iter().any(|c| Arc::ptr_eq(item, c)))
            .cloned()
            .collect()
    };
    let same = |left: &Option<ValueClass>, right: &Option<ValueClass>| match (left, right) {
        (Some(left), Some(right)) => Arc::ptr_eq(left, right),
        _ => false,
    };
    // Keys that are equal or images of one input class determine each other.
    let mut parent: Vec<usize> = (0..count).collect();
    let find = |parent: &[usize], mut index: usize| {
        while parent[index] != index {
            index = parent[index];
        }
        index
    };
    for index in 0..count {
        for other in 0..index {
            if equal[index] == equal[other] || same(&key_inputs[index], &key_inputs[other]) {
                let (a, b) = (find(&parent, index), find(&parent, other));
                parent[a] = b;
            }
        }
    }
    let mut units: IndexMap<usize, Vec<usize>> = IndexMap::new();
    for index in 0..count {
        units.entry(find(&parent, index)).or_default().push(index);
    }
    let options: Vec<Vec<ValueClass>> = units
        .values()
        .filter(|indices| !indices.iter().any(|index| constant[*index]))
        .map(|indices| _distinct_classes(indices.iter().filter_map(|i| key_classes[*i].clone())))
        .collect();
    let selected: Vec<Option<ValueClass>> = (0..count)
        .map(|i| {
            if members[i].is_empty() {
                None
            } else {
                key_classes[i].clone()
            }
        })
        .collect();
    let none = vec![None; count];
    let compared = compared.filter(|items| !items.is_empty()).unwrap_or(&none);
    let mut required: Vec<(Vec<ValueClass>, ProjectRowUniquenessStrength)> = Vec::new();
    if count > 0 && selected.iter().all(Option::is_some) {
        required.push((
            _distinct_classes(selected.iter().flatten().cloned()),
            ProjectRowUniquenessStrength::Strict,
        ));
    }
    let mut groups: Vec<Vec<ValueClass>> =
        if count > 0 && options.iter().all(|option| !option.is_empty()) {
            _key_choices(&options)
        } else {
            Vec::new()
        };
    if groups.len() == 1 && groups[0].is_empty() && key_classes.iter().all(Option::is_some) {
        // `()` hides no key: `main`'s, by every GROUP BY key, stays first beside it.
        groups = vec![key_classes.iter().flatten().cloned().collect(), Vec::new()];
    }
    let mut imaged: Vec<(Arc<ProjectIROutputCandidateKey>, Vec<Vec<ValueClass>>)> = Vec::new();
    for key in &incoming.keys {
        // The image `main` gave, by the first selected key comparing each class.
        let image: Vec<Option<ValueClass>> = key
            .determinants
            .iter()
            .map(|determinant| {
                selected
                    .iter()
                    .zip(compared)
                    .find_map(|(item, source)| match (item, source) {
                        (Some(item), Some(source)) if Arc::ptr_eq(source, determinant) => {
                            Some(item.clone())
                        }
                        _ => None,
                    })
            })
            .collect();
        let image: Option<Vec<ValueClass>> = image.into_iter().collect();
        if let Some(image) = &image
            && !key.alternative
        {
            required.push((_distinct_classes(image.iter().cloned()), key.strength));
        }
        let images: Vec<Vec<ValueClass>> = key
            .determinants
            .iter()
            .map(|determinant| {
                _distinct_classes(key_classes.iter().zip(key_inputs).filter_map(
                    |(item, source)| match (item, source) {
                        (Some(item), Some(source)) if Arc::ptr_eq(source, determinant) => {
                            Some(item.clone())
                        }
                        _ => None,
                    },
                ))
            })
            .collect();
        let mut choices: Vec<Vec<ValueClass>> = Vec::new();
        let candidates = image
            .into_iter()
            .chain(if images.iter().all(|item| !item.is_empty()) {
                _key_choices(&images)
            } else {
                Vec::new()
            });
        for choice in candidates {
            if !choices
                .iter()
                .any(|item| _same_class_sequence(item, &choice))
            {
                choices.push(choice);
            }
        }
        if !choices.is_empty() {
            imaged.push((key.clone(), choices));
        }
    }
    // Past the budget only the first choices of the keys that stand for `main`'s.
    if groups.len()
        + imaged
            .iter()
            .map(|(_, choices)| choices.len())
            .sum::<usize>()
        > GROUPED_KEY_CHOICES
    {
        groups.truncate(1);
        imaged = imaged
            .into_iter()
            .filter(|(key, _)| !key.alternative)
            .map(|(key, mut choices)| {
                choices.truncate(1);
                (key, choices)
            })
            .collect();
    }
    let mut keys: Vec<Arc<ProjectIROutputCandidateKey>> = groups
        .iter()
        .map(|choice| {
            ProjectIROutputCandidateKey::make_alt(
                output,
                ordered(choice),
                ProjectRowUniquenessStrength::Strict,
                supports.to_vec(),
                true,
                ProjectIRFactProvenance::EveryState,
                Relied::default(),
            )
        })
        .collect();
    for (key, choices) in &imaged {
        for choice in choices {
            let chosen = ordered(choice);
            // Only a key that the groups' own key does not already give.
            if keys.iter().any(|item| {
                _same_class_set(&chosen, &item.determinants)
                    && (item.strength == ProjectRowUniquenessStrength::Strict
                        || item.strength == key.strength)
            }) {
                continue;
            }
            keys.push(ProjectIROutputCandidateKey::make_alt(
                output,
                chosen,
                key.strength,
                supports.to_vec(),
                true,
                key.provenance,
                key.relied.clone(),
            ));
        }
    }
    (classes, _frontier_with(&keys, Some(required)))
}

/// py: `_project/project_ir_relational_properties.py:746`: a JOIN pairs keys that are
/// alternatives only while its pairs of keys number at most this.
pub const JOIN_ALTERNATIVE_PAIRS: usize = 64;
/// A JOIN that matches no key pairs every key of one side with every key of the other only
/// while the pairs number at most this, past it one key of each, the first strict one if any:
/// over a chain of such JOINs of inputs with `k` keys they would number `k` to the power of the
/// JOINs. A key left out proves nothing, so a proof that needs it fails closed.
pub const JOIN_KEY_PAIRS: usize = 4096;
/// A relation with more keys than this leaves out the fact of a key that others lead to every
/// class, until the key ends: a chain of JOINs would add one of each key at every JOIN.
pub const CHAINED_KEYS: usize = 64;
/// py: `_project/project_ir_relational_properties.py:749`: a grouping keys its groups by
/// every choice only while the choices of all its keys number at most this.
pub const GROUPED_KEY_CHOICES: usize = 64;

/// `tuple(dict.fromkeys(items))` over value classes (each is equal only to itself).
fn _distinct_classes(items: impl IntoIterator<Item = ValueClass>) -> Vec<ValueClass> {
    let mut result: Vec<ValueClass> = Vec::new();
    for item in items {
        if !result.iter().any(|other| Arc::ptr_eq(other, &item)) {
            result.push(item);
        }
    }
    result
}

/// `left == right` over tuples of value classes.
fn _same_class_sequence(left: &[ValueClass], right: &[ValueClass]) -> bool {
    left.len() == right.len() && left.iter().zip(right).all(|(a, b)| Arc::ptr_eq(a, b))
}

/// py: `_project/project_ir_relational_properties.py:753`
///
/// Every choice of one item of each option tuple, or, where there would be
/// more than 16, only the choice of each tuple's first item: a key per choice
/// would grow exponentially with the GROUP BY keys.
pub fn _key_choices<T: Clone>(options: &[Vec<T>]) -> Vec<Vec<T>> {
    // `prod` saturates: past 16 its exact value is never read.
    if options
        .iter()
        .fold(1usize, |total, items| total.saturating_mul(items.len()))
        > 16
    {
        return vec![options.iter().map(|items| items[0].clone()).collect()];
    }
    let mut result: Vec<Vec<T>> = vec![Vec::new()];
    for items in options {
        result = result
            .into_iter()
            .flat_map(|prefix| {
                items.iter().map(move |item| {
                    let mut choice = prefix.clone();
                    choice.push(item.clone());
                    choice
                })
            })
            .collect();
    }
    result
}

/// The declared keys of the stronger of two derivations of one fact, or of the first.
fn _stronger(
    first: (ProjectIRFactProvenance, &Relied),
    other: (ProjectIRFactProvenance, &Relied),
) -> Relied {
    if other.0 > first.0 {
        other.1.clone()
    } else {
        first.1.clone()
    }
}

/// `set(left) == set(right)` over value classes (identity).
fn _same_class_set(left: &[ValueClass], right: &[ValueClass]) -> bool {
    left.iter()
        .all(|item| right.iter().any(|other| Arc::ptr_eq(item, other)))
        && right
            .iter()
            .all(|item| left.iter().any(|other| Arc::ptr_eq(item, other)))
}

/// py: `_project/project_ir_relational_properties.py:775` with `required=None`.
pub fn _frontier(
    keys: &[Arc<ProjectIROutputCandidateKey>],
) -> Vec<Arc<ProjectIROutputCandidateKey>> {
    _frontier_with(keys, None)
}

/// py: `_project/project_ir_relational_properties.py:775`
///
/// The keys that no other key hides. For each key that `main` gave,
/// `required` or else each of `keys` that is no alternative, from the
/// smallest, one retained key that hides it is no alternative either.
#[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
pub fn _frontier_with(
    keys: &[Arc<ProjectIROutputCandidateKey>],
    required: Option<Vec<(Vec<ValueClass>, ProjectRowUniquenessStrength)>>,
) -> Vec<Arc<ProjectIROutputCandidateKey>> {
    use ProjectRowUniquenessStrength::{Lax, Strict};

    // A class set as bits, including each repeated determinant just once.
    let mut named = IndexSet::new();
    let mut bits = |items: &[ValueClass]| -> Mask {
        (items.iter())
            .map(|item| named.insert_full(Arc::as_ptr(item)).0)
            .collect()
    };
    let mut merged: IndexMap<
        (Mask, ProjectRowUniquenessStrength),
        Arc<ProjectIROutputCandidateKey>,
    > = IndexMap::new();
    for key in keys {
        match merged.entry((bits(&key.determinants), key.strength)) {
            Entry::Vacant(entry) => {
                entry.insert(key.clone());
            }
            Entry::Occupied(mut entry) => {
                let first = entry.get();
                let supports = first
                    .supports
                    .iter()
                    .chain(&key.supports)
                    .cloned()
                    .collect();
                let value = ProjectIROutputCandidateKey::make_alt(
                    &key.output,
                    first.determinants.clone(),
                    key.strength,
                    supports,
                    first.alternative && key.alternative,
                    first.provenance.max(key.provenance),
                    _stronger(
                        (first.provenance, &first.relied),
                        (key.provenance, &key.relied),
                    ),
                );
                entry.insert(value);
            }
        }
    }
    // The key of at most one row hides no other key: a NULL-extending JOIN
    // drops it and keeps the others.
    let hides = |(other, other_strength): &(Mask, ProjectRowUniquenessStrength),
                 (fields, strength): &(Mask, ProjectRowUniquenessStrength)| {
        (!other.is_zero() || fields.is_zero())
            && fields.covers(other)
            && (*other_strength == Strict || other_strength == strength)
    };
    let required: Option<Vec<_>> = required.map(|items| {
        let items = items.iter();
        items
            .map(|(item, strength)| (bits(item), *strength))
            .collect()
    });
    // With at most two keys each has at most one other key to check.
    let mut sizes = Vec::new();
    if merged.len() > 2 {
        sizes.extend(merged.keys().map(|(fields, _)| fields.count()));
    }
    let smallest = sizes.iter().copied().filter(|&size| size != 0).min();
    let shortest: Vec<_> = merged
        .keys()
        .zip(&sizes)
        .filter_map(|(key, &size)| (Some(size) == smallest).then_some(key))
        .collect();
    // A subset cannot share more fields with a fixed key than its superset does.
    // For each overlap, find the smallest nonempty key with at most that overlap.
    // Use a shortest key to keep the table small, and skip it for few wide keys.
    let bounds = if let Some((width, (pivot, _))) = smallest.zip(shortest.first())
        && (width as usize) < sizes.len()
        && sizes.iter().any(|&n| n.saturating_sub(width) > 1)
    {
        let mut minimum = vec![u32::MAX; width as usize + 1];
        for ((fields, _), &size) in merged.keys().zip(&sizes) {
            if size != 0 {
                let slot = &mut minimum[fields.intersection_count(pivot) as usize];
                *slot = (*slot).min(size);
            }
        }
        for i in 1..minimum.len() {
            minimum[i] = minimum[i].min(minimum[i - 1]);
        }
        Some((pivot, minimum))
    } else {
        None
    };
    let mut start = 0;
    let mut hidden = |index: usize, key: &(Mask, ProjectRowUniquenessStrength)| {
        let Some(&size) = sizes.get(index) else {
            return merged.keys().any(|other| other != key && hides(other, key));
        };
        let (fields, strength) = key;
        // At equal size only the strict key on the very same set can hide a lax key.
        if *strength == Lax && merged.contains_key(&(fields.clone(), Strict)) {
            return true;
        }
        if fields.is_zero() || Some(size) == smallest {
            return false;
        }
        // A JOIN often adds just one field. The only shorter keys that can
        // hide the result are then the shortest nonempty keys.
        if Some(size - 1) == smallest {
            // Pairs with the same left key are adjacent. Try that key and
            // its successor before the full scan in the original order.
            let mut indices = (start..shortest.len()).take(2).chain(0..shortest.len());
            if let Some(found) = indices.find(|&i| hides(shortest[i], key)) {
                start = found;
                return true;
            }
            return false;
        }
        if let Some((pivot, minimum)) = &bounds
            && minimum[fields.intersection_count(pivot) as usize] >= size
        {
            return false;
        }
        merged
            .keys()
            .zip(&sizes)
            .any(|(other, &n)| n < size && hides(other, key))
    };
    let mut retained = Vec::new();
    let mut main = Vec::new();
    for (index, (fields, key)) in merged.iter().enumerate() {
        if !hidden(index, fields) {
            retained.push((fields, key.clone()));
        } else if required.is_none() && !key.alternative {
            main.push(fields);
        }
    }
    if retained.iter().any(|(_, key)| key.alternative) {
        if let Some(items) = &required {
            main.extend(items);
        }
        main.sort_by_key(|(fields, _)| fields.count());
        for fields in main {
            let hiding: Vec<usize> = (0..retained.len())
                .filter(|p| hides(retained[*p].0, fields))
                .collect();
            if !hiding.is_empty() && hiding.iter().all(|p| retained[*p].1.alternative) {
                let mut key = (*retained[hiding[0]].1).clone();
                key.alternative = false;
                retained[hiding[0]].1 = Arc::new(key);
            }
        }
    }
    retained.into_iter().map(|(_, key)| key).collect()
}

/// The facts of `keys` over the other classes, added to `facts`. A closure uses the facts in
/// their order, so a key adds none where facts over some of its own fields together give every
/// class, as those of its two halves do for a pair of a JOIN that matches no key: they last as
/// long as its own would. Facts that lead there through another class do not: a projection can
/// drop that class, and a NULL-extending JOIN drops a fact over no column. They stand in for a
/// key only past `CHAINED_KEYS` keys, and only until the key `ends`.
#[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
pub fn _add_key_facts(
    output: &ProjectIRRelationalRowOutput,
    classes: &[ValueClass],
    keys: &[Arc<ProjectIROutputCandidateKey>],
    facts: &mut Vec<Arc<ProjectIROutputValueFD>>,
    ends: bool,
) {
    fn remaining<'a>(
        classes: &'a [ValueClass],
        fields: &'a Mask,
    ) -> impl Iterator<Item = &'a ValueClass> {
        classes
            .iter()
            .enumerate()
            .filter_map(move |(position, class)| (!fields.has(position)).then_some(class))
    }

    let chained = !ends && keys.len() > CHAINED_KEYS;
    let positions: IndexMap<ValueClass, i64> = classes.iter().cloned().zip(0..).collect();
    let unique = positions.len() == classes.len();
    let mask = |items: &[ValueClass]| -> Mask {
        // Dependents often follow row order. Only an exact identity at a unique
        // position can replace a lookup, including after a gap or reordering.
        let mut next = 0;
        items
            .iter()
            .map(|item| {
                let position = if unique && classes.get(next).is_some_and(|c| Arc::ptr_eq(c, item))
                {
                    next
                } else {
                    positions[item] as usize
                };
                next = position + 1;
                position
            })
            .collect()
    };
    let mut rules: Vec<(Mask, Mask)> = facts
        .iter()
        .map(|fact| (mask(&fact.determinants), mask(&fact.dependents)))
        .collect();
    for key in keys {
        let fields = mask(&key.determinants);
        let mut size = fields.count() as usize;
        if size == classes.len() {
            continue;
        }
        // `strict_output_fd_closure`, which every proof uses, reads no LAX fact: a LAX key that
        // ends loses no proof, and past `CHAINED_KEYS` LAX facts may lead a LAX key on.
        if ends && key.strength != ProjectRowUniquenessStrength::Strict {
            continue;
        }
        let mut known = fields.clone();
        loop {
            for ((from, to), fact) in rules.iter().zip(facts.iter()) {
                if fact.strength != ProjectRowUniquenessStrength::Strict
                    && fact.strength != key.strength
                {
                    continue;
                }
                // Chaining already includes every direct rule, even for the empty key.
                let applies = if chained {
                    known.covers(from)
                } else {
                    fields.covers(from) && (!from.is_zero() || fields.is_zero())
                };
                if applies {
                    known.union_with(to);
                }
            }
            let previous = size;
            size = known.count() as usize;
            if !chained || size == previous || size == classes.len() {
                break;
            }
        }
        // The very fact stays: the two merge in `_key_fds`.
        let stated = |((from, _), fact): (&(Mask, Mask), &Arc<ProjectIROutputValueFD>)| {
            *from == fields
                && fact.strength == key.strength
                && fact.determinants == key.determinants
                && fact.dependents.iter().eq(remaining(classes, &fields))
        };
        let covered = size == classes.len();
        if covered && (ends || !rules.iter().zip(facts.iter()).any(stated)) {
            continue;
        }
        // Many keys may end at once: each states only what the facts over its fields leave out.
        let given = if ends { &known } else { &fields };
        let dependents: Vec<_> = remaining(classes, given).cloned().collect();
        rules.push((fields, mask(&dependents)));
        facts.push(ProjectIROutputValueFD::make(
            output,
            key.determinants.clone(),
            dependents,
            key.strength,
            vec![ProjectIRSupport::Key(key.clone())],
            key.provenance,
            key.relied.clone(),
        ));
    }
}

/// py: `_project/project_ir_relational_properties.py:550`
///
/// The `inherited` facts, then those of `keys` (`_add_key_facts`), each once.
pub fn _key_fds(
    output: &ProjectIRRelationalRowOutput,
    classes: &[ValueClass],
    keys: &[Arc<ProjectIROutputCandidateKey>],
    inherited: Vec<Arc<ProjectIROutputValueFD>>,
) -> Vec<Arc<ProjectIROutputValueFD>> {
    let mut facts = inherited;
    _add_key_facts(output, classes, keys, &mut facts, false);
    // Index by the exact merge identity; a merge keeps its first position.
    let mut merged: IndexMap<
        (
            Vec<ValueClass>,
            Vec<ValueClass>,
            ProjectRowUniquenessStrength,
        ),
        Arc<ProjectIROutputValueFD>,
    > = IndexMap::new();
    for fact in facts {
        let identity = (
            fact.determinants.clone(),
            fact.dependents.clone(),
            fact.strength,
        );
        let value = match merged.get(&identity) {
            None => fact,
            Some(existing) => ProjectIROutputValueFD::make(
                output,
                fact.determinants.clone(),
                fact.dependents.clone(),
                fact.strength,
                existing
                    .supports
                    .iter()
                    .chain(&fact.supports)
                    .cloned()
                    .collect(),
                existing.provenance.max(fact.provenance),
                _stronger(
                    (existing.provenance, &existing.relied),
                    (fact.provenance, &fact.relied),
                ),
            ),
        };
        merged.insert(identity, value);
    }
    merged.into_values().collect()
}

/// py: `_project/project_ir_relational_properties.py:590`. Transfer keys and FDs once
/// through an exact output-local class image.
pub fn _image_keys_and_fds(
    incoming: &ProjectIROutputRelationalProperties,
    output: &ProjectIRRelationalRowOutput,
    classes: &[ValueClass],
    images: &Images,
    support: Option<Witness>,
    coalesced: bool,
) -> (
    Vec<Arc<ProjectIROutputCandidateKey>>,
    Vec<Arc<ProjectIROutputValueFD>>,
) {
    _require_images(incoming, classes, images);
    let keys = _image_keys(
        incoming,
        output,
        classes,
        images,
        support.as_ref(),
        coalesced,
    );
    let fds = _image_fds(
        &incoming.fds,
        output,
        classes,
        images,
        support.as_ref(),
        coalesced,
        &keys,
    );
    (keys, fds)
}

fn _require_images(
    incoming: &ProjectIROutputRelationalProperties,
    classes: &[ValueClass],
    images: &Images,
) {
    if images.len() != incoming.value_classes.len()
        || incoming
            .value_classes
            .iter()
            .any(|item| !images.contains_key(item))
        || images
            .values()
            .flatten()
            .any(|image| !classes.contains(image))
    {
        panic!("ValueError: Relational property image requires exact class authority.");
    }
}

fn retained_support(item: ProjectIRSupport, support: Option<&Witness>) -> Vec<ProjectIRSupport> {
    std::iter::once(item)
        .chain(support.map(|support| ProjectIRSupport::Opaque(support.clone())))
        .collect()
}

fn mapped(
    values: &[ValueClass],
    classes: &[ValueClass],
    images: &Images,
    coalesced: bool,
) -> Vec<ValueClass> {
    let values: Vec<_> = values
        .iter()
        .filter_map(|value| images[value].clone())
        .collect();
    if coalesced {
        classes
            .iter()
            .filter(|value| values.contains(value))
            .cloned()
            .collect()
    } else {
        values
    }
}

fn _image_keys(
    incoming: &ProjectIROutputRelationalProperties,
    output: &ProjectIRRelationalRowOutput,
    classes: &[ValueClass],
    images: &Images,
    support: Option<&Witness>,
    coalesced: bool,
) -> Vec<Arc<ProjectIROutputCandidateKey>> {
    let transferred: Vec<_> = incoming
        .keys
        .iter()
        .filter(|key| key.determinants.iter().all(|item| images[item].is_some()))
        .map(|key| {
            let strict = key.determinants.iter().all(|item| {
                images[item]
                    .as_ref()
                    .expect("filtered above")
                    .members
                    .iter()
                    .all(|member| {
                        member.effective_nullability == ProjectRowFieldNullability::NonNull
                    })
            });
            ProjectIROutputCandidateKey::make_alt(
                output,
                mapped(&key.determinants, classes, images, coalesced),
                if strict {
                    ProjectRowUniquenessStrength::Strict
                } else {
                    key.strength
                },
                retained_support(ProjectIRSupport::Key(key.clone()), support),
                key.alternative,
                key.provenance,
                key.relied.clone(),
            )
        })
        .collect();
    _frontier(&transferred)
}

/// The dependencies of the image: those of the incoming row whose determinants all stay, and
/// those of the image's own `keys`.
pub(crate) fn _image_fds(
    facts: &[Arc<ProjectIROutputValueFD>],
    output: &ProjectIRRelationalRowOutput,
    classes: &[ValueClass],
    images: &Images,
    support: Option<&Witness>,
    coalesced: bool,
    keys: &[Arc<ProjectIROutputCandidateKey>],
) -> Vec<Arc<ProjectIROutputValueFD>> {
    let mapped_fds: Vec<_> = facts
        .iter()
        .filter(|fact| fact.determinants.iter().all(|item| images[item].is_some()))
        .filter_map(|fact| {
            let determinants = mapped(&fact.determinants, classes, images, coalesced);
            let mut dependents = mapped(&fact.dependents, classes, images, coalesced);
            if dependents.iter().all(|item| determinants.contains(item)) {
                return None;
            }
            if coalesced {
                dependents.retain(|item| !determinants.contains(item));
            }
            Some(ProjectIROutputValueFD::make(
                output,
                determinants,
                dependents,
                fact.strength,
                retained_support(ProjectIRSupport::Fd(fact.clone()), support),
                fact.provenance,
                fact.relied.clone(),
            ))
        })
        .collect();
    _key_fds(output, classes, keys, mapped_fds)
}

/// The image of `source` over `output`, whose classes and grain are given. While nobody has read
/// the dependencies of `source`, nor are those of the image computed before somebody reads them.
pub fn imaged_properties(
    source: &Arc<ProjectIROutputRelationalProperties>,
    output: &ProjectIRRelationalRowOutput,
    fields: Vec<Arc<ProjectIROutputFieldOccurrence>>,
    classes: Vec<ValueClass>,
    images: Images,
    support: Option<Witness>,
    grain: Arc<ProjectIRProvidedIntrinsicGrain>,
) -> Arc<ProjectIROutputRelationalProperties> {
    if !source.fd_index_deferred() {
        let (keys, fds) = _image_keys_and_fds(source, output, &classes, &images, support, false);
        return ProjectIROutputRelationalProperties::make(
            output, fields, classes, keys, fds, grain,
        );
    }
    _require_images(source, &classes, &images);
    let keys = _image_keys(source, output, &classes, &images, support.as_ref(), false);
    let dependencies = JoinDependencies::imaged(output, &classes, &keys, source, images, support);
    let properties = ProjectIROutputRelationalProperties {
        output: output.clone(),
        fields,
        value_classes: classes,
        keys,
        dependencies: OutputDependencies::Join(Arc::new(dependencies)),
        grain,
    };
    properties.__post_init__();
    Arc::new(properties)
}

/// The image of a JOIN's row in another plan: `source` with its classes, keys and dependencies
/// over `output`.
pub fn imaged_join_properties(
    source: &Arc<ProjectIROutputRelationalProperties>,
    output: &ProjectIRRelationalRowOutput,
    grain: Arc<ProjectIRProvidedIntrinsicGrain>,
) -> Arc<ProjectIROutputRelationalProperties> {
    let fields = _field_occurrences(output);
    let (classes, images) = _preserving_classes(source, output, &fields);
    let support = Some(Witness::of(source));
    imaged_properties(source, output, fields, classes, images, support, grain)
}

/// py: `_project/project_ir_relational_properties.py:668`
pub fn _compile_output_fd_index(
    output: &ProjectIRRelationalRowOutput,
    universe: &[ValueClass],
    facts: &[Arc<ProjectIROutputValueFD>],
) -> Arc<ProjectIROutputFDIndex> {
    let positions: IndexMap<ValueClass, i64> = universe
        .iter()
        .enumerate()
        .map(|(position, item)| (item.clone(), position as i64))
        .collect();
    let rules = |strength| -> Vec<_> {
        facts
            .iter()
            .filter(|fact| fact.strength == strength)
            .map(|fact| {
                Arc::new(ProjectIRCompiledOutputFDRule {
                    fact: fact.clone(),
                    lhs_mask: _sum_mask(&positions, &fact.determinants),
                    rhs_mask: _sum_mask(&positions, &fact.dependents),
                })
            })
            .collect()
    };
    let strict_rules = rules(ProjectRowUniquenessStrength::Strict);
    let lax_rules = rules(ProjectRowUniquenessStrength::Lax);
    let incidents = rule_incidents(
        universe.len(),
        strict_rules.iter().map(|rule| &rule.lhs_mask),
    );
    Arc::new(ProjectIROutputFDIndex {
        output: output.clone(),
        universe: universe.to_vec(),
        facts: facts.to_vec(),
        positions,
        strict_rules,
        lax_rules,
        incidents,
    })
}

/// The STRICT/indexed worklist shared by output-FD and grain closures (py: lines 732 and
/// 1053): `(closure mask, [(rule position, derived positions)])`.
fn _indexed_closure(
    seed_positions: impl IntoIterator<Item = usize>,
    seed_mask: &Mask,
    rules: &[(&Mask, &Mask)],
    incidents: &[Vec<i64>],
    size: usize,
    fire_empty: bool,
) -> (Mask, Vec<(usize, Vec<usize>)>) {
    let mut closure_mask = seed_mask.clone();
    let mut unsatisfied: Vec<u32> = rules.iter().map(|(lhs, _)| lhs.count()).collect();
    let mut pending: VecDeque<usize> = seed_positions.into_iter().collect();
    // A rule with no determinant (the key of at most one row) always fires
    // (the FD closure only).
    let mut ready: BinaryHeap<Reverse<usize>> = (0..rules.len())
        .filter(|position| fire_empty && unsatisfied[*position] == 0)
        .map(Reverse)
        .collect();
    let mut fired = vec![false; rules.len()];
    let mut witness = Vec::new();
    loop {
        while let Some(position) = pending.pop_front() {
            for rule_position in &incidents[position] {
                let rule_position = *rule_position as usize;
                if fired[rule_position] {
                    continue;
                }
                unsatisfied[rule_position] -= 1;
                if unsatisfied[rule_position] == 0 {
                    ready.push(Reverse(rule_position));
                }
            }
        }
        let Some(Reverse(rule_position)) = ready.pop() else {
            break;
        };
        fired[rule_position] = true;
        let new_mask = rules[rule_position].1.and_not(&closure_mask);
        if new_mask.is_zero() {
            continue;
        }
        closure_mask = closure_mask.or(&new_mask);
        let derived: Vec<usize> = new_mask.positions(size).collect();
        pending.extend(derived.iter().copied());
        witness.push((rule_position, derived));
    }
    (closure_mask, witness)
}

/// py: `_project/project_ir_relational_properties.py:732`
pub fn strict_output_fd_closure(
    index: &Arc<ProjectIROutputFDIndex>,
    seed: &Arc<ProjectIROutputValueClassSet>,
) -> Arc<ProjectIROutputStrictClosure> {
    #[cfg(feature = "forge-counters")]
    pietto_semantic::forge_counters::hit(
        "project_ir_relational_properties.strict_output_fd_closure",
    );
    if !Arc::ptr_eq(&seed.index, index) {
        panic!("ValueError: STRICT closure requires one exact output-local universe.");
    }
    let rules: Vec<_> = index
        .strict_rules
        .iter()
        .map(|rule| (&rule.lhs_mask, &rule.rhs_mask))
        .collect();
    let (closure_mask, steps) = _indexed_closure(
        seed.classes
            .iter()
            .map(|item| index.positions[item] as usize),
        &seed.mask,
        &rules,
        &index.incidents,
        index.universe.len(),
        true,
    );
    let witness = steps
        .into_iter()
        .map(|(rule_position, derived)| {
            Arc::new(ProjectIROutputFDProofStep {
                fact: index.strict_rules[rule_position].fact.clone(),
                derived: derived
                    .into_iter()
                    .map(|position| index.universe[position].clone())
                    .collect(),
            })
        })
        .collect();
    let classes = ProjectIROutputValueClassSet::new(
        index,
        closure_mask.selected(&index.universe).cloned().collect(),
    );
    Arc::new(ProjectIROutputStrictClosure {
        seed: seed.clone(),
        classes,
        witness,
    })
}

/// py: `_project/project_ir_relational_properties.py:772`
pub fn strictly_determines_output(
    index: &Arc<ProjectIROutputFDIndex>,
    seed: &Arc<ProjectIROutputValueClassSet>,
    requested: &Arc<ProjectIROutputValueClassSet>,
) -> Arc<ProjectIROutputDeterminationResult> {
    #[cfg(feature = "forge-counters")]
    pietto_semantic::forge_counters::hit(
        "project_ir_relational_properties.strictly_determines_output",
    );
    if !Arc::ptr_eq(&seed.index, index) || !Arc::ptr_eq(&requested.index, index) {
        panic!("ValueError: Determination requires one exact output-local universe.");
    }
    let closure = strict_output_fd_closure(index, seed);
    let status = if closure.classes.mask.covers(&requested.mask) {
        ProjectIROutputDeterminationStatus::Proven
    } else {
        ProjectIROutputDeterminationStatus::NotProven
    };
    Arc::new(ProjectIROutputDeterminationResult {
        seed: seed.clone(),
        requested: requested.clone(),
        closure,
        status,
    })
}

/// py: `_project/project_ir_relational_properties.py:789`
pub fn _source_seed(
    origins: &Arc<ProjectGrainOriginSet>,
    output: &ProjectIRRelationalRowOutput,
    classes: &[ValueClass],
) -> (
    Vec<Arc<ProjectIROutputCandidateKey>>,
    Arc<ProjectIRProvidedIntrinsicGrain>,
) {
    let owner = output.relation().identity.clone();
    let matches: Vec<_> = origins
        .source_origins
        .iter()
        .filter(|origin| origin.identity.owner == owner)
        .collect();
    if matches.len() != 1 {
        panic!("ValueError: Source output requires one exact grain origin.");
    }
    let origin = matches[0];
    let keys = origins
        .value_fds
        .row_keys
        .candidate_keys
        .iter()
        .filter(|key| key.identity.owner == owner)
        .map(|key| {
            ProjectIROutputCandidateKey::make(
                output,
                key.identity
                    .determinants
                    .iter()
                    .map(|item| classes[item.field_position as usize].clone())
                    .collect(),
                key.identity.strength,
                vec![ProjectIRSupport::CandidateKeyFact(key.clone())],
                ProjectIRFactProvenance::Declared,
                declared(key),
            )
        })
        .collect();
    let factors = origin.basis.universe.factors.clone();
    let grain = ProjectIRProvidedIntrinsicGrain::make(
        output,
        origin.basis.state,
        factors.clone(),
        factors.iter().map(|item| item.identity.clone()).collect(),
        origin.basis.dependencies.clone(),
        origins.clone(),
        Witness::of(origin),
    );
    (keys, grain)
}

/// Whether the GROUP BY of a table or query has several grouping sets.
pub fn has_grouping_sets(
    ast: &Ast,
    definition: &crate::py::DefinitionOrValuesRelationDefEtcab6652,
) -> bool {
    use crate::py::DefinitionOrValuesRelationDefEtcab6652 as O;
    use pietto_ast::ast_nodes::Definition as D;
    let clause = match definition {
        O::Definition(D::TableDef(id)) => ast.get(*id).group_by_clause,
        O::Definition(D::QueryDef(id)) => ast.get(*id).group_by_clause,
        _ => None,
    };
    clause.is_some_and(|clause| !ast.get(clause).grouping_sets.is_empty())
}

/// py: `_project/project_ir_relational_properties.py:825`
/// `key.item` of one GROUP BY key fact.
pub fn group_key_item(
    key: &crate::_project::aggregate_grouped_schema::ProjectAnyGroupKeyFact,
) -> pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::GroupByItem> {
    use crate::_project::aggregate_grouped_schema::ProjectAnyGroupKeyFact as Key;
    match key {
        Key::ProjectGroupKeyFact(fact) => fact.item,
        Key::ProjectComputedGroupKeyFact(fact) => fact.item,
    }
}

/// py: `_project/project_ir_relational_properties.py:935`
///
/// Each GROUP BY key's selected outputs, the input class it is a one-to-one
/// image of, its links and the input class it compares, read from the grouped
/// finalization's projections as the query-block IR reads them; no members
/// when an output selects no exact key.
pub fn _group_key_members(
    ast: &Ast,
    context: &crate::_project::project_ir_evaluation_context::ProjectIRAggregateEvaluationContext,
    fields: &[Arc<ProjectIROutputFieldOccurrence>],
    incoming: &ProjectIROutputRelationalProperties,
) -> (
    Option<Vec<Vec<Arc<ProjectIROutputFieldOccurrence>>>>,
    Vec<Option<ValueClass>>,
    (Vec<usize>, Vec<bool>),
    Vec<Option<ValueClass>>,
) {
    use crate::_project::aggregate_grouped_clause_facts::ProjectRelationClauseDependencyKind as Kind;
    use crate::py::ProjectAnyGroupKeyFactOrSelectItem as Target;
    let readiness = &context.readiness;
    let keys: Vec<_> = readiness
        .dependency_facts
        .iter()
        .filter(|fact| fact.kind == Kind::GroupKeyInput)
        .map(|fact| match &fact.target_occurrence {
            Target::ProjectAnyGroupKeyFact(key) => key.clone(),
            Target::SelectItem(_) => {
                panic!("AttributeError: 'SelectItem' object has no attribute 'key_field'")
            }
        })
        .collect();
    let (sources, equal, constant) =
        crate::_project::aggregate_grouped_clause_facts::group_key_links(
            ast,
            readiness,
            context.semantic_facts.let_scope_facts.as_deref(),
        );
    let input_class = |evidence: &Arc<crate::_project::model::ProjectRowField>| {
        incoming
            .value_classes
            .iter()
            .find(|item| {
                item.members
                    .iter()
                    .any(|member| Arc::ptr_eq(&member.evidence, evidence))
            })
            .cloned()
    };
    let key_inputs: Vec<Option<ValueClass>> = sources
        .iter()
        .map(|source| source.as_ref().and_then(input_class))
        .collect();
    let compared: Vec<Option<ValueClass>> = keys
        .iter()
        .map(|key| input_class(&key.key_field()))
        .collect();
    let mut members: Vec<Vec<Arc<ProjectIROutputFieldOccurrence>>> = vec![Vec::new(); keys.len()];
    for member in fields {
        if member.evidence.result_role != crate::_project::model::ProjectRowResultRole::GroupKey {
            continue;
        }
        let items: Vec<_> = context
            .semantic_facts
            .select_facts
            .iter()
            .filter(|fact| {
                fact.field
                    .as_ref()
                    .is_some_and(|field| Arc::ptr_eq(field, &member.evidence))
            })
            .map(|fact| fact.item)
            .collect();
        let projected: Vec<_> = readiness
            .finalization
            .group_projections
            .iter()
            .filter(|(item, _)| items.len() == 1 && *item == items[0])
            .map(|(_, key)| key)
            .collect();
        let index: Vec<usize> = keys
            .iter()
            .enumerate()
            .filter(|(_, key)| {
                projected.len() == 1
                    && group_key_item(key) == group_key_item(projected[0])
                    && Arc::ptr_eq(&key.key_field(), &projected[0].key_field())
            })
            .map(|(position, _)| position)
            .collect();
        if index.len() != 1 {
            return (None, key_inputs, (equal, constant), compared);
        }
        members[index[0]].push(member.clone());
    }
    (Some(members), key_inputs, (equal, constant), compared)
}

pub fn build_project_ir_relational_property_stage(
    ast: &Ast,
    origins: &Arc<ProjectGrainOriginSet>,
    verification: &Arc<ProjectIRVerificationResult>,
) -> Arc<ProjectIRRelationalPropertyStage> {
    let order = derive_project_ir_topological_order(verification);
    if !Arc::ptr_eq(&origins.evaluation, &verification.stage) {
        panic!("ValueError: Relational construction requires exact shared roots.");
    }
    let origin_set: Arc<dyn ProjectGrainOriginAuthority> = origins.clone();
    let entries = NodeEntries::of(verification);
    let mut built = HashMap::new();
    let mut values = Vec::new();
    for node in &order {
        let row_output = _row_output(&entries, node);
        let output = ProjectIRRelationalRowOutput::ProjectIRRelationRowOutput(row_output.clone());
        let operator = _operator(&entries, node);
        let fields = _field_occurrences(&output);
        let incoming = _incoming(&entries, node, &built);
        let (classes, keys, fds, grain) = match &incoming {
            None => {
                let classes = _singleton_classes(&output, &fields);
                let (keys, grain) = _source_seed(origins, &output, &classes);
                let fds = _key_fds(&output, &classes, &keys, Vec::new());
                (classes, keys, fds, grain)
            }
            Some(incoming) if operator.kind == ProjectIRLogicalOperatorKind::GroupAggregate => {
                let context = verification
                    .stage
                    .aggregate_contexts
                    .iter()
                    .find(|item| Arc::ptr_eq(&item.operator, &operator))
                    .expect("StopIteration");
                let origin = origins
                    .aggregate_origins
                    .iter()
                    .find(|item| item.identity.operator.as_ref() == Some(&operator.node.r#ref))
                    .expect("StopIteration");
                let mut dependencies = incoming.grain.dependencies.clone();
                // A row stands in a group of each set, and a key shows None in the rows that
                // total it: the groups have no key and give no dependency.
                let several_sets = has_grouping_sets(ast, &context.semantic_facts.owner.definition);
                let factors: Vec<_> = incoming
                    .grain
                    .factors
                    .iter()
                    .chain(&origin.basis.universe.factors)
                    .cloned()
                    .collect();
                let (classes, active, keys, state) = if context.group_keys.is_empty() {
                    (
                        _singleton_classes(&output, &fields),
                        Vec::new(),
                        Vec::new(),
                        ProjectGrainBasisState::Global,
                    )
                } else {
                    let active: Vec<_> = origin
                        .basis
                        .universe
                        .factors
                        .iter()
                        .map(|item| item.identity.clone())
                        .collect();
                    // An input with no active grain factors, such as one global aggregate row,
                    // gives no dependency either way.
                    if !incoming.grain.active.is_empty() && !several_sets {
                        dependencies.push(_dependency(
                            &incoming.grain.active,
                            &active,
                            Relied::default(),
                        ));
                    }
                    let group_fields: Vec<_> = context
                        .semantic_facts
                        .clause_dependencies
                        .iter()
                        .filter(|fact| fact.role.value() == "group_key")
                        .flat_map(|fact| fact.target_fields.iter())
                        .collect();
                    let grouped: Vec<_> = incoming
                        .keys
                        .iter()
                        .filter(|key| {
                            key.strength == ProjectRowUniquenessStrength::Strict
                                && key.determinants.iter().all(|determinant| {
                                    group_fields.iter().any(|target| {
                                        determinant
                                            .members
                                            .iter()
                                            .any(|member| Arc::ptr_eq(target, &member.evidence))
                                    })
                                })
                        })
                        .cloned()
                        .collect();
                    if !incoming.grain.active.is_empty()
                        && !several_sets
                        && let Some(relied) = least(&grouped)
                    {
                        dependencies.push(_dependency(&active, &incoming.grain.active, relied));
                    }
                    let (members, key_inputs, links, compared) =
                        _group_key_members(ast, context, &fields, incoming);
                    let (classes, keys) = grouped_key_classes(
                        &output,
                        &fields,
                        members.as_deref().filter(|_| !several_sets),
                        &key_inputs,
                        incoming,
                        &[
                            ProjectIRSupport::GroupedContext(context.clone()),
                            ProjectIRSupport::Opaque(Witness::of(origin)),
                        ],
                        Some((&links.0, &links.1)),
                        Some(&compared),
                    );
                    (classes, active, keys, ProjectGrainBasisState::Factorized)
                };
                let grain = ProjectIRProvidedIntrinsicGrain::make(
                    &output,
                    state,
                    factors,
                    active,
                    dependencies,
                    origin_set.clone(),
                    Witness::Tuple(vec![
                        Witness::of(&incoming.grain),
                        Witness::Record(context.clone()),
                        Witness::of(origin),
                    ]),
                );
                let fds = _key_fds(&output, &classes, &keys, Vec::new());
                (classes, keys, fds, grain)
            }
            Some(incoming) => {
                // The rows of a window step have the SELECT items, as those of the projection do.
                let selects = matches!(
                    operator.kind,
                    ProjectIRLogicalOperatorKind::WindowEvaluation
                        | ProjectIRLogicalOperatorKind::FinalProjection
                );
                let (classes, images) = if selects {
                    _projection_images(ast, incoming, &operator, &output, &fields)
                } else {
                    _preserving_classes(incoming, &output, &fields)
                };
                let (keys, fds) =
                    _image_keys_and_fds(incoming, &output, &classes, &images, None, false);
                let grain = incoming.grain.preserving(
                    &output,
                    origin_set.clone(),
                    Witness::Tuple(vec![Witness::of(&incoming.grain), Witness::of(&operator)]),
                );
                (classes, keys, fds, grain)
            }
        };
        let mut item =
            ProjectIROutputRelationalProperties::make(&output, fields, classes, keys, fds, grain);
        if incoming.is_some()
            && operator.kind == ProjectIRLogicalOperatorKind::Limit
            && limit_at_most_one(ast, &operator.evidence.owner)
        {
            item = with_at_most_one_row(&item, ProjectIRSupport::Opaque(Witness::of(&operator)));
        }
        if operator.kind == ProjectIRLogicalOperatorKind::RowFilter {
            let evidence = &operator.evidence;
            item = with_where_fixed(
                ast,
                &item,
                &evidence.owner,
                evidence.let_scope_facts.as_deref(),
                ProjectIRSupport::Opaque(Witness::of(&operator)),
            );
        }
        built.insert(row_output.occurrence.r#ref.clone(), item.clone());
        values.push(item);
    }
    let stage = ProjectIRRelationalPropertyStage {
        origins: origins.clone(),
        verification: verification.clone(),
        outputs: values,
    };
    stage.__post_init__();
    Arc::new(stage)
}

fn _dependency(
    determinants: &[ProjectGrainFactorIdentity],
    dependents: &[ProjectGrainFactorIdentity],
    relied: Relied,
) -> Arc<ProjectGrainDependencyFact> {
    let fact = ProjectGrainDependencyFact {
        determinants: determinants.to_vec(),
        dependents: dependents.to_vec(),
        relied,
    };
    fact.__post_init__();
    Arc::new(fact)
}
/// py: `_project/project_ir_relational_properties.py:964`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectIRGrainDirectionStatus {
    /// `PROVEN`
    Proven,
    /// `NOT_PROVEN`
    NotProven,
}
impl ProjectIRGrainDirectionStatus {
    pub const ALL: &'static [Self] = &[Self::Proven, Self::NotProven];
    pub fn value(self) -> &'static str {
        match self {
            Self::Proven => "proven",
            Self::NotProven => "not_proven",
        }
    }
}
impl PartialOrd for ProjectIRGrainDirectionStatus {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectIRGrainDirectionStatus {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_ir_relational_properties.py:1011`
#[derive(Clone)]
pub struct ProjectIRCompiledGrainComparisonRule {
    pub fact: Arc<ProjectGrainDependencyFact>,
    pub lhs_mask: Mask,
    pub rhs_mask: Mask,
}
crate::_project::project_ir::py_eq!(ProjectIRCompiledGrainComparisonRule; lhs_mask, rhs_mask);

/// py: `_project/project_ir_relational_properties.py:1018`
#[derive(Clone)]
pub struct ProjectIRGrainComparisonDomain {
    pub factors: Vec<ProjectGrainFactorIdentity>,
    pub facts: Vec<Arc<ProjectGrainDependencyFact>>,
    pub positions: IndexMap<ProjectGrainFactorIdentity, i64>,
    pub rules: Vec<Arc<ProjectIRCompiledGrainComparisonRule>>,
    pub incidents: Vec<Vec<i64>>,
}
crate::_project::project_ir::py_eq!(ProjectIRGrainComparisonDomain; factors, facts, rules, incidents);

fn _factor_sum(
    positions: &IndexMap<ProjectGrainFactorIdentity, i64>,
    items: &[ProjectGrainFactorIdentity],
) -> Mask {
    Mask::sum(items.iter().map(|item| {
        let Some(position) = positions.get(item) else {
            panic!("ValueError: Comparison factor set requires its exact domain.");
        };
        *position as usize
    }))
}

/// py: `_project/project_ir_relational_properties.py:1068`
#[derive(Clone, PartialEq, Eq)]
pub struct ProjectIRGrainComparisonFactorSet {
    pub domain: Arc<ProjectIRGrainComparisonDomain>,
    pub factors: Vec<ProjectGrainFactorIdentity>,
    pub mask: Mask,
}
impl ProjectIRGrainComparisonFactorSet {
    /// py: line 1074 (`mask` is derived, `init=False`)
    pub fn new(
        domain: &Arc<ProjectIRGrainComparisonDomain>,
        factors: Vec<ProjectGrainFactorIdentity>,
    ) -> Arc<Self> {
        let mask = _factor_sum(&domain.positions, &factors);
        if !mask.selected(&domain.factors).eq(factors.iter()) {
            panic!("ValueError: Comparison factor set must follow domain order.");
        }
        Arc::new(Self {
            domain: domain.clone(),
            factors,
            mask,
        })
    }
}

/// py: `_project/project_ir_relational_properties.py:1088`
#[derive(Clone)]
pub struct ProjectIRGrainProofStep {
    pub fact: Arc<ProjectGrainDependencyFact>,
    pub derived: Vec<ProjectGrainFactorIdentity>,
}
crate::_project::project_ir::py_eq!(ProjectIRGrainProofStep; derived);

/// py: `_project/project_ir_relational_properties.py:1094`
pub fn _indexed_grain_closure(
    domain: &ProjectIRGrainComparisonDomain,
    seed_mask: &Mask,
) -> (Mask, Vec<Arc<ProjectIRGrainProofStep>>) {
    let rules: Vec<_> = domain
        .rules
        .iter()
        .map(|rule| (&rule.lhs_mask, &rule.rhs_mask))
        .collect();
    let size = domain.factors.len();
    let (closure_mask, steps) = _indexed_closure(
        seed_mask.positions(size),
        seed_mask,
        &rules,
        &domain.incidents,
        size,
        false,
    );
    let witness = steps
        .into_iter()
        .map(|(rule_position, derived)| {
            Arc::new(ProjectIRGrainProofStep {
                fact: domain.rules[rule_position].fact.clone(),
                derived: derived
                    .into_iter()
                    .map(|position| domain.factors[position].clone())
                    .collect(),
            })
        })
        .collect();
    (closure_mask, witness)
}

/// py: `_project/project_ir_relational_properties.py:1130`
#[derive(Clone)]
pub struct ProjectIRGrainDirectionalDetermination {
    pub source: Arc<ProjectIRProvidedIntrinsicGrain>,
    pub target: Arc<ProjectIRProvidedIntrinsicGrain>,
    pub seed: Arc<ProjectIRGrainComparisonFactorSet>,
    pub requested: Arc<ProjectIRGrainComparisonFactorSet>,
    pub closure: Arc<ProjectIRGrainComparisonFactorSet>,
    pub witness: Vec<Arc<ProjectIRGrainProofStep>>,
    pub status: ProjectIRGrainDirectionStatus,
}
crate::_project::project_ir::py_eq!(
    ProjectIRGrainDirectionalDetermination; seed, requested, closure, witness, status
);
impl ProjectIRGrainDirectionalDetermination {
    /// py: line 1456
    pub fn __post_init__(&self) {
        if !Arc::ptr_eq(&self.seed.domain, &self.requested.domain)
            || !Arc::ptr_eq(&self.seed.domain, &self.closure.domain)
        {
            panic!("ValueError: Directional result requires one exact comparison domain.");
        }
        let within = |active: &[ProjectGrainFactorIdentity]| -> Vec<_> {
            (self.seed.domain.factors.iter())
                .filter(|factor| active.contains(factor))
                .cloned()
                .collect()
        };
        if self.seed.factors != within(&self.source.active)
            || self.requested.factors != within(&self.target.active)
        {
            panic!("ValueError: Directional seed/request must retain exact properties.");
        }
        let (expected_mask, expected_witness) = if self.requested.mask.is_zero() {
            (self.seed.mask.clone(), Vec::new())
        } else {
            _indexed_grain_closure(&self.seed.domain, &self.seed.mask)
        };
        if self.closure.mask != expected_mask
            || self.witness.len() != expected_witness.len()
            || self
                .witness
                .iter()
                .zip(&expected_witness)
                .any(|(actual, expected)| {
                    !Arc::ptr_eq(&actual.fact, &expected.fact) || actual.derived != expected.derived
                })
        {
            panic!("ValueError: Directional witness must replay the indexed fixed point.");
        }
        let expected_status = if self.closure.mask.covers(&self.requested.mask) {
            ProjectIRGrainDirectionStatus::Proven
        } else {
            ProjectIRGrainDirectionStatus::NotProven
        };
        if self.status != expected_status {
            panic!("ValueError: Directional status must match the retained closure.");
        }
    }
}

/// py: `_project/project_ir_relational_properties.py:1164`
pub fn _comparison_domain(
    left: &ProjectIRProvidedIntrinsicGrain,
    right: &ProjectIRProvidedIntrinsicGrain,
) -> Arc<ProjectIRGrainComparisonDomain> {
    let mut factors: Vec<ProjectGrainFactorIdentity> = Vec::new();
    for factor in left.factors.iter().chain(&right.factors) {
        if !factors.contains(&factor.identity) {
            factors.push(factor.identity.clone());
        }
    }
    let mut facts: Vec<Arc<ProjectGrainDependencyFact>> = Vec::new();
    for fact in left.dependencies.iter().chain(&right.dependencies) {
        if !facts.iter().any(|retained| Arc::ptr_eq(retained, fact)) {
            facts.push(fact.clone());
        }
        for factor in fact.determinants.iter().chain(&fact.dependents) {
            if !factors.contains(factor) {
                factors.push(factor.clone());
            }
        }
    }
    let positions: IndexMap<_, _> = factors
        .iter()
        .enumerate()
        .map(|(position, factor)| (factor.clone(), position as i64))
        .collect();
    let rules: Vec<_> = facts
        .iter()
        .map(|fact| {
            Arc::new(ProjectIRCompiledGrainComparisonRule {
                fact: fact.clone(),
                lhs_mask: _factor_sum(&positions, &fact.determinants),
                rhs_mask: _factor_sum(&positions, &fact.dependents),
            })
        })
        .collect();
    let incidents = rule_incidents(factors.len(), rules.iter().map(|rule| &rule.lhs_mask));
    Arc::new(ProjectIRGrainComparisonDomain {
        factors,
        facts,
        positions,
        rules,
        incidents,
    })
}

/// py: `_project/project_ir_relational_properties.py:1203`
pub fn _direction(
    domain: &Arc<ProjectIRGrainComparisonDomain>,
    source: &Arc<ProjectIRProvidedIntrinsicGrain>,
    target: &Arc<ProjectIRProvidedIntrinsicGrain>,
) -> Arc<ProjectIRGrainDirectionalDetermination> {
    let within = |active: &[ProjectGrainFactorIdentity]| -> Vec<_> {
        domain
            .factors
            .iter()
            .filter(|factor| active.contains(factor))
            .cloned()
            .collect()
    };
    let seed = ProjectIRGrainComparisonFactorSet::new(domain, within(&source.active));
    let requested = ProjectIRGrainComparisonFactorSet::new(domain, within(&target.active));
    let (closure_mask, witness) = if requested.mask.is_zero() {
        (seed.mask.clone(), Vec::new())
    } else {
        _indexed_grain_closure(domain, &seed.mask)
    };
    let closure = ProjectIRGrainComparisonFactorSet::new(
        domain,
        closure_mask.selected(&domain.factors).cloned().collect(),
    );
    let status = if closure.mask.covers(&requested.mask) {
        ProjectIRGrainDirectionStatus::Proven
    } else {
        ProjectIRGrainDirectionStatus::NotProven
    };
    let value = ProjectIRGrainDirectionalDetermination {
        source: source.clone(),
        target: target.clone(),
        seed,
        requested,
        closure,
        witness,
        status,
    };
    value.__post_init__();
    Arc::new(value)
}

/// py: `_project/project_ir_relational_properties.py:1243`
#[derive(Clone)]
pub struct ProjectIRGrainComparison {
    pub left: Arc<ProjectIRProvidedIntrinsicGrain>,
    pub right: Arc<ProjectIRProvidedIntrinsicGrain>,
    pub domain: Arc<ProjectIRGrainComparisonDomain>,
    pub left_to_right: Arc<ProjectIRGrainDirectionalDetermination>,
    pub right_to_left: Arc<ProjectIRGrainDirectionalDetermination>,
    pub status: ProjectIRGrainComparisonStatus,
}
crate::_project::project_ir::py_eq!(
    ProjectIRGrainComparison; left, right, domain, left_to_right, right_to_left, status
);

/// py: `_project/project_ir_relational_properties.py:1284`
pub fn compare_project_ir_grain(
    left: &Arc<ProjectIRProvidedIntrinsicGrain>,
    right: &Arc<ProjectIRProvidedIntrinsicGrain>,
) -> Arc<ProjectIRGrainComparison> {
    use ProjectIRGrainDirectionStatus::{NotProven, Proven};
    let domain = _comparison_domain(left, right);
    let left_to_right = _direction(&domain, left, right);
    let right_to_left = _direction(&domain, right, left);
    let status = match (left_to_right.status, right_to_left.status) {
        (Proven, Proven) => ProjectIRGrainComparisonStatus::Equal,
        (Proven, NotProven) => ProjectIRGrainComparisonStatus::LeftFiner,
        (NotProven, Proven) => ProjectIRGrainComparisonStatus::RightFiner,
        (NotProven, NotProven) => ProjectIRGrainComparisonStatus::Incomparable,
    };
    Arc::new(ProjectIRGrainComparison {
        left: left.clone(),
        right: right.clone(),
        domain,
        left_to_right,
        right_to_left,
        status,
    })
}

/// py: `_project/project_ir_relational_properties.py:1307`. Exact positional subset images in
/// the existing property kernel.
pub fn transfer_set_properties(
    ast: &Ast,
    output: &ProjectIRRelationalRowOutput,
    inputs: &[Arc<ProjectIROutputRelationalProperties>],
    origin: &Arc<ProjectSetGrainOrigin>,
) -> Arc<ProjectIROutputRelationalProperties> {
    let fields = _field_occurrences(output);
    let operation = &origin.witness;
    let pietto_ast::ast_nodes::Definition::SetRelationDef(definition) = (match &operation
        .owner
        .definition
    {
        crate::py::DefinitionOrValuesRelationDefEtcab6652::Definition(definition) => *definition,
        _ => panic!("ValueError: Set property transfer requires every exact positional input."),
    }) else {
        panic!("ValueError: Set property transfer requires every exact positional input.");
    };
    if inputs.len() != operation.uses.len()
        || inputs.iter().any(|item| item.fields.len() != fields.len())
    {
        panic!("ValueError: Set property transfer requires every exact positional input.");
    }
    let kind = ast.get(ast.get(definition).body).kind;
    transfer_resolved_set_properties(
        output,
        inputs,
        origin.clone(),
        origin
            .factor
            .clone()
            .map(ProjectGrainFactorIdentity::ProjectSetGrainFactorIdentity),
        kind,
        Witness::of(operation),
        operation.uses.iter().map(Witness::of).collect(),
        Some(fields),
        origin.factor.is_none().then(|| {
            ProjectGrainFactorIdentity::ProjectSetGrainFactorIdentity(Arc::new(
                crate::_project::project_grain::ProjectSetGrainFactorIdentity {
                    origin: Arc::downgrade(origin),
                    owner: crate::_project::module_attribution::_declaration_identity(
                        &operation.owner,
                    ),
                    kind: crate::_project::project_grain::ProjectGrainFactorKind::SetDomain,
                },
            ))
        }),
        kind != SetOperationKind::Except
            || !reads_capturing_limit(
                ast,
                &operation.uses[0].authority.owner,
                &operation.uses[0].authority.completion,
            ),
    )
}

/// py: `_project/project_ir_relational_properties.py:1490`. The same positional key/FD/grain
/// kernel after resolved SET admission; `origin` is the origin authority, `factor` its
/// `origin.factor`. An INTERSECT or EXCEPT ALL keeps its left input's grain when a strict key
/// identifies each left row. Without one, which of two equal left rows survives is no fact, so
/// its rows are their own domain (`subset_factor`), as a UNION ALL's are. `repeatable` says
/// whether two reads of the left input give the same rows.
#[allow(clippy::too_many_arguments)] // Python's keyword arguments
pub fn transfer_resolved_set_properties(
    output: &ProjectIRRelationalRowOutput,
    inputs: &[Arc<ProjectIROutputRelationalProperties>],
    origin: Arc<dyn ProjectGrainOriginAuthority>,
    factor: Option<ProjectGrainFactorIdentity>,
    kind: SetOperationKind,
    operation: Witness,
    uses: Vec<Witness>,
    fields: Option<Vec<Arc<ProjectIROutputFieldOccurrence>>>,
    subset_factor: Option<ProjectGrainFactorIdentity>,
    repeatable: bool,
) -> Arc<ProjectIROutputRelationalProperties> {
    let fields = fields.unwrap_or_else(|| _field_occurrences(output));
    if inputs.len() != uses.len() || inputs.iter().any(|item| item.fields.len() != fields.len()) {
        panic!("ValueError: Set property transfer requires every exact positional input.");
    }
    let subsets: &[Arc<ProjectIROutputRelationalProperties>] = match kind {
        SetOperationKind::Union => &[],
        SetOperationKind::Intersect => inputs,
        _ => &inputs[..1],
    };
    // Merge only value-class images guaranteed by the retained subset inputs.
    let mut groups: Vec<HashSet<i64>> = (0..fields.len() as i64)
        .map(|i| HashSet::from([i]))
        .collect();
    for incoming in subsets {
        for value in &incoming.value_classes {
            let positions: HashSet<i64> = value
                .members
                .iter()
                .map(|member| member.field_position)
                .collect();
            let (overlaps, rest): (Vec<_>, Vec<_>) = groups
                .into_iter()
                .partition(|group| !group.is_disjoint(&positions));
            groups = rest;
            groups.push(overlaps.into_iter().flatten().collect());
        }
    }
    groups.sort_by_key(|group| group.iter().min().copied());
    let classes: Vec<ValueClass> = groups
        .iter()
        .map(|group| {
            ProjectIROutputValueClass::new(
                output,
                fields
                    .iter()
                    .filter(|field| group.contains(&field.field_position))
                    .cloned()
                    .collect(),
            )
        })
        .collect();
    let mut keys = Vec::new();
    let mut fds = Vec::new();
    for (ordinal, incoming) in subsets.iter().enumerate() {
        let images: Images = incoming
            .value_classes
            .iter()
            .map(|old| {
                let position = old.members[0].field_position;
                let image = classes
                    .iter()
                    .find(|group| {
                        group
                            .members
                            .iter()
                            .any(|member| member.field_position == position)
                    })
                    .expect("StopIteration")
                    .clone();
                (old.clone(), Some(image))
            })
            .collect();
        // One anchor, which a portable plan encodes; the use names its operation.
        let support = uses[ordinal].clone();
        let (mapped_keys, mapped_fds) =
            _image_keys_and_fds(incoming, output, &classes, &images, Some(support), true);
        keys.extend(mapped_keys);
        fds.extend(mapped_fds);
    }
    let retained_keys = _frontier(&keys);
    let retained_fds = _key_fds(output, &classes, &retained_keys, fds);
    let left = &inputs[0].grain;
    let grain = if let Some(factor) = factor {
        ProjectIRProvidedIntrinsicGrain::make(
            output,
            ProjectGrainBasisState::Factorized,
            vec![Arc::new(ProjectGrainDomainFactor {
                identity: factor.clone(),
            })],
            vec![factor],
            Vec::new(),
            origin,
            operation.clone(),
        )
    } else if left.state == ProjectGrainBasisState::Global
        || (kind == SetOperationKind::Intersect
            && inputs
                .iter()
                .any(|item| item.grain.state == ProjectGrainBasisState::Global))
    {
        ProjectIRProvidedIntrinsicGrain::make(
            output,
            ProjectGrainBasisState::Global,
            Vec::new(),
            Vec::new(),
            Vec::new(),
            origin,
            operation.clone(),
        )
    } else if left.state == ProjectGrainBasisState::Factorized
        && inputs[0]
            .keys
            .iter()
            .any(|key| key.strength == ProjectRowUniquenessStrength::Strict)
    {
        // A strict key identifies each left row class uniquely; no duplicate winner.
        ProjectIRProvidedIntrinsicGrain::make(
            output,
            left.state,
            left.factors.clone(),
            left.active.clone(),
            left.dependencies.clone(),
            origin,
            Witness::Tuple(vec![operation.clone(), Witness::of(&inputs[0])]),
        )
    } else if left.state == ProjectGrainBasisState::Factorized
        && let Some(subset_factor) = subset_factor
    {
        ProjectIRProvidedIntrinsicGrain::make(
            output,
            ProjectGrainBasisState::Factorized,
            vec![Arc::new(ProjectGrainDomainFactor {
                identity: subset_factor.clone(),
            })],
            vec![subset_factor],
            Vec::new(),
            origin,
            operation.clone(),
        )
    } else {
        ProjectIRProvidedIntrinsicGrain::make(
            output,
            ProjectGrainBasisState::Unknown,
            left.factors.clone(),
            Vec::new(),
            left.dependencies.clone(),
            origin,
            operation.clone(),
        )
    };
    let result = ProjectIROutputRelationalProperties::make(
        output,
        fields,
        classes,
        retained_keys,
        retained_fds,
        grain,
    );
    // An EXCEPT that removes the rows of its own left input keeps none where
    // both reads of that one CTE give the same rows.
    if kind == SetOperationKind::Except
        && repeatable
        && inputs[1..].iter().any(|item| Arc::ptr_eq(item, &inputs[0]))
    {
        return with_at_most_one_row(&result, ProjectIRSupport::Opaque(operation));
    }
    result
}

/// py: `_project/project_ir_relational_properties.py:1615`
///
/// A SELECT DISTINCT output keeps no two equal rows, so its complete row is a
/// key; a nested field has no equality, so it leaves no such key.
pub fn with_distinct_row_key(
    properties: &Arc<ProjectIROutputRelationalProperties>,
    support: ProjectIRSupport,
) -> Arc<ProjectIROutputRelationalProperties> {
    if properties.value_classes.is_empty()
        || properties
            .fields
            .iter()
            .any(|item| item.evidence.resolved_type.kind == ProjectResolvedTypeKind::NestedRelation)
    {
        return properties.clone();
    }
    let key = ProjectIROutputCandidateKey::make(
        &properties.output,
        properties.value_classes.clone(),
        ProjectRowUniquenessStrength::Strict,
        vec![support],
        ProjectIRFactProvenance::EveryState,
        Relied::default(),
    );
    let mut keys = properties.keys.clone();
    keys.push(key);
    let keys = _frontier(&keys);
    if keys.len() == properties.keys.len()
        && keys
            .iter()
            .zip(&properties.keys)
            .all(|(left, right)| **left == **right && left.alternative == right.alternative)
    {
        // The row key merged into an equal key: lift only that key's marker, keeping its
        // supports, so nothing a plan records changes.
        if keys
            .iter()
            .zip(&properties.keys)
            .all(|(merged, old)| merged.provenance == old.provenance)
        {
            return properties.clone();
        }
        let lifted = ProjectIROutputRelationalProperties {
            keys: (keys.iter().zip(&properties.keys))
                .map(|(merged, old)| {
                    if merged.provenance == old.provenance {
                        return old.clone();
                    }
                    let mut key = (**old).clone();
                    key.provenance = merged.provenance;
                    key.relied = merged.relied.clone();
                    Arc::new(key)
                })
                .collect(),
            ..(**properties).clone()
        };
        lifted.__post_init__();
        return Arc::new(lifted);
    }
    let replaced = ProjectIROutputRelationalProperties {
        keys,
        ..(**properties).clone()
    };
    replaced.__post_init__();
    Arc::new(replaced)
}

/// py: `with_fixed_classes`. The rows a WHERE keeps whose conjuncts fix the value classes
/// `fixed`, each to one value (true) or only to NULL (false): a key holds without a fixed
/// class, a LAX key only without one fixed to a value, as it says nothing of rows with a NULL.
pub fn with_fixed_classes(
    properties: &Arc<ProjectIROutputRelationalProperties>,
    fixed: &IndexMap<ValueClass, bool>,
    support: ProjectIRSupport,
) -> Arc<ProjectIROutputRelationalProperties> {
    let reduced: Vec<Arc<ProjectIROutputCandidateKey>> = properties
        .keys
        .iter()
        .filter_map(|key| {
            let rest: Vec<ValueClass> = key
                .determinants
                .iter()
                .filter(|item| {
                    !fixed.get(*item).is_some_and(|value| {
                        *value || key.strength == ProjectRowUniquenessStrength::Strict
                    })
                })
                .cloned()
                .collect();
            (rest.len() < key.determinants.len()).then(|| {
                let mut supports = key.supports.clone();
                supports.push(support.clone());
                ProjectIROutputCandidateKey::make_alt(
                    &properties.output,
                    rest,
                    key.strength,
                    supports,
                    key.alternative,
                    key.provenance,
                    key.relied.clone(),
                )
            })
        })
        .collect();
    if reduced.is_empty() {
        return properties.clone();
    }
    let (output, classes) = (&properties.output, &properties.value_classes);
    let fds = _key_fds(output, classes, &reduced, properties.fds.clone());
    let mut keys = properties.keys.clone();
    keys.extend(reduced);
    let replaced = ProjectIROutputRelationalProperties {
        keys: _frontier(&keys),
        dependencies: OutputDependencies::Ready(Arc::new(ProjectOutputFDs {
            fd_index: _compile_output_fd_index(output, classes, &fds),
            fds,
        })),
        ..(**properties).clone()
    };
    replaced.__post_init__();
    Arc::new(replaced)
}

/// py: `with_where_fixed`. `with_fixed_classes` of the classes holding the input fields that
/// the WHERE of `owner`'s body fixes (`where_fixed_fields`).
pub fn with_where_fixed(
    ast: &Ast,
    properties: &Arc<ProjectIROutputRelationalProperties>,
    owner: &ProjectDeclarationOccurrence,
    let_scope: Option<&crate::_project::let_scope_facts::ProjectRelationLetScopeFacts>,
    support: ProjectIRSupport,
) -> Arc<ProjectIROutputRelationalProperties> {
    let mut marks: IndexMap<ValueClass, bool> = IndexMap::new();
    for (field, value_fixed) in
        crate::_project::aggregate_grouped_clause_facts::where_fixed_fields(ast, owner, let_scope)
    {
        for value in &properties.value_classes {
            if value
                .members
                .iter()
                .any(|member| Arc::ptr_eq(&member.evidence, &field))
            {
                let mark = marks.entry(value.clone()).or_insert(false);
                *mark = *mark || value_fixed;
            }
        }
    }
    with_fixed_classes(properties, &marks, support)
}

/// py: `with_at_most_one_row`. An output of at most one row: the empty column set is its key,
/// and it determines every value class.
pub fn with_at_most_one_row(
    properties: &Arc<ProjectIROutputRelationalProperties>,
    support: ProjectIRSupport,
) -> Arc<ProjectIROutputRelationalProperties> {
    let output = &properties.output;
    let classes = &properties.value_classes;
    let key = ProjectIROutputCandidateKey::make(
        output,
        Vec::new(),
        ProjectRowUniquenessStrength::Strict,
        vec![support],
        ProjectIRFactProvenance::EveryState,
        Relied::default(),
    );
    let fds = _key_fds(
        output,
        classes,
        std::slice::from_ref(&key),
        properties.fds.clone(),
    );
    let mut keys = properties.keys.clone();
    keys.push(key);
    let replaced = ProjectIROutputRelationalProperties {
        keys: _frontier(&keys),
        dependencies: OutputDependencies::Ready(Arc::new(ProjectOutputFDs {
            fd_index: _compile_output_fd_index(output, classes, &fds),
            fds,
        })),
        ..(**properties).clone()
    };
    replaced.__post_init__();
    Arc::new(replaced)
}

/// The `limit_clause` of a TABLE or QUERY definition (Python's `getattr(definition,
/// "limit_clause", None)`).
fn definition_limit_clause(
    ast: &Ast,
    definition: &crate::py::DefinitionOrValuesRelationDefEtcab6652,
) -> Option<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::LimitClause>> {
    use pietto_ast::ast_nodes::Definition as D;
    match definition {
        crate::py::DefinitionOrValuesRelationDefEtcab6652::Definition(D::TableDef(id)) => {
            ast.get(*id).limit_clause
        }
        crate::py::DefinitionOrValuesRelationDefEtcab6652::Definition(D::QueryDef(id)) => {
            ast.get(*id).limit_clause
        }
        _ => None,
    }
}

/// Whether an occurrence is a capturing let.
fn capturing_let(ast: &Ast, owner: &ProjectDeclarationOccurrence) -> bool {
    matches!(&owner.authored_block, Some(crate::py::BlockRelationDefOrLetRelationDef::LetRelationDef(id))
        if !ast.get(*id).captures.is_empty())
}

/// py: `limit_at_most_one`. Whether a relation's `limit` literal keeps at most one row of it. A
/// capturing let runs once per outer row, so its `limit` bounds the rows of one outer row only.
pub fn limit_at_most_one(ast: &Ast, owner: &ProjectDeclarationOccurrence) -> bool {
    if capturing_let(ast, owner) {
        return false;
    }
    let Some(clause) = definition_limit_clause(ast, &owner.definition) else {
        return false;
    };
    let Expr::LiteralExpr(literal) = ast.get(clause).expression else {
        return false;
    };
    let pietto_ast::ast_nodes::LiteralValue::Int(value) = &ast.get(literal).value else {
        return false;
    };
    let text = value.decimal_unlimited();
    text.starts_with('-') || text.parse::<i64>().is_ok_and(|value| value <= 1)
}

/// py: `reads_capturing_limit`. Whether a relation reads a capturing let with a `limit`, itself
/// or through the relations and blocks it reads. MySQL may merge a CTE into each of its reads,
/// each of which then runs that `limit` again, and the `limit` may pick other tied rows each time.
pub fn reads_capturing_limit(
    ast: &Ast,
    owner: &Arc<ProjectDeclarationOccurrence>,
    completion: &crate::_project::project_completion::ProjectCompletion,
) -> bool {
    let uses = completion.expression_uses();
    let edges: Vec<_> = completion
        .dependencies
        .iter()
        .map(|edge| (&edge.consumer, &edge.target))
        .chain(uses.iter().map(|edge| (&edge.consumer, &edge.target)))
        .collect();
    let mut pending = vec![owner.clone()];
    let mut seen: HashSet<*const ProjectDeclarationOccurrence> = HashSet::new();
    while let Some(current) = pending.pop() {
        if !seen.insert(Arc::as_ptr(&current)) {
            continue;
        }
        if capturing_let(ast, &current)
            && definition_limit_clause(ast, &current.definition).is_some()
        {
            return true;
        }
        pending.extend(
            edges
                .iter()
                .filter(|(consumer, _)| Arc::ptr_eq(consumer, &current))
                .map(|(_, target)| (*target).clone()),
        );
    }
    false
}

/// py: `_project/project_ir_relational_properties.py:1450`. The existing DISTINCT quotient
/// posture for semantic and combined outputs.
pub fn distinct_output_grain(
    output: &ProjectIRRelationalRowOutput,
    origin: &crate::py::ProjectDistinctGrainOriginOrCompiledGrainChange,
    witness: Witness,
) -> Arc<ProjectIRProvidedIntrinsicGrain> {
    use crate::py::ProjectDistinctGrainOriginOrCompiledGrainChange as Origin;
    let (factor, origin_set): (
        Option<ProjectGrainFactorIdentity>,
        Arc<dyn ProjectGrainOriginAuthority>,
    ) = match origin {
        Origin::ProjectDistinctGrainOrigin(origin) => (
            origin
                .factor
                .clone()
                .map(ProjectGrainFactorIdentity::ProjectDistinctGrainFactorIdentity),
            origin.clone(),
        ),
        Origin::CompiledGrainChange(origin) => (
            origin
                .factor
                .clone()
                .map(ProjectGrainFactorIdentity::CompiledGrainFactorIdentity),
            origin.clone(),
        ),
    };
    match factor {
        None => ProjectIRProvidedIntrinsicGrain::make(
            output,
            ProjectGrainBasisState::Global,
            Vec::new(),
            Vec::new(),
            Vec::new(),
            origin_set,
            witness,
        ),
        Some(factor) => ProjectIRProvidedIntrinsicGrain::make(
            output,
            ProjectGrainBasisState::Factorized,
            vec![Arc::new(ProjectGrainDomainFactor {
                identity: factor.clone(),
            })],
            vec![factor],
            Vec::new(),
            origin_set,
            witness,
        ),
    }
}
