//! Mirror of `pietto._project.capability_availability` (`src/pietto/_project/capability_availability.py`, 370 lines; Pietto 191f0eed).
//!
//! Private declared profile availability and package requirement ownership. The constructors
//! return the `ValueError` text of `__post_init__`; the `type(x) is not C` checks are the Rust
//! types. `x is y` on profiles, project roots and occurrences is `Arc::ptr_eq` (the compiler
//! authority is a singleton). The bucket, blocker, ready and blocked records have one
//! constructor, [`build_declared_capability_profile_availability`], whose grouping proves their
//! `__post_init__` invariants; their `__post_init__` checks a forged record (L5, INDEX Q3).

use std::sync::Arc;

use indexmap::IndexMap;
use pietto_package::_project::package_load_plan::LoadedPackage;
use pietto_project_core::_project::model::ProjectRoot;
use pietto_semantic::semantic::capability_profiles::{
    CapabilityProfileReference, CapabilityRequirementCollection, StaticCapabilityProfile,
};
use pyvalue::{PyError, PyErrorKind};

pub(crate) fn value_error(message: impl Into<String>) -> PyError {
    PyError {
        kind: PyErrorKind::ValueError,
        message: message.into(),
    }
}

/// py: `_project/capability_availability.py:20`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CompilerCapabilityProfileAvailabilityAuthority {
    /// `COMPILER`
    Compiler,
}
impl CompilerCapabilityProfileAvailabilityAuthority {
    pub const ALL: &'static [Self] = &[Self::Compiler];
    #[must_use]
    pub fn value(self) -> &'static str {
        match self {
            Self::Compiler => "compiler",
        }
    }
}
impl PartialOrd for CompilerCapabilityProfileAvailabilityAuthority {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for CompilerCapabilityProfileAvailabilityAuthority {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/capability_availability.py:24`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum CapabilityProfileAvailabilityOwner {
    CompilerCapabilityProfileAvailabilityAuthority(CompilerCapabilityProfileAvailabilityAuthority),
    ProjectRoot(Arc<ProjectRoot>),
}
impl CapabilityProfileAvailabilityOwner {
    /// Python's `id(owner)`: `None` for the compiler singleton.
    fn identity(&self) -> Option<*const ProjectRoot> {
        match self {
            Self::CompilerCapabilityProfileAvailabilityAuthority(_) => None,
            Self::ProjectRoot(project) => Some(Arc::as_ptr(project)),
        }
    }
}

/// py: `_project/capability_availability.py:30`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CapabilityProfileAvailabilityOccurrence {
    pub owner: CapabilityProfileAvailabilityOwner,
    pub position: i64,
    pub profile: Arc<StaticCapabilityProfile>,
}
impl CapabilityProfileAvailabilityOccurrence {
    /// py: line 35
    pub fn new(
        owner: CapabilityProfileAvailabilityOwner,
        position: i64,
        profile: Arc<StaticCapabilityProfile>,
    ) -> Result<Self, PyError> {
        if position < 0 {
            return Err(value_error(
                "profile availability requires a non-negative position",
            ));
        }
        Ok(Self {
            owner,
            position,
            profile,
        })
    }
    /// py: line 47
    #[must_use]
    pub fn reference(&self) -> &Arc<CapabilityProfileReference> {
        &self.profile.profile
    }
}

/// py: `_project/capability_availability.py:51`
pub fn _validate_occurrences(
    occurrences: &[Arc<CapabilityProfileAvailabilityOccurrence>],
    label: &str,
) -> Result<(), PyError> {
    if occurrences
        .iter()
        .enumerate()
        .any(|(position, occurrence)| occurrence.position != position as i64)
    {
        return Err(value_error(format!(
            "{label} positions must be dense and declaration ordered"
        )));
    }
    Ok(())
}

/// py: `_project/capability_availability.py:64`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CompilerCapabilityProfileAvailabilityLedger {
    pub occurrences: Vec<Arc<CapabilityProfileAvailabilityOccurrence>>,
}
impl CompilerCapabilityProfileAvailabilityLedger {
    /// py: line 67
    pub fn new(
        occurrences: Vec<Arc<CapabilityProfileAvailabilityOccurrence>>,
    ) -> Result<Self, PyError> {
        _validate_occurrences(&occurrences, "compiler availability")?;
        if occurrences
            .iter()
            .any(|occurrence| occurrence.owner.identity().is_some())
        {
            return Err(value_error(
                "compiler availability requires compiler owner authority",
            ));
        }
        Ok(Self { occurrences })
    }
}

/// py: `_project/capability_availability.py:78`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectCapabilityProfileAvailabilityLedger {
    pub project: Arc<ProjectRoot>,
    pub occurrences: Vec<Arc<CapabilityProfileAvailabilityOccurrence>>,
}
impl ProjectCapabilityProfileAvailabilityLedger {
    /// py: line 82
    pub fn new(
        project: Arc<ProjectRoot>,
        occurrences: Vec<Arc<CapabilityProfileAvailabilityOccurrence>>,
    ) -> Result<Self, PyError> {
        _validate_occurrences(&occurrences, "project availability")?;
        if occurrences
            .iter()
            .any(|occurrence| occurrence.owner.identity() != Some(Arc::as_ptr(&project)))
        {
            return Err(value_error(
                "project availability requires exact project authority",
            ));
        }
        Ok(Self {
            project,
            occurrences,
        })
    }
}

/// py: `_project/capability_availability.py:90`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DeclaredCapabilityProfileAvailabilityBlockerKind {
    /// `EXACT_DUPLICATE_AVAILABILITY_DECLARATION`
    ExactDuplicateAvailabilityDeclaration,
    /// `AMBIGUOUS_PROFILE_REFERENCE`
    AmbiguousProfileReference,
}
impl DeclaredCapabilityProfileAvailabilityBlockerKind {
    pub const ALL: &'static [Self] = &[
        Self::ExactDuplicateAvailabilityDeclaration,
        Self::AmbiguousProfileReference,
    ];
    #[must_use]
    pub fn value(self) -> &'static str {
        match self {
            Self::ExactDuplicateAvailabilityDeclaration => {
                "exact_duplicate_availability_declaration"
            }
            Self::AmbiguousProfileReference => "ambiguous_profile_reference",
        }
    }
}
impl PartialOrd for DeclaredCapabilityProfileAvailabilityBlockerKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for DeclaredCapabilityProfileAvailabilityBlockerKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/capability_availability.py:98`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DeclaredCapabilityProfileAvailabilityBlocker {
    pub kind: DeclaredCapabilityProfileAvailabilityBlockerKind,
    pub occurrences: Vec<Arc<CapabilityProfileAvailabilityOccurrence>>,
}
impl DeclaredCapabilityProfileAvailabilityBlocker {
    /// py: line 102 (the exact-type checks are the Rust types)
    pub fn __post_init__(&self) -> Result<(), PyError> {
        let occurrences = &self.occurrences;
        if occurrences.len() < 2 {
            return Err(value_error(
                "availability blocker requires multiple occurrences",
            ));
        }
        let reference = occurrences[0].reference();
        if occurrences[1..]
            .iter()
            .any(|occurrence| occurrence.reference() != reference)
        {
            return Err(value_error(
                "availability blocker requires one exact reference",
            ));
        }
        if self.kind
            == DeclaredCapabilityProfileAvailabilityBlockerKind::ExactDuplicateAvailabilityDeclaration
        {
            let first = &occurrences[0];
            if occurrences[1..].iter().any(|occurrence| {
                occurrence.owner.identity() != first.owner.identity()
                    || !Arc::ptr_eq(&occurrence.profile, &first.profile)
            }) {
                return Err(value_error(
                    "duplicate availability blocker requires one exact authority",
                ));
            }
        } else if occurrences
            .iter()
            .all(|occurrence| Arc::ptr_eq(&occurrence.profile, &occurrences[0].profile))
        {
            return Err(value_error(
                "ambiguous availability blocker requires distinct profile authorities",
            ));
        }
        Ok(())
    }

    /// py: line 131
    #[must_use]
    pub fn reference(&self) -> &Arc<CapabilityProfileReference> {
        self.occurrences[0].reference()
    }
}

/// py: `_project/capability_availability.py:148`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DeclaredCapabilityProfileReferenceBucket {
    pub reference: Arc<CapabilityProfileReference>,
    pub profile: Arc<StaticCapabilityProfile>,
    pub occurrences: Vec<Arc<CapabilityProfileAvailabilityOccurrence>>,
}
impl DeclaredCapabilityProfileReferenceBucket {
    /// py: line 153 (the exact-type checks are the Rust types)
    pub fn __post_init__(&self) -> Result<(), PyError> {
        if self.occurrences.is_empty()
            || self.occurrences.iter().any(|occurrence| {
                !Arc::ptr_eq(&occurrence.profile, &self.profile)
                    || **occurrence.reference() != *self.reference
            })
        {
            return Err(value_error(
                "availability bucket requires one exact profile authority",
            ));
        }
        Ok(())
    }
}

/// py: `_project/capability_availability.py:255`: the declared occurrences, checked by identity.
pub fn _validate_availability_authority(
    compiler: &CompilerCapabilityProfileAvailabilityLedger,
    project: Option<&Arc<ProjectCapabilityProfileAvailabilityLedger>>,
    occurrences: &[Arc<CapabilityProfileAvailabilityOccurrence>],
) -> Result<Vec<Arc<CapabilityProfileAvailabilityOccurrence>>, PyError> {
    let expected: Vec<_> = compiler
        .occurrences
        .iter()
        .chain(project.into_iter().flat_map(|project| &project.occurrences))
        .cloned()
        .collect();
    if occurrences.len() != expected.len()
        || occurrences
            .iter()
            .zip(&expected)
            .any(|(left, right)| !Arc::ptr_eq(left, right))
    {
        return Err(value_error(
            "availability result requires exact declaration ledgers",
        ));
    }
    Ok(expected)
}

/// py: `_project/capability_availability.py:171`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DeclaredCapabilityProfileAvailabilityReady {
    pub compiler: Arc<CompilerCapabilityProfileAvailabilityLedger>,
    pub project: Option<Arc<ProjectCapabilityProfileAvailabilityLedger>>,
    pub occurrences: Vec<Arc<CapabilityProfileAvailabilityOccurrence>>,
    pub reference_buckets: Vec<Arc<DeclaredCapabilityProfileReferenceBucket>>,
}
impl DeclaredCapabilityProfileAvailabilityReady {
    /// py: line 177 (the exact-type checks are the Rust types)
    pub fn __post_init__(&self) -> Result<(), PyError> {
        let expected = _validate_availability_authority(
            &self.compiler,
            self.project.as_ref(),
            &self.occurrences,
        )?;
        let mut expected_groups: IndexMap<&CapabilityProfileReference, Vec<&Arc<_>>> =
            IndexMap::new();
        for occurrence in &expected {
            expected_groups
                .entry(&**occurrence.reference())
                .or_default()
                .push(occurrence);
        }
        let authority = || value_error("ready availability requires exact declaration authority");
        if self.reference_buckets.len() != expected_groups.len()
            || self
                .reference_buckets
                .iter()
                .zip(expected_groups.keys())
                .any(|(bucket, reference)| *bucket.reference != **reference)
        {
            return Err(authority());
        }
        for (bucket, group) in self.reference_buckets.iter().zip(expected_groups.values()) {
            if bucket.occurrences.len() != group.len()
                || bucket
                    .occurrences
                    .iter()
                    .zip(group)
                    .any(|(actual, authority)| !Arc::ptr_eq(actual, authority))
            {
                return Err(authority());
            }
        }
        Ok(())
    }

    /// py: line 211
    #[must_use]
    pub fn profiles(&self) -> Vec<Arc<StaticCapabilityProfile>> {
        self.reference_buckets
            .iter()
            .map(|bucket| Arc::clone(&bucket.profile))
            .collect()
    }
}

/// py: `_project/capability_availability.py:216`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DeclaredCapabilityProfileAvailabilityBlocked {
    pub compiler: Arc<CompilerCapabilityProfileAvailabilityLedger>,
    pub project: Option<Arc<ProjectCapabilityProfileAvailabilityLedger>>,
    pub occurrences: Vec<Arc<CapabilityProfileAvailabilityOccurrence>>,
    pub blockers: Vec<Arc<DeclaredCapabilityProfileAvailabilityBlocker>>,
}
impl DeclaredCapabilityProfileAvailabilityBlocked {
    /// py: line 222 (the exact-type checks are the Rust types)
    pub fn __post_init__(&self) -> Result<(), PyError> {
        let expected = _validate_availability_authority(
            &self.compiler,
            self.project.as_ref(),
            &self.occurrences,
        )?;
        if self.blockers.is_empty() {
            return Err(value_error(
                "blocked availability requires exact blocker evidence",
            ));
        }
        if self.blockers.iter().any(|blocker| {
            blocker
                .occurrences
                .iter()
                .any(|occurrence| !expected.iter().any(|known| Arc::ptr_eq(known, occurrence)))
        }) {
            return Err(value_error(
                "blocked availability requires declared blocker authority",
            ));
        }
        Ok(())
    }
}

/// py: `_project/capability_availability.py:248`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum DeclaredCapabilityProfileAvailabilityResult {
    DeclaredCapabilityProfileAvailabilityReady(Arc<DeclaredCapabilityProfileAvailabilityReady>),
    DeclaredCapabilityProfileAvailabilityBlocked(Arc<DeclaredCapabilityProfileAvailabilityBlocked>),
}

/// py: `_project/capability_availability.py:275`
#[must_use]
pub fn build_declared_capability_profile_availability(
    compiler: &Arc<CompilerCapabilityProfileAvailabilityLedger>,
    project: Option<&Arc<ProjectCapabilityProfileAvailabilityLedger>>,
) -> DeclaredCapabilityProfileAvailabilityResult {
    type Occurrence = Arc<CapabilityProfileAvailabilityOccurrence>;
    let occurrences: Vec<Occurrence> = compiler
        .occurrences
        .iter()
        .chain(project.into_iter().flat_map(|project| &project.occurrences))
        .cloned()
        .collect();
    let mut duplicate_groups: IndexMap<_, Vec<(usize, &Occurrence)>> = IndexMap::new();
    let mut reference_groups: IndexMap<&CapabilityProfileReference, Vec<(usize, &Occurrence)>> =
        IndexMap::new();
    for (position, occurrence) in occurrences.iter().enumerate() {
        duplicate_groups
            .entry((
                occurrence.owner.identity(),
                Arc::as_ptr(&occurrence.profile),
            ))
            .or_default()
            .push((position, occurrence));
        reference_groups
            .entry(occurrence.reference())
            .or_default()
            .push((position, occurrence));
    }
    let group_occurrences =
        |group: &[(usize, &Occurrence)]| group.iter().map(|(_, o)| Arc::clone(o)).collect();

    let mut blocker_records = Vec::new();
    for group in duplicate_groups.values().filter(|group| group.len() > 1) {
        blocker_records.push((
            group[0].0,
            0,
            DeclaredCapabilityProfileAvailabilityBlockerKind::ExactDuplicateAvailabilityDeclaration,
            group_occurrences(group),
        ));
    }
    for group in reference_groups.values() {
        let first = &group[0].1.profile;
        if group.iter().any(|(_, o)| !Arc::ptr_eq(&o.profile, first)) {
            blocker_records.push((
                group[0].0,
                1,
                DeclaredCapabilityProfileAvailabilityBlockerKind::AmbiguousProfileReference,
                group_occurrences(group),
            ));
        }
    }
    if !blocker_records.is_empty() {
        blocker_records.sort_by_key(|record| (record.0, record.1));
        return DeclaredCapabilityProfileAvailabilityResult::DeclaredCapabilityProfileAvailabilityBlocked(
            Arc::new(DeclaredCapabilityProfileAvailabilityBlocked {
                compiler: Arc::clone(compiler),
                project: project.cloned(),
                occurrences,
                blockers: blocker_records
                    .into_iter()
                    .map(|(_, _, kind, occurrences)| {
                        Arc::new(DeclaredCapabilityProfileAvailabilityBlocker { kind, occurrences })
                    })
                    .collect(),
            }),
        );
    }

    let reference_buckets = reference_groups
        .values()
        .map(|group| {
            let first = group[0].1;
            Arc::new(DeclaredCapabilityProfileReferenceBucket {
                reference: Arc::clone(first.reference()),
                profile: Arc::clone(&first.profile),
                occurrences: group_occurrences(group),
            })
        })
        .collect();
    DeclaredCapabilityProfileAvailabilityResult::DeclaredCapabilityProfileAvailabilityReady(
        Arc::new(DeclaredCapabilityProfileAvailabilityReady {
            compiler: Arc::clone(compiler),
            project: project.cloned(),
            occurrences,
            reference_buckets,
        }),
    )
}

/// py: `_project/capability_availability.py:360`: its `__post_init__` checks only exact types.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PackageCapabilityRequirementBinding {
    pub package: LoadedPackage,
    pub requirements: Arc<CapabilityRequirementCollection>,
}
