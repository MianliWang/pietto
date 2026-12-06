//! Mirror of `pietto.semantic.capability_lookup` (`src/pietto/semantic/capability_lookup.py`, 144 lines; Pietto 191f0eed).

use std::sync::Arc;

use pyvalue::PyError;

use crate::semantic::capability_facts::{
    CapabilityFact, CapabilityKey, CapabilityReasonCode, has_duplicates, value_error,
};

/// py: `semantic/capability_lookup.py:18`: one exact capability fact matched the requested key.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Found {
    pub fact: Arc<CapabilityFact>,
}
impl Found {
    pub fn new(fact: Arc<CapabilityFact>) -> Self {
        Self { fact }
    }
}

/// py: `semantic/capability_lookup.py:31`: a complete lookup domain has no fact for the key.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Absent {
    pub key: Arc<CapabilityKey>,
    pub reason: CapabilityReasonCode,
}
impl Absent {
    /// `Absent(key, reason=NO_CATALOG_ENTRY)`.
    pub fn new(key: Arc<CapabilityKey>, reason: CapabilityReasonCode) -> Result<Self, PyError> {
        if reason != CapabilityReasonCode::NoCatalogEntry {
            return Err(value_error("Absent requires NO_CATALOG_ENTRY"));
        }
        Ok(Self { key, reason })
    }
}

/// py: `semantic/capability_lookup.py:47`: an incomplete lookup domain cannot decide the key.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Unknown {
    pub reason: CapabilityReasonCode,
}
impl Unknown {
    pub fn new(reason: CapabilityReasonCode) -> Result<Self, PyError> {
        if inadmissible_unknown(reason) {
            return Err(value_error("Unknown forbids absence and conflict reasons"));
        }
        Ok(Self { reason })
    }
}

/// `reason in {NO_CATALOG_ENTRY, CONFLICTING_EVIDENCE}`
pub(crate) fn inadmissible_unknown(reason: CapabilityReasonCode) -> bool {
    matches!(
        reason,
        CapabilityReasonCode::NoCatalogEntry | CapabilityReasonCode::ConflictingEvidence
    )
}

/// py: `semantic/capability_lookup.py:65`: distinct facts make the exact-key lookup contradictory.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Conflict {
    pub reason: CapabilityReasonCode,
    pub evidence: Vec<Arc<CapabilityFact>>,
}
impl Conflict {
    pub fn new(
        reason: CapabilityReasonCode,
        evidence: Vec<Arc<CapabilityFact>>,
    ) -> Result<Self, PyError> {
        if reason != CapabilityReasonCode::ConflictingEvidence {
            return Err(value_error("Conflict requires CONFLICTING_EVIDENCE"));
        }
        if evidence.len() < 2 {
            return Err(value_error("Conflict requires at least two facts"));
        }
        if has_duplicates(&evidence) {
            return Err(value_error("Conflict requires mutually distinct facts"));
        }
        if evidence[1..].iter().any(|fact| fact.key != evidence[0].key) {
            return Err(value_error("Conflict requires one exact capability key"));
        }
        Ok(Self { reason, evidence })
    }
}

/// py: `type CapabilityLookupResult = Found | Absent | Unknown | Conflict`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum CapabilityLookupResult {
    Found(Arc<Found>),
    Absent(Arc<Absent>),
    Unknown(Arc<Unknown>),
    Conflict(Arc<Conflict>),
}

/// py: `semantic/capability_lookup.py:97`: resolve one exact key without normalization,
/// inference, or fallback.
pub fn lookup_capability(
    key: &Arc<CapabilityKey>,
    facts: &[Arc<CapabilityFact>],
    domain_complete: bool,
    unknown_reason: Option<CapabilityReasonCode>,
) -> Result<CapabilityLookupResult, PyError> {
    if unknown_reason.is_some_and(inadmissible_unknown) {
        return Err(value_error(
            "Capability lookup forbids an inadmissible unknown reason",
        ));
    }
    let mut matches: Vec<Arc<CapabilityFact>> = Vec::new();
    for fact in facts {
        if fact.key == *key && !matches.contains(fact) {
            matches.push(fact.clone());
        }
    }
    if matches.len() == 1 {
        return Ok(CapabilityLookupResult::Found(Arc::new(Found::new(
            matches.remove(0),
        ))));
    }
    if matches.len() > 1 {
        let conflict = Conflict::new(CapabilityReasonCode::ConflictingEvidence, matches)?;
        return Ok(CapabilityLookupResult::Conflict(Arc::new(conflict)));
    }
    if domain_complete {
        if unknown_reason.is_some() {
            return Err(value_error(
                "Complete-domain absence forbids an unknown reason",
            ));
        }
        let absent = Absent::new(key.clone(), CapabilityReasonCode::NoCatalogEntry)?;
        return Ok(CapabilityLookupResult::Absent(Arc::new(absent)));
    }
    let unknown = Unknown::new(unknown_reason.unwrap_or(CapabilityReasonCode::NotEvidenced))?;
    Ok(CapabilityLookupResult::Unknown(Arc::new(unknown)))
}
