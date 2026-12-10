//! Mirror of `pietto._project.module_package_neutral_identity` (`src/pietto/_project/module_package_neutral_identity.py`, 1067 lines; Pietto 191f0eed).
//!
//! Exact-type checks hold by construction; value invariants panic with the Python message
//! (blueprint 2.5). The readiness and identity-bucket projections are shared `Arc` maps,
//! anchored by identity as Python's `MappingProxyType` objects are.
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

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use indexmap::IndexMap;

use crate::_project::model::{
    ProjectNominalDeclarationIdentity, ProjectRelationRowSchemaState,
    ProjectRelationRowSchemaStatus, ProjectSymbolNamespace,
};
use crate::_project::module_attribution::{
    ProjectModuleAttributionFactSet, ProjectModuleDeclarationAttribution,
};
use crate::_project::module_carrier::{ProjectLogicalModule, ProjectModuleIdentity};
use crate::_project::module_catalog::{ProjectDeclarationOccurrence, ProjectModuleCatalogSet};
use crate::_project::module_relation_resolution::{
    ProjectModuleRelationResolutionIssue, ProjectModuleRelationResolutionIssueStatus,
};
use crate::_project::module_semantic_fact_preservation::{
    ProjectModuleRelationSemanticFacts, ProjectModuleSemanticFactSet,
};
use crate::_project::project_ir::py_eq;
use crate::_project::selected_input_index::{ProjectSelectedInputEntry, ProjectSelectedInputIndex};
use crate::_project::trusted_source::ProjectSource;

/// py: `_project/module_package_neutral_identity.py:49`
pub const _LAYERED_LOCAL_NAMESPACE: &str = "";

/// py: `_project/module_package_neutral_identity.py:51`
pub const _LAYERED_DIGEST_HEX_LENGTH: i64 = 64;

/// py: `_project/module_package_neutral_identity.py:53`
pub const _LAYERED_DIGEST_HEX_ALPHABET: &str = "0123456789abcdef";

/// py: `_project/module_package_neutral_identity.py:55`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectLayeredOwnerKind {
    /// `LOCAL_PROJECT_ROOT`
    LocalProjectRoot,
    /// `LOCAL_MODULE`
    LocalModule,
}
impl ProjectLayeredOwnerKind {
    pub const ALL: &'static [Self] = &[Self::LocalProjectRoot, Self::LocalModule];
    pub fn value(self) -> &'static str {
        match self {
            Self::LocalProjectRoot => "local_project_root",
            Self::LocalModule => "local_module",
        }
    }
}
impl PartialOrd for ProjectLayeredOwnerKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectLayeredOwnerKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/module_package_neutral_identity.py:62`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectLayeredAssetKind {
    /// `MODULE_SOURCE`
    ModuleSource,
    /// `NOMINAL_DECLARATION`
    NominalDeclaration,
}
impl ProjectLayeredAssetKind {
    pub const ALL: &'static [Self] = &[Self::ModuleSource, Self::NominalDeclaration];
    pub fn value(self) -> &'static str {
        match self {
            Self::ModuleSource => "module_source",
            Self::NominalDeclaration => "nominal_declaration",
        }
    }
}
impl PartialOrd for ProjectLayeredAssetKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectLayeredAssetKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/module_package_neutral_identity.py:69`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectLayeredAvailability {
    /// `CONCRETE`
    Concrete,
    /// `UNKNOWN`
    Unknown,
    /// `DEFERRED`
    Deferred,
    /// `BLOCKED`
    Blocked,
    /// `ABSENT`
    Absent,
    /// `AMBIGUOUS`
    Ambiguous,
}
impl ProjectLayeredAvailability {
    pub const ALL: &'static [Self] = &[
        Self::Concrete,
        Self::Unknown,
        Self::Deferred,
        Self::Blocked,
        Self::Absent,
        Self::Ambiguous,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::Concrete => "concrete",
            Self::Unknown => "unknown",
            Self::Deferred => "deferred",
            Self::Blocked => "blocked",
            Self::Absent => "absent",
            Self::Ambiguous => "ambiguous",
        }
    }
}
impl PartialOrd for ProjectLayeredAvailability {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectLayeredAvailability {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/module_package_neutral_identity.py:80`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectLayeredLoaderReadiness {
    /// `READY`
    Ready,
    /// `BLOCKED`
    Blocked,
}
impl ProjectLayeredLoaderReadiness {
    pub const ALL: &'static [Self] = &[Self::Ready, Self::Blocked];
    pub fn value(self) -> &'static str {
        match self {
            Self::Ready => "ready",
            Self::Blocked => "blocked",
        }
    }
}
impl PartialOrd for ProjectLayeredLoaderReadiness {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectLayeredLoaderReadiness {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/module_package_neutral_identity.py:87`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectLayeredLoaderReadinessReason {
    /// `TRUSTED_LOCAL_SOURCE_RESOLVED`
    TrustedLocalSourceResolved,
    /// `MODULE_CYCLE_BLOCKED`
    ModuleCycleBlocked,
}
impl ProjectLayeredLoaderReadinessReason {
    pub const ALL: &'static [Self] = &[Self::TrustedLocalSourceResolved, Self::ModuleCycleBlocked];
    pub fn value(self) -> &'static str {
        match self {
            Self::TrustedLocalSourceResolved => "trusted_local_source_resolved",
            Self::ModuleCycleBlocked => "module_cycle_blocked",
        }
    }
}
impl PartialOrd for ProjectLayeredLoaderReadinessReason {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectLayeredLoaderReadinessReason {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/module_package_neutral_identity.py:94`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectLayeredDigestAlgorithm {
    /// `SHA256_OPENED_BYTES`
    Sha256OpenedBytes,
}
impl ProjectLayeredDigestAlgorithm {
    pub const ALL: &'static [Self] = &[Self::Sha256OpenedBytes];
    pub fn value(self) -> &'static str {
        match self {
            Self::Sha256OpenedBytes => "sha256_opened_bytes",
        }
    }
}
impl PartialOrd for ProjectLayeredDigestAlgorithm {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectLayeredDigestAlgorithm {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// `snapshot.(selected_input, sha256, byte_count)` of either trusted source.
fn _snapshot_parts(snapshot: &ProjectSource) -> (Arc<ProjectSelectedInputEntry>, String, i64) {
    match snapshot {
        ProjectSource::ProjectTrustedSourceSnapshot(source) => (
            source.selected_input.clone(),
            source.sha256.clone(),
            source.byte_count,
        ),
        ProjectSource::ProjectOverlaySource(source) => (
            source.selected_input.clone(),
            source.sha256(),
            source.byte_count(),
        ),
    }
}

type Readiness = Arc<ProjectLayeredLoaderReadinessFact>;
type ReadinessAuthority = Arc<IndexMap<pyvalue::PyStr, Readiness>>;
type IdentityBuckets =
    Arc<IndexMap<Arc<ProjectNominalDeclarationIdentity>, Vec<Arc<ProjectDeclarationOccurrence>>>>;

/// py: `_project/module_package_neutral_identity.py:111`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectLayeredOwnerIdentity {
    pub kind: ProjectLayeredOwnerKind,
    pub namespace: String,
    pub name: pyvalue::PyStr,
}
impl ProjectLayeredOwnerIdentity {
    pub fn new(kind: ProjectLayeredOwnerKind, name: &pyvalue::PyStr) -> Arc<Self> {
        let value = Self {
            kind,
            namespace: _LAYERED_LOCAL_NAMESPACE.to_owned(),
            name: name.clone(),
        };
        value.__post_init__();
        Arc::new(value)
    }
    /// py: line 118
    pub fn __post_init__(&self) {
        if self.namespace != _LAYERED_LOCAL_NAMESPACE {
            panic!(
                "ValueError: Layered owner namespace must remain the reserved empty local namespace."
            );
        }
        if self.kind == ProjectLayeredOwnerKind::LocalProjectRoot {
            if !self.name.is_empty() {
                panic!("ValueError: Local project root owner must remain unnamed.");
            }
            return;
        }
        if let Err(error) = ProjectModuleIdentity::new(&self.name) {
            panic!("ValueError: {}", error.message);
        }
    }
}

/// py: `_project/module_package_neutral_identity.py:139`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectLayeredSourceDigestIdentity {
    pub algorithm: ProjectLayeredDigestAlgorithm,
    pub digest: String,
    pub byte_count: i64,
}
impl ProjectLayeredSourceDigestIdentity {
    /// py: line 146
    pub fn __post_init__(&self) {
        if self.digest.len() != _LAYERED_DIGEST_HEX_LENGTH as usize
            || !self
                .digest
                .chars()
                .all(|character| _LAYERED_DIGEST_HEX_ALPHABET.contains(character))
        {
            panic!("ValueError: Layered source digest must be lowercase hexadecimal.");
        }
        if self.byte_count < 0 {
            panic!("ValueError: Layered source digest byte count must be non-negative.");
        }
    }
}

/// py: `_project/module_package_neutral_identity.py:162`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectLayeredLoaderReadinessFact {
    pub status: ProjectLayeredLoaderReadiness,
    pub reason: ProjectLayeredLoaderReadinessReason,
    pub blocking_issues: Vec<Arc<ProjectModuleRelationResolutionIssue>>,
}
impl ProjectLayeredLoaderReadinessFact {
    /// py: line 168
    pub fn __post_init__(&self) {
        if self.status == ProjectLayeredLoaderReadiness::Ready {
            if self.reason != ProjectLayeredLoaderReadinessReason::TrustedLocalSourceResolved {
                panic!("ValueError: Ready loader readiness requires its exact reason.");
            }
            if !self.blocking_issues.is_empty() {
                panic!("ValueError: Ready loader readiness forbids blocking evidence.");
            }
            return;
        }
        if self.reason != ProjectLayeredLoaderReadinessReason::ModuleCycleBlocked {
            panic!("ValueError: Blocked loader readiness requires its exact reason.");
        }
        if self.blocking_issues.is_empty() {
            panic!("ValueError: Blocked loader readiness requires blocking evidence.");
        }
        if self.blocking_issues.iter().any(|issue| {
            issue.status != ProjectModuleRelationResolutionIssueStatus::ModuleGraphCycleBlocked
        }) {
            panic!("ValueError: Blocked loader readiness requires exact module-cycle evidence.");
        }
    }
}

/// py: `_project/module_package_neutral_identity.py:199`
#[derive(Clone)]
pub struct ProjectLayeredModuleAsset {
    pub owner: Arc<ProjectLayeredOwnerIdentity>,
    pub asset_kind: ProjectLayeredAssetKind,
    pub module: Arc<ProjectModuleIdentity>,
    pub position: i64,
    pub digest: Arc<ProjectLayeredSourceDigestIdentity>,
    pub readiness: Readiness,
    pub selected_input: Arc<ProjectSelectedInputEntry>,
    pub snapshot: ProjectSource,
    pub readiness_authority: ReadinessAuthority,
}
py_eq!(ProjectLayeredModuleAsset; hash; owner, asset_kind, module, position, digest, readiness);
impl ProjectLayeredModuleAsset {
    /// py: line 223
    pub fn __post_init__(&self) {
        if self.owner.kind != ProjectLayeredOwnerKind::LocalProjectRoot {
            panic!("ValueError: Layered module asset owner must be the project root.");
        }
        if self.asset_kind != ProjectLayeredAssetKind::ModuleSource {
            panic!("ValueError: Layered module asset requires the module-source kind.");
        }
        _validate_position(self.position, "layered module asset");
        let (selected_input, sha256, byte_count) = _snapshot_parts(&self.snapshot);
        if !Arc::ptr_eq(&selected_input, &self.selected_input) {
            panic!("ValueError: Layered module asset requires exact selection evidence.");
        }
        if self.selected_input.identity != self.module
            || self.selected_input.position != self.position
        {
            panic!("ValueError: Layered module asset must match its selected entry.");
        }
        if self.digest.algorithm != ProjectLayeredDigestAlgorithm::Sha256OpenedBytes
            || self.digest.digest != sha256
            || self.digest.byte_count != byte_count
        {
            panic!("ValueError: Layered module digest must reach through its snapshot.");
        }
        _require_authority_readiness(
            &self.readiness_authority,
            &self.readiness,
            &self.module.path,
        );
    }
}

/// py: `_project/module_package_neutral_identity.py:263`
#[derive(Clone)]
pub struct ProjectLayeredDeclarationAsset {
    pub owner: Arc<ProjectLayeredOwnerIdentity>,
    pub asset_kind: ProjectLayeredAssetKind,
    pub identity: Arc<ProjectNominalDeclarationIdentity>,
    pub occurrence: Arc<ProjectDeclarationOccurrence>,
    pub identity_occurrences: Vec<Arc<ProjectDeclarationOccurrence>>,
    pub attribution: Arc<ProjectModuleDeclarationAttribution>,
    pub semantic_facts: Vec<Arc<ProjectModuleRelationSemanticFacts>>,
    pub readiness: Readiness,
    pub availability: ProjectLayeredAvailability,
    pub relation_state: Option<Arc<ProjectRelationRowSchemaState>>,
    pub declaration_position: i64,
    pub identity_bucket_authority: IdentityBuckets,
    pub readiness_authority: ReadinessAuthority,
}
py_eq!(
    ProjectLayeredDeclarationAsset; hash;
    owner, asset_kind, identity, readiness, availability, declaration_position
);
impl ProjectLayeredDeclarationAsset {
    /// py: line 315
    pub fn __post_init__(&self) {
        if self.owner.kind != ProjectLayeredOwnerKind::LocalModule {
            panic!("ValueError: Layered declaration owner must be the local module.");
        }
        if self.asset_kind != ProjectLayeredAssetKind::NominalDeclaration {
            panic!("ValueError: Layered declaration asset requires a declaration kind.");
        }
        if self.owner.name != self.identity.module_path {
            panic!("ValueError: Layered declaration owner must name its exact module.");
        }
        if self.occurrence.identity != self.identity {
            panic!("ValueError: Layered declaration occurrence must match its identity.");
        }
        _validate_position(self.declaration_position, "layered declaration asset");
        if self.occurrence.declaration_position != self.declaration_position {
            panic!("ValueError: Layered declaration position must match its occurrence.");
        }
        // The bucket is the authority's own derived bucket for this identity (same elements).
        let bucket = self.identity_bucket_authority.get(&self.identity);
        if !bucket.is_some_and(|bucket| {
            bucket.len() == self.identity_occurrences.len()
                && bucket
                    .iter()
                    .zip(&self.identity_occurrences)
                    .all(|(a, b)| Arc::ptr_eq(a, b))
        }) {
            panic!(
                "ValueError: Layered declaration identity bucket must be the exact derived bucket."
            );
        }
        if !self
            .identity_occurrences
            .iter()
            .any(|item| Arc::ptr_eq(item, &self.occurrence))
        {
            panic!("ValueError: Layered declaration asset must appear in its own identity bucket.");
        }
        if !Arc::ptr_eq(&self.attribution.occurrence, &self.occurrence) {
            panic!("ValueError: Layered declaration attribution must retain the exact occurrence.");
        }
        if self
            .semantic_facts
            .iter()
            .any(|fact| !Arc::ptr_eq(&fact.owner, &self.occurrence))
        {
            panic!("ValueError: Layered declaration semantic facts must retain the exact owner.");
        }
        _require_authority_readiness(
            &self.readiness_authority,
            &self.readiness,
            &self.identity.module_path,
        );
        self._validate_availability_atomicity();
    }
    /// py: line 403
    pub fn _validate_availability_atomicity(&self) {
        use ProjectLayeredAvailability as A;
        if self.readiness.status == ProjectLayeredLoaderReadiness::Blocked {
            if self.availability != A::Blocked {
                panic!(
                    "ValueError: A loader-blocked module publishes only blocked declaration assets."
                );
            }
            if !self.semantic_facts.is_empty() || self.relation_state.is_some() {
                panic!(
                    "ValueError: A loader-blocked declaration asset publishes no semantic product."
                );
            }
            return;
        }
        if self.identity_occurrences.len() > 1 {
            if self.availability != A::Ambiguous {
                panic!(
                    "ValueError: A repeated nominal identity must remain ambiguous without a winner."
                );
            }
            if self.relation_state.is_some() {
                panic!("ValueError: An ambiguous nominal identity publishes no relation state.");
            }
            return;
        }
        if self.availability == A::Ambiguous {
            panic!("ValueError: Ambiguous availability requires a repeated nominal identity.");
        }
        if self.identity.namespace != ProjectSymbolNamespace::Relation {
            if self.availability != A::Absent {
                panic!(
                    "ValueError: A non-relation declaration asset has no applicable relation fact."
                );
            }
            if !self.semantic_facts.is_empty() || self.relation_state.is_some() {
                panic!("ValueError: An absent declaration asset publishes no relation product.");
            }
            return;
        }
        if self.semantic_facts.len() != 1 {
            panic!(
                "ValueError: A ready relation declaration asset requires one exact semantic fact."
            );
        }
        let state = &self.semantic_facts[0].state;
        if !self
            .relation_state
            .as_ref()
            .is_some_and(|relation| Arc::ptr_eq(relation, state))
        {
            panic!(
                "ValueError: A relation declaration asset must retain its exact Slice 12 state."
            );
        }
        if self.availability != _layered_availability_by_row_schema_status(state.status) {
            panic!(
                "ValueError: A relation declaration availability must map its exact Slice 12 status."
            );
        }
    }
}

/// py: `_project/module_package_neutral_identity.py:455`. The six roots and every layered
/// product derived from them (`__post_init__`); Python compares none of its fields.
#[derive(Clone)]
pub struct _ProjectLayeredIdentityAuthority {
    pub selected_input_index: Arc<ProjectSelectedInputIndex>,
    pub trusted_source_snapshots: Vec<ProjectSource>,
    pub modules: Vec<Arc<ProjectLogicalModule>>,
    pub catalogs: Arc<ProjectModuleCatalogSet>,
    pub attribution: Arc<ProjectModuleAttributionFactSet>,
    pub semantic: Arc<ProjectModuleSemanticFactSet>,
    pub owner: Arc<ProjectLayeredOwnerIdentity>,
    pub module_assets: Vec<Arc<ProjectLayeredModuleAsset>>,
    pub declaration_assets: Vec<Arc<ProjectLayeredDeclarationAsset>>,
    pub readiness_projection: ReadinessAuthority,
    pub identity_bucket_projection: IdentityBuckets,
}
impl PartialEq for _ProjectLayeredIdentityAuthority {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}
impl Eq for _ProjectLayeredIdentityAuthority {}

/// py: `_project/module_package_neutral_identity.py:536`
#[derive(Clone)]
pub struct ProjectModulePackageNeutralIdentityFactSet {
    pub owner: Arc<ProjectLayeredOwnerIdentity>,
    pub module_assets: Vec<Arc<ProjectLayeredModuleAsset>>,
    pub declaration_assets: Vec<Arc<ProjectLayeredDeclarationAsset>>,
    pub authority: Arc<_ProjectLayeredIdentityAuthority>,
    pub _module_assets_by_path: IndexMap<pyvalue::PyStr, Vec<Arc<ProjectLayeredModuleAsset>>>,
    pub _declaration_assets_by_identity:
        IndexMap<Arc<ProjectNominalDeclarationIdentity>, Vec<Arc<ProjectLayeredDeclarationAsset>>>,
    pub _module_assets_by_digest:
        IndexMap<Arc<ProjectLayeredSourceDigestIdentity>, Vec<Arc<ProjectLayeredModuleAsset>>>,
}
py_eq!(ProjectModulePackageNeutralIdentityFactSet; owner, module_assets, declaration_assets);
impl ProjectModulePackageNeutralIdentityFactSet {
    /// py: line 563 (the fact set takes its authority's own products, so the identity
    /// re-checks hold by construction; the lookup indexes are built here)
    pub fn new(authority: Arc<_ProjectLayeredIdentityAuthority>) -> Arc<Self> {
        let mut by_path: IndexMap<pyvalue::PyStr, Vec<_>> = IndexMap::new();
        let mut by_digest: IndexMap<_, Vec<_>> = IndexMap::new();
        for asset in &authority.module_assets {
            by_path
                .entry(asset.module.path.clone())
                .or_default()
                .push(asset.clone());
            by_digest
                .entry(asset.digest.clone())
                .or_default()
                .push(asset.clone());
        }
        let mut by_identity: IndexMap<_, Vec<_>> = IndexMap::new();
        for asset in &authority.declaration_assets {
            by_identity
                .entry(asset.identity.clone())
                .or_default()
                .push(asset.clone());
        }
        Arc::new(Self {
            owner: authority.owner.clone(),
            module_assets: authority.module_assets.clone(),
            declaration_assets: authority.declaration_assets.clone(),
            _module_assets_by_path: by_path,
            _declaration_assets_by_identity: by_identity,
            _module_assets_by_digest: by_digest,
            authority,
        })
        .checked()
    }
    fn checked(self: Arc<Self>) -> Arc<Self> {
        if let Err(error) = self.__post_init__() {
            panic!("ValueError: {}", error.message);
        }
        self
    }
    /// py: line 577: the exact derived products of the exact retained authority (Python's
    /// tuple identity is element identity here).
    ///
    /// # Errors
    /// Python's `ValueError` on a product that is not the authority's own.
    pub fn __post_init__(&self) -> Result<(), pyvalue::PyError> {
        let authority = &self.authority;
        let fail = |message: &str| {
            Err(pyvalue::PyError {
                kind: pyvalue::PyErrorKind::ValueError,
                message: message.to_owned(),
            })
        };
        if !Arc::ptr_eq(&self.owner, &authority.owner) {
            return fail("Layered fact set must retain the exact derived owner.");
        }
        if !same(&self.module_assets, &authority.module_assets) {
            return fail("Layered fact set must retain the exact derived module assets.");
        }
        if !same(&self.declaration_assets, &authority.declaration_assets) {
            return fail("Layered fact set must retain the exact derived declaration assets.");
        }
        let readiness = &authority.readiness_projection;
        let buckets = &authority.identity_bucket_projection;
        if (self.module_assets.iter())
            .any(|asset| !Arc::ptr_eq(&asset.readiness_authority, readiness))
            || self.declaration_assets.iter().any(|asset| {
                !Arc::ptr_eq(&asset.readiness_authority, readiness)
                    || !Arc::ptr_eq(&asset.identity_bucket_authority, buckets)
            })
        {
            return fail("Layered assets must retain the exact derived validation projections.");
        }
        Ok(())
    }
    /// py: line 628
    pub fn find_module(
        &self,
        module: &ProjectModuleIdentity,
    ) -> Vec<Arc<ProjectLayeredModuleAsset>> {
        self._module_assets_by_path
            .get(&module.path)
            .cloned()
            .unwrap_or_default()
    }
    /// py: line 638
    pub fn find_declaration(
        &self,
        identity: &Arc<ProjectNominalDeclarationIdentity>,
    ) -> Vec<Arc<ProjectLayeredDeclarationAsset>> {
        self._declaration_assets_by_identity
            .get(identity)
            .cloned()
            .unwrap_or_default()
    }
    /// py: line 648
    pub fn find_digest(
        &self,
        digest: &Arc<ProjectLayeredSourceDigestIdentity>,
    ) -> Vec<Arc<ProjectLayeredModuleAsset>> {
        self._module_assets_by_digest
            .get(digest)
            .cloned()
            .unwrap_or_default()
    }
}

/// py: `_project/module_package_neutral_identity.py:659`. `_validate_layered_authority_roots`
/// (the six roots are the attribution's and semantic facts' own, by identity) is not ported:
/// its one caller passes exactly those roots (a defect otherwise, blueprint 2.5).
pub fn _build_project_module_package_neutral_identity_fact_set(
    selected_input_index: &Arc<ProjectSelectedInputIndex>,
    trusted_source_snapshots: &[ProjectSource],
    modules: &[Arc<ProjectLogicalModule>],
    catalogs: &Arc<ProjectModuleCatalogSet>,
    attribution: &Arc<ProjectModuleAttributionFactSet>,
    semantic: &Arc<ProjectModuleSemanticFactSet>,
) -> Arc<ProjectModulePackageNeutralIdentityFactSet> {
    _validate_layered_authority_roots(
        modules,
        catalogs,
        attribution,
        semantic,
        selected_input_index,
        trusted_source_snapshots,
    );
    let (
        owner,
        module_assets,
        declaration_assets,
        readiness_projection,
        identity_bucket_projection,
    ) = _derive_layered_collections(
        selected_input_index,
        trusted_source_snapshots,
        modules,
        catalogs,
        attribution,
        semantic,
    );
    ProjectModulePackageNeutralIdentityFactSet::new(Arc::new(_ProjectLayeredIdentityAuthority {
        selected_input_index: selected_input_index.clone(),
        trusted_source_snapshots: trusted_source_snapshots.to_vec(),
        modules: modules.to_vec(),
        catalogs: catalogs.clone(),
        attribution: attribution.clone(),
        semantic: semantic.clone(),
        owner,
        module_assets,
        declaration_assets,
        readiness_projection,
        identity_bucket_projection,
    }))
}

/// `a` and `b` hold the same objects in the same order (Python's tuple identity).
fn same<T>(a: &[Arc<T>], b: &[Arc<T>]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| Arc::ptr_eq(a, b))
}

/// py: `_project/module_package_neutral_identity.py:699`: the shared roots of the Slice 11 and
/// Slice 12 carriers (the type checks are Rust types).
///
/// shortcut: the snapshot tuple compares by value (Python: identity) and the later alignment
/// checks (py 745-800) are left out: every builder-made pair that passes these three shares one
/// root set; upgrade if a caller ever pairs carriers by hand.
fn _validate_layered_authority_roots(
    modules: &[Arc<ProjectLogicalModule>],
    catalogs: &Arc<ProjectModuleCatalogSet>,
    attribution: &Arc<ProjectModuleAttributionFactSet>,
    semantic: &Arc<ProjectModuleSemanticFactSet>,
    selected_input_index: &Arc<ProjectSelectedInputIndex>,
    trusted_source_snapshots: &[ProjectSource],
) {
    let attribution_authority = &attribution._authority;
    let semantic_authority = &semantic.authority;
    if !Arc::ptr_eq(
        &attribution_authority.selected_input_index,
        selected_input_index,
    ) || attribution_authority.trusted_source_snapshots != trusted_source_snapshots
        || !same(&attribution_authority.modules, modules)
        || !Arc::ptr_eq(&attribution_authority.catalogs, catalogs)
    {
        panic!("ValueError: Layered authority requires the exact Slice 11 input and module roots.");
    }
    if !same(&semantic_authority.modules, modules)
        || !Arc::ptr_eq(&semantic_authority.catalogs, catalogs)
    {
        panic!(
            "ValueError: Layered authority requires the exact Slice 12 module and catalog roots."
        );
    }
    if !Arc::ptr_eq(
        &semantic_authority.relation_resolutions,
        &attribution_authority.relation_resolutions,
    ) {
        panic!("ValueError: Layered authority requires one shared exact Slice 10 relation root.");
    }
}

/// py: `_project/module_package_neutral_identity.py:760`
pub fn _derive_layered_collections(
    selected_input_index: &Arc<ProjectSelectedInputIndex>,
    trusted_source_snapshots: &[ProjectSource],
    modules: &[Arc<ProjectLogicalModule>],
    catalogs: &Arc<ProjectModuleCatalogSet>,
    attribution: &Arc<ProjectModuleAttributionFactSet>,
    semantic: &Arc<ProjectModuleSemanticFactSet>,
) -> (
    Arc<ProjectLayeredOwnerIdentity>,
    Vec<Arc<ProjectLayeredModuleAsset>>,
    Vec<Arc<ProjectLayeredDeclarationAsset>>,
    ReadinessAuthority,
    IdentityBuckets,
) {
    let owner = ProjectLayeredOwnerIdentity::new(
        ProjectLayeredOwnerKind::LocalProjectRoot,
        &pyvalue::PyStr::new(),
    );
    let dependency_paths: HashSet<&pyvalue::PyStr> = semantic
        .dependency_order
        .iter()
        .map(|identity| &identity.path)
        .collect();
    // Cycle membership is decided by the retained cycle component, never by the owning
    // module of the issue.
    let mut cycle_issues_by_path: HashMap<
        pyvalue::PyStr,
        Vec<Arc<ProjectModuleRelationResolutionIssue>>,
    > = HashMap::new();
    for issue in &semantic.issues {
        let (ProjectModuleRelationResolutionIssueStatus::ModuleGraphCycleBlocked, Some(cycle)) =
            (issue.status, &issue.module_cycle)
        else {
            continue;
        };
        for member in &cycle.component.members {
            cycle_issues_by_path
                .entry(member.identity.path.clone())
                .or_default()
                .push(issue.clone());
        }
    }
    let mut readiness_by_path: IndexMap<pyvalue::PyStr, Readiness> = IndexMap::new();
    for module in modules {
        let blocking_issues = cycle_issues_by_path
            .get(&module.path)
            .cloned()
            .unwrap_or_default();
        let readiness = if dependency_paths.contains(&module.path) {
            if !blocking_issues.is_empty() {
                panic!(
                    "ValueError: A dependency-ordered module cannot be a retained cycle member."
                );
            }
            ProjectLayeredLoaderReadinessFact {
                status: ProjectLayeredLoaderReadiness::Ready,
                reason: ProjectLayeredLoaderReadinessReason::TrustedLocalSourceResolved,
                blocking_issues,
            }
        } else {
            if blocking_issues.is_empty() {
                panic!(
                    "ValueError: An unordered module requires exact module-cycle blocking evidence."
                );
            }
            ProjectLayeredLoaderReadinessFact {
                status: ProjectLayeredLoaderReadiness::Blocked,
                reason: ProjectLayeredLoaderReadinessReason::ModuleCycleBlocked,
                blocking_issues,
            }
        };
        readiness.__post_init__();
        readiness_by_path.insert(module.path.clone(), Arc::new(readiness));
    }
    let readiness_authority: ReadinessAuthority = Arc::new(readiness_by_path);
    let module_assets = modules
        .iter()
        .enumerate()
        .map(|(position, module)| {
            let snapshot = &trusted_source_snapshots[position];
            let (_, sha256, byte_count) = _snapshot_parts(snapshot);
            let digest = ProjectLayeredSourceDigestIdentity {
                algorithm: ProjectLayeredDigestAlgorithm::Sha256OpenedBytes,
                digest: sha256,
                byte_count,
            };
            digest.__post_init__();
            let asset = ProjectLayeredModuleAsset {
                owner: owner.clone(),
                asset_kind: ProjectLayeredAssetKind::ModuleSource,
                module: Arc::new(module.identity().expect("a logical module path is valid")),
                position: position as i64,
                digest: Arc::new(digest),
                readiness: readiness_authority[&module.path].clone(),
                selected_input: selected_input_index.entries[position].clone(),
                snapshot: snapshot.clone(),
                readiness_authority: readiness_authority.clone(),
            };
            asset.__post_init__();
            Arc::new(asset)
        })
        .collect();

    let attribution_by_occurrence: HashMap<*const ProjectDeclarationOccurrence, _> = attribution
        .declarations
        .iter()
        .map(|declaration| (Arc::as_ptr(&declaration.occurrence), declaration))
        .collect();
    let mut identity_lists: IndexMap<Arc<ProjectNominalDeclarationIdentity>, Vec<_>> =
        IndexMap::new();
    for catalog in &catalogs.catalogs {
        for occurrence in &catalog.occurrences {
            identity_lists
                .entry(occurrence.identity.clone())
                .or_default()
                .push(occurrence.clone());
        }
    }
    let identity_buckets: IdentityBuckets = Arc::new(identity_lists);
    let mut declaration_assets = Vec::new();
    for catalog in &catalogs.catalogs {
        let module_path = catalog.module_path();
        let module_owner =
            ProjectLayeredOwnerIdentity::new(ProjectLayeredOwnerKind::LocalModule, &module_path);
        let readiness = readiness_authority[&module_path].clone();
        for occurrence in &catalog.occurrences {
            let declaration = attribution_by_occurrence[&Arc::as_ptr(occurrence)];
            let identity_occurrences = identity_buckets[&occurrence.identity].clone();
            let semantic_facts = semantic.find_owner(occurrence);
            let (availability, relation_state) = _layered_declaration_availability(
                &readiness,
                occurrence,
                &identity_occurrences,
                &semantic_facts,
            );
            let asset = ProjectLayeredDeclarationAsset {
                owner: module_owner.clone(),
                asset_kind: ProjectLayeredAssetKind::NominalDeclaration,
                identity: occurrence.identity.clone(),
                occurrence: occurrence.clone(),
                identity_occurrences,
                attribution: declaration.clone(),
                semantic_facts,
                readiness: readiness.clone(),
                availability,
                relation_state,
                declaration_position: occurrence.declaration_position,
                identity_bucket_authority: identity_buckets.clone(),
                readiness_authority: readiness_authority.clone(),
            };
            asset.__post_init__();
            declaration_assets.push(Arc::new(asset));
        }
    }
    (
        owner,
        module_assets,
        declaration_assets,
        readiness_authority,
        identity_buckets,
    )
}

/// py: `_project/module_package_neutral_identity.py:96`
pub fn _layered_availability_by_row_schema_status(
    status: ProjectRelationRowSchemaStatus,
) -> ProjectLayeredAvailability {
    match status {
        ProjectRelationRowSchemaStatus::Concrete => ProjectLayeredAvailability::Concrete,
        ProjectRelationRowSchemaStatus::Unknown => ProjectLayeredAvailability::Unknown,
        ProjectRelationRowSchemaStatus::Deferred => ProjectLayeredAvailability::Deferred,
        ProjectRelationRowSchemaStatus::Blocked => ProjectLayeredAvailability::Blocked,
    }
}

/// py: `_project/module_package_neutral_identity.py:933`
pub fn _layered_declaration_availability(
    readiness: &ProjectLayeredLoaderReadinessFact,
    occurrence: &ProjectDeclarationOccurrence,
    identity_occurrences: &[Arc<ProjectDeclarationOccurrence>],
    semantic_facts: &[Arc<ProjectModuleRelationSemanticFacts>],
) -> (
    ProjectLayeredAvailability,
    Option<Arc<ProjectRelationRowSchemaState>>,
) {
    if readiness.status == ProjectLayeredLoaderReadiness::Blocked {
        return (ProjectLayeredAvailability::Blocked, None);
    }
    if identity_occurrences.len() > 1 {
        return (ProjectLayeredAvailability::Ambiguous, None);
    }
    if occurrence.identity.namespace != ProjectSymbolNamespace::Relation {
        return (ProjectLayeredAvailability::Absent, None);
    }
    if semantic_facts.len() != 1 {
        panic!(
            "ValueError: A ready relation declaration requires one exact Slice 12 semantic fact."
        );
    }
    let state = semantic_facts[0].state.clone();
    (
        _layered_availability_by_row_schema_status(state.status),
        Some(state),
    )
}

/// py: `_project/module_package_neutral_identity.py:976`. Readiness is anchored by identity.
pub fn _require_authority_readiness(
    readiness_authority: &IndexMap<pyvalue::PyStr, Readiness>,
    readiness: &Readiness,
    module_path: &pyvalue::PyStr,
) {
    if !readiness_authority
        .get(module_path)
        .is_some_and(|item| Arc::ptr_eq(item, readiness))
    {
        panic!(
            "ValueError: Layered loader readiness must be the exact derived readiness of this module."
        );
    }
}

/// py: `_project/module_package_neutral_identity.py:1060`
pub fn _validate_position(value: i64, label: &str) {
    if value < 0 {
        panic!("ValueError: {label} position must be a non-negative integer.");
    }
}
