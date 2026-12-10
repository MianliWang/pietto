//! Mirror of `pietto.semantic.capability_composition` (`src/pietto/semantic/capability_composition.py`, 438 lines; Pietto 191f0eed).
//!
//! The result carriers are built only by `compose_capability_profiles`, which satisfies their
//! `__post_init__` invariants by construction, so they are plain structs here; each keeps its
//! `__post_init__` for a value built by hand (Python's exact-type checks are the Rust types).
//! `id(x)` and `is` on profiles are `Arc::ptr_eq`; dict and set keys on references and facts
//! compare by value.

use std::collections::HashSet;
use std::sync::Arc;

use indexmap::IndexMap;

use pyvalue::PyError;

use crate::semantic::capability_facts::{CapabilityFact, value_error};
use crate::semantic::capability_profiles::{
    CapabilityProfileBaseOccurrence, CapabilityProfileFactOccurrence, CapabilityProfileKind,
    CapabilityProfileReference, StaticCapabilityProfile,
};

/// py: `semantic/capability_composition.py:21`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CapabilityProfileCompositionBlockerKind {
    InvalidBaseKind,
    InvalidOverlayKind,
    DuplicateProfileReference,
    UnresolvedBase,
    AmbiguousBaseReference,
    Cycle,
    ChainNotRooted,
    TargetFamilyMismatch,
    TargetReleaseMismatch,
    SchemaVersionMismatch,
    ExactDuplicateCapabilityFact,
}
impl CapabilityProfileCompositionBlockerKind {
    pub const ALL: &'static [Self] = &[
        Self::InvalidBaseKind,
        Self::InvalidOverlayKind,
        Self::DuplicateProfileReference,
        Self::UnresolvedBase,
        Self::AmbiguousBaseReference,
        Self::Cycle,
        Self::ChainNotRooted,
        Self::TargetFamilyMismatch,
        Self::TargetReleaseMismatch,
        Self::SchemaVersionMismatch,
        Self::ExactDuplicateCapabilityFact,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::InvalidBaseKind => "invalid_base_kind",
            Self::InvalidOverlayKind => "invalid_overlay_kind",
            Self::DuplicateProfileReference => "duplicate_profile_reference",
            Self::UnresolvedBase => "unresolved_base",
            Self::AmbiguousBaseReference => "ambiguous_base_reference",
            Self::Cycle => "cycle",
            Self::ChainNotRooted => "chain_not_rooted",
            Self::TargetFamilyMismatch => "target_family_mismatch",
            Self::TargetReleaseMismatch => "target_release_mismatch",
            Self::SchemaVersionMismatch => "schema_version_mismatch",
            Self::ExactDuplicateCapabilityFact => "exact_duplicate_capability_fact",
        }
    }
}
impl PartialOrd for CapabilityProfileCompositionBlockerKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for CapabilityProfileCompositionBlockerKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

type Profile = Arc<StaticCapabilityProfile>;
type Reference = Arc<CapabilityProfileReference>;

/// py: `semantic/capability_composition.py:36`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CapabilityProfileCompositionBlocker {
    pub kind: CapabilityProfileCompositionBlockerKind,
    pub profiles: Vec<Profile>,
    pub base_occurrences: Vec<Arc<CapabilityProfileBaseOccurrence>>,
    pub fact_occurrences: Vec<Arc<CapabilityProfileFactOccurrence>>,
    pub reference_chain: Vec<Reference>,
}

impl CapabilityProfileCompositionBlocker {
    /// py: line 43 (the exact-type checks are the Rust types)
    ///
    /// # Errors
    /// Python's `ValueError` for an empty profile tuple or reference chain.
    pub fn __post_init__(&self) -> Result<(), PyError> {
        if self.profiles.is_empty() {
            return Err(value_error(
                "composition blocker requires an exact profile tuple",
            ));
        }
        if self.reference_chain.is_empty() {
            return Err(value_error(
                "composition blocker requires an exact reference chain",
            ));
        }
        Ok(())
    }
}

/// py: `semantic/capability_composition.py:72`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct EffectiveCapabilityProfileFactOccurrence {
    pub profile: Profile,
    pub occurrence: Arc<CapabilityProfileFactOccurrence>,
}
impl EffectiveCapabilityProfileFactOccurrence {
    /// py: line 76
    ///
    /// # Errors
    /// Python's `ValueError` when the occurrence's owner is not the profile's reference.
    pub fn __post_init__(&self) -> Result<(), PyError> {
        if !Arc::ptr_eq(&self.occurrence.owner, &self.profile.profile) {
            return Err(value_error(
                "effective occurrence requires exact owner authority",
            ));
        }
        Ok(())
    }

    pub fn fact(&self) -> Arc<CapabilityFact> {
        self.occurrence.fact.clone()
    }
}

/// py: `semantic/capability_composition.py:90`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CapabilityProfileCompositionSuccess {
    pub base: Profile,
    pub overlays: Vec<Profile>,
    pub dependency_order: Vec<Profile>,
    pub effective_occurrences: Vec<Arc<EffectiveCapabilityProfileFactOccurrence>>,
}
impl CapabilityProfileCompositionSuccess {
    /// py: line 96 (the exact-type checks are the Rust types)
    ///
    /// # Errors
    /// Python's `ValueError` for a non-BASE base, a non-OVERLAY overlay, a dependency order
    /// that is not exactly the selected profiles (base first), or effective occurrences that
    /// are not every ordered profile's occurrences in order.
    pub fn __post_init__(&self) -> Result<(), PyError> {
        if self.base.kind != CapabilityProfileKind::Base {
            return Err(value_error(
                "successful composition requires a BASE profile",
            ));
        }
        if self
            .overlays
            .iter()
            .any(|profile| profile.kind != CapabilityProfileKind::Overlay)
        {
            return Err(value_error(
                "successful composition requires OVERLAY profiles",
            ));
        }
        let selected: HashSet<*const StaticCapabilityProfile> = std::iter::once(&self.base)
            .chain(&self.overlays)
            .map(Arc::as_ptr)
            .collect();
        let ordered: HashSet<*const StaticCapabilityProfile> =
            self.dependency_order.iter().map(Arc::as_ptr).collect();
        if self
            .dependency_order
            .first()
            .is_none_or(|first| !Arc::ptr_eq(first, &self.base))
            || self.dependency_order.len() != self.overlays.len() + 1
            || selected.len() != self.overlays.len() + 1
            || ordered != selected
        {
            return Err(value_error(
                "successful composition requires exact selected authority",
            ));
        }
        let expected = self.dependency_order.iter().flat_map(|profile| {
            profile
                .capability_occurrences
                .iter()
                .map(move |occurrence| (Arc::as_ptr(profile), Arc::as_ptr(occurrence)))
        });
        let actual = self
            .effective_occurrences
            .iter()
            .map(|item| (Arc::as_ptr(&item.profile), Arc::as_ptr(&item.occurrence)));
        if !expected.eq(actual) {
            return Err(value_error(
                "successful composition requires canonical fact authority",
            ));
        }
        Ok(())
    }

    pub fn facts(&self) -> Vec<Arc<CapabilityFact>> {
        self.effective_occurrences
            .iter()
            .map(|item| item.fact())
            .collect()
    }
}

/// py: `semantic/capability_composition.py:150`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CapabilityProfileCompositionBlocked {
    pub base: Profile,
    pub overlays: Vec<Profile>,
    pub blockers: Vec<Arc<CapabilityProfileCompositionBlocker>>,
}

impl CapabilityProfileCompositionBlocked {
    /// py: line 155 (the exact-type checks are the Rust types)
    ///
    /// # Errors
    /// Python's `ValueError` without blocker evidence.
    pub fn __post_init__(&self) -> Result<(), PyError> {
        if self.blockers.is_empty() {
            return Err(value_error(
                "blocked composition requires exact blocker evidence",
            ));
        }
        Ok(())
    }
}

/// py: `type CapabilityProfileCompositionResult = Success | Blocked`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum CapabilityProfileCompositionResult {
    CapabilityProfileCompositionSuccess(Arc<CapabilityProfileCompositionSuccess>),
    CapabilityProfileCompositionBlocked(Arc<CapabilityProfileCompositionBlocked>),
}

/// py: `semantic/capability_composition.py:194`
fn _append_blocker(
    blockers: &mut Vec<Arc<CapabilityProfileCompositionBlocker>>,
    kind: CapabilityProfileCompositionBlockerKind,
    profiles: Vec<Profile>,
    base_occurrences: Vec<Arc<CapabilityProfileBaseOccurrence>>,
    fact_occurrences: Vec<Arc<CapabilityProfileFactOccurrence>>,
    reference_chain: Vec<Reference>,
) {
    blockers.push(Arc::new(CapabilityProfileCompositionBlocker {
        kind,
        profiles,
        base_occurrences,
        fact_occurrences,
        reference_chain,
    }));
}

/// py: `semantic/capability_composition.py:214`: compose one exact base and ordered additive
/// overlays without inference.
pub fn compose_capability_profiles(
    base: &Profile,
    overlays: &[Profile],
) -> CapabilityProfileCompositionResult {
    use CapabilityProfileCompositionBlockerKind as B;
    let selected: Vec<&Profile> = std::iter::once(base).chain(overlays).collect();
    let mut blockers = Vec::new();

    let mut profiles_by_reference: IndexMap<&CapabilityProfileReference, Vec<&Profile>> =
        IndexMap::new();
    for profile in &selected {
        profiles_by_reference
            .entry(&profile.profile)
            .or_default()
            .push(profile);
    }
    let duplicate_references: HashSet<&CapabilityProfileReference> = profiles_by_reference
        .iter()
        .filter(|(_, profiles)| profiles.len() > 1)
        .map(|(reference, _)| *reference)
        .collect();
    let all = |reference: &CapabilityProfileReference| -> Vec<Profile> {
        profiles_by_reference[reference]
            .iter()
            .map(|profile| (*profile).clone())
            .collect()
    };
    let mut emitted_duplicate_references: HashSet<&CapabilityProfileReference> = HashSet::new();
    if base.kind != CapabilityProfileKind::Base {
        _append_blocker(
            &mut blockers,
            B::InvalidBaseKind,
            vec![base.clone()],
            vec![],
            vec![],
            vec![base.profile.clone()],
        );
    }
    if duplicate_references.contains(&*base.profile) {
        emitted_duplicate_references.insert(&base.profile);
        _append_blocker(
            &mut blockers,
            B::DuplicateProfileReference,
            all(&base.profile),
            vec![],
            vec![],
            vec![base.profile.clone()],
        );
    }

    let unique_profiles: IndexMap<&CapabilityProfileReference, &Profile> = profiles_by_reference
        .iter()
        .filter(|(_, profiles)| profiles.len() == 1)
        .map(|(reference, profiles)| (*reference, profiles[0]))
        .collect();
    let mut parent_by_reference: IndexMap<&CapabilityProfileReference, &Reference> =
        IndexMap::new();
    let mut edge_by_reference: IndexMap<
        &CapabilityProfileReference,
        &Arc<CapabilityProfileBaseOccurrence>,
    > = IndexMap::new();
    for profile in overlays {
        if profile.kind != CapabilityProfileKind::Overlay {
            _append_blocker(
                &mut blockers,
                B::InvalidOverlayKind,
                vec![profile.clone()],
                vec![],
                vec![],
                vec![profile.profile.clone()],
            );
        }
        if duplicate_references.contains(&*profile.profile)
            && !emitted_duplicate_references.contains(&*profile.profile)
        {
            emitted_duplicate_references.insert(&profile.profile);
            _append_blocker(
                &mut blockers,
                B::DuplicateProfileReference,
                all(&profile.profile),
                vec![],
                vec![],
                vec![profile.profile.clone()],
            );
        }
        let pair = || vec![base.clone(), profile.clone()];
        let chain = || vec![base.profile.clone(), profile.profile.clone()];
        if profile.schema_version != base.schema_version {
            _append_blocker(
                &mut blockers,
                B::SchemaVersionMismatch,
                pair(),
                vec![],
                vec![],
                chain(),
            );
        }
        if profile.kind != CapabilityProfileKind::Overlay {
            continue;
        }
        if profile.target.family != base.target.family {
            _append_blocker(
                &mut blockers,
                B::TargetFamilyMismatch,
                pair(),
                vec![],
                vec![],
                chain(),
            );
        }
        if profile.target.release != base.target.release {
            _append_blocker(
                &mut blockers,
                B::TargetReleaseMismatch,
                pair(),
                vec![],
                vec![],
                chain(),
            );
        }
        let occurrence = &profile.base_occurrences[0];
        let matches = profiles_by_reference
            .get(&*occurrence.base)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        let chain = vec![profile.profile.clone(), occurrence.base.clone()];
        if matches.is_empty() {
            _append_blocker(
                &mut blockers,
                B::UnresolvedBase,
                vec![profile.clone()],
                vec![occurrence.clone()],
                vec![],
                chain,
            );
        } else if matches.len() > 1 {
            let profiles = std::iter::once(profile.clone())
                .chain(matches.iter().map(|m| (*m).clone()))
                .collect();
            _append_blocker(
                &mut blockers,
                B::AmbiguousBaseReference,
                profiles,
                vec![occurrence.clone()],
                vec![],
                chain,
            );
        } else if !duplicate_references.contains(&*profile.profile) {
            parent_by_reference.insert(&profile.profile, &matches[0].profile);
            edge_by_reference.insert(&profile.profile, occurrence);
        }
    }

    let mut processed: HashSet<&CapabilityProfileReference> = HashSet::new();
    let mut unrooted_terminals: HashSet<&CapabilityProfileReference> = HashSet::new();
    for profile in overlays {
        let start: &CapabilityProfileReference = &profile.profile;
        if processed.contains(start) || !parent_by_reference.contains_key(start) {
            continue;
        }
        let mut path: Vec<&CapabilityProfileReference> = Vec::new();
        let mut positions: IndexMap<&CapabilityProfileReference, usize> = IndexMap::new();
        let mut current: &CapabilityProfileReference = start;
        // The chain's references as the Python objects it reports: each one is the selected
        // profile's own `profile` reference, except the last hop's base reference.
        let mut path_refs: Vec<Reference> = Vec::new();
        let mut current_ref: Reference = profile.profile.clone();
        loop {
            if *current == *base.profile {
                processed.extend(path.iter().copied());
                break;
            }
            if let Some(&cycle_start) = positions.get(current) {
                let cycle_nodes = &path[cycle_start..];
                let mut reference_chain: Vec<Reference> = path_refs[cycle_start..].to_vec();
                reference_chain.push(current_ref.clone());
                _append_blocker(
                    &mut blockers,
                    B::Cycle,
                    cycle_nodes
                        .iter()
                        .map(|reference| unique_profiles[reference].clone())
                        .collect(),
                    cycle_nodes
                        .iter()
                        .map(|reference| edge_by_reference[reference].clone())
                        .collect(),
                    vec![],
                    reference_chain,
                );
                processed.extend(path.iter().copied());
                break;
            }
            if processed.contains(current) {
                processed.extend(path.iter().copied());
                break;
            }
            positions.insert(current, path.len());
            path.push(current);
            path_refs.push(current_ref.clone());
            let Some(&parent) = parent_by_reference.get(current) else {
                let terminal = unique_profiles.get(current);
                if terminal.is_some_and(|terminal| terminal.kind == CapabilityProfileKind::Base)
                    && !unrooted_terminals.contains(current)
                {
                    unrooted_terminals.insert(current);
                    _append_blocker(
                        &mut blockers,
                        B::ChainNotRooted,
                        path.iter()
                            .map(|reference| unique_profiles[reference].clone())
                            .collect(),
                        path.iter()
                            .filter_map(|reference| {
                                edge_by_reference.get(reference).map(|e| (*e).clone())
                            })
                            .collect(),
                        vec![],
                        path_refs.clone(),
                    );
                }
                processed.extend(path.iter().copied());
                break;
            };
            current = parent.as_ref();
            current_ref = parent.clone();
        }
    }

    let mut fact_sources: IndexMap<
        &CapabilityFact,
        Vec<(&Profile, &Arc<CapabilityProfileFactOccurrence>)>,
    > = IndexMap::new();
    for profile in &selected {
        for occurrence in &profile.capability_occurrences {
            fact_sources
                .entry(&occurrence.fact)
                .or_default()
                .push((profile, occurrence));
        }
    }
    for sources in fact_sources.values() {
        if sources.len() > 1 {
            _append_blocker(
                &mut blockers,
                B::ExactDuplicateCapabilityFact,
                sources
                    .iter()
                    .map(|(profile, _)| (*profile).clone())
                    .collect(),
                vec![],
                sources
                    .iter()
                    .map(|(_, occurrence)| (*occurrence).clone())
                    .collect(),
                sources
                    .iter()
                    .map(|(profile, _)| profile.profile.clone())
                    .collect(),
            );
        }
    }

    if !blockers.is_empty() {
        return CapabilityProfileCompositionResult::CapabilityProfileCompositionBlocked(Arc::new(
            CapabilityProfileCompositionBlocked {
                base: base.clone(),
                overlays: overlays.to_vec(),
                blockers,
            },
        ));
    }

    let mut dependency_order: Vec<Profile> = vec![base.clone()];
    let mut remaining: Vec<&Profile> = overlays.iter().collect();
    // ponytail: stable O(n²) selection; use an indexed queue if profile counts grow.
    while !remaining.is_empty() {
        let position = remaining.iter().position(|profile| {
            let parent = unique_profiles[parent_by_reference[&*profile.profile].as_ref()];
            dependency_order
                .iter()
                .any(|ordered| Arc::ptr_eq(ordered, parent))
        });
        let Some(position) = position else {
            unreachable!("validated profile graph must have a dependency order");
        };
        dependency_order.push(remaining.remove(position).clone());
    }
    let effective_occurrences = dependency_order
        .iter()
        .flat_map(|profile| {
            profile
                .capability_occurrences
                .iter()
                .map(move |occurrence| {
                    Arc::new(EffectiveCapabilityProfileFactOccurrence {
                        profile: profile.clone(),
                        occurrence: occurrence.clone(),
                    })
                })
        })
        .collect();
    CapabilityProfileCompositionResult::CapabilityProfileCompositionSuccess(Arc::new(
        CapabilityProfileCompositionSuccess {
            base: base.clone(),
            overlays: overlays.to_vec(),
            dependency_order,
            effective_occurrences,
        },
    ))
}
