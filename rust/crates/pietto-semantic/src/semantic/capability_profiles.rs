//! Mirror of `pietto.semantic.capability_profiles` (`src/pietto/semantic/capability_profiles.py`, 256 lines; Pietto 191f0eed).
//!
//! The constructors return the `ValueError` text of `__post_init__`; the `type(x) is not C`
//! checks are the Rust types. `x is y` on the owner references is `Arc::ptr_eq`.

use std::sync::Arc;

use indexmap::IndexMap;
use pyvalue::PyError;

use crate::semantic::capability_facts::{
    _require_nonblank_text, _require_optional_nonblank_text, CapabilityFact, CapabilityKey,
    value_error,
};

/// py: `semantic/capability_profiles.py:17`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum CapabilityProfileSchemaVersion {
    /// `PROFILE_V1`
    ProfileV1,
}
impl CapabilityProfileSchemaVersion {
    pub const ALL: &'static [Self] = &[Self::ProfileV1];
    pub fn value(self) -> &'static str {
        "pietto.capability-profile.v1"
    }
}

/// py: `semantic/capability_profiles.py:21`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CapabilityProfileKind {
    /// `BASE`
    Base,
    /// `OVERLAY`
    Overlay,
}
impl CapabilityProfileKind {
    pub const ALL: &'static [Self] = &[Self::Base, Self::Overlay];
    pub fn value(self) -> &'static str {
        match self {
            Self::Base => "base",
            Self::Overlay => "overlay",
        }
    }
    /// The member name (`self.kind.name`).
    pub fn name(self) -> &'static str {
        match self {
            Self::Base => "BASE",
            Self::Overlay => "OVERLAY",
        }
    }
}
impl PartialOrd for CapabilityProfileKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for CapabilityProfileKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `semantic/capability_profiles.py:26`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CapabilityProfileTargetKind {
    /// `DATABASE`
    Database,
    /// `EXTENSION`
    Extension,
}
impl CapabilityProfileTargetKind {
    pub const ALL: &'static [Self] = &[Self::Database, Self::Extension];
    pub fn value(self) -> &'static str {
        match self {
            Self::Database => "database",
            Self::Extension => "extension",
        }
    }
    /// The member name.
    pub fn name(self) -> &'static str {
        match self {
            Self::Database => "DATABASE",
            Self::Extension => "EXTENSION",
        }
    }
}
impl PartialOrd for CapabilityProfileTargetKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for CapabilityProfileTargetKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `semantic/capability_profiles.py:31`
pub fn _require_text(value: &str, label: &str) -> Result<String, PyError> {
    _require_nonblank_text(value, label)
}

/// py: `semantic/capability_profiles.py:37`
pub fn _require_optional_text(value: Option<&str>, label: &str) -> Result<Option<String>, PyError> {
    _require_optional_nonblank_text(value, label)
}

/// An occurrence carrier with a source position.
pub trait Positioned {
    fn position(&self) -> i64;
}

/// py: `semantic/capability_profiles.py:43` (the iterable and exact-type checks are the Rust types)
pub fn _freeze_occurrences<T: Positioned>(values: &[Arc<T>], label: &str) -> Result<(), PyError> {
    for (position, value) in values.iter().enumerate() {
        if value.position() != position as i64 {
            return Err(value_error(format!(
                "{label} positions must be dense and source ordered"
            )));
        }
    }
    Ok(())
}

fn non_negative(position: i64, what: &str) -> Result<(), PyError> {
    if position < 0 {
        return Err(value_error(format!(
            "{what} requires a non-negative position"
        )));
    }
    Ok(())
}

/// py: `semantic/capability_profiles.py:63`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CapabilityProfileIdentity {
    pub namespace: String,
    pub name: String,
}
impl CapabilityProfileIdentity {
    pub fn new(namespace: &str, name: &str) -> Result<Self, PyError> {
        _require_text(namespace, "profile namespace")?;
        _require_text(name, "profile name")?;
        Ok(Self {
            namespace: namespace.to_owned(),
            name: name.to_owned(),
        })
    }
}

/// py: `semantic/capability_profiles.py:73`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CapabilityProfileReference {
    pub identity: Arc<CapabilityProfileIdentity>,
    pub release: String,
}
impl CapabilityProfileReference {
    pub fn new(identity: Arc<CapabilityProfileIdentity>, release: &str) -> Result<Self, PyError> {
        _require_text(release, "profile release")?;
        Ok(Self {
            identity,
            release: release.to_owned(),
        })
    }
}

/// py: `semantic/capability_profiles.py:84`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CapabilityProfileTarget {
    pub kind: CapabilityProfileTargetKind,
    pub family: String,
    pub release: String,
    pub extension_identity: Option<String>,
    pub extension_release: Option<String>,
}
impl CapabilityProfileTarget {
    pub fn new(
        kind: CapabilityProfileTargetKind,
        family: &str,
        release: &str,
        extension_identity: Option<&str>,
        extension_release: Option<&str>,
    ) -> Result<Self, PyError> {
        _require_text(family, "target family")?;
        _require_text(release, "target release")?;
        let identity = _require_optional_text(extension_identity, "extension identity")?;
        let ext_release = _require_optional_text(extension_release, "extension release")?;
        let has_extension = identity.is_some() || ext_release.is_some();
        if kind == CapabilityProfileTargetKind::Database && has_extension {
            return Err(value_error("database targets forbid extension identity"));
        }
        if kind == CapabilityProfileTargetKind::Extension
            && (identity.is_none() || ext_release.is_none())
        {
            return Err(value_error(
                "extension targets require exact extension identity",
            ));
        }
        Ok(Self {
            kind,
            family: family.to_owned(),
            release: release.to_owned(),
            extension_identity: identity,
            extension_release: ext_release,
        })
    }
}

/// py: `semantic/capability_profiles.py:114`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CapabilityProfileBaseOccurrence {
    pub owner: Arc<CapabilityProfileReference>,
    pub position: i64,
    pub base: Arc<CapabilityProfileReference>,
}
impl CapabilityProfileBaseOccurrence {
    pub fn new(
        owner: Arc<CapabilityProfileReference>,
        position: i64,
        base: Arc<CapabilityProfileReference>,
    ) -> Result<Self, PyError> {
        non_negative(position, "profile base occurrence")?;
        Ok(Self {
            owner,
            position,
            base,
        })
    }
}
impl Positioned for CapabilityProfileBaseOccurrence {
    fn position(&self) -> i64 {
        self.position
    }
}

/// py: `semantic/capability_profiles.py:129`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CapabilityProfileFactOccurrence {
    pub owner: Arc<CapabilityProfileReference>,
    pub position: i64,
    pub fact: Arc<CapabilityFact>,
}
impl CapabilityProfileFactOccurrence {
    pub fn new(
        owner: Arc<CapabilityProfileReference>,
        position: i64,
        fact: Arc<CapabilityFact>,
    ) -> Result<Self, PyError> {
        non_negative(position, "profile fact occurrence")?;
        Ok(Self {
            owner,
            position,
            fact,
        })
    }
}
impl Positioned for CapabilityProfileFactOccurrence {
    fn position(&self) -> i64 {
        self.position
    }
}

/// py: `semantic/capability_profiles.py:144`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct StaticCapabilityProfile {
    pub schema_version: CapabilityProfileSchemaVersion,
    pub profile: Arc<CapabilityProfileReference>,
    pub target: Arc<CapabilityProfileTarget>,
    pub kind: CapabilityProfileKind,
    pub base_occurrences: Vec<Arc<CapabilityProfileBaseOccurrence>>,
    pub capability_occurrences: Vec<Arc<CapabilityProfileFactOccurrence>>,
}
impl StaticCapabilityProfile {
    pub fn new(
        schema_version: CapabilityProfileSchemaVersion,
        profile: Arc<CapabilityProfileReference>,
        target: Arc<CapabilityProfileTarget>,
        kind: CapabilityProfileKind,
        base_occurrences: Vec<Arc<CapabilityProfileBaseOccurrence>>,
        capability_occurrences: Vec<Arc<CapabilityProfileFactOccurrence>>,
    ) -> Result<Self, PyError> {
        let required_target_kind = match kind {
            CapabilityProfileKind::Base => CapabilityProfileTargetKind::Database,
            CapabilityProfileKind::Overlay => CapabilityProfileTargetKind::Extension,
        };
        if target.kind != required_target_kind {
            return Err(value_error(format!(
                "{} capability profiles require {} targets",
                kind.name(),
                required_target_kind.name()
            )));
        }
        _freeze_occurrences(&base_occurrences, "profile base occurrences")?;
        _freeze_occurrences(&capability_occurrences, "profile capability occurrences")?;
        let owners = base_occurrences
            .iter()
            .map(|occurrence| &occurrence.owner)
            .chain(
                capability_occurrences
                    .iter()
                    .map(|occurrence| &occurrence.owner),
            );
        for owner in owners {
            if !Arc::ptr_eq(owner, &profile) {
                return Err(value_error(
                    "profile occurrences require exact owner authority",
                ));
            }
        }
        let mut first_base_position: IndexMap<&CapabilityProfileReference, i64> = IndexMap::new();
        for occurrence in &base_occurrences {
            let first = *first_base_position
                .entry(&occurrence.base)
                .or_insert(occurrence.position);
            if first != occurrence.position {
                return Err(value_error(format!(
                    "profile base position {} duplicates position {first}",
                    occurrence.position
                )));
            }
        }
        if kind == CapabilityProfileKind::Base && !base_occurrences.is_empty() {
            return Err(value_error(
                "BASE capability profiles forbid a base declaration",
            ));
        }
        if kind == CapabilityProfileKind::Overlay && base_occurrences.len() != 1 {
            return Err(value_error(
                "OVERLAY capability profiles require one exact base",
            ));
        }
        let mut first_fact_position: IndexMap<&CapabilityFact, i64> = IndexMap::new();
        for occurrence in &capability_occurrences {
            let first = *first_fact_position
                .entry(&occurrence.fact)
                .or_insert(occurrence.position);
            if first != occurrence.position {
                return Err(value_error(format!(
                    "profile fact position {} duplicates position {first}",
                    occurrence.position
                )));
            }
        }
        Ok(Self {
            schema_version,
            profile,
            target,
            kind,
            base_occurrences,
            capability_occurrences,
        })
    }
}

/// py: `semantic/capability_profiles.py:210`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CapabilityRequirementCollectionIdentity {
    pub namespace: String,
    pub name: String,
}
impl CapabilityRequirementCollectionIdentity {
    pub fn new(namespace: &str, name: &str) -> Result<Self, PyError> {
        _require_text(namespace, "requirement namespace")?;
        _require_text(name, "requirement name")?;
        Ok(Self {
            namespace: namespace.to_owned(),
            name: name.to_owned(),
        })
    }
}

/// py: `semantic/capability_profiles.py:220`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CapabilityRequirementOccurrence {
    pub owner: Arc<CapabilityRequirementCollectionIdentity>,
    pub position: i64,
    pub key: Arc<CapabilityKey>,
}
impl CapabilityRequirementOccurrence {
    pub fn new(
        owner: Arc<CapabilityRequirementCollectionIdentity>,
        position: i64,
        key: Arc<CapabilityKey>,
    ) -> Result<Self, PyError> {
        non_negative(position, "requirement occurrence")?;
        Ok(Self {
            owner,
            position,
            key,
        })
    }
}
impl Positioned for CapabilityRequirementOccurrence {
    fn position(&self) -> i64 {
        self.position
    }
}

/// py: `semantic/capability_profiles.py:235`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CapabilityRequirementCollection {
    pub identity: Arc<CapabilityRequirementCollectionIdentity>,
    pub occurrences: Vec<Arc<CapabilityRequirementOccurrence>>,
}
impl CapabilityRequirementCollection {
    pub fn new(
        identity: Arc<CapabilityRequirementCollectionIdentity>,
        occurrences: Vec<Arc<CapabilityRequirementOccurrence>>,
    ) -> Result<Self, PyError> {
        _freeze_occurrences(&occurrences, "requirement occurrences")?;
        let mut first_key_position: IndexMap<&CapabilityKey, i64> = IndexMap::new();
        for occurrence in &occurrences {
            if !Arc::ptr_eq(&occurrence.owner, &identity) {
                return Err(value_error("requirements require exact owner authority"));
            }
            let first = *first_key_position
                .entry(&occurrence.key)
                .or_insert(occurrence.position);
            if first != occurrence.position {
                return Err(value_error(format!(
                    "requirement position {} duplicates position {first}",
                    occurrence.position
                )));
            }
        }
        Ok(Self {
            identity,
            occurrences,
        })
    }
}
