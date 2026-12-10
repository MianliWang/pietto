//! `_pietto_project_extension_inspection._production_context()` and `_inspection(...)` (base
//! `c32efdd`): pgvector and pg_trgm declared by the compiler, four selector-bound requirements.

use std::sync::Arc;

use pietto_capability::_project::extension_catalog_availability::{
    DeclaredExtensionCatalogAvailability, ExtensionCatalogAvailabilityDeclaration,
    ExtensionCatalogAvailabilityOwner, select_extension_catalog,
};
use pietto_capability::_project::extension_catalog_inspection::{
    ExtensionCatalogInspectionFactSet, build_extension_catalog_inspection,
};
use pietto_capability::_project::extension_signature_provider::{
    ExtensionSignatureProviderContext, ExtensionSignatureProviderSelectionOccurrence,
};
use pietto_semantic::semantic::capability_facts::{CapabilityDomain, CapabilityKey};
use pietto_semantic::semantic::capability_profiles::{
    CapabilityRequirementCollection, CapabilityRequirementCollectionIdentity,
    CapabilityRequirementOccurrence,
};
use pietto_semantic::semantic::extension_catalog as ec;
use pietto_semantic::semantic::extension_catalog_pg_trgm::PG_TRGM_V16_POSTGRESQL18_CATALOG;
use pietto_semantic::semantic::extension_catalog_pgvector::PGVECTOR_V086_POSTGRESQL18_CATALOG;
use pietto_semantic::semantic::extension_signature_requirements::{
    ExtensionSignatureRequirementSelector, ExtensionSignatureRequirementSelectorOccurrence,
    ExtensionSignatureRequirementSelectors,
};
use sha2::{Digest, Sha256};

/// `(len(data), hashlib.sha256(data).hexdigest())`.
pub fn sized_sha256(data: &[u8]) -> (usize, String) {
    let digest = Sha256::digest(data);
    (
        data.len(),
        digest.iter().map(|byte| format!("{byte:02x}")).collect(),
    )
}

fn reference(
    kind: ec::ExtensionCatalogTypeReferenceKind,
    name: &str,
    owner: Option<&str>,
) -> Arc<ec::ExtensionCatalogTypeReference> {
    Arc::new(ec::ExtensionCatalogTypeReference::new(kind, None, Some(name), owner).unwrap())
}

/// `_scalar_scope(name, *inputs)`.
fn scalar_scope(
    name: &str,
    inputs: &[&Arc<ec::ExtensionCatalogTypeReference>],
) -> Arc<ec::ExtensionCatalogLookupScope> {
    let identity = ec::PostgreSQLCallableIdentity::new(
        name,
        inputs.iter().map(|input| Arc::clone(input)).collect(),
    )
    .unwrap();
    Arc::new(
        ec::ExtensionCatalogLookupScope::new(
            ec::ExtensionCatalogEntryFamily::ScalarFunction,
            ec::_ExtensionCatalogLookupIdentity::PostgreSQLCallableIdentity(Arc::new(identity)),
        )
        .unwrap(),
    )
}

/// `_key(name, extension=...)`.
fn key(name: &str, extension: &str) -> Arc<CapabilityKey> {
    Arc::new(
        CapabilityKey::new(
            CapabilityDomain::ExtensionSignature,
            Some(name),
            Some("exact signature"),
            &["semantic", "text", "only"],
            Some("typed selector is separate"),
            Some("postgresql"),
            Some(extension),
        )
        .unwrap(),
    )
}

/// `_production_context()`.
pub fn production_context() -> Arc<ExtensionSignatureProviderContext> {
    let (pgvector, pg_trgm) = (
        Arc::clone(&PGVECTOR_V086_POSTGRESQL18_CATALOG),
        Arc::clone(&PG_TRGM_V16_POSTGRESQL18_CATALOG),
    );
    let availability = Arc::new(
        DeclaredExtensionCatalogAvailability::new(
            [&pgvector, &pg_trgm]
                .into_iter()
                .zip(0..)
                .map(|(catalog, position)| {
                    Arc::new(
                        ExtensionCatalogAvailabilityDeclaration::new(
                            ExtensionCatalogAvailabilityOwner::Compiler,
                            position,
                            Arc::clone(catalog),
                            None,
                        )
                        .unwrap(),
                    )
                })
                .collect(),
        )
        .unwrap(),
    );
    let vector_selection =
        select_extension_catalog(&availability, &pgvector.metadata.target, None).unwrap();
    let trgm_selection =
        select_extension_catalog(&availability, &pg_trgm.metadata.target, None).unwrap();
    let identity = Arc::new(
        CapabilityRequirementCollectionIdentity::new("consumer", "production-golden").unwrap(),
    );
    let keys = [
        key("pgvector direct", "vector"),
        key("pg_trgm direct", "pg_trgm"),
        key("pg_trgm unmodeled", "pg_trgm"),
        key("pg_trgm support", "pg_trgm"),
    ];
    let requirements = Arc::new(
        CapabilityRequirementCollection::new(
            Arc::clone(&identity),
            keys.into_iter()
                .zip(0..)
                .map(|(key, position)| {
                    Arc::new(
                        CapabilityRequirementOccurrence::new(Arc::clone(&identity), position, key)
                            .unwrap(),
                    )
                })
                .collect(),
        )
        .unwrap(),
    );
    let vector = reference(
        ec::ExtensionCatalogTypeReferenceKind::ExtensionNative,
        "vector",
        Some("vector"),
    );
    let text = reference(
        ec::ExtensionCatalogTypeReferenceKind::PostgresBuiltin,
        "text",
        None,
    );
    let bindings = [
        (
            scalar_scope("l2_distance", &[&vector, &vector]),
            vector_selection,
        ),
        (
            scalar_scope("similarity", &[&text, &text]),
            Arc::clone(&trgm_selection),
        ),
        (
            scalar_scope("show_trgm", &[&text]),
            Arc::clone(&trgm_selection),
        ),
        (
            scalar_scope("similarity_op", &[&text, &text]),
            trgm_selection,
        ),
    ];
    let selectors = ExtensionSignatureRequirementSelectors::new(
        requirements,
        bindings
            .iter()
            .zip(0..)
            .map(|((scope, _), position)| {
                Arc::new(
                    ExtensionSignatureRequirementSelectorOccurrence::new(
                        position,
                        Arc::new(ExtensionSignatureRequirementSelector {
                            scope: Arc::clone(scope),
                        }),
                    )
                    .unwrap(),
                )
            })
            .collect(),
    )
    .unwrap();
    Arc::new(
        ExtensionSignatureProviderContext::new(
            Arc::new(selectors),
            bindings
                .iter()
                .zip(0..)
                .map(|((_, selection), position)| {
                    Arc::new(
                        ExtensionSignatureProviderSelectionOccurrence::new(
                            position,
                            Arc::clone(selection),
                        )
                        .unwrap(),
                    )
                })
                .collect(),
        )
        .unwrap(),
    )
}

/// `_inspection(context)`.
pub fn inspection(
    context: &Arc<ExtensionSignatureProviderContext>,
) -> Arc<ExtensionCatalogInspectionFactSet> {
    build_extension_catalog_inspection(context).unwrap()
}

/// `EXPECTED_INSPECTION`: the production fact set's canonical bytes.
pub const EXPECTED_INSPECTION: (usize, &str) = (
    540_042,
    "7710033bd7b1b939bee3f3da1f4d354b7d53db385a36e61f538bc4aacf8fb4ce",
);
/// `EXPECTED_PGVECTOR` and `EXPECTED_PG_TRGM`.
pub const EXPECTED_PGVECTOR: (usize, &str) = (
    993_469,
    "686e68fe9d60c20cb276e2b26007d310ff8877a5b4a8274e5c9194116fa74654",
);
pub const EXPECTED_PG_TRGM: (usize, &str) = (
    216_386,
    "09eb10a0660a05ca180d43a23f1eda7aaf4b6198f5de249591317194cc9576b7",
);
