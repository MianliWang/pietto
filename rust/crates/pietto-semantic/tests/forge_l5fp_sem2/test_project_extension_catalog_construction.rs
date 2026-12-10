//! `tests/test_project_extension_catalog_construction.py`: catalog
//! construction refusals and forged metadata. Set collections
//! (`INVALID_ENTRY_COLLECTION`/`INVALID_COMPLETENESS_COLLECTION`), the
//! argument-less constructors (`TypeError`) and frozen assignment are
//! type-enforced (Q1): `&[_ExtensionCatalogEntry]`,
//! `&[Arc<ExtensionCatalogCompletenessClaim>]`, Rust struct literals, `Arc`.

use std::sync::Arc;

use pietto_semantic::semantic::extension_catalog::{
    _ExtensionCatalogEntry as Entry, _ExtensionCatalogLookupIdentity as LookupIdentity,
    _construct_extension_catalog, ConstructedExtensionCatalog,
    ExtensionCatalogCompletenessClaim as Claim, ExtensionCatalogCompletenessClaimKind as ClaimKind,
    ExtensionCatalogConstructionResult, ExtensionCatalogDeclarationTypeUse as TypeUse,
    ExtensionCatalogDeclarationTypeUseKind as UseKind, ExtensionCatalogEntryEvidence as Evidence,
    ExtensionCatalogEntryFamily as Family, ExtensionCatalogExposure as Exposure,
    ExtensionCatalogIdentity, ExtensionCatalogLookupScope as Scope,
    ExtensionCatalogMatchability as Matchability, ExtensionCatalogMetadata as Metadata,
    ExtensionCatalogReference as Reference, ExtensionCatalogSchemaVersion::ExtensionCatalogV1,
    ExtensionCatalogSourceOccurrence as Occurrence, ExtensionCatalogSourceProvenance as Provenance,
    ExtensionCatalogStructuralFailureKind as FailureKind, ExtensionCatalogTarget,
    ExtensionScalarFunctionCatalogEntry, PostgreSQLCallableDeclaration, PostgreSQLCallableIdentity,
    PostgreSQLNullCallBehavior, PostgreSQLParallelSafety, PostgreSQLVolatility,
};

use super::common::{assert_extension_signature_predecessor_posture, synthetic_extension_key};
use super::test_project_extension_catalog_types::builtin;
use crate::replace;

fn reference(name: &str) -> Arc<Reference> {
    let identity = Arc::new(ExtensionCatalogIdentity::new("org.example.catalogs", name).unwrap());
    Arc::new(Reference::new(identity, "catalog-release-1").unwrap())
}

/// `_metadata(source_count=...)`: the occurrences name an equal, reconstructed owner.
fn metadata(source_count: i64) -> Arc<Metadata> {
    let owner = reference("synthetic");
    let occurrences = (0..source_count)
        .map(|position| {
            let provenance = Provenance::new(
                "example/upstream",
                &format!("revision-{position}"),
                &format!("sql/source-{position}.sql:declaration"),
                &format!("curation-{position}"),
            )
            .unwrap();
            Arc::new(
                Occurrence::new(reference("synthetic"), position, Arc::new(provenance)).unwrap(),
            )
        })
        .collect();
    let target =
        ExtensionCatalogTarget::new("PostgreSQL", "17.4", "example_extension", "2.0").unwrap();
    Arc::new(Metadata::new(ExtensionCatalogV1, owner, Arc::new(target), occurrences).unwrap())
}

fn text() -> Arc<TypeUse> {
    Arc::new(
        TypeUse::new(
            UseKind::Exact,
            Some(Arc::new(builtin("text").unwrap())),
            None,
            vec![],
        )
        .unwrap(),
    )
}

/// `_scalar_entry(positions)`.
fn scalar_entry(positions: &[i64]) -> Entry {
    let identity =
        PostgreSQLCallableIdentity::new("shared", vec![Arc::new(builtin("text").unwrap())])
            .unwrap();
    let declaration =
        PostgreSQLCallableDeclaration::new("shared", vec![text()], Some(Arc::new(identity)))
            .unwrap();
    let evidence = Evidence::new(
        Matchability::ExactMatchable,
        Exposure::DirectSqlSurface,
        vec![],
        positions.to_vec(),
    )
    .unwrap();
    Entry::ExtensionScalarFunctionCatalogEntry(Arc::new(
        ExtensionScalarFunctionCatalogEntry::new(
            Arc::new(declaration),
            text(),
            PostgreSQLNullCallBehavior::Strict,
            PostgreSQLVolatility::Immutable,
            PostgreSQLParallelSafety::Safe,
            false,
            false,
            false,
            false,
            Arc::new(evidence),
        )
        .unwrap(),
    ))
}

fn construct(
    metadata: &Arc<Metadata>,
    entries: &[Entry],
    claims: &[Arc<Claim>],
) -> ExtensionCatalogConstructionResult {
    _construct_extension_catalog(metadata, entries, claims).unwrap()
}

fn kinds(result: &ExtensionCatalogConstructionResult) -> Vec<FailureKind> {
    result.failures.iter().map(|failure| failure.kind).collect()
}

/// tests/test_project_extension_catalog_construction.py::test_constructed_catalog_is_immutable_and_reconstructed_owner_is_value_exact
#[test]
fn test_constructed_catalog_is_immutable_and_reconstructed_owner_is_value_exact() {
    let (first_metadata, second_metadata) = (metadata(3), metadata(3));
    assert_eq!(
        first_metadata.catalog,
        first_metadata.source_occurrences[0].owner
    );
    assert!(!Arc::ptr_eq(
        &first_metadata.catalog,
        &first_metadata.source_occurrences[0].owner
    ));
    assert_eq!(first_metadata.catalog, second_metadata.catalog);
    assert!(!Arc::ptr_eq(
        &first_metadata.catalog,
        &second_metadata.catalog
    ));
    let artifact = |metadata: &Arc<Metadata>| {
        let result = construct(metadata, &[scalar_entry(&[0])], &[]);
        assert!(result.ok() && result.failures.is_empty());
        result.catalog.unwrap()
    };
    let (first, second) = (artifact(&first_metadata), artifact(&second_metadata));
    assert_eq!(first.entries, second.entries);
    assert_eq!(first.canonical_bytes, second.canonical_bytes);
    assert_eq!(first.content_sha256, second.content_sha256);
    assert_eq!(
        first.metadata.source_occurrences,
        first_metadata.source_occurrences
    );
    let ConstructedExtensionCatalog {
        metadata: _,
        entries: _,
        exact_entry_groups: _,
        completeness_claims: _,
        completeness_groups: _,
        canonical_bytes: _,
        content_sha256: _,
    } = &*first;
}

/// tests/test_project_extension_catalog_construction.py::test_structural_failures_prevent_artifact_bytes_and_preserve_failure_multiplicity
///
/// The `object.__setattr__` forges of the metadata's first occurrence
/// (position 2, a foreign owner) are `replace!(@set ...)` of the occurrence
/// and of the metadata that holds it (no `__post_init__` re-run).
#[test]
fn test_structural_failures_prevent_artifact_bytes_and_preserve_failure_multiplicity() {
    let metadata = metadata(1);
    let identity =
        PostgreSQLCallableIdentity::new("missing", vec![Arc::new(builtin("text").unwrap())])
            .unwrap();
    let scope = Arc::new(
        Scope::new(
            Family::ScalarFunction,
            LookupIdentity::PostgreSQLCallableIdentity(Arc::new(identity)),
        )
        .unwrap(),
    );
    let claim = Arc::new(Claim::new(scope, ClaimKind::Complete, vec![4]).unwrap());
    let result = construct(&metadata, &[scalar_entry(&[3, 3])], &[claim]);
    assert!(!result.ok());
    assert!(result.catalog.is_none());
    assert_eq!(
        kinds(&result),
        [
            FailureKind::EntrySourcePositionOutOfRange,
            FailureKind::EntrySourcePositionOutOfRange,
            FailureKind::CompletenessSourcePositionOutOfRange,
        ]
    );
    assert_eq!(
        result
            .failures
            .iter()
            .map(|failure| failure.source_position)
            .collect::<Vec<_>>(),
        [Some(3), Some(3), Some(4)]
    );
    let occurrence =
        replace!(@set *metadata.source_occurrences[0], position = 2, owner = reference("foreign"));
    let forged =
        Arc::new(replace!(@set *metadata, source_occurrences = vec![Arc::new(occurrence)]));
    let owner_failures = construct(&forged, &[], &[]);
    assert!(owner_failures.catalog.is_none());
    assert_eq!(
        kinds(&owner_failures),
        [
            FailureKind::SourcePositionSequenceMismatch,
            FailureKind::SourceOwnerMismatch
        ]
    );
    let ExtensionCatalogConstructionResult {
        catalog: _,
        failures: _,
    } = owner_failures;
}

/// tests/test_project_extension_catalog_construction.py::test_slice5_remains_private_and_preserves_phase56_and_package_boundaries
///
/// `__all__`, module attribute absence, `package_manifest`'s import list and
/// `package_smoke.py` texts are Python surface (no Rust image).
#[test]
fn test_slice5_remains_private_and_preserves_phase56_and_package_boundaries() {
    assert_extension_signature_predecessor_posture(&synthetic_extension_key(None, None));
}
