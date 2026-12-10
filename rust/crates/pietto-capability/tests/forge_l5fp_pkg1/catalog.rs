//! Builders of the extension catalog helpers (`_pietto_project_extension_availability`,
//! `_pietto_project_extension_catalog`, `_pietto_project_extension_provider`) through the
//! semantic constructors and `select_extension_catalog`.
#![allow(dead_code)]

use std::sync::Arc;

use pietto_capability::_project::extension_catalog_availability::{
    DeclaredExtensionCatalogAvailability, ExtensionCatalogAvailabilityDeclaration,
    ExtensionCatalogAvailabilityOwner as Owner, ExtensionCatalogSelectionResult,
    select_extension_catalog,
};
use pietto_capability::_project::extension_signature_provider::{
    ExtensionSignatureProviderContext, ExtensionSignatureProviderSelectionOccurrence,
};
use pietto_project_core::_project::model::ProjectRoot;
use pietto_semantic::semantic::capability_facts::{CapabilityDomain, CapabilityKey};
use pietto_semantic::semantic::capability_profiles::{
    CapabilityRequirementCollection, CapabilityRequirementCollectionIdentity,
    CapabilityRequirementOccurrence,
};
use pietto_semantic::semantic::extension_catalog::{
    _ExtensionCatalogEntry, _construct_extension_catalog, ConstructedExtensionCatalog,
    ExtensionCatalogCompletenessClaim, ExtensionCatalogEntryEvidence, ExtensionCatalogExposure,
    ExtensionCatalogIdentity, ExtensionCatalogLookupScope, ExtensionCatalogMatchability,
    ExtensionCatalogMetadata, ExtensionCatalogReference, ExtensionCatalogSchemaVersion,
    ExtensionCatalogSourceOccurrence, ExtensionCatalogSourceProvenance, ExtensionCatalogTarget,
    ExtensionCatalogTypeReference, ExtensionCatalogTypeReferenceKind,
    ExtensionNativeTypeCatalogEntry,
};
use pietto_semantic::semantic::extension_signature_requirements::{
    ExtensionSignatureRequirementSelector, ExtensionSignatureRequirementSelectorOccurrence,
    ExtensionSignatureRequirementSelectors,
};
use pietto_semantic::semantic::generic_compatibility::LogicalTypeIdentity;
use pietto_semantic::semantic::model::TypeKind;

/// `_reference(name, release=...)`.
pub fn reference(name: &str, release: &str) -> Arc<ExtensionCatalogReference> {
    let identity = ExtensionCatalogIdentity::new("org.example.catalogs", name).unwrap();
    Arc::new(ExtensionCatalogReference::new(Arc::new(identity), release).unwrap())
}

/// `_target(database_release=...)` with the other defaults.
pub fn target_release(database_release: &str) -> Arc<ExtensionCatalogTarget> {
    Arc::new(
        ExtensionCatalogTarget::new("PostgreSQL", database_release, "example_extension", "2.0")
            .unwrap(),
    )
}

/// `_target()`.
pub fn target() -> Arc<ExtensionCatalogTarget> {
    target_release("17.4")
}

/// `_artifact(reference=..., target=..., source_labels=..., entries=...)`.
pub fn artifact(
    reference: &Arc<ExtensionCatalogReference>,
    target: &Arc<ExtensionCatalogTarget>,
    source_labels: &[&str],
    entries: &[_ExtensionCatalogEntry],
) -> Arc<ConstructedExtensionCatalog> {
    artifact_with_claims(reference, target, source_labels, entries, &[])
}

/// `_artifact(..., claims=...)`.
pub fn artifact_with_claims(
    reference: &Arc<ExtensionCatalogReference>,
    target: &Arc<ExtensionCatalogTarget>,
    source_labels: &[&str],
    entries: &[_ExtensionCatalogEntry],
    claims: &[Arc<ExtensionCatalogCompletenessClaim>],
) -> Arc<ConstructedExtensionCatalog> {
    let occurrences = source_labels
        .iter()
        .enumerate()
        .map(|(position, label)| {
            let provenance = ExtensionCatalogSourceProvenance::new(
                "example/upstream",
                label,
                &format!("sql/{label}.sql:declaration"),
                &format!("curation-{label}"),
            )
            .unwrap();
            let occurrence = ExtensionCatalogSourceOccurrence::new(
                Arc::new((**reference).clone()),
                position as i64,
                Arc::new(provenance),
            );
            Arc::new(occurrence.unwrap())
        })
        .collect();
    let metadata = ExtensionCatalogMetadata::new(
        ExtensionCatalogSchemaVersion::ExtensionCatalogV1,
        Arc::clone(reference),
        Arc::clone(target),
        occurrences,
    )
    .unwrap();
    let result = _construct_extension_catalog(&Arc::new(metadata), entries, claims).unwrap();
    assert!(
        result.ok() && result.failures.is_empty(),
        "{:?}",
        result.failures
    );
    result.catalog.unwrap()
}

/// `_pietto_project_extension_provider._catalog(entries)`: one source, reference `slice8`.
pub fn provider_catalog(entries: &[_ExtensionCatalogEntry]) -> Arc<ConstructedExtensionCatalog> {
    artifact(
        &reference("slice8", "catalog-release"),
        &target(),
        &["source-0"],
        entries,
    )
}

/// `_pietto_project_extension_catalog._native_entry()`: `native` mapped to logical `Text`.
pub fn native_entry() -> _ExtensionCatalogEntry {
    let native = ExtensionCatalogTypeReference::new(
        ExtensionCatalogTypeReferenceKind::ExtensionNative,
        None,
        Some("native"),
        Some("example_extension"),
    )
    .unwrap();
    let logical = ExtensionCatalogTypeReference::new(
        ExtensionCatalogTypeReferenceKind::PiettoLogical,
        Some(LogicalTypeIdentity::new("Text", TypeKind::Builtin).unwrap()),
        None,
        None,
    )
    .unwrap();
    let evidence = ExtensionCatalogEntryEvidence::new(
        ExtensionCatalogMatchability::ExactMatchable,
        ExtensionCatalogExposure::DirectSqlSurface,
        Vec::new(),
        vec![0],
    )
    .unwrap();
    let entry = ExtensionNativeTypeCatalogEntry::new(
        Arc::new(native),
        Some(Arc::new(logical)),
        Arc::new(evidence),
    );
    _ExtensionCatalogEntry::ExtensionNativeTypeCatalogEntry(Arc::new(entry.unwrap()))
}

pub fn root(path: &str) -> Arc<ProjectRoot> {
    Arc::new(ProjectRoot { path: path.into() })
}

/// One `_availability` argument: owner, catalog, project root.
pub type Declared<'a> = (
    Owner,
    &'a Arc<ConstructedExtensionCatalog>,
    Option<Arc<ProjectRoot>>,
);

/// `_availability(*declarations)`.
pub fn availability(declarations: &[Declared<'_>]) -> Arc<DeclaredExtensionCatalogAvailability> {
    let declarations = declarations
        .iter()
        .enumerate()
        .map(|(position, (owner, catalog, project))| {
            let declaration = ExtensionCatalogAvailabilityDeclaration::new(
                *owner,
                position as i64,
                Arc::clone(catalog),
                project.clone(),
            );
            Arc::new(declaration.unwrap())
        })
        .collect();
    Arc::new(DeclaredExtensionCatalogAvailability::new(declarations).unwrap())
}

/// `_selection(catalog)`: the compiler declares the catalog, selected for its own target.
pub fn selection(
    catalog: &Arc<ConstructedExtensionCatalog>,
) -> Arc<ExtensionCatalogSelectionResult> {
    select_extension_catalog(
        &availability(&[(Owner::Compiler, catalog, None)]),
        &catalog.metadata.target,
        None,
    )
    .unwrap()
}

/// `_undeclared_selection()`.
pub fn undeclared_selection() -> Arc<ExtensionCatalogSelectionResult> {
    let empty = Arc::new(DeclaredExtensionCatalogAvailability::new(Vec::new()).unwrap());
    select_extension_catalog(&empty, &target(), None).unwrap()
}

/// `_key(name)`: an extension-signature key.
pub fn key(name: &str) -> Arc<CapabilityKey> {
    let subject = format!("semantic {name}");
    Arc::new(
        CapabilityKey::new(
            CapabilityDomain::ExtensionSignature,
            Some(&subject),
            Some("opaque request text"),
            &["not", "a", "physical", "identity"],
            Some("not parsed"),
            Some("postgresql"),
            Some("example_extension"),
        )
        .unwrap(),
    )
}

/// `_requirements(*keys, name=...)`.
pub fn requirements(
    keys: &[Arc<CapabilityKey>],
    name: &str,
) -> Arc<CapabilityRequirementCollection> {
    let identity =
        Arc::new(CapabilityRequirementCollectionIdentity::new("consumer", name).unwrap());
    let occurrences = keys
        .iter()
        .enumerate()
        .map(|(position, key)| {
            let occurrence = CapabilityRequirementOccurrence::new(
                Arc::clone(&identity),
                position as i64,
                Arc::clone(key),
            );
            Arc::new(occurrence.unwrap())
        })
        .collect();
    Arc::new(CapabilityRequirementCollection::new(identity, occurrences).unwrap())
}

/// `_pietto_project_extension_provider._context(requirements, (position, scope, selection), ...)`.
pub fn provider_context(
    requirements: &Arc<CapabilityRequirementCollection>,
    bindings: &[(
        i64,
        &Arc<ExtensionCatalogLookupScope>,
        &Arc<ExtensionCatalogSelectionResult>,
    )],
) -> Arc<ExtensionSignatureProviderContext> {
    let occurrences = bindings
        .iter()
        .map(|(position, scope, _)| {
            let selector = Arc::new(ExtensionSignatureRequirementSelector {
                scope: Arc::clone(scope),
            });
            Arc::new(
                ExtensionSignatureRequirementSelectorOccurrence::new(*position, selector).unwrap(),
            )
        })
        .collect();
    let selectors =
        ExtensionSignatureRequirementSelectors::new(Arc::clone(requirements), occurrences).unwrap();
    let selections = bindings
        .iter()
        .map(|(position, _, selection)| {
            let occurrence = ExtensionSignatureProviderSelectionOccurrence::new(
                *position,
                Arc::clone(selection),
            );
            Arc::new(occurrence.unwrap())
        })
        .collect();
    Arc::new(ExtensionSignatureProviderContext::new(Arc::new(selectors), selections).unwrap())
}
