//! Mirror of `pietto._project.project_value_fds` (`src/pietto/_project/project_value_fds.py`, 761 lines; Pietto 191f0eed).
//!
//! Python's unbounded `int` field masks are [`Mask`] bit sets. Exact-type checks hold by
//! construction; value invariants panic with the Python message (blueprint 2.5).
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
use std::collections::{BinaryHeap, HashSet, VecDeque};
use std::sync::Arc;

use indexmap::IndexMap;

use crate::_project::model::{
    ProjectDeclarationOccurrenceIdentity, ProjectModuleRowFieldIdentity, ProjectModuleRowFieldKind,
    ProjectRelationRowSchemaStatus, value_error,
};
use crate::_project::module_attribution::_declaration_identity;
use crate::_project::module_semantic_fact_preservation::ProjectModuleRelationSemanticFacts;
use crate::_project::project_ir::py_eq;
use crate::_project::project_row_keys::{
    ProjectCandidateKeyFact, ProjectCandidateKeyIdentity, ProjectConstraintEnforcementPosture,
    ProjectConstraintEvidenceOrigin, ProjectConstraintEvidenceTrust,
    ProjectExactRowOutputConstraintScope, ProjectRelationshipConstraintScopeKind, ProjectRowKeySet,
    ProjectRowUniquenessStrength,
};
use crate::py::DefinitionOrValuesRelationDefEtcab6652 as OccDef;
use pietto_ast::ast_nodes::Definition;

/// A Python non-negative `int` used as a bit set (no trailing zero words, so `==` is value
/// equality).
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Mask(Vec<u64>);

/// The positions as one set: each once, however often it comes.
impl FromIterator<usize> for Mask {
    fn from_iter<T: IntoIterator<Item = usize>>(positions: T) -> Self {
        let mut mask = Self::default();
        for position in positions {
            mask.set(position);
        }
        mask
    }
}

impl Mask {
    /// `1 << position`.
    pub fn bit(position: usize) -> Self {
        let mut words = vec![0; position / 64 + 1];
        words[position / 64] = 1 << (position % 64);
        Self(words)
    }
    /// `self |= 1 << position`, in place.
    pub fn set(&mut self, position: usize) {
        let word = position / 64;
        if self.0.len() <= word {
            self.0.resize(word + 1, 0);
        }
        self.0[word] |= 1 << (position % 64);
    }
    /// Python's `sum` of `1 << position`: a repeated position carries.
    pub fn sum(positions: impl IntoIterator<Item = usize>) -> Self {
        let mut mask = Self::default();
        for position in positions {
            if mask.has(position) {
                mask = mask.add(&Self::bit(position));
            } else {
                mask.set(position);
            }
        }
        mask
    }
    /// `mask & (1 << position) != 0`.
    pub fn has(&self, position: usize) -> bool {
        self.0
            .get(position / 64)
            .is_some_and(|word| word & (1 << (position % 64)) != 0)
    }
    /// Set positions in universe order. A repeated determinant can carry past the end.
    #[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
    pub(super) fn positions(&self, size: usize) -> impl Iterator<Item = usize> {
        self.0
            .iter()
            .take(size.div_ceil(64))
            .copied()
            .enumerate()
            .flat_map(|(index, mut word)| {
                std::iter::from_fn(move || {
                    if word == 0 {
                        return None;
                    }
                    let position = index * 64 + word.trailing_zeros() as usize;
                    word &= word - 1;
                    Some(position)
                })
            })
            .take_while(move |&position| position < size)
    }
    #[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
    pub(super) fn selected<'a, T>(&'a self, universe: &'a [T]) -> impl Iterator<Item = &'a T> {
        self.positions(universe.len())
            .map(move |position| &universe[position])
    }
    /// `mask == 0`.
    pub fn is_zero(&self) -> bool {
        self.0.is_empty()
    }
    /// `mask.bit_count()`.
    pub fn count(&self) -> u32 {
        self.0.iter().map(|word| word.count_ones()).sum()
    }
    /// The size of the intersection without building another mask.
    #[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
    pub(super) fn intersection_count(&self, other: &Self) -> u32 {
        self.0
            .iter()
            .zip(&other.0)
            .map(|(left, right)| (left & right).count_ones())
            .sum()
    }
    fn trimmed(mut words: Vec<u64>) -> Self {
        while words.last() == Some(&0) {
            words.pop();
        }
        Self(words)
    }
    /// Add the other mask's fields without copying the accumulated set.
    #[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
    pub(super) fn union_with(&mut self, other: &Self) {
        if self.0.len() < other.0.len() {
            self.0.resize(other.0.len(), 0);
        }
        for (word, other) in self.0.iter_mut().zip(&other.0) {
            *word |= other;
        }
    }
    /// `self | other`.
    pub fn or(&self, other: &Self) -> Self {
        let (long, short) = if self.0.len() >= other.0.len() {
            (self, other)
        } else {
            (other, self)
        };
        let mut result = long.clone();
        result.union_with(short);
        result
    }
    /// `self + other` (Python `sum` of bits: a repeated bit carries).
    pub fn add(&self, other: &Self) -> Self {
        let mut words = Vec::with_capacity(self.0.len().max(other.0.len()) + 1);
        let mut carry = 0u64;
        for index in 0..self.0.len().max(other.0.len()) {
            let (left, right) = (
                self.0.get(index).copied().unwrap_or(0),
                other.0.get(index).copied().unwrap_or(0),
            );
            let (sum, first) = left.overflowing_add(right);
            let (sum, second) = sum.overflowing_add(carry);
            words.push(sum);
            carry = u64::from(first || second);
        }
        if carry != 0 {
            words.push(carry);
        }
        Self::trimmed(words)
    }
    /// `self & other`.
    pub fn and(&self, other: &Self) -> Self {
        Self::trimmed(
            self.0
                .iter()
                .zip(&other.0)
                .map(|(left, right)| left & right)
                .collect(),
        )
    }
    /// `self & ~other`.
    pub fn and_not(&self, other: &Self) -> Self {
        Self::trimmed(
            self.0
                .iter()
                .enumerate()
                .map(|(index, word)| word & !other.0.get(index).copied().unwrap_or(0))
                .collect(),
        )
    }
    /// `other & self == other`.
    pub fn covers(&self, other: &Self) -> bool {
        other.0.len() <= self.0.len()
            && (other.0.iter().zip(&self.0)).all(|(other, word)| other & !word == 0)
    }
}

/// For each in-universe premise, retain every rule that uses it, in rule order.
#[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
pub(super) fn rule_incidents<'a>(
    size: usize,
    premises: impl Iterator<Item = &'a Mask>,
) -> Vec<Vec<i64>> {
    let mut incidents = vec![Vec::new(); size];
    for (rule, mask) in premises.enumerate() {
        for position in mask.positions(size) {
            incidents[position].push(rule as i64);
        }
    }
    incidents
}

/// py: `_project/project_value_fds.py:41`
pub fn _require_fields(
    values: &[Arc<ProjectModuleRowFieldIdentity>],
    owner: &Arc<ProjectDeclarationOccurrenceIdentity>,
    label: &str,
    allow_empty: bool,
) {
    if values
        .iter()
        .any(|value| value.kind != ProjectModuleRowFieldKind::SourceField || value.owner != *owner)
    {
        panic!("TypeError: {label} require exact source-output field identities.");
    }
    if !allow_empty && values.is_empty() {
        panic!("ValueError: {label} cannot be empty.");
    }
    if values.iter().collect::<HashSet<_>>().len() != values.len()
        || values
            .windows(2)
            .any(|pair| pair[0].field_position >= pair[1].field_position)
    {
        panic!("ValueError: {label} must follow exact output order without repeats.");
    }
}

fn _is_source(relation: &ProjectModuleRelationSemanticFacts) -> bool {
    matches!(
        relation.owner.definition,
        OccDef::Definition(Definition::SourceDef(_))
    )
}

fn _schema_names(scope: &ProjectExactRowOutputConstraintScope) -> Vec<&str> {
    let schema = scope
        .relation
        .state
        .schema
        .as_ref()
        .expect("AssertionError");
    schema.fields.keys().map(String::as_str).collect()
}

/// py: `_project/project_value_fds.py:67`
#[derive(Clone)]
pub struct ProjectValueFDFieldUniverse {
    pub scope: Arc<ProjectExactRowOutputConstraintScope>,
    pub fields: Vec<Arc<ProjectModuleRowFieldIdentity>>,
}
py_eq!(ProjectValueFDFieldUniverse; hash; scope, fields);
impl ProjectValueFDFieldUniverse {
    /// py: line 74
    pub fn __post_init__(&self) {
        if !_is_source(&self.scope.relation) {
            panic!("TypeError: Value-FD universe requires one exact source output.");
        }
        _require_fields(
            &self.fields,
            &self.scope.owner,
            "Value-FD universe fields",
            true,
        );
        if self
            .fields
            .iter()
            .enumerate()
            .any(|(position, field)| field.field_position != position as i64)
            || !self
                .fields
                .iter()
                .map(|field| field.name.as_str())
                .eq(_schema_names(&self.scope))
        {
            panic!("ValueError: Value-FD universe must retain complete output order.");
        }
    }
}

/// py: `_project/project_value_fds.py:93`
#[derive(Clone)]
pub struct ProjectValueFDIdentity {
    pub scope: Arc<ProjectExactRowOutputConstraintScope>,
    pub determinants: Vec<Arc<ProjectModuleRowFieldIdentity>>,
    pub dependents: Vec<Arc<ProjectModuleRowFieldIdentity>>,
    pub strength: ProjectRowUniquenessStrength,
    pub premise: Arc<ProjectCandidateKeyIdentity>,
}
py_eq!(ProjectValueFDIdentity; hash; scope, determinants, dependents, strength, premise);
impl ProjectValueFDIdentity {
    /// py: line 102
    pub fn __post_init__(&self) {
        if !_is_source(&self.scope.relation) {
            panic!("TypeError: Value FD requires one exact source-output scope.");
        }
        if self.premise.owner != self.scope.owner {
            panic!("TypeError: Value FD requires one exact candidate-key premise.");
        }
        _require_fields(
            &self.determinants,
            &self.scope.owner,
            "Value-FD determinants",
            false,
        );
        _require_fields(
            &self.dependents,
            &self.scope.owner,
            "Value-FD dependents",
            false,
        );
        if self.determinants != self.premise.determinants {
            panic!("ValueError: Value-FD determinants must retain the key premise.");
        }
        if self.strength != self.premise.strength {
            panic!("ValueError: Value-FD strength must retain the key premise.");
        }
        let determinants: HashSet<_> = self.determinants.iter().collect();
        if self
            .dependents
            .iter()
            .any(|field| determinants.contains(field))
        {
            panic!("ValueError: Non-trivial value FDs forbid self-dependencies.");
        }
        let schema_names = _schema_names(&self.scope);
        if self
            .determinants
            .iter()
            .chain(&self.dependents)
            .any(|field| {
                schema_names.get(field.field_position as usize) != Some(&field.name.as_str())
            })
        {
            panic!("ValueError: Value-FD fields must belong to the exact row output.");
        }
    }
}

/// py: `_project/project_value_fds.py:143`
#[derive(Clone)]
pub struct ProjectValueFDFact {
    pub identity: Arc<ProjectValueFDIdentity>,
    pub premise: Arc<ProjectCandidateKeyFact>,
    pub origin: ProjectConstraintEvidenceOrigin,
    pub trust: ProjectConstraintEvidenceTrust,
    pub enforcement: ProjectConstraintEnforcementPosture,
}
py_eq!(ProjectValueFDFact; hash; identity, origin, trust, enforcement);
impl ProjectValueFDFact {
    /// py: line 157
    pub fn __post_init__(&self) {
        if !Arc::ptr_eq(&self.premise.identity, &self.identity.premise) {
            panic!("ValueError: Value-FD fact requires its exact candidate-key premise.");
        }
        if self.origin != ProjectConstraintEvidenceOrigin::DerivedTheorem
            || self.trust != ProjectConstraintEvidenceTrust::Trusted
            || self.enforcement != ProjectConstraintEnforcementPosture::ModelContract
        {
            panic!("ValueError: Slice 5 constructs trusted model-derived FDs only.");
        }
    }
}

/// py: `_project/project_value_fds.py:172`
pub fn _field_mask(
    universe: &ProjectValueFDFieldUniverse,
    fields: &[Arc<ProjectModuleRowFieldIdentity>],
) -> Mask {
    let mut mask = Mask::default();
    for field in fields {
        let position = field.field_position as usize;
        if universe.fields.get(position) != Some(field) {
            panic!("ValueError: Value-FD field is outside the exact universe.");
        }
        mask.set(position);
    }
    mask
}

/// py: `_project/project_value_fds.py:184`
#[derive(Clone)]
pub struct ProjectCompiledValueFDRule {
    pub fact: Arc<ProjectValueFDFact>,
    pub lhs_mask: Mask,
    pub rhs_mask: Mask,
}
py_eq!(ProjectCompiledValueFDRule; hash; lhs_mask, rhs_mask);
impl ProjectCompiledValueFDRule {
    /// py: line 191
    pub fn __post_init__(&self) {
        if self.lhs_mask.is_zero()
            || self.rhs_mask.is_zero()
            || !self.lhs_mask.and(&self.rhs_mask).is_zero()
        {
            panic!("ValueError: Compiled value-FD masks must be non-trivial and disjoint.");
        }
    }
}

/// py: `_project/project_value_fds.py:206`
pub fn _compiled_rule(
    universe: &ProjectValueFDFieldUniverse,
    fact: &Arc<ProjectValueFDFact>,
) -> Arc<ProjectCompiledValueFDRule> {
    if !Arc::ptr_eq(&fact.identity.scope, &universe.scope) {
        panic!("ValueError: Compiled value FD requires the exact field universe.");
    }
    let rule = ProjectCompiledValueFDRule {
        fact: fact.clone(),
        lhs_mask: _field_mask(universe, &fact.identity.determinants),
        rhs_mask: _field_mask(universe, &fact.identity.dependents),
    };
    rule.__post_init__();
    Arc::new(rule)
}

/// py: `_project/project_value_fds.py:220`
#[derive(Clone)]
pub struct ProjectValueFDIndex {
    pub universe: Arc<ProjectValueFDFieldUniverse>,
    pub facts: Vec<Arc<ProjectValueFDFact>>,
    pub positions: IndexMap<Arc<ProjectModuleRowFieldIdentity>, i64>,
    pub strict_rules: Vec<Arc<ProjectCompiledValueFDRule>>,
    pub lax_rules: Vec<Arc<ProjectCompiledValueFDRule>>,
    pub strict_incidents: Vec<Vec<i64>>,
}
py_eq!(ProjectValueFDIndex; universe, facts, strict_rules, lax_rules, strict_incidents);

/// py: `_project/project_value_fds.py:282`. `ProjectValueFDIndex.__post_init__` re-derives
/// exactly this projection; its only constructor is this function.
pub fn _compile_project_value_fd_index(
    universe: &Arc<ProjectValueFDFieldUniverse>,
    facts: &[Arc<ProjectValueFDFact>],
) -> Arc<ProjectValueFDIndex> {
    let (strict_rules, lax_rules): (Vec<_>, Vec<_>) = facts
        .iter()
        .map(|fact| _compiled_rule(universe, fact))
        .partition(|rule| rule.fact.identity.strength == ProjectRowUniquenessStrength::Strict);
    let strict_incidents = rule_incidents(
        universe.fields.len(),
        strict_rules.iter().map(|rule| &rule.lhs_mask),
    );
    Arc::new(ProjectValueFDIndex {
        universe: universe.clone(),
        facts: facts.to_vec(),
        positions: universe
            .fields
            .iter()
            .enumerate()
            .map(|(position, field)| (field.clone(), position as i64))
            .collect(),
        strict_rules,
        lax_rules,
        strict_incidents,
    })
}

/// py: `_project/project_value_fds.py:321`
#[derive(Clone)]
pub struct ProjectValueFDFieldSet {
    pub universe: Arc<ProjectValueFDFieldUniverse>,
    pub fields: Vec<Arc<ProjectModuleRowFieldIdentity>>,
    pub mask: Mask,
}
py_eq!(ProjectValueFDFieldSet; hash; universe, fields, mask);
impl ProjectValueFDFieldSet {
    /// py: line 329 (`mask` is derived here, `init=False`)
    pub fn new(
        universe: &Arc<ProjectValueFDFieldUniverse>,
        fields: Vec<Arc<ProjectModuleRowFieldIdentity>>,
    ) -> Arc<Self> {
        _require_fields(&fields, &universe.scope.owner, "Value-FD field set", true);
        let mask = _field_mask(universe, &fields);
        if !fields.iter().eq(universe
            .fields
            .iter()
            .filter(|field| mask.has(field.field_position as usize)))
        {
            panic!("ValueError: Value-FD field set must follow exact universe order.");
        }
        Arc::new(Self {
            universe: universe.clone(),
            fields,
            mask,
        })
    }
}

/// py: `_project/project_value_fds.py:349`
#[derive(Clone)]
pub struct ProjectStrictClosureProofStep {
    pub fact: Arc<ProjectValueFDFact>,
    pub derived_fields: Vec<Arc<ProjectModuleRowFieldIdentity>>,
}
py_eq!(ProjectStrictClosureProofStep; hash; derived_fields);
impl ProjectStrictClosureProofStep {
    /// py: line 355
    pub fn __post_init__(&self) {
        if self.fact.identity.strength != ProjectRowUniquenessStrength::Strict {
            panic!("TypeError: STRICT proof step requires one direct STRICT FD.");
        }
        _require_fields(
            &self.derived_fields,
            &self.fact.identity.scope.owner,
            "STRICT proof derived fields",
            false,
        );
        if self
            .derived_fields
            .iter()
            .any(|field| !self.fact.identity.dependents.contains(field))
        {
            panic!("ValueError: STRICT proof step must derive direct dependent fields.");
        }
    }
}

/// py: `_project/project_value_fds.py:371`
#[derive(Clone)]
pub struct ProjectStrictClosureResult {
    pub seed: Arc<ProjectValueFDFieldSet>,
    pub fields: Arc<ProjectValueFDFieldSet>,
    pub witness: Vec<Arc<ProjectStrictClosureProofStep>>,
}
py_eq!(ProjectStrictClosureResult; hash; seed, fields, witness);
impl ProjectStrictClosureResult {
    /// py: line 378
    pub fn __post_init__(&self) {
        if !Arc::ptr_eq(&self.seed.universe, &self.fields.universe)
            || !self.fields.mask.covers(&self.seed.mask)
        {
            panic!("ValueError: STRICT closure must retain its exact seed universe.");
        }
        let universe = &self.seed.universe;
        if self
            .witness
            .iter()
            .any(|step| !Arc::ptr_eq(&step.fact.identity.scope, &universe.scope))
        {
            panic!("ValueError: STRICT closure witness must use exact direct facts.");
        }
        let mut replay_mask = self.seed.mask.clone();
        for step in &self.witness {
            let lhs_mask = _field_mask(universe, &step.fact.identity.determinants);
            if !replay_mask.covers(&lhs_mask) {
                panic!("ValueError: STRICT closure witness requires satisfied premises.");
            }
            let new_mask =
                _field_mask(universe, &step.fact.identity.dependents).and_not(&replay_mask);
            if !step
                .derived_fields
                .iter()
                .eq(new_mask.selected(&universe.fields))
            {
                panic!("ValueError: STRICT closure witness must retain exact new fields.");
            }
            replay_mask = replay_mask.or(&new_mask);
        }
        if replay_mask != self.fields.mask {
            panic!("ValueError: STRICT closure witness must replay the exact fixed point.");
        }
    }
}

/// py: `_project/project_value_fds.py:418`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectValueFDDeterminationStatus {
    /// `PROVEN`
    Proven,
    /// `NOT_PROVEN`
    NotProven,
}
impl ProjectValueFDDeterminationStatus {
    pub const ALL: &'static [Self] = &[Self::Proven, Self::NotProven];
    pub fn value(self) -> &'static str {
        match self {
            Self::Proven => "proven",
            Self::NotProven => "not_proven",
        }
    }
}
impl PartialOrd for ProjectValueFDDeterminationStatus {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectValueFDDeterminationStatus {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_value_fds.py:426`
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct ProjectValueFDDeterminationResult {
    pub seed: Arc<ProjectValueFDFieldSet>,
    pub targets: Arc<ProjectValueFDFieldSet>,
    pub closure: Arc<ProjectStrictClosureResult>,
    pub status: ProjectValueFDDeterminationStatus,
}
impl ProjectValueFDDeterminationResult {
    /// py: line 435
    pub fn __post_init__(&self) {
        if !Arc::ptr_eq(&self.seed.universe, &self.targets.universe)
            || !Arc::ptr_eq(&self.closure.seed, &self.seed)
        {
            panic!("ValueError: Determination query requires one exact field universe.");
        }
        if self.status != _determination_status(&self.targets, &self.closure) {
            panic!("ValueError: Determination status must match the strict fixed point.");
        }
    }
}

fn _determination_status(
    targets: &ProjectValueFDFieldSet,
    closure: &ProjectStrictClosureResult,
) -> ProjectValueFDDeterminationStatus {
    if closure.fields.mask.covers(&targets.mask) {
        ProjectValueFDDeterminationStatus::Proven
    } else {
        ProjectValueFDDeterminationStatus::NotProven
    }
}

/// py: `_project/project_value_fds.py:455`
#[derive(Clone, PartialEq, Eq)]
pub struct ProjectValueFDBasis {
    pub universe: Arc<ProjectValueFDFieldUniverse>,
    pub facts: Vec<Arc<ProjectValueFDFact>>,
    pub index: Arc<ProjectValueFDIndex>,
}

/// py: `_project/project_value_fds.py:480`
#[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
pub fn _concrete_source_rows(
    row_keys: &ProjectRowKeySet,
) -> Result<
    Vec<(
        Arc<ProjectDeclarationOccurrenceIdentity>,
        Arc<ProjectModuleRelationSemanticFacts>,
        Vec<Arc<ProjectModuleRowFieldIdentity>>,
    )>,
    pyvalue::PyError,
> {
    let semantic_result = &row_keys.semantic_result;
    let (Some(catalogs), Some(semantic_facts), Some(attribution)) = (
        &semantic_result.module_catalogs,
        &semantic_result.module_semantic_facts,
        &semantic_result.module_attribution_facts,
    ) else {
        return Err(value_error(
            "Value FDs require exact existing Project sidecars.",
        ));
    };
    let mut rows = Vec::new();
    for catalog in &catalogs.catalogs {
        for occurrence in &catalog.occurrences {
            if !matches!(
                occurrence.definition,
                OccDef::Definition(Definition::SourceDef(_))
            ) {
                continue;
            }
            let semantic_bucket = semantic_facts.find_owner(occurrence);
            if semantic_bucket.len() != 1
                || semantic_bucket[0].state.status != ProjectRelationRowSchemaStatus::Concrete
            {
                continue;
            }
            let semantic = semantic_bucket[0].clone();
            let owner = _declaration_identity(occurrence);
            let lineage_bucket = attribution.find_row_lineage(&owner);
            if lineage_bucket.len() != 1 {
                return Err(value_error(
                    "Concrete source requires exact row-field authority.",
                ));
            }
            let lineage = &lineage_bucket[0];
            let fields: Vec<_> = lineage
                .fields
                .iter()
                .map(|item| item.field.clone())
                .collect();
            let schema = semantic
                .state
                .schema
                .as_ref()
                .ok_or_else(|| value_error("A concrete source requires its row schema."))?;
            if lineage.status != ProjectRelationRowSchemaStatus::Concrete
                || !fields
                    .iter()
                    .map(|field| &field.name)
                    .eq(schema.fields.keys())
            {
                return Err(value_error(
                    "Concrete source field authority must be complete.",
                ));
            }
            rows.push((owner, semantic, fields));
        }
    }
    Ok(rows)
}

/// py: `_project/project_value_fds.py:534`
#[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
pub fn _source_scope(
    owner: &Arc<ProjectDeclarationOccurrenceIdentity>,
    semantic: &Arc<ProjectModuleRelationSemanticFacts>,
    candidates: &[&Arc<ProjectCandidateKeyFact>],
) -> Result<Arc<ProjectExactRowOutputConstraintScope>, pyvalue::PyError> {
    if let Some(candidate) = candidates.first() {
        let scope = &candidate
            .supports
            .first()
            .ok_or_else(|| value_error("Candidate key requires supporting UNIQUE evidence."))?
            .scope;
        if scope.owner != *owner || !Arc::ptr_eq(&scope.relation, semantic) {
            return Err(value_error(
                "Candidate key scope must match its exact source output.",
            ));
        }
        return Ok(scope.clone());
    }
    let scope = ProjectExactRowOutputConstraintScope {
        kind: ProjectRelationshipConstraintScopeKind::UnconditionalOnExactRowOutput,
        owner: owner.clone(),
        relation: semantic.clone(),
    };
    scope.__post_init__()?;
    Ok(Arc::new(scope))
}

/// py: `_project/project_value_fds.py:551`
#[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
pub fn _basis_for_source(
    row_keys: &ProjectRowKeySet,
    owner: &Arc<ProjectDeclarationOccurrenceIdentity>,
    semantic: &Arc<ProjectModuleRelationSemanticFacts>,
    fields: Vec<Arc<ProjectModuleRowFieldIdentity>>,
) -> Result<Arc<ProjectValueFDBasis>, pyvalue::PyError> {
    let candidates: Vec<_> = row_keys
        .candidate_keys
        .iter()
        .filter(|candidate| candidate.identity.owner == *owner)
        .collect();
    let universe = ProjectValueFDFieldUniverse {
        scope: _source_scope(owner, semantic, &candidates)?,
        fields,
    };
    universe.__post_init__();
    let universe = Arc::new(universe);
    let mut facts = Vec::new();
    for candidate in candidates {
        let determinant_set: HashSet<_> = candidate.identity.determinants.iter().collect();
        let dependents: Vec<_> = universe
            .fields
            .iter()
            .filter(|field| !determinant_set.contains(field))
            .cloned()
            .collect();
        if dependents.is_empty() {
            continue;
        }
        let identity = ProjectValueFDIdentity {
            scope: universe.scope.clone(),
            determinants: candidate.identity.determinants.clone(),
            dependents,
            strength: candidate.identity.strength,
            premise: candidate.identity.clone(),
        };
        identity.__post_init__();
        let fact = ProjectValueFDFact {
            identity: Arc::new(identity),
            premise: candidate.clone(),
            origin: ProjectConstraintEvidenceOrigin::DerivedTheorem,
            trust: ProjectConstraintEvidenceTrust::Trusted,
            enforcement: ProjectConstraintEnforcementPosture::ModelContract,
        };
        fact.__post_init__();
        facts.push(Arc::new(fact));
    }
    let index = _compile_project_value_fd_index(&universe, &facts);
    Ok(Arc::new(ProjectValueFDBasis {
        universe,
        facts,
        index,
    }))
}

/// py: `_project/project_value_fds.py:596`
#[derive(Clone)]
pub struct ProjectValueFDBasisSet {
    pub row_keys: Arc<ProjectRowKeySet>,
    pub bases: Vec<Arc<ProjectValueFDBasis>>,
}
py_eq!(ProjectValueFDBasisSet; bases);
impl ProjectValueFDBasisSet {
    // py: line 602. `build_project_value_fds` is the only constructor; Python's re-derivation of
    // the same bases from the same row keys is not repeated (a defect if it differs).

    /// py: line 649
    #[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
    pub fn find_owner(
        &self,
        owner: &Arc<ProjectDeclarationOccurrenceIdentity>,
    ) -> Vec<Arc<ProjectValueFDBasis>> {
        self.bases
            .iter()
            .filter(|basis| basis.universe.scope.owner == *owner)
            .cloned()
            .collect()
    }
}

/// py: `_project/project_value_fds.py:660`
#[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
pub fn build_project_value_fds(
    row_keys: &Arc<ProjectRowKeySet>,
) -> Result<Arc<ProjectValueFDBasisSet>, pyvalue::PyError> {
    let bases = _concrete_source_rows(row_keys)?
        .into_iter()
        .map(|(owner, semantic, fields)| _basis_for_source(row_keys, &owner, &semantic, fields))
        .collect::<Result<_, _>>()?;
    Ok(Arc::new(ProjectValueFDBasisSet {
        row_keys: row_keys.clone(),
        bases,
    }))
}

fn _fields_of(
    universe: &ProjectValueFDFieldUniverse,
    mask: &Mask,
) -> Vec<Arc<ProjectModuleRowFieldIdentity>> {
    mask.selected(&universe.fields).cloned().collect()
}

/// py: `_project/project_value_fds.py:674`
pub fn strict_value_fd_closure(
    index: &Arc<ProjectValueFDIndex>,
    seed: &Arc<ProjectValueFDFieldSet>,
) -> Arc<ProjectStrictClosureResult> {
    if !Arc::ptr_eq(&seed.universe, &index.universe) {
        panic!("ValueError: STRICT closure requires one exact field universe.");
    }
    let position_of = |field: &Arc<ProjectModuleRowFieldIdentity>| index.positions[field] as usize;
    let mut closure_mask = seed.mask.clone();
    let mut unsatisfied: Vec<u32> = index
        .strict_rules
        .iter()
        .map(|rule| rule.lhs_mask.count())
        .collect();
    let mut fired = vec![false; index.strict_rules.len()];
    let mut pending: VecDeque<usize> = seed.fields.iter().map(position_of).collect();
    let mut ready: BinaryHeap<Reverse<usize>> = BinaryHeap::new();
    let mut witness = Vec::new();
    while !pending.is_empty() || !ready.is_empty() {
        while let Some(field_position) = pending.pop_front() {
            for rule_position in &index.strict_incidents[field_position] {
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
        let rule = &index.strict_rules[rule_position];
        let new_mask = rule.rhs_mask.and_not(&closure_mask);
        if new_mask.is_zero() {
            continue;
        }
        closure_mask = closure_mask.or(&new_mask);
        let derived_fields = _fields_of(&index.universe, &new_mask);
        pending.extend(derived_fields.iter().map(position_of));
        let step = ProjectStrictClosureProofStep {
            fact: rule.fact.clone(),
            derived_fields,
        };
        step.__post_init__();
        witness.push(Arc::new(step));
    }
    let closure_fields =
        ProjectValueFDFieldSet::new(&index.universe, _fields_of(&index.universe, &closure_mask));
    let result = ProjectStrictClosureResult {
        seed: seed.clone(),
        fields: closure_fields,
        witness,
    };
    result.__post_init__();
    Arc::new(result)
}

/// py: `_project/project_value_fds.py:737`
pub fn strictly_determines(
    index: &Arc<ProjectValueFDIndex>,
    seed: &Arc<ProjectValueFDFieldSet>,
    targets: &Arc<ProjectValueFDFieldSet>,
) -> Arc<ProjectValueFDDeterminationResult> {
    if !Arc::ptr_eq(&seed.universe, &index.universe)
        || !Arc::ptr_eq(&targets.universe, &index.universe)
    {
        panic!("ValueError: Determination query requires one exact field universe.");
    }
    let closure = strict_value_fd_closure(index, seed);
    let result = ProjectValueFDDeterminationResult {
        seed: seed.clone(),
        targets: targets.clone(),
        status: _determination_status(targets, &closure),
        closure,
    };
    result.__post_init__();
    Arc::new(result)
}

#[cfg(test)]
mod tests {
    use super::Mask;

    #[test]
    fn mask_positions_visit_only_set_bits_within_the_universe() {
        let mask = Mask::sum([0, 62, 63, 63, 65, 192, 193]);
        for size in [0, 1, 63, 64, 65, 128, 193, 194, 256] {
            assert!(mask.positions(size).eq((0..size).filter(|&p| mask.has(p))));
        }
    }

    #[test]
    fn mask_union_reuses_storage_once_the_widest_field_fits() {
        let mut growing = Mask::bit(3);
        growing.union_with(&Mask::bit(70));
        assert_eq!(growing, [3, 70].into_iter().collect());

        let mut accumulated = Mask::default();
        accumulated.union_with(&Mask::bit(70));
        let storage = accumulated.0.as_ptr();
        for other in [
            Mask::bit(3),
            Mask::bit(3).or(&Mask::bit(70)),
            Mask::default(),
        ] {
            accumulated.union_with(&other);
            assert_eq!(accumulated.0.as_ptr(), storage);
        }
        assert_eq!(accumulated, [3, 70].into_iter().collect());
    }

    #[test]
    fn mask_matches_python_int_bit_operations() {
        let wide = Mask::bit(3).or(&Mask::bit(70));
        assert!(wide.has(70) && wide.has(3) && !wide.has(64));
        assert_eq!(wide.count(), 2);
        assert_eq!(wide.and_not(&Mask::bit(70)), Mask::bit(3));
        assert!(wide.and(&Mask::bit(5)).is_zero());
        assert!(wide.covers(&Mask::bit(70)) && !Mask::bit(70).covers(&wide));
        assert_eq!(Mask::bit(70).and_not(&Mask::bit(70)), Mask::default());
        assert_eq!(Mask::bit(63).add(&Mask::bit(63)), Mask::bit(64));
        assert_eq!(Mask::sum([63, 3, 63]), Mask::bit(64).or(&Mask::bit(3)));
        assert_eq!([70, 3, 70].into_iter().collect::<Mask>(), wide);
        assert_eq!(
            Mask::bit(2).add(&Mask::bit(5)),
            Mask::bit(2).or(&Mask::bit(5))
        );
    }
}
