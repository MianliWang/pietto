//! Mirror of `pietto._project.extension_signature_provider` (`src/pietto/_project/extension_signature_provider.py`, 529 lines; Pietto 191f0eed).
//!
//! Private target-scoped extension-signature capability provider. The constructors return the
//! `ValueError` text of `__post_init__`; the exact-type and iterable checks and the `__new__`
//! refusals are the Rust types. `is` on catalogs, scopes, groups and entries is `Arc::ptr_eq`.

use std::sync::Arc;

use pietto_semantic::semantic::capability_facts::{
    CapabilityDisposition, CapabilityDispositionKind, CapabilityDomain, CapabilityEvidence,
    CapabilityEvidenceSource, CapabilityFact, CapabilityKey, CapabilityReasonCode,
    CapabilitySupport,
};
use pietto_semantic::semantic::capability_profiles::CapabilityRequirementOccurrence;
use pietto_semantic::semantic::capability_providers::CanonicalCapabilityProviderInputs;
use pietto_semantic::semantic::extension_catalog::{
    _ExtensionCatalogEntry, _ExtensionCatalogLookupIdentity, _entry_family,
    ConstructedExtensionCatalog, ExtensionCatalogCompletenessGroup,
    ExtensionCatalogCompletenessState, ExtensionCatalogDeclarationTypeUseKind,
    ExtensionCatalogExactEntryGroup, ExtensionCatalogExactEntryGroupState,
    ExtensionCatalogExposure, ExtensionCatalogLookupScope, ExtensionCatalogMatchability,
};
use pietto_semantic::semantic::extension_signature_requirements::{
    ExtensionSignatureRequirementSelectorOccurrence, ExtensionSignatureRequirementSelectors,
    extension_signature_dialect_family_bridge,
};
use pyvalue::PyError;

use crate::_project::capability_availability::value_error;
use crate::_project::extension_catalog_availability::{
    ExtensionCatalogSelectionOutcome, ExtensionCatalogSelectionResult,
};

/// py: `_project/extension_signature_provider.py:56`
pub type _CatalogEntry = _ExtensionCatalogEntry;

/// Python's `a is b` on two catalog entries.
pub(crate) fn same_entry(left: &_CatalogEntry, right: &_CatalogEntry) -> bool {
    use _ExtensionCatalogEntry as E;
    match (left, right) {
        (E::ExtensionNativeTypeCatalogEntry(l), E::ExtensionNativeTypeCatalogEntry(r)) => {
            Arc::ptr_eq(l, r)
        }
        (E::ExtensionScalarFunctionCatalogEntry(l), E::ExtensionScalarFunctionCatalogEntry(r)) => {
            Arc::ptr_eq(l, r)
        }
        (E::ExtensionAggregateCatalogEntry(l), E::ExtensionAggregateCatalogEntry(r)) => {
            Arc::ptr_eq(l, r)
        }
        (E::ExtensionOperatorCatalogEntry(l), E::ExtensionOperatorCatalogEntry(r)) => {
            Arc::ptr_eq(l, r)
        }
        (E::ExtensionCastCatalogEntry(l), E::ExtensionCastCatalogEntry(r)) => Arc::ptr_eq(l, r),
        _ => false,
    }
}

fn same_option<T>(left: Option<&Arc<T>>, right: Option<&Arc<T>>) -> bool {
    match (left, right) {
        (Some(l), Some(r)) => Arc::ptr_eq(l, r),
        (None, None) => true,
        _ => false,
    }
}

/// py: `_project/extension_signature_provider.py:82`
pub fn _validate_selection_result(
    selection: &ExtensionCatalogSelectionResult,
) -> Result<(), PyError> {
    let requested = &*selection.requested_target;
    for candidate in &selection.candidates {
        if *candidate.identity.target != *requested
            || *candidate.catalog.metadata.target != *requested
        {
            return Err(value_error(
                "extension provider candidate target authority disagrees",
            ));
        }
    }
    let selected = selection.selected_catalog.as_ref();
    if selection.outcome == ExtensionCatalogSelectionOutcome::Selected {
        let agrees = selected.is_some_and(|selected| {
            *selected.metadata.target == *requested
                && selection
                    .candidates
                    .iter()
                    .any(|candidate| Arc::ptr_eq(&candidate.catalog, selected))
        });
        if !agrees {
            return Err(value_error(
                "extension provider selected target authority disagrees",
            ));
        }
    } else if selected.is_some() {
        return Err(value_error(
            "unselected extension provider authority forbids a catalog",
        ));
    }
    Ok(())
}

/// py: `_project/extension_signature_provider.py:116`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExtensionSignatureProviderSelectionOccurrence {
    pub requirement_position: i64,
    pub selection: Arc<ExtensionCatalogSelectionResult>,
}
impl ExtensionSignatureProviderSelectionOccurrence {
    /// py: line 121
    pub fn new(
        requirement_position: i64,
        selection: Arc<ExtensionCatalogSelectionResult>,
    ) -> Result<Self, PyError> {
        if requirement_position < 0 {
            return Err(value_error(
                "extension provider selection requires an exact position",
            ));
        }
        _validate_selection_result(&selection)?;
        Ok(Self {
            requirement_position,
            selection,
        })
    }
}

/// py: `_project/extension_signature_provider.py:128`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExtensionSignatureProviderContext {
    pub selectors: Arc<ExtensionSignatureRequirementSelectors>,
    pub selections: Vec<Arc<ExtensionSignatureProviderSelectionOccurrence>>,
}
impl ExtensionSignatureProviderContext {
    /// py: line 133
    pub fn new(
        selectors: Arc<ExtensionSignatureRequirementSelectors>,
        selections: Vec<Arc<ExtensionSignatureProviderSelectionOccurrence>>,
    ) -> Result<Self, PyError> {
        let expected = selectors.occurrences.iter().map(|o| o.requirement_position);
        if !expected.eq(selections.iter().map(|o| o.requirement_position)) {
            return Err(value_error(
                "extension provider selections must cover each selector exactly once in source order",
            ));
        }
        Ok(Self {
            selectors,
            selections,
        })
    }
}

/// py: `_project/extension_signature_provider.py:151`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExtensionSignatureProviderAuthority {
    pub requirement: Arc<CapabilityRequirementOccurrence>,
    pub selector_occurrence: Arc<ExtensionSignatureRequirementSelectorOccurrence>,
    pub selection_occurrence: Arc<ExtensionSignatureProviderSelectionOccurrence>,
    pub selected_catalog: Option<Arc<ConstructedExtensionCatalog>>,
    pub scope: Arc<ExtensionCatalogLookupScope>,
    pub exact_group: Option<Arc<ExtensionCatalogExactEntryGroup>>,
    pub unmodeled_blockers: Vec<_CatalogEntry>,
    pub completeness_group: Option<Arc<ExtensionCatalogCompletenessGroup>>,
    pub provider_inputs: Arc<CanonicalCapabilityProviderInputs>,
}

/// py: `_project/extension_signature_provider.py:167`
pub fn _unknown_inputs(
    key: &Arc<CapabilityKey>,
    reason: CapabilityReasonCode,
) -> Result<Arc<CanonicalCapabilityProviderInputs>, PyError> {
    CanonicalCapabilityProviderInputs::new(Arc::clone(key), Vec::new(), false, Some(reason))
        .map(Arc::new)
}

/// py: `_project/extension_signature_provider.py:174`
pub fn _entry_evidence(
    catalog: &ConstructedExtensionCatalog,
    key: &CapabilityKey,
    member_position: usize,
    entry: &_CatalogEntry,
) -> Result<Vec<Arc<CapabilityEvidence>>, PyError> {
    let reference = &catalog.metadata.catalog;
    entry
        .evidence()
        .source_positions
        .iter()
        .enumerate()
        .map(|(evidence_position, &source_position)| {
            let source = &catalog.metadata.source_occurrences[source_position as usize];
            CapabilityEvidence::new(
                CapabilityEvidenceSource::SemanticCatalog,
                &source.provenance.source_locator,
                &format!(
                    "{}/{}@{} sha256:{} member:{member_position} evidence:{evidence_position} source:{source_position}",
                    reference.identity.namespace,
                    reference.identity.name,
                    reference.release,
                    catalog.content_sha256,
                ),
                None,
                key.dialect.as_deref(),
                None,
                key.extension.as_deref(),
            )
            .map(Arc::new)
        })
        .collect()
}

/// py: `_project/extension_signature_provider.py:200`
pub fn _fact<'a>(
    key: &Arc<CapabilityKey>,
    catalog: &ConstructedExtensionCatalog,
    members: impl IntoIterator<Item = (usize, &'a _CatalogEntry)>,
) -> Result<Arc<CapabilityFact>, PyError> {
    let mut evidence = Vec::new();
    for (member_position, entry) in members {
        evidence.extend(_entry_evidence(catalog, key, member_position, entry)?);
    }
    CapabilityFact::new(
        Arc::clone(key),
        CapabilitySupport::Supported,
        Arc::new(CapabilityDisposition::new(
            CapabilityDispositionKind::None,
            None,
            None,
        )?),
        evidence,
    )
    .map(Arc::new)
}

/// py: `_project/extension_signature_provider.py:217`. A lookup scope's identity always fits its
/// family (`ExtensionCatalogLookupScope.__post_init__`), so Python's asserts always hold.
#[must_use]
pub fn _unmodeled_entry_is_relevant(
    entry: &_CatalogEntry,
    scope: &ExtensionCatalogLookupScope,
) -> bool {
    use _ExtensionCatalogEntry as E;
    use _ExtensionCatalogLookupIdentity as I;
    if entry.evidence().matchability != ExtensionCatalogMatchability::CatalogedUnmodeled
        || _entry_family(entry) != scope.family
    {
        return false;
    }
    match (entry, &scope.identity) {
        (E::ExtensionNativeTypeCatalogEntry(entry), identity) => {
            matches!(identity, I::ExtensionCatalogTypeReference(t) if **t == *entry.type_identity)
        }
        (
            E::ExtensionScalarFunctionCatalogEntry(_) | E::ExtensionAggregateCatalogEntry(_),
            I::PostgreSQLCallableIdentity(identity),
        ) => {
            let declaration = match entry {
                E::ExtensionScalarFunctionCatalogEntry(e) => &e.declaration,
                E::ExtensionAggregateCatalogEntry(e) => &e.declaration,
                _ => unreachable!(),
            };
            match &declaration.identity {
                Some(declared) => **declared == **identity,
                None => declaration.sql_name == identity.sql_name,
            }
        }
        (E::ExtensionOperatorCatalogEntry(entry), I::PostgreSQLOperatorIdentity(identity)) => {
            match &entry.identity {
                Some(declared) => **declared == **identity,
                None => {
                    entry.operator_name == identity.operator_name && entry.arity == identity.arity
                }
            }
        }
        (E::ExtensionCastCatalogEntry(entry), I::PostgreSQLCastIdentity(identity)) => {
            let mut known_endpoints = 0;
            for (type_use, expected) in [
                (&entry.source_type, &identity.source_type),
                (&entry.target_type, &identity.target_type),
            ] {
                if type_use.kind == ExtensionCatalogDeclarationTypeUseKind::Exact {
                    known_endpoints += 1;
                    if type_use.exact_type.as_deref() != Some(&**expected) {
                        return false;
                    }
                }
            }
            known_endpoints < 2 || entry.identity.as_deref() == Some(&**identity)
        }
        _ => unreachable!("lookup scope identity fits its family"),
    }
}

/// py: `_project/extension_signature_provider.py:263`
pub fn _matching_group(
    catalog: &ConstructedExtensionCatalog,
    scope: &ExtensionCatalogLookupScope,
) -> Result<Option<Arc<ExtensionCatalogExactEntryGroup>>, PyError> {
    let mut matches = catalog
        .exact_entry_groups
        .iter()
        .filter(|group| *group.scope == *scope);
    let first = matches.next().cloned();
    if matches.next().is_some() {
        return Err(value_error(
            "extension catalog has duplicate exact lookup groups",
        ));
    }
    Ok(first)
}

/// py: `_project/extension_signature_provider.py:275`
pub fn _matching_completeness_group(
    catalog: &ConstructedExtensionCatalog,
    scope: &ExtensionCatalogLookupScope,
) -> Result<Option<Arc<ExtensionCatalogCompletenessGroup>>, PyError> {
    let mut matches = catalog
        .completeness_groups
        .iter()
        .filter(|group| *group.scope == *scope);
    let first = matches.next().cloned();
    if matches.next().is_some() {
        return Err(value_error(
            "extension catalog has duplicate completeness groups",
        ));
    }
    Ok(first)
}

/// py: `_project/extension_signature_provider.py:328`
pub fn _derive_authority(
    requirement: &Arc<CapabilityRequirementOccurrence>,
    selector_occurrence: &Arc<ExtensionSignatureRequirementSelectorOccurrence>,
    selection_occurrence: &Arc<ExtensionSignatureProviderSelectionOccurrence>,
) -> Result<Arc<ExtensionSignatureProviderAuthority>, PyError> {
    if requirement.position != selector_occurrence.requirement_position
        || requirement.position != selection_occurrence.requirement_position
    {
        return Err(value_error(
            "extension provider authority positions must agree",
        ));
    }
    let key = &requirement.key;
    if key.domain != CapabilityDomain::ExtensionSignature {
        return Err(value_error(
            "extension provider authority requires an extension signature",
        ));
    }
    let selection = &selection_occurrence.selection;
    _validate_selection_result(selection)?;
    let scope = &selector_occurrence.selector.scope;
    let authority = |selected_catalog: Option<&Arc<ConstructedExtensionCatalog>>,
                     exact_group,
                     unmodeled_blockers,
                     completeness_group,
                     provider_inputs| {
        Arc::new(ExtensionSignatureProviderAuthority {
            requirement: Arc::clone(requirement),
            selector_occurrence: Arc::clone(selector_occurrence),
            selection_occurrence: Arc::clone(selection_occurrence),
            selected_catalog: selected_catalog.cloned(),
            scope: Arc::clone(scope),
            exact_group,
            unmodeled_blockers,
            completeness_group,
            provider_inputs,
        })
    };
    let selected_catalog = selection.selected_catalog.as_ref();

    let target = &selection.requested_target;
    let bridge = extension_signature_dialect_family_bridge(key.dialect.as_deref());
    if bridge.is_none_or(|bridge| {
        key.extension.as_deref() != Some(target.extension_identity.as_str())
            || bridge.database_family() != target.database_family
    }) {
        let inputs = _unknown_inputs(key, CapabilityReasonCode::ExtensionCatalogTargetMismatch)?;
        return Ok(authority(selected_catalog, None, Vec::new(), None, inputs));
    }

    let reason = match selection.outcome {
        ExtensionCatalogSelectionOutcome::Undeclared => {
            Some(CapabilityReasonCode::ExtensionCatalogUndeclared)
        }
        ExtensionCatalogSelectionOutcome::Ambiguous => {
            Some(CapabilityReasonCode::ExtensionCatalogSelectionAmbiguous)
        }
        ExtensionCatalogSelectionOutcome::Conflict => {
            Some(CapabilityReasonCode::ExtensionCatalogSelectionConflict)
        }
        ExtensionCatalogSelectionOutcome::Selected => None,
    };
    if let Some(reason) = reason {
        let inputs = _unknown_inputs(key, reason)?;
        return Ok(authority(None, None, Vec::new(), None, inputs));
    }
    let catalog = selected_catalog.expect("a selected outcome carries its catalog");

    if let Some(exact_group) = _matching_group(catalog, scope)? {
        let inputs = if exact_group.state == ExtensionCatalogExactEntryGroupState::EvidenceConflict
        {
            let facts = exact_group
                .entries
                .iter()
                .enumerate()
                .map(|member| _fact(key, catalog, [member]))
                .collect::<Result<_, _>>()?;
            Arc::new(CanonicalCapabilityProviderInputs::new(
                Arc::clone(key),
                facts,
                false,
                None,
            )?)
        } else {
            let evidence = exact_group.entries[0].evidence();
            if evidence.matchability != ExtensionCatalogMatchability::ExactMatchable {
                return Err(value_error(
                    "exact lookup group requires exact-matchable entries",
                ));
            }
            if evidence.exposure == ExtensionCatalogExposure::DirectSqlSurface {
                let fact = _fact(key, catalog, exact_group.entries.iter().enumerate())?;
                Arc::new(CanonicalCapabilityProviderInputs::new(
                    Arc::clone(key),
                    vec![fact],
                    false,
                    None,
                )?)
            } else {
                _unknown_inputs(
                    key,
                    CapabilityReasonCode::ExtensionCatalogNotProviderEligible,
                )?
            }
        };
        return Ok(authority(
            Some(catalog),
            Some(exact_group),
            Vec::new(),
            None,
            inputs,
        ));
    }

    let blockers: Vec<_> = catalog
        .entries
        .iter()
        .filter(|entry| _unmodeled_entry_is_relevant(entry, scope))
        .cloned()
        .collect();
    if !blockers.is_empty() {
        let inputs = _unknown_inputs(key, CapabilityReasonCode::ExtensionCatalogedUnmodeled)?;
        return Ok(authority(Some(catalog), None, blockers, None, inputs));
    }

    let completeness = _matching_completeness_group(catalog, scope)?;
    let inputs = match completeness.as_ref().map(|group| group.state) {
        None => _unknown_inputs(
            key,
            CapabilityReasonCode::ExtensionCatalogCompletenessUnavailable,
        )?,
        Some(ExtensionCatalogCompletenessState::Complete) => Arc::new(
            CanonicalCapabilityProviderInputs::new(Arc::clone(key), Vec::new(), true, None)?,
        ),
        Some(ExtensionCatalogCompletenessState::Incomplete) => _unknown_inputs(
            key,
            CapabilityReasonCode::ExtensionCatalogCompletenessIncomplete,
        )?,
        Some(ExtensionCatalogCompletenessState::Conflict) => _unknown_inputs(
            key,
            CapabilityReasonCode::ExtensionCatalogCompletenessConflict,
        )?,
    };
    Ok(authority(
        Some(catalog),
        None,
        Vec::new(),
        completeness,
        inputs,
    ))
}

/// py: `_project/extension_signature_provider.py:466`
pub fn extension_signature_provider_authority(
    context: &ExtensionSignatureProviderContext,
    requirement: &Arc<CapabilityRequirementOccurrence>,
) -> Result<Arc<ExtensionSignatureProviderAuthority>, PyError> {
    let requirements = &context.selectors.requirements.occurrences;
    let own = usize::try_from(requirement.position)
        .ok()
        .and_then(|position| requirements.get(position))
        .is_some_and(|own| Arc::ptr_eq(own, requirement));
    if !own {
        return Err(value_error(
            "extension provider rejects foreign requirement authority",
        ));
    }
    let selector = context
        .selectors
        .occurrences
        .iter()
        .find(|occurrence| occurrence.requirement_position == requirement.position);
    let selection = context
        .selections
        .iter()
        .find(|occurrence| occurrence.requirement_position == requirement.position);
    let (Some(selector), Some(selection)) = (selector, selection) else {
        return Err(value_error(
            "extension provider requirement lacks exact authority",
        ));
    };
    _derive_authority(requirement, selector, selection)
}

/// py: `_project/extension_signature_provider.py:500`
pub fn extension_signature_provider_inputs(
    authority: &ExtensionSignatureProviderAuthority,
) -> Result<Arc<CanonicalCapabilityProviderInputs>, PyError> {
    let expected = _derive_authority(
        &authority.requirement,
        &authority.selector_occurrence,
        &authority.selection_occurrence,
    )?;
    if !same_option(
        authority.selected_catalog.as_ref(),
        expected.selected_catalog.as_ref(),
    ) || !Arc::ptr_eq(&authority.scope, &expected.scope)
        || !same_option(
            authority.exact_group.as_ref(),
            expected.exact_group.as_ref(),
        )
        || authority.unmodeled_blockers.len() != expected.unmodeled_blockers.len()
        || authority
            .unmodeled_blockers
            .iter()
            .zip(&expected.unmodeled_blockers)
            .any(|(actual, derived)| !same_entry(actual, derived))
        || !same_option(
            authority.completeness_group.as_ref(),
            expected.completeness_group.as_ref(),
        )
        || authority.provider_inputs != expected.provider_inputs
    {
        return Err(value_error(
            "extension provider authority rejects grafted inputs",
        ));
    }
    Ok(Arc::clone(&authority.provider_inputs))
}
