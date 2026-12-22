//! Mirror of `pietto._project.module_inspection` (`src/pietto/_project/module_inspection.py`, 2869 lines; Pietto 191f0eed).
//!
//! Exact-type checks hold by construction and are dropped (`_require_tuple`, `_require_text`,
//! `_require_optional_text`, `_frozen_bucket_mapping`). Each inspected carrier has one
//! constructor, its `_derive_*` function, which copies the fields from the retained fact, so
//! the "must mirror its exact fact/request/asset" re-checks, the positions copied from
//! validated upstream facts and `_validate_inspection_authority_roots` (its one caller passes
//! the attribution's, semantic and layered roots, by identity) hold by construction and are
//! not ported (blueprint 2.5: a failure is a defect). Every serialized integer still passes
//! `_integer`'s non-negative check. Value invariants that read data (a nested type kind, the
//! issue vocabulary, readiness cycles against the graph component, non-empty components)
//! panic with the Python message prefixed by the exception name.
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

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::{Arc, LazyLock, OnceLock};

use indexmap::IndexMap;
use pietto_observe::_project::module_pure_boundary::{
    PURE_ABSENT, ProjectPureDocument, ProjectPureField, ProjectPureRecord, ProjectPureStatus,
    ProjectPureValue, evaluate_pure_document, pure_boolean, pure_enumeration, pure_integer,
    pure_text,
};

use crate::_project::model::{
    ProjectDeclarationOccurrenceIdentity, ProjectModuleRowFieldIdentity, ProjectModuleRowFieldKind,
    ProjectNominalDeclarationIdentity, ProjectRelationRowSchemaReason,
    ProjectRelationRowSchemaStatus, ProjectResolvedTypeKind, ProjectRowFieldNullability,
    ProjectRowResultRole, ProjectSymbolKind, ProjectSymbolNamespace,
};
use crate::_project::module_attribution::{
    ProjectModuleAttributionFactSet, ProjectModuleDependencyFact, ProjectModuleDependencyKind,
    ProjectModuleOriginPath, ProjectModuleProjectionKind, ProjectModuleReferenceRole,
    ProjectModuleRelationLineage,
};
use crate::_project::module_bindings::{
    ProjectModuleBindingEnvironment, ProjectModuleBindingEnvironmentSet,
    ProjectModuleBindingIssueStatus, ProjectModuleImportRequest,
};
use crate::_project::module_carrier::{ProjectLogicalModule, ProjectModuleIdentity};
use crate::_project::module_catalog::{ProjectDeclarationOccurrence, ProjectModuleCatalogSet};
use crate::_project::module_exports::{
    ProjectModuleExportEntryOrigin, ProjectModuleExportIssueStatus, ProjectModuleExportRequest,
    ProjectModuleExportSurface, ProjectModuleExportSurfaceSet,
};
use crate::_project::module_graph::{
    ProjectModuleGraph, ProjectModuleGraphIssueStatus, ProjectModuleStronglyConnectedComponent,
};
use crate::_project::module_package_neutral_identity::{
    ProjectLayeredAvailability, ProjectLayeredDeclarationAsset, ProjectLayeredLoaderReadiness,
    ProjectLayeredLoaderReadinessFact, ProjectLayeredLoaderReadinessReason,
    ProjectLayeredModuleAsset, ProjectLayeredOwnerIdentity, ProjectLayeredSourceDigestIdentity,
    ProjectModulePackageNeutralIdentityFactSet,
};
use crate::_project::module_relation_resolution::{
    ProjectModuleRelationResolutionIssueStatus, ProjectModuleRelationResolutionSet,
    ProjectResolvedModuleRelationReference,
};
use crate::_project::module_resolution::{
    ProjectModuleTypeReferenceRole, ProjectResolvedModuleSourceShapeReference,
    ProjectResolvedModuleTypeReference, ProjectTypeSourceResolutionIssueStatus,
    ProjectTypeSourceResolutionSet,
};
use crate::_project::module_semantic_fact_preservation::{
    ProjectModuleCandidateBucketStatus, ProjectModuleFactOccurrenceRole,
    ProjectModuleRelationSemanticFacts, ProjectModuleSemanticFactSet,
};
use crate::_project::project_ir::py_eq;

/// py: `_project/module_inspection.py:107`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectInspectionFormat {
    /// `MODULE_INSPECTION_V1`
    ModuleInspectionV1,
}
impl ProjectInspectionFormat {
    pub const ALL: &'static [Self] = &[Self::ModuleInspectionV1];
    pub fn value(self) -> &'static str {
        match self {
            Self::ModuleInspectionV1 => "pietto.module-inspection.v1",
        }
    }
}
impl PartialOrd for ProjectInspectionFormat {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectInspectionFormat {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/module_inspection.py:113`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectInspectionBinding {
    /// `LOCAL_DECLARATION`
    LocalDeclaration,
    /// `IMPORTED_BINDING`
    ImportedBinding,
}
impl ProjectInspectionBinding {
    pub const ALL: &'static [Self] = &[Self::LocalDeclaration, Self::ImportedBinding];
    pub fn value(self) -> &'static str {
        match self {
            Self::LocalDeclaration => "local_declaration",
            Self::ImportedBinding => "imported_binding",
        }
    }
}
impl PartialOrd for ProjectInspectionBinding {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectInspectionBinding {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/module_inspection.py:120`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectInspectionIssueFamily {
    /// `GRAPH`
    Graph,
    /// `TYPE_SOURCE`
    TypeSource,
    /// `RELATION`
    Relation,
}
impl ProjectInspectionIssueFamily {
    pub const ALL: &'static [Self] = &[Self::Graph, Self::TypeSource, Self::Relation];
    pub fn value(self) -> &'static str {
        match self {
            Self::Graph => "graph",
            Self::TypeSource => "type_source",
            Self::Relation => "relation",
        }
    }
}
impl PartialOrd for ProjectInspectionIssueFamily {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectInspectionIssueFamily {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/module_inspection.py:128`
pub static _INSPECTION_ISSUE_STATUS_VALUES: LazyLock<
    IndexMap<ProjectInspectionIssueFamily, BTreeSet<String>>,
> = LazyLock::new(|| {
    fn values<'a>(items: impl Iterator<Item = &'a str>) -> BTreeSet<String> {
        items.map(str::to_owned).collect()
    }
    IndexMap::from([
        (
            ProjectInspectionIssueFamily::Graph,
            values(ProjectModuleGraphIssueStatus::ALL.iter().map(|m| m.value())),
        ),
        (
            ProjectInspectionIssueFamily::TypeSource,
            values(
                ProjectTypeSourceResolutionIssueStatus::ALL
                    .iter()
                    .map(|m| m.value()),
            ),
        ),
        (
            ProjectInspectionIssueFamily::Relation,
            values(
                ProjectModuleRelationResolutionIssueStatus::ALL
                    .iter()
                    .map(|m| m.value()),
            ),
        ),
    ])
});

/// py: `_project/module_inspection.py:146`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectInspectionModuleCycle {
    pub members: Vec<Arc<ProjectModuleIdentity>>,
}
impl ProjectInspectionModuleCycle {
    /// py: line 151
    pub fn new(members: Vec<Arc<ProjectModuleIdentity>>) -> Arc<Self> {
        if members.is_empty() {
            panic!("ValueError: Inspection cycle requires at least one member.");
        }
        Arc::new(Self { members })
    }
}

/// py: `_project/module_inspection.py:160`
#[derive(Debug, Clone)]
pub struct ProjectInspectionReadiness {
    pub status: ProjectLayeredLoaderReadiness,
    pub reason: ProjectLayeredLoaderReadinessReason,
    pub cycles: Vec<Arc<ProjectInspectionModuleCycle>>,
    pub fact: Arc<ProjectLayeredLoaderReadinessFact>,
}
py_eq!(ProjectInspectionReadiness; hash; status, reason, cycles);

/// py: `_project/module_inspection.py:193`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectInspectionImportEvidence {
    pub target: Arc<ProjectModuleIdentity>,
    pub module_statement_position: i64,
    pub item_position: i64,
}

/// py: `_project/module_inspection.py:210`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectInspectionGraph {
    pub component_members: Vec<Arc<ProjectModuleIdentity>>,
    pub component_is_cyclic: bool,
    pub dependency_targets: Vec<Arc<ProjectModuleIdentity>>,
    pub import_evidence: Vec<Arc<ProjectInspectionImportEvidence>>,
}

/// py: `_project/module_inspection.py:243`
#[derive(Debug, Clone)]
pub struct ProjectInspectionImport {
    pub local_name: String,
    pub namespace: ProjectSymbolNamespace,
    pub declaration_kind: ProjectSymbolKind,
    pub target_module_path: String,
    pub exported_name: String,
    pub module_statement_position: i64,
    pub item_position: i64,
    pub resolved_target: Option<Arc<ProjectNominalDeclarationIdentity>>,
    pub issue_statuses: Vec<ProjectModuleBindingIssueStatus>,
    pub request: Arc<ProjectModuleImportRequest>,
}
py_eq!(ProjectInspectionImport; hash; local_name, namespace, declaration_kind,
    target_module_path, exported_name, module_statement_position, item_position,
    resolved_target, issue_statuses);

/// py: `_project/module_inspection.py:302`
#[derive(Debug, Clone)]
pub struct ProjectInspectionExport {
    pub local_name: String,
    pub namespace: ProjectSymbolNamespace,
    pub declaration_kind: ProjectSymbolKind,
    pub module_statement_position: i64,
    pub item_position: i64,
    pub exposed_name: Option<String>,
    pub entry_origin: Option<ProjectModuleExportEntryOrigin>,
    pub target_identity: Option<Arc<ProjectNominalDeclarationIdentity>>,
    pub issue_statuses: Vec<ProjectModuleExportIssueStatus>,
    pub request: Arc<ProjectModuleExportRequest>,
}
py_eq!(ProjectInspectionExport; hash; local_name, namespace, declaration_kind,
    module_statement_position, item_position, exposed_name, entry_origin, target_identity,
    issue_statuses);

/// py: `_project/module_inspection.py:362`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectInspectionRowField {
    pub name: String,
    pub nullability: ProjectRowFieldNullability,
    pub result_role: ProjectRowResultRole,
}

/// py: `_project/module_inspection.py:380`
#[derive(Clone)]
pub struct ProjectInspectionDeclaration {
    pub owner: Arc<ProjectLayeredOwnerIdentity>,
    pub identity: Arc<ProjectNominalDeclarationIdentity>,
    pub declaration_position: i64,
    pub availability: ProjectLayeredAvailability,
    pub occurrence_count: i64,
    pub occurrence_index: i64,
    pub relation_status: Option<ProjectRelationRowSchemaStatus>,
    pub relation_reason: Option<ProjectRelationRowSchemaReason>,
    pub row_fields: Vec<Arc<ProjectInspectionRowField>>,
    pub asset: Arc<ProjectLayeredDeclarationAsset>,
}
py_eq!(ProjectInspectionDeclaration; owner, identity, declaration_position, availability,
    occurrence_count, occurrence_index, relation_status, relation_reason, row_fields);

/// py: `_project/module_inspection.py:452`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectInspectionOriginHop {
    pub import_target_module_path: String,
    pub import_exported_name: String,
    pub import_module_statement_position: i64,
    pub import_item_position: i64,
    pub facade_module_path: pyvalue::PyStr,
    pub facade_exposed_name: String,
    pub facade_origin: ProjectModuleExportEntryOrigin,
    pub target_identity: Arc<ProjectNominalDeclarationIdentity>,
}

/// py: `_project/module_inspection.py:480`
#[derive(Debug, Clone)]
pub struct ProjectInspectionOrigin {
    pub namespace: ProjectSymbolNamespace,
    pub declaration_kind: ProjectSymbolKind,
    pub local_name: String,
    pub binding: ProjectInspectionBinding,
    pub target_module_path: pyvalue::PyStr,
    pub target_declaration_position: i64,
    pub target_declared_name: String,
    pub hops: Vec<Arc<ProjectInspectionOriginHop>>,
    pub path: Arc<ProjectModuleOriginPath>,
}
py_eq!(ProjectInspectionOrigin; hash; namespace, declaration_kind, local_name, binding,
    target_module_path, target_declaration_position, target_declared_name, hops);

/// py: `_project/module_inspection.py:533`
#[derive(Debug, Clone)]
pub struct ProjectInspectionDependency {
    pub kind: ProjectModuleDependencyKind,
    pub reference_owner_declaration_position: i64,
    pub reference_role: ProjectModuleReferenceRole,
    pub reference_member_position: i64,
    pub target_declaration: Option<Arc<ProjectDeclarationOccurrenceIdentity>>,
    pub target_row_field: Option<Arc<ProjectModuleRowFieldIdentity>>,
    pub fact: Arc<ProjectModuleDependencyFact>,
}
py_eq!(ProjectInspectionDependency; hash; kind, reference_owner_declaration_position,
    reference_role, reference_member_position, target_declaration, target_row_field);

/// py: `_project/module_inspection.py:585`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectInspectionLineageHop {
    pub projection_kind: ProjectModuleProjectionKind,
    pub output_field_name: String,
    pub upstream_field_name: String,
}

/// py: `_project/module_inspection.py:602`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectInspectionLineagePath {
    pub root_module_path: pyvalue::PyStr,
    pub root_owner_declaration_position: i64,
    pub root_field_position: i64,
    pub root_field_name: String,
    pub hops: Vec<Arc<ProjectInspectionLineageHop>>,
}

/// py: `_project/module_inspection.py:629`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectInspectionFieldLineage {
    pub kind: ProjectModuleRowFieldKind,
    pub field_position: i64,
    pub name: String,
    pub paths: Vec<Arc<ProjectInspectionLineagePath>>,
}

/// py: `_project/module_inspection.py:652`
#[derive(Debug, Clone)]
pub struct ProjectInspectionRowLineage {
    pub owner_declaration_position: i64,
    pub status: ProjectRelationRowSchemaStatus,
    pub reason: ProjectRelationRowSchemaReason,
    pub fields: Vec<Arc<ProjectInspectionFieldLineage>>,
    pub lineage: Arc<ProjectModuleRelationLineage>,
}
py_eq!(ProjectInspectionRowLineage; hash; owner_declaration_position, status, reason, fields);

/// py: `_project/module_inspection.py:690`
#[derive(Debug, Clone)]
pub struct ProjectInspectionTypeResolution {
    pub owner_declaration_position: i64,
    pub role: ProjectModuleTypeReferenceRole,
    pub member_position: i64,
    pub direct_kind: ProjectResolvedTypeKind,
    pub canonical_kind: ProjectResolvedTypeKind,
    pub canonical_name: String,
    pub canonical_target: Option<Arc<ProjectNominalDeclarationIdentity>>,
    pub alias_chain: Arc<[Arc<ProjectNominalDeclarationIdentity>]>,
    pub resolution: Arc<ProjectResolvedModuleTypeReference>,
}
py_eq!(ProjectInspectionTypeResolution; hash; owner_declaration_position, role,
    member_position, direct_kind, canonical_kind, canonical_name, canonical_target,
    alias_chain);
impl ProjectInspectionTypeResolution {
    /// py: line 711 (`__post_init__`), its kind half (py 720-724; the `type(...)` checks are
    /// Rust types).
    ///
    /// shortcut: the mirror of the exact Slice 9 fact (py 738-748) is the builder's own
    /// derivation; port it when a caller other than the builder makes one.
    pub fn __post_init__(&self) {
        if self.direct_kind == ProjectResolvedTypeKind::NestedRelation
            || self.canonical_kind == ProjectResolvedTypeKind::NestedRelation
        {
            panic!("ValueError: Inspection type resolution never names a nested type.");
        }
    }
}

/// py: `_project/module_inspection.py:752`
#[derive(Debug, Clone)]
pub struct ProjectInspectionSourceShapeResolution {
    pub owner_declaration_position: i64,
    pub target_identity: Arc<ProjectNominalDeclarationIdentity>,
    pub resolution: Arc<ProjectResolvedModuleSourceShapeReference>,
}
py_eq!(ProjectInspectionSourceShapeResolution; hash; owner_declaration_position,
    target_identity);

/// py: `_project/module_inspection.py:783`
#[derive(Debug, Clone)]
pub struct ProjectInspectionRelationResolution {
    pub owner_declaration_position: i64,
    pub local_name: String,
    pub target_identity: Arc<ProjectNominalDeclarationIdentity>,
    pub resolution: Arc<ProjectResolvedModuleRelationReference>,
}
py_eq!(ProjectInspectionRelationResolution; hash; owner_declaration_position, local_name,
    target_identity);

/// py: `_project/module_inspection.py:818`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectInspectionLetBinding {
    pub binding_ordinal: i64,
    pub has_value_type: bool,
}

/// py: `_project/module_inspection.py:833`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectInspectionSelect {
    pub selected_output_ordinal: i64,
    pub output_name: Option<String>,
}

/// py: `_project/module_inspection.py:847`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectInspectionClauseDependency {
    pub role: ProjectModuleFactOccurrenceRole,
    pub source_ordinal: i64,
    pub status: ProjectModuleCandidateBucketStatus,
}

/// py: `_project/module_inspection.py:865`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectInspectionWindowOutput {
    pub selected_output_ordinal: i64,
    pub output_name: Option<String>,
    pub status: ProjectModuleCandidateBucketStatus,
}

/// py: `_project/module_inspection.py:882`
#[derive(Clone)]
pub struct ProjectInspectionSemanticFacts {
    pub owner_declaration_position: i64,
    pub status: ProjectRelationRowSchemaStatus,
    pub reason: ProjectRelationRowSchemaReason,
    pub let_bindings: Vec<Arc<ProjectInspectionLetBinding>>,
    pub selects: Vec<Arc<ProjectInspectionSelect>>,
    pub clause_dependencies: Vec<Arc<ProjectInspectionClauseDependency>>,
    pub window_outputs: Vec<Arc<ProjectInspectionWindowOutput>>,
    pub facts: Arc<ProjectModuleRelationSemanticFacts>,
}
py_eq!(ProjectInspectionSemanticFacts; owner_declaration_position, status, reason,
    let_bindings, selects, clause_dependencies, window_outputs);

/// py: `_project/module_inspection.py:940`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectInspectionIssue {
    pub family: ProjectInspectionIssueFamily,
    pub status: String,
    pub local_name: Option<String>,
}
impl ProjectInspectionIssue {
    /// py: line 947
    pub fn new(
        family: ProjectInspectionIssueFamily,
        status: &str,
        local_name: Option<String>,
    ) -> Arc<Self> {
        if !_INSPECTION_ISSUE_STATUS_VALUES[&family].contains(status) {
            panic!("ValueError: Inspection issue status must belong to its family.");
        }
        Arc::new(Self {
            family,
            status: status.to_owned(),
            local_name,
        })
    }
}

/// py: `_project/module_inspection.py:959`
#[derive(Clone)]
pub struct ProjectModuleInspectionRecord {
    pub module: Arc<ProjectModuleIdentity>,
    pub position: i64,
    pub digest: Arc<ProjectLayeredSourceDigestIdentity>,
    pub readiness: Arc<ProjectInspectionReadiness>,
    pub graph: Arc<ProjectInspectionGraph>,
    pub imports: Vec<Arc<ProjectInspectionImport>>,
    pub exports: Vec<Arc<ProjectInspectionExport>>,
    pub declarations: Vec<Arc<ProjectInspectionDeclaration>>,
    pub origins: Vec<Arc<ProjectInspectionOrigin>>,
    pub dependencies: Vec<Arc<ProjectInspectionDependency>>,
    pub row_lineage: Vec<Arc<ProjectInspectionRowLineage>>,
    pub type_resolutions: Vec<Arc<ProjectInspectionTypeResolution>>,
    pub source_shape_resolutions: Vec<Arc<ProjectInspectionSourceShapeResolution>>,
    pub relation_resolutions: Vec<Arc<ProjectInspectionRelationResolution>>,
    pub semantic_facts: Vec<Arc<ProjectInspectionSemanticFacts>>,
    pub issues: Vec<Arc<ProjectInspectionIssue>>,
    pub asset: Arc<ProjectLayeredModuleAsset>,
}
py_eq!(ProjectModuleInspectionRecord; module, position, digest, readiness, graph, imports,
    exports, declarations, origins, dependencies, row_lineage, type_resolutions,
    source_shape_resolutions, relation_resolutions, semantic_facts, issues);
impl ProjectModuleInspectionRecord {
    /// py: line 980 (the data-reading invariant; the asset mirror holds by construction)
    pub fn __post_init__(&self) {
        let component = &self.graph.component_members;
        if self.readiness.cycles.iter().any(|cycle| {
            !cycle
                .members
                .iter()
                .map(|m| &m.path)
                .eq(component.iter().map(|m| &m.path))
        }) {
            panic!(
                "ValueError: Inspected readiness cycles must be the module's own graph component."
            );
        }
    }
}

/// py: `_project/module_inspection.py:1058`
#[derive(Clone, PartialEq, Eq)]
pub struct ProjectModuleInspection {
    pub format: ProjectInspectionFormat,
    pub owner: Arc<ProjectLayeredOwnerIdentity>,
    pub modules: Vec<Arc<ProjectModuleInspectionRecord>>,
}
impl ProjectModuleInspection {
    /// py: line 1065 (`__post_init__`; the format marker and owner checks are Rust types: one
    /// format variant, an owner `Arc`).
    pub fn __post_init__(&self) {
        if (self.modules.iter().enumerate())
            .any(|(position, record)| record.position != position as i64)
        {
            panic!("ValueError: Inspection modules must follow selected-input order.");
        }
    }
}

/// py: `_project/module_inspection.py:1084`. Every field is `compare=False`, so every two
/// authorities compare equal, as in Python.
#[derive(Clone)]
pub struct _ProjectModuleInspectionAuthority {
    pub modules: Vec<Arc<ProjectLogicalModule>>,
    pub catalogs: Arc<ProjectModuleCatalogSet>,
    pub exports: Arc<ProjectModuleExportSurfaceSet>,
    pub bindings: Arc<ProjectModuleBindingEnvironmentSet>,
    pub graph: Arc<ProjectModuleGraph>,
    pub type_source_resolutions: Arc<ProjectTypeSourceResolutionSet>,
    pub relation_resolutions: Arc<ProjectModuleRelationResolutionSet>,
    pub attribution: Arc<ProjectModuleAttributionFactSet>,
    pub semantic: Arc<ProjectModuleSemanticFactSet>,
    pub package_identity: Arc<ProjectModulePackageNeutralIdentityFactSet>,
    pub inspection: Arc<ProjectModuleInspection>,
    /// Shared with the fact set, as Python retains the one bytes object; serialized by the first
    /// read (`ProjectModuleInspectionFactSet::canonical_bytes`), since no command reads them and
    /// they hold every alias of every type's chain.
    pub canonical_bytes: Arc<OnceLock<Vec<u8>>>,
}
impl PartialEq for _ProjectModuleInspectionAuthority {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}
impl Eq for _ProjectModuleInspectionAuthority {}

/// py: `_project/module_inspection.py:1179`
#[derive(Clone)]
pub struct ProjectModuleInspectionFactSet {
    pub inspection: Arc<ProjectModuleInspection>,
    pub canonical_bytes: Arc<OnceLock<Vec<u8>>>,
    pub authority: Arc<_ProjectModuleInspectionAuthority>,
    pub _modules_by_path: IndexMap<pyvalue::PyStr, Vec<Arc<ProjectModuleInspectionRecord>>>,
    pub _declarations_by_identity:
        IndexMap<Arc<ProjectNominalDeclarationIdentity>, Vec<Arc<ProjectInspectionDeclaration>>>,
}
// The canonical bytes are a function of the projection.
py_eq!(ProjectModuleInspectionFactSet; inspection);
impl ProjectModuleInspectionFactSet {
    /// py: line 1200 `__post_init__` — the exact derived projection and payload of its
    /// authority, by identity (a value-equal payload can be produced from any projection).
    ///
    /// # Errors
    /// `ValueError` with Python's message for a grafted projection or a forged payload.
    pub fn __post_init__(&self) -> Result<(), pyvalue::PyError> {
        let fail = |message: &str| {
            Err(pyvalue::PyError {
                kind: pyvalue::PyErrorKind::ValueError,
                message: message.to_owned(),
            })
        };
        if !Arc::ptr_eq(&self.inspection, &self.authority.inspection) {
            return fail("Inspection fact set must retain the exact derived projection.");
        }
        if !Arc::ptr_eq(&self.canonical_bytes, &self.authority.canonical_bytes) {
            return fail("Inspection fact set must retain the exact derived canonical bytes.");
        }
        Ok(())
    }
    /// py: line 1200 (the fact set takes its authority's own products, so the identity
    /// re-checks hold by construction; the lookup indexes are built here)
    pub fn new(authority: Arc<_ProjectModuleInspectionAuthority>) -> Arc<Self> {
        let mut modules_by_path: IndexMap<pyvalue::PyStr, Vec<_>> = IndexMap::new();
        let mut declarations_by_identity: IndexMap<_, Vec<_>> = IndexMap::new();
        for record in &authority.inspection.modules {
            modules_by_path
                .entry(record.module.path.clone())
                .or_default()
                .push(record.clone());
            for declaration in &record.declarations {
                declarations_by_identity
                    .entry(declaration.identity.clone())
                    .or_default()
                    .push(declaration.clone());
            }
        }
        Arc::new(Self {
            inspection: authority.inspection.clone(),
            canonical_bytes: authority.canonical_bytes.clone(),
            authority,
            _modules_by_path: modules_by_path,
            _declarations_by_identity: declarations_by_identity,
        })
    }
    /// The canonical payload of the projection.
    pub fn canonical_bytes(&self) -> &Vec<u8> {
        self.canonical_bytes
            .get_or_init(|| _serialize_inspection(&self.inspection))
    }
    /// py: line 1238
    pub fn find_module(
        &self,
        module: &ProjectModuleIdentity,
    ) -> Vec<Arc<ProjectModuleInspectionRecord>> {
        self._modules_by_path
            .get(&module.path)
            .cloned()
            .unwrap_or_default()
    }
    /// py: line 1248
    pub fn find_declaration(
        &self,
        identity: &ProjectNominalDeclarationIdentity,
    ) -> Vec<Arc<ProjectInspectionDeclaration>> {
        self._declarations_by_identity
            .get(identity)
            .cloned()
            .unwrap_or_default()
    }
}

/// py: `_project/module_inspection.py:1259` (with `_ProjectModuleInspectionAuthority`'s
/// `__post_init__`, line 1147: derive the projection; its canonical payload waits for a read)
pub fn _build_project_module_inspection_fact_set(
    modules: &[Arc<ProjectLogicalModule>],
    catalogs: &Arc<ProjectModuleCatalogSet>,
    exports: &Arc<ProjectModuleExportSurfaceSet>,
    bindings: &Arc<ProjectModuleBindingEnvironmentSet>,
    graph: &Arc<ProjectModuleGraph>,
    type_source_resolutions: &Arc<ProjectTypeSourceResolutionSet>,
    relation_resolutions: &Arc<ProjectModuleRelationResolutionSet>,
    attribution: &Arc<ProjectModuleAttributionFactSet>,
    semantic: &Arc<ProjectModuleSemanticFactSet>,
    package_identity: &Arc<ProjectModulePackageNeutralIdentityFactSet>,
) -> Arc<ProjectModuleInspectionFactSet> {
    _validate_inspection_authority_roots(
        modules,
        catalogs,
        exports,
        bindings,
        graph,
        type_source_resolutions,
        relation_resolutions,
        attribution,
        semantic,
        package_identity,
    );
    let inspection = _derive_inspection(
        modules,
        exports,
        bindings,
        graph,
        type_source_resolutions,
        relation_resolutions,
        attribution,
        semantic,
        package_identity,
    );
    ProjectModuleInspectionFactSet::new(Arc::new(_ProjectModuleInspectionAuthority {
        modules: modules.to_vec(),
        catalogs: catalogs.clone(),
        exports: exports.clone(),
        bindings: bindings.clone(),
        graph: graph.clone(),
        type_source_resolutions: type_source_resolutions.clone(),
        relation_resolutions: relation_resolutions.clone(),
        attribution: attribution.clone(),
        semantic: semantic.clone(),
        package_identity: package_identity.clone(),
        inspection,
        canonical_bytes: Arc::new(OnceLock::new()),
    }))
}

/// py: `_project/module_inspection.py:1292`: the ten settled roots are one aligned exact
/// authority root set (the `type(...)` checks are Rust types).
///
/// shortcut: the Slice 10 `dependency_order` / `issues` identity check (py 1366) is left out:
/// both are plain `Vec`s here with no object identity to compare; the builders share them by value.
#[allow(clippy::too_many_arguments)] // Python's ten roots
fn _validate_inspection_authority_roots(
    modules: &[Arc<ProjectLogicalModule>],
    catalogs: &Arc<ProjectModuleCatalogSet>,
    exports: &Arc<ProjectModuleExportSurfaceSet>,
    bindings: &Arc<ProjectModuleBindingEnvironmentSet>,
    graph: &Arc<ProjectModuleGraph>,
    type_source_resolutions: &Arc<ProjectTypeSourceResolutionSet>,
    relation_resolutions: &Arc<ProjectModuleRelationResolutionSet>,
    attribution: &Arc<ProjectModuleAttributionFactSet>,
    semantic: &Arc<ProjectModuleSemanticFactSet>,
    package_identity: &Arc<ProjectModulePackageNeutralIdentityFactSet>,
) {
    let same = |a: &[Arc<ProjectLogicalModule>]| {
        a.len() == modules.len() && a.iter().zip(modules).all(|(x, y)| Arc::ptr_eq(x, y))
    };
    let layered = &package_identity.authority;
    if !same(&layered.modules)
        || !Arc::ptr_eq(&layered.catalogs, catalogs)
        || !Arc::ptr_eq(&layered.attribution, attribution)
        || !Arc::ptr_eq(&layered.semantic, semantic)
    {
        panic!(
            "ValueError: Inspection authority requires the exact Slice 13 module, catalog, and sidecar roots."
        );
    }
    let attributed = &attribution._authority;
    if !same(&attributed.modules)
        || !Arc::ptr_eq(&attributed.catalogs, catalogs)
        || !Arc::ptr_eq(&attributed.exports, exports)
        || !Arc::ptr_eq(&attributed.graph, graph)
        || !Arc::ptr_eq(&attributed.type_source_resolutions, type_source_resolutions)
        || !Arc::ptr_eq(&attributed.relation_resolutions, relation_resolutions)
        || !Arc::ptr_eq(&attributed.binding_authority, bindings)
        || !Arc::ptr_eq(&attribution.binding_authority, bindings)
    {
        panic!("ValueError: Inspection authority requires the exact Slice 11 roots.");
    }
    let semantic_authority = &semantic.authority;
    if !same(&semantic_authority.modules)
        || !Arc::ptr_eq(&semantic_authority.catalogs, catalogs)
        || !Arc::ptr_eq(
            &semantic_authority.relation_resolutions,
            relation_resolutions,
        )
    {
        panic!("ValueError: Inspection authority requires the exact Slice 12 roots.");
    }
    if !Arc::ptr_eq(&attributed.semantic_facts, semantic) {
        panic!(
            "ValueError: Inspection authority requires exact coupled attribution/semantic roots."
        );
    }
    if !Arc::ptr_eq(&graph.binding_authority, bindings) {
        panic!("ValueError: Inspection authority requires the exact Slice 8 root.");
    }
    let relation_environments = &relation_resolutions.environments;
    if semantic.environments.len() != relation_environments.len()
        || (semantic.environments.iter())
            .zip(relation_environments)
            .any(|(item, relation)| !Arc::ptr_eq(&item.resolution_environment, relation))
    {
        panic!("ValueError: Inspection authority requires the exact Slice 10 environments.");
    }
    let count = modules.len();
    if catalogs.catalogs.len() != count
        || exports.surfaces.len() != count
        || bindings.environments.len() != count
        || graph.vertices.len() != count
        || package_identity.module_assets.len() != count
    {
        panic!("ValueError: Inspection authority requires one exact root per module.");
    }
}

/// Append `item` to the bucket of `key`, keeping first-seen key order (`dict.setdefault`).
fn push<K: std::hash::Hash + Eq, V>(map: &mut IndexMap<K, Vec<V>>, key: K, item: V) {
    map.entry(key).or_default().push(item);
}

/// py: `_project/module_inspection.py:1456` (`catalogs` is not read)
pub fn _derive_inspection(
    modules: &[Arc<ProjectLogicalModule>],
    exports: &Arc<ProjectModuleExportSurfaceSet>,
    bindings: &Arc<ProjectModuleBindingEnvironmentSet>,
    graph: &Arc<ProjectModuleGraph>,
    type_source_resolutions: &Arc<ProjectTypeSourceResolutionSet>,
    relation_resolutions: &Arc<ProjectModuleRelationResolutionSet>,
    attribution: &Arc<ProjectModuleAttributionFactSet>,
    semantic: &Arc<ProjectModuleSemanticFactSet>,
    package_identity: &Arc<ProjectModulePackageNeutralIdentityFactSet>,
) -> Arc<ProjectModuleInspection> {
    let mut component_by_path: HashMap<
        &pyvalue::PyStr,
        (
            &Arc<ProjectModuleStronglyConnectedComponent>,
            Vec<Arc<ProjectModuleIdentity>>,
            bool,
        ),
    > = HashMap::new();
    for component in &graph.components {
        let members: Vec<_> = component
            .members
            .iter()
            .map(|m| m.identity.clone())
            .collect();
        let is_cyclic = component.is_cyclic();
        for member in &component.members {
            component_by_path.insert(
                &member.identity.path,
                (component, members.clone(), is_cyclic),
            );
        }
    }

    let mut evidence_by_path: IndexMap<&pyvalue::PyStr, Vec<_>> = IndexMap::new();
    for edge in &graph.evidence_edges {
        push(
            &mut evidence_by_path,
            &edge.origin.identity.path,
            Arc::new(ProjectInspectionImportEvidence {
                target: edge.target.identity.clone(),
                module_statement_position: edge.request.module_statement_position,
                item_position: edge.request.item_position,
            }),
        );
    }

    let mut declaration_assets_by_path: IndexMap<&pyvalue::PyStr, Vec<_>> = IndexMap::new();
    for asset in &package_identity.declaration_assets {
        push(
            &mut declaration_assets_by_path,
            &asset.identity.module_path,
            asset.clone(),
        );
    }
    let occurrence_positions = _derive_occurrence_positions(&package_identity.declaration_assets);

    // Relation lets and table-function inputs are block-local owners, not declarations: this
    // declaration-level projection leaves every fact one owns or targets out.
    let mut origins_by_path: IndexMap<&pyvalue::PyStr, Vec<_>> = IndexMap::new();
    for origin in &attribution.origins {
        if !origin.target_occurrence.block_local() {
            push(
                &mut origins_by_path,
                &origin.owning_module_path,
                origin.clone(),
            );
        }
    }
    let mut dependencies_by_path: IndexMap<&pyvalue::PyStr, Vec<_>> = IndexMap::new();
    for fact in &attribution.dependencies {
        if !_touches_let(fact) {
            push(
                &mut dependencies_by_path,
                &fact.reference.owner.identity.module_path,
                fact.clone(),
            );
        }
    }
    let mut lineages_by_path: IndexMap<&pyvalue::PyStr, Vec<_>> = IndexMap::new();
    for lineage in &attribution.row_lineages {
        if !lineage.owner.block_local() {
            push(
                &mut lineages_by_path,
                &lineage.owner.identity.module_path,
                lineage.clone(),
            );
        }
    }

    let mut issues_by_path: [IndexMap<&pyvalue::PyStr, Vec<Arc<ProjectInspectionIssue>>>; 3] =
        Default::default();
    for issue in &graph.issues {
        push(
            &mut issues_by_path[0],
            &issue.owning_vertex.identity.path,
            ProjectInspectionIssue::new(
                ProjectInspectionIssueFamily::Graph,
                issue.status.value(),
                None,
            ),
        );
    }
    for issue in &type_source_resolutions.issues {
        push(
            &mut issues_by_path[1],
            &issue.owning_module_path,
            ProjectInspectionIssue::new(
                ProjectInspectionIssueFamily::TypeSource,
                issue.status.value(),
                issue.local_name.clone(),
            ),
        );
    }
    for issue in &relation_resolutions.issues {
        push(
            &mut issues_by_path[2],
            &issue.owning_module_path,
            ProjectInspectionIssue::new(
                ProjectInspectionIssueFamily::Relation,
                issue.status.value(),
                issue.local_name.clone(),
            ),
        );
    }

    fn bucket<'a, V>(map: &'a IndexMap<&pyvalue::PyStr, Vec<V>>, path: &pyvalue::PyStr) -> &'a [V] {
        map.get(path).map_or(&[], Vec::as_slice)
    }
    let records = modules
        .iter()
        .enumerate()
        .map(|(position, module)| {
            let path = &module.path;
            let asset = &package_identity.module_assets[position];
            let (component, component_members, component_is_cyclic) = &component_by_path[path];
            let vertex = &graph.vertices[position];
            let record = ProjectModuleInspectionRecord {
                module: asset.module.clone(),
                position: position as i64,
                digest: asset.digest.clone(),
                readiness: _derive_readiness(&asset.readiness, component, component_members),
                graph: Arc::new(ProjectInspectionGraph {
                    component_members: component_members.clone(),
                    component_is_cyclic: *component_is_cyclic,
                    dependency_targets: graph
                        .outgoing(vertex)
                        .iter()
                        .map(|edge| edge.target.identity.clone())
                        .collect(),
                    import_evidence: bucket(&evidence_by_path, path).to_vec(),
                }),
                imports: _derive_imports(&bindings.environments[position]),
                exports: _derive_exports(&exports.surfaces[position]),
                declarations: _derive_declarations(
                    bucket(&declaration_assets_by_path, path),
                    &occurrence_positions,
                ),
                origins: _derive_origins(bucket(&origins_by_path, path)),
                dependencies: _derive_dependencies(bucket(&dependencies_by_path, path)),
                row_lineage: _derive_row_lineage(bucket(&lineages_by_path, path)),
                type_resolutions: _derive_type_resolutions(type_source_resolutions, path),
                source_shape_resolutions: _derive_source_shape_resolutions(
                    type_source_resolutions,
                    path,
                ),
                relation_resolutions: _derive_relation_resolutions(relation_resolutions, path),
                semantic_facts: _derive_semantic_facts(semantic, path),
                issues: issues_by_path
                    .iter()
                    .flat_map(|family| bucket(family, path).iter().cloned())
                    .collect(),
                asset: asset.clone(),
            };
            if record.graph.component_members.is_empty() {
                panic!("ValueError: Inspection graph requires a non-empty component.");
            }
            record.__post_init__();
            Arc::new(record)
        })
        .collect();
    let inspection = ProjectModuleInspection {
        format: ProjectInspectionFormat::ModuleInspectionV1,
        owner: package_identity.owner.clone(),
        modules: records,
    };
    inspection.__post_init__();
    Arc::new(inspection)
}

/// py: `_project/module_inspection.py:1623`. Every blocking issue keeps one cycle entry; the
/// entries over this module's own component share one cycle over the graph's member list.
pub fn _derive_readiness(
    readiness: &Arc<ProjectLayeredLoaderReadinessFact>,
    component: &Arc<ProjectModuleStronglyConnectedComponent>,
    component_members: &[Arc<ProjectModuleIdentity>],
) -> Arc<ProjectInspectionReadiness> {
    let mut own: Option<Arc<ProjectInspectionModuleCycle>> = None;
    let cycles = readiness
        .blocking_issues
        .iter()
        .map(|issue| {
            let Some(cycle) = &issue.module_cycle else {
                panic!("ValueError: Blocking readiness evidence requires a retained cycle.");
            };
            if !Arc::ptr_eq(&cycle.component, component) {
                return ProjectInspectionModuleCycle::new(
                    cycle
                        .component
                        .members
                        .iter()
                        .map(|m| m.identity.clone())
                        .collect(),
                );
            }
            own.get_or_insert_with(|| ProjectInspectionModuleCycle::new(component_members.to_vec()))
                .clone()
        })
        .collect();
    Arc::new(ProjectInspectionReadiness {
        status: readiness.status,
        reason: readiness.reason,
        cycles,
        fact: readiness.clone(),
    })
}

/// py: `_project/module_inspection.py:1664`. Python keys the lookups by `id(request)`; a
/// request holds its own AST item, so its value identifies it as well.
pub fn _derive_imports(
    environment: &ProjectModuleBindingEnvironment,
) -> Vec<Arc<ProjectInspectionImport>> {
    let resolved: HashMap<&ProjectModuleImportRequest, &Arc<ProjectNominalDeclarationIdentity>> =
        environment
            .bindings
            .iter()
            .map(|binding| (&*binding.request, &binding.target_identity))
            .collect();
    let mut issues: HashMap<&ProjectModuleImportRequest, Vec<ProjectModuleBindingIssueStatus>> =
        HashMap::new();
    for issue in &environment.issues {
        issues
            .entry(&*issue.request)
            .or_default()
            .push(issue.status);
    }
    environment
        .requests
        .iter()
        .map(|request| {
            Arc::new(ProjectInspectionImport {
                local_name: request.identity.local_binding_name.clone(),
                namespace: request.identity.namespace,
                declaration_kind: request.identity.declaration_kind,
                target_module_path: request.target_module_path.clone(),
                exported_name: request.exported_name.clone(),
                module_statement_position: request.module_statement_position,
                item_position: request.item_position,
                resolved_target: resolved.get(&**request).map(|&target| target.clone()),
                issue_statuses: issues.get(&**request).cloned().unwrap_or_default(),
                request: request.clone(),
            })
        })
        .collect()
}

/// py: `_project/module_inspection.py:1692` (request lookups by value, as `_derive_imports`)
pub fn _derive_exports(surface: &ProjectModuleExportSurface) -> Vec<Arc<ProjectInspectionExport>> {
    let entries: HashMap<&ProjectModuleExportRequest, _> = surface
        .entries
        .iter()
        .map(|entry| (&*entry.request, entry))
        .collect();
    let mut issues: HashMap<&ProjectModuleExportRequest, Vec<ProjectModuleExportIssueStatus>> =
        HashMap::new();
    for issue in &surface.issues {
        issues
            .entry(&*issue.request)
            .or_default()
            .push(issue.status);
    }
    surface
        .requests
        .iter()
        .map(|request| {
            let entry = entries.get(&**request);
            Arc::new(ProjectInspectionExport {
                local_name: request.local_name.clone(),
                namespace: request.namespace,
                declaration_kind: request.declaration_kind,
                module_statement_position: request.module_statement_position,
                item_position: request.item_position,
                exposed_name: entry.map(|e| e.exposed_name.clone()),
                entry_origin: entry.map(|e| e.origin),
                target_identity: entry.map(|e| e.target_identity.clone()),
                issue_statuses: issues.get(&**request).cloned().unwrap_or_default(),
                request: request.clone(),
            })
        })
        .collect()
}

/// py: `_project/module_inspection.py:1721`. Index every occurrence inside its own identity
/// bucket once: every occurrence of one nominal identity retains the same bucket, so each
/// distinct identity's bucket is walked exactly once (Python keys buckets and occurrences by
/// `id`; an occurrence holds its own AST definition, so its value identifies it as well).
pub fn _derive_occurrence_positions(
    declaration_assets: &[Arc<ProjectLayeredDeclarationAsset>],
) -> HashMap<&ProjectDeclarationOccurrence, i64> {
    let mut positions = HashMap::new();
    let mut indexed: HashSet<&ProjectNominalDeclarationIdentity> = HashSet::new();
    for asset in declaration_assets {
        if !indexed.insert(&asset.identity) {
            continue;
        }
        for (position, occurrence) in asset.identity_occurrences.iter().enumerate() {
            positions.insert(&**occurrence, position as i64);
        }
    }
    positions
}

/// py: `_project/module_inspection.py:1746`
pub fn _derive_declarations(
    declaration_assets: &[Arc<ProjectLayeredDeclarationAsset>],
    occurrence_positions: &HashMap<&ProjectDeclarationOccurrence, i64>,
) -> Vec<Arc<ProjectInspectionDeclaration>> {
    declaration_assets
        .iter()
        .map(|asset| {
            let Some(&occurrence_index) = occurrence_positions.get(&*asset.occurrence) else {
                panic!("ValueError: Inspected declaration must appear in its own bucket.");
            };
            let state = asset.relation_state.as_ref();
            let row_fields = state
                .and_then(|state| state.schema.as_ref())
                .map(|schema| {
                    schema
                        .fields
                        .values()
                        .map(|field| {
                            Arc::new(ProjectInspectionRowField {
                                name: field.name.clone(),
                                nullability: field.nullability,
                                result_role: field.result_role,
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            Arc::new(ProjectInspectionDeclaration {
                owner: asset.owner.clone(),
                identity: asset.identity.clone(),
                declaration_position: asset.declaration_position,
                availability: asset.availability,
                occurrence_count: asset.identity_occurrences.len() as i64,
                occurrence_index,
                relation_status: state.map(|state| state.status),
                relation_reason: state.map(|state| state.reason),
                row_fields,
                asset: asset.clone(),
            })
        })
        .collect()
}

/// py: `_project/module_inspection.py:1788`
pub fn _derive_origins(
    origin_paths: &[Arc<ProjectModuleOriginPath>],
) -> Vec<Arc<ProjectInspectionOrigin>> {
    origin_paths
        .iter()
        .map(|origin| {
            let target = &origin.target_occurrence;
            Arc::new(ProjectInspectionOrigin {
                namespace: origin.namespace,
                declaration_kind: origin.declaration_kind,
                local_name: origin.local_name.clone(),
                binding: if origin.import_occurrence.is_some() {
                    ProjectInspectionBinding::ImportedBinding
                } else {
                    ProjectInspectionBinding::LocalDeclaration
                },
                target_module_path: target.identity.module_path.clone(),
                target_declaration_position: target.declaration_position,
                target_declared_name: target.identity.declared_name.clone(),
                hops: origin
                    .hops
                    .iter()
                    .map(|hop| {
                        Arc::new(ProjectInspectionOriginHop {
                            import_target_module_path: hop
                                .import_occurrence
                                .target_module_path
                                .clone(),
                            import_exported_name: hop.import_occurrence.exported_name.clone(),
                            import_module_statement_position: hop
                                .import_occurrence
                                .module_statement_position,
                            import_item_position: hop.import_occurrence.item_position,
                            facade_module_path: hop.facade_occurrence.owning_module_path.clone(),
                            facade_exposed_name: hop.facade_occurrence.exposed_name.clone(),
                            facade_origin: hop.facade_origin,
                            target_identity: hop.target_identity.clone(),
                        })
                    })
                    .collect(),
                path: origin.clone(),
            })
        })
        .collect()
}

/// py: `_project/module_inspection.py:1832`
pub fn _derive_dependencies(
    dependency_facts: &[Arc<ProjectModuleDependencyFact>],
) -> Vec<Arc<ProjectInspectionDependency>> {
    dependency_facts
        .iter()
        .map(|fact| {
            let reference = &fact.reference;
            Arc::new(ProjectInspectionDependency {
                kind: fact.kind,
                reference_owner_declaration_position: reference.owner.declaration_position,
                reference_role: reference.role,
                reference_member_position: reference.member_position,
                target_declaration: fact.target_declaration.clone(),
                target_row_field: fact.target_row_field.clone(),
                fact: fact.clone(),
            })
        })
        .collect()
}

/// py: `_project/module_inspection.py:1856`
pub fn _derive_row_lineage(
    relation_lineages: &[Arc<ProjectModuleRelationLineage>],
) -> Vec<Arc<ProjectInspectionRowLineage>> {
    relation_lineages
        .iter()
        .map(|lineage| {
            let fields = lineage
                .fields
                .iter()
                .map(|field_lineage| {
                    let paths = field_lineage
                        .paths
                        .iter()
                        .map(|path| {
                            let root = &path.root_field;
                            Arc::new(ProjectInspectionLineagePath {
                                root_module_path: root.owner.identity.module_path.clone(),
                                root_owner_declaration_position: root.owner.declaration_position,
                                root_field_position: root.field_position,
                                root_field_name: root.name.clone(),
                                hops: path
                                    .hops
                                    .iter()
                                    .map(|hop| {
                                        Arc::new(ProjectInspectionLineageHop {
                                            projection_kind: hop.projection_kind,
                                            output_field_name: hop.output_field.name.clone(),
                                            upstream_field_name: hop.upstream_field.name.clone(),
                                        })
                                    })
                                    .collect(),
                            })
                        })
                        .collect();
                    let field = &field_lineage.field;
                    Arc::new(ProjectInspectionFieldLineage {
                        kind: field.kind,
                        field_position: field.field_position,
                        name: field.name.clone(),
                        paths,
                    })
                })
                .collect();
            Arc::new(ProjectInspectionRowLineage {
                owner_declaration_position: lineage.owner.declaration_position,
                status: lineage.status,
                reason: lineage.reason,
                fields,
                lineage: lineage.clone(),
            })
        })
        .collect()
}

/// py: `_project/module_inspection.py:1907`
pub fn _derive_type_resolutions(
    type_source_resolutions: &ProjectTypeSourceResolutionSet,
    module_path: &pyvalue::PyStr,
) -> Vec<Arc<ProjectInspectionTypeResolution>> {
    let Some(environment) = type_source_resolutions
        .find_module_path(module_path)
        .into_iter()
        .next()
    else {
        return Vec::new();
    };
    environment
        .type_resolutions
        .iter()
        .map(|resolution| {
            // A declared type is written in source, and no source spells a collected
            // relation: the inspection vocabulary keeps its five kinds.
            if resolution.direct_kind == ProjectResolvedTypeKind::NestedRelation
                || resolution.canonical_kind == ProjectResolvedTypeKind::NestedRelation
            {
                panic!("ValueError: Inspection type resolution never names a nested type.");
            }
            let reference = &resolution.reference;
            Arc::new(ProjectInspectionTypeResolution {
                owner_declaration_position: reference.owner.declaration_position,
                role: reference.role,
                member_position: reference.member_position,
                direct_kind: resolution.direct_kind,
                canonical_kind: resolution.canonical_kind,
                canonical_name: resolution.canonical_name.clone(),
                canonical_target: resolution.canonical_target_identity.clone(),
                alias_chain: resolution.alias_chain.clone(),
                resolution: resolution.clone(),
            })
        })
        .collect()
}

/// py: `_project/module_inspection.py:1934`
pub fn _derive_source_shape_resolutions(
    type_source_resolutions: &ProjectTypeSourceResolutionSet,
    module_path: &pyvalue::PyStr,
) -> Vec<Arc<ProjectInspectionSourceShapeResolution>> {
    let Some(environment) = type_source_resolutions
        .find_module_path(module_path)
        .into_iter()
        .next()
    else {
        return Vec::new();
    };
    environment
        .source_shape_resolutions
        .iter()
        .map(|resolution| {
            Arc::new(ProjectInspectionSourceShapeResolution {
                owner_declaration_position: resolution.reference.owner.declaration_position,
                target_identity: resolution.target_symbol.target_identity.clone(),
                resolution: resolution.clone(),
            })
        })
        .collect()
}

/// py: `_project/module_inspection.py:1955`
pub fn _derive_relation_resolutions(
    relation_resolutions: &ProjectModuleRelationResolutionSet,
    module_path: &pyvalue::PyStr,
) -> Vec<Arc<ProjectInspectionRelationResolution>> {
    let Some(environment) = relation_resolutions
        .find_module_path(module_path)
        .into_iter()
        .next()
    else {
        return Vec::new();
    };
    environment
        .resolutions
        .iter()
        .filter(|resolution| {
            !resolution.reference.owner.block_local()
                && !resolution.target_symbol.target_occurrence.block_local()
        })
        .map(|resolution| {
            Arc::new(ProjectInspectionRelationResolution {
                owner_declaration_position: resolution.reference.owner.declaration_position,
                local_name: resolution.target_symbol.local_name.clone(),
                target_identity: resolution.target_symbol.target_identity.clone(),
                resolution: resolution.clone(),
            })
        })
        .collect()
}

/// py: `_project/module_inspection.py:1979`
pub fn _touches_let(dependency_fact: &ProjectModuleDependencyFact) -> bool {
    dependency_fact.reference.owner.block_local()
        || dependency_fact
            .target_declaration
            .as_ref()
            .is_some_and(|t| t.block_local())
        || dependency_fact
            .target_row_field
            .as_ref()
            .is_some_and(|f| f.owner.block_local())
}

/// py: `_project/module_inspection.py:1989`
pub fn _derive_semantic_facts(
    semantic: &ProjectModuleSemanticFactSet,
    module_path: &pyvalue::PyStr,
) -> Vec<Arc<ProjectInspectionSemanticFacts>> {
    let Some(environment) = semantic.find_module_path(module_path).into_iter().next() else {
        return Vec::new();
    };
    environment
        .relation_facts
        .iter()
        .filter(|facts| !facts.owner.block_local())
        .map(|facts| {
            Arc::new(ProjectInspectionSemanticFacts {
                owner_declaration_position: facts.owner.declaration_position,
                status: facts.state.status,
                reason: facts.state.reason,
                let_bindings: facts
                    .let_bindings
                    .iter()
                    .map(|binding| {
                        Arc::new(ProjectInspectionLetBinding {
                            binding_ordinal: binding.binding_ordinal,
                            has_value_type: binding.value_type.is_some(),
                        })
                    })
                    .collect(),
                selects: facts
                    .select_facts
                    .iter()
                    .map(|select| {
                        Arc::new(ProjectInspectionSelect {
                            selected_output_ordinal: select.selected_output_ordinal,
                            output_name: select.output_name.clone(),
                        })
                    })
                    .collect(),
                clause_dependencies: facts
                    .clause_dependencies
                    .iter()
                    .map(|clause| {
                        Arc::new(ProjectInspectionClauseDependency {
                            role: clause.role,
                            source_ordinal: clause.source_ordinal,
                            status: clause.status,
                        })
                    })
                    .collect(),
                window_outputs: facts
                    .window_outputs
                    .iter()
                    .map(|output| {
                        Arc::new(ProjectInspectionWindowOutput {
                            selected_output_ordinal: output.selected_output_ordinal,
                            output_name: output.output_name.clone(),
                            status: output.status,
                        })
                    })
                    .collect(),
                facts: facts.clone(),
            })
        })
        .collect()
}

/// py: `_project/module_inspection.py:2040`. Project the canonical inspection into one
/// portable document value: every enumeration is its declared text, every identity its
/// retained project-relative value.
pub fn _project_pure_document(inspection: &ProjectModuleInspection) -> ProjectPureDocument {
    let mut emitted = Vec::new();
    let e = &mut emitted;
    _record(
        e,
        "inspection",
        vec![
            ("format", _enumeration(inspection.format.value())),
            ("modules", _integer(inspection.modules.len() as i64)),
        ],
    );
    let owner = &inspection.owner;
    _record(
        e,
        "owner",
        vec![
            ("kind", _enumeration(owner.kind.value())),
            ("namespace", _text(&owner.namespace)),
            ("name", _text(&owner.name)),
        ],
    );
    for record in &inspection.modules {
        let module = _integer(record.position);
        _record(
            e,
            "module",
            vec![
                ("module", module.clone()),
                ("path", _text(&record.module.path)),
            ],
        );
        _serialize_digest(e, &module, record);
        _serialize_readiness(e, &module, record);
        _serialize_graph(e, &module, record);
        _serialize_imports(e, &module, record);
        _serialize_exports(e, &module, record);
        _serialize_declarations(e, &module, record);
        _serialize_origins(e, &module, record);
        _serialize_dependencies(e, &module, record);
        _serialize_row_lineage(e, &module, record);
        _serialize_type_resolutions(e, &module, record);
        _serialize_relation_resolutions(e, &module, record);
        _serialize_semantic_facts(e, &module, record);
        _serialize_issues(e, &module, record);
    }
    ProjectPureDocument { records: emitted }
}

/// py: `_project/module_inspection.py:2085`. A read of the payload evaluates the same portable
/// pure boundary the differential vectors evaluate.
pub fn _serialize_inspection(inspection: &ProjectModuleInspection) -> Vec<u8> {
    let outcome = match evaluate_pure_document(&_project_pure_document(inspection)) {
        Ok(outcome) => outcome,
        Err(error) => panic!("{error:?}"),
    };
    match outcome.canonical_bytes {
        Some(bytes) if outcome.status == ProjectPureStatus::Ok => bytes,
        _ => {
            let position = |p: Option<usize>| p.map_or("None".to_owned(), |p| p.to_string());
            panic!(
                "ValueError: Canonical inspection payload must evaluate exactly: {} at record {} \
                 field {}.",
                outcome.status.value(),
                position(outcome.record_position),
                position(outcome.field_position),
            )
        }
    }
}

type Emitted = Vec<ProjectPureRecord>;

/// py: `_project/module_inspection.py:2105`
pub fn _serialize_digest(
    emitted: &mut Emitted,
    module: &ProjectPureValue,
    record: &ProjectModuleInspectionRecord,
) {
    let digest = &record.digest;
    _record(
        emitted,
        "digest",
        vec![
            ("module", module.clone()),
            ("algorithm", _enumeration(digest.algorithm.value())),
            ("digest", _text(&digest.digest)),
            ("byte_count", _integer(digest.byte_count)),
        ],
    );
}

/// py: `_project/module_inspection.py:2122`. Every blocking cycle is the module's own graph
/// component, so the first cycle lists its members once and every further cycle is one
/// counted reference to that same component.
pub fn _serialize_readiness(
    emitted: &mut Emitted,
    module: &ProjectPureValue,
    record: &ProjectModuleInspectionRecord,
) {
    let readiness = &record.readiness;
    _record(
        emitted,
        "readiness",
        vec![
            ("module", module.clone()),
            ("status", _enumeration(readiness.status.value())),
            ("reason", _enumeration(readiness.reason.value())),
            ("cycles", _integer(readiness.cycles.len() as i64)),
        ],
    );
    for (cycle_ordinal, cycle) in readiness.cycles.iter().enumerate() {
        let cycle_token = _integer(cycle_ordinal as i64);
        _record(
            emitted,
            "readiness_cycle",
            vec![
                ("module", module.clone()),
                ("cycle", cycle_token.clone()),
                ("members", _integer(cycle.members.len() as i64)),
            ],
        );
        if cycle_ordinal != 0 {
            continue;
        }
        for (member_ordinal, member) in cycle.members.iter().enumerate() {
            _record(
                emitted,
                "readiness_cycle_member",
                vec![
                    ("module", module.clone()),
                    ("cycle", cycle_token.clone()),
                    ("member", _integer(member_ordinal as i64)),
                    ("path", _text(&member.path)),
                ],
            );
        }
    }
}

/// py: `_project/module_inspection.py:2165`
pub fn _serialize_graph(
    emitted: &mut Emitted,
    module: &ProjectPureValue,
    record: &ProjectModuleInspectionRecord,
) {
    let graph = &record.graph;
    _record(
        emitted,
        "graph",
        vec![
            ("module", module.clone()),
            ("component_is_cyclic", _boolean(graph.component_is_cyclic)),
            (
                "component_members",
                _integer(graph.component_members.len() as i64),
            ),
            (
                "dependency_targets",
                _integer(graph.dependency_targets.len() as i64),
            ),
            (
                "import_evidence",
                _integer(graph.import_evidence.len() as i64),
            ),
        ],
    );
    for (ordinal, member) in graph.component_members.iter().enumerate() {
        _record(
            emitted,
            "graph_component_member",
            vec![
                ("module", module.clone()),
                ("member", _integer(ordinal as i64)),
                ("path", _text(&member.path)),
            ],
        );
    }
    for (ordinal, target) in graph.dependency_targets.iter().enumerate() {
        _record(
            emitted,
            "graph_dependency_target",
            vec![
                ("module", module.clone()),
                ("target", _integer(ordinal as i64)),
                ("path", _text(&target.path)),
            ],
        );
    }
    for (ordinal, evidence) in graph.import_evidence.iter().enumerate() {
        _record(
            emitted,
            "graph_import_evidence",
            vec![
                ("module", module.clone()),
                ("evidence", _integer(ordinal as i64)),
                ("path", _text(&evidence.target.path)),
                (
                    "module_statement_position",
                    _integer(evidence.module_statement_position),
                ),
                ("item_position", _integer(evidence.item_position)),
            ],
        );
    }
}

/// py: `_project/module_inspection.py:2213`
pub fn _serialize_imports(
    emitted: &mut Emitted,
    module: &ProjectPureValue,
    record: &ProjectModuleInspectionRecord,
) {
    for (ordinal, projected) in record.imports.iter().enumerate() {
        let request = _integer(ordinal as i64);
        let target = projected.resolved_target.as_deref();
        _record(
            emitted,
            "import",
            vec![
                ("module", module.clone()),
                ("request", request.clone()),
                ("local_name", _text(&projected.local_name)),
                ("namespace", _enumeration(projected.namespace.value())),
                (
                    "declaration_kind",
                    _enumeration(projected.declaration_kind.value()),
                ),
                ("target_module_path", _text(&projected.target_module_path)),
                ("exported_name", _text(&projected.exported_name)),
                (
                    "module_statement_position",
                    _integer(projected.module_statement_position),
                ),
                ("item_position", _integer(projected.item_position)),
                (
                    "resolved_module_path",
                    _optional_text(target.map(|t| &t.module_path)),
                ),
                (
                    "resolved_namespace",
                    _optional_enumeration(target.map(|t| t.namespace.value())),
                ),
                (
                    "resolved_declaration_kind",
                    _optional_enumeration(target.map(|t| t.declaration_kind.value())),
                ),
                (
                    "resolved_declared_name",
                    _optional_text(target.map(|t| t.declared_name.as_str())),
                ),
                ("issues", _integer(projected.issue_statuses.len() as i64)),
            ],
        );
        for (issue_ordinal, status) in projected.issue_statuses.iter().enumerate() {
            _record(
                emitted,
                "import_issue",
                vec![
                    ("module", module.clone()),
                    ("request", request.clone()),
                    ("issue", _integer(issue_ordinal as i64)),
                    ("status", _enumeration(status.value())),
                ],
            );
        }
    }
}

/// py: `_project/module_inspection.py:2269`
pub fn _serialize_exports(
    emitted: &mut Emitted,
    module: &ProjectPureValue,
    record: &ProjectModuleInspectionRecord,
) {
    for (ordinal, projected) in record.exports.iter().enumerate() {
        let request = _integer(ordinal as i64);
        let target = projected.target_identity.as_deref();
        _record(
            emitted,
            "export",
            vec![
                ("module", module.clone()),
                ("request", request.clone()),
                ("local_name", _text(&projected.local_name)),
                ("namespace", _enumeration(projected.namespace.value())),
                (
                    "declaration_kind",
                    _enumeration(projected.declaration_kind.value()),
                ),
                (
                    "module_statement_position",
                    _integer(projected.module_statement_position),
                ),
                ("item_position", _integer(projected.item_position)),
                (
                    "exposed_name",
                    _optional_text(projected.exposed_name.as_deref()),
                ),
                (
                    "entry_origin",
                    _optional_enumeration(projected.entry_origin.map(|o| o.value())),
                ),
                (
                    "target_module_path",
                    _optional_text(target.map(|t| &t.module_path)),
                ),
                (
                    "target_namespace",
                    _optional_enumeration(target.map(|t| t.namespace.value())),
                ),
                (
                    "target_declaration_kind",
                    _optional_enumeration(target.map(|t| t.declaration_kind.value())),
                ),
                (
                    "target_declared_name",
                    _optional_text(target.map(|t| t.declared_name.as_str())),
                ),
                ("issues", _integer(projected.issue_statuses.len() as i64)),
            ],
        );
        for (issue_ordinal, status) in projected.issue_statuses.iter().enumerate() {
            _record(
                emitted,
                "export_issue",
                vec![
                    ("module", module.clone()),
                    ("request", request.clone()),
                    ("issue", _integer(issue_ordinal as i64)),
                    ("status", _enumeration(status.value())),
                ],
            );
        }
    }
}

/// py: `_project/module_inspection.py:2325`
pub fn _serialize_declarations(
    emitted: &mut Emitted,
    module: &ProjectPureValue,
    record: &ProjectModuleInspectionRecord,
) {
    for projected in &record.declarations {
        let declaration = _integer(projected.declaration_position);
        let identity = &projected.identity;
        _record(
            emitted,
            "declaration",
            vec![
                ("module", module.clone()),
                ("declaration", declaration.clone()),
                ("owner_kind", _enumeration(projected.owner.kind.value())),
                ("owner_namespace", _text(&projected.owner.namespace)),
                ("owner_name", _text(&projected.owner.name)),
                ("namespace", _enumeration(identity.namespace.value())),
                (
                    "declaration_kind",
                    _enumeration(identity.declaration_kind.value()),
                ),
                ("declared_name", _text(&identity.declared_name)),
                ("availability", _enumeration(projected.availability.value())),
                ("occurrence_count", _integer(projected.occurrence_count)),
                ("occurrence_index", _integer(projected.occurrence_index)),
                (
                    "relation_status",
                    _optional_enumeration(projected.relation_status.map(|s| s.value())),
                ),
                (
                    "relation_reason",
                    _optional_enumeration(projected.relation_reason.map(|r| r.value())),
                ),
                ("row_fields", _integer(projected.row_fields.len() as i64)),
            ],
        );
        for (ordinal, row_field) in projected.row_fields.iter().enumerate() {
            _record(
                emitted,
                "declaration_row_field",
                vec![
                    ("module", module.clone()),
                    ("declaration", declaration.clone()),
                    ("field", _integer(ordinal as i64)),
                    ("name", _text(&row_field.name)),
                    ("nullability", _enumeration(row_field.nullability.value())),
                    ("result_role", _enumeration(row_field.result_role.value())),
                ],
            );
        }
    }
}

/// py: `_project/module_inspection.py:2365`
pub fn _serialize_origins(
    emitted: &mut Emitted,
    module: &ProjectPureValue,
    record: &ProjectModuleInspectionRecord,
) {
    for (ordinal, projected) in record.origins.iter().enumerate() {
        let origin = _integer(ordinal as i64);
        _record(
            emitted,
            "origin",
            vec![
                ("module", module.clone()),
                ("origin", origin.clone()),
                ("namespace", _enumeration(projected.namespace.value())),
                (
                    "declaration_kind",
                    _enumeration(projected.declaration_kind.value()),
                ),
                ("local_name", _text(&projected.local_name)),
                ("binding", _enumeration(projected.binding.value())),
                ("target_module_path", _text(&projected.target_module_path)),
                (
                    "target_declaration_position",
                    _integer(projected.target_declaration_position),
                ),
                (
                    "target_declared_name",
                    _text(&projected.target_declared_name),
                ),
                ("hops", _integer(projected.hops.len() as i64)),
            ],
        );
        for (hop_ordinal, hop) in projected.hops.iter().enumerate() {
            _record(
                emitted,
                "origin_hop",
                vec![
                    ("module", module.clone()),
                    ("origin", origin.clone()),
                    ("hop", _integer(hop_ordinal as i64)),
                    (
                        "import_target_module_path",
                        _text(&hop.import_target_module_path),
                    ),
                    ("import_exported_name", _text(&hop.import_exported_name)),
                    (
                        "import_module_statement_position",
                        _integer(hop.import_module_statement_position),
                    ),
                    ("import_item_position", _integer(hop.import_item_position)),
                    ("facade_module_path", _text(&hop.facade_module_path)),
                    ("facade_exposed_name", _text(&hop.facade_exposed_name)),
                    ("facade_origin", _enumeration(hop.facade_origin.value())),
                    (
                        "target_module_path",
                        _text(&hop.target_identity.module_path),
                    ),
                    (
                        "target_declared_name",
                        _text(&hop.target_identity.declared_name),
                    ),
                ],
            );
        }
    }
}

/// py: `_project/module_inspection.py:2416`
pub fn _serialize_dependencies(
    emitted: &mut Emitted,
    module: &ProjectPureValue,
    record: &ProjectModuleInspectionRecord,
) {
    for (ordinal, projected) in record.dependencies.iter().enumerate() {
        let declaration = projected.target_declaration.as_deref();
        let row_field = projected.target_row_field.as_deref();
        _record(
            emitted,
            "dependency",
            vec![
                ("module", module.clone()),
                ("dependency", _integer(ordinal as i64)),
                ("kind", _enumeration(projected.kind.value())),
                (
                    "reference_owner_declaration_position",
                    _integer(projected.reference_owner_declaration_position),
                ),
                (
                    "reference_role",
                    _enumeration(projected.reference_role.value()),
                ),
                (
                    "reference_member_position",
                    _integer(projected.reference_member_position),
                ),
                (
                    "target_declaration_module_path",
                    _optional_text(declaration.map(|d| &d.identity.module_path)),
                ),
                (
                    "target_declaration_position",
                    _optional_integer(declaration.map(|d| d.declaration_position)),
                ),
                (
                    "target_declaration_declared_name",
                    _optional_text(declaration.map(|d| d.identity.declared_name.as_str())),
                ),
                (
                    "target_row_field_owner_declaration_position",
                    _optional_integer(row_field.map(|f| f.owner.declaration_position)),
                ),
                (
                    "target_row_field_kind",
                    _optional_enumeration(row_field.map(|f| f.kind.value())),
                ),
                (
                    "target_row_field_position",
                    _optional_integer(row_field.map(|f| f.field_position)),
                ),
                (
                    "target_row_field_name",
                    _optional_text(row_field.map(|f| f.name.as_str())),
                ),
            ],
        );
    }
}

/// py: `_project/module_inspection.py:2496`
pub fn _serialize_row_lineage(
    emitted: &mut Emitted,
    module: &ProjectPureValue,
    record: &ProjectModuleInspectionRecord,
) {
    for (lineage_ordinal, projected) in record.row_lineage.iter().enumerate() {
        let lineage = _integer(lineage_ordinal as i64);
        _record(
            emitted,
            "row_lineage",
            vec![
                ("module", module.clone()),
                ("lineage", lineage.clone()),
                (
                    "owner_declaration_position",
                    _integer(projected.owner_declaration_position),
                ),
                ("status", _enumeration(projected.status.value())),
                ("reason", _enumeration(projected.reason.value())),
                ("fields", _integer(projected.fields.len() as i64)),
            ],
        );
        for (field_ordinal, field_lineage) in projected.fields.iter().enumerate() {
            let field_token = _integer(field_ordinal as i64);
            _record(
                emitted,
                "row_lineage_field",
                vec![
                    ("module", module.clone()),
                    ("lineage", lineage.clone()),
                    ("field", field_token.clone()),
                    ("kind", _enumeration(field_lineage.kind.value())),
                    ("field_position", _integer(field_lineage.field_position)),
                    ("name", _text(&field_lineage.name)),
                    ("paths", _integer(field_lineage.paths.len() as i64)),
                ],
            );
            for (path_ordinal, path) in field_lineage.paths.iter().enumerate() {
                let path_token = _integer(path_ordinal as i64);
                _record(
                    emitted,
                    "row_lineage_path",
                    vec![
                        ("module", module.clone()),
                        ("lineage", lineage.clone()),
                        ("field", field_token.clone()),
                        ("path", path_token.clone()),
                        ("root_module_path", _text(&path.root_module_path)),
                        (
                            "root_owner_declaration_position",
                            _integer(path.root_owner_declaration_position),
                        ),
                        ("root_field_position", _integer(path.root_field_position)),
                        ("root_field_name", _text(&path.root_field_name)),
                        ("hops", _integer(path.hops.len() as i64)),
                    ],
                );
                for (hop_ordinal, hop) in path.hops.iter().enumerate() {
                    _record(
                        emitted,
                        "row_lineage_hop",
                        vec![
                            ("module", module.clone()),
                            ("lineage", lineage.clone()),
                            ("field", field_token.clone()),
                            ("path", path_token.clone()),
                            ("hop", _integer(hop_ordinal as i64)),
                            ("projection_kind", _enumeration(hop.projection_kind.value())),
                            ("output_field_name", _text(&hop.output_field_name)),
                            ("upstream_field_name", _text(&hop.upstream_field_name)),
                        ],
                    );
                }
            }
        }
    }
}

/// py: `_project/module_inspection.py:2567`
pub fn _serialize_type_resolutions(
    emitted: &mut Emitted,
    module: &ProjectPureValue,
    record: &ProjectModuleInspectionRecord,
) {
    for (ordinal, projected) in record.type_resolutions.iter().enumerate() {
        let resolution = _integer(ordinal as i64);
        let target = projected.canonical_target.as_deref();
        _record(
            emitted,
            "type_resolution",
            vec![
                ("module", module.clone()),
                ("resolution", resolution.clone()),
                (
                    "owner_declaration_position",
                    _integer(projected.owner_declaration_position),
                ),
                ("role", _enumeration(projected.role.value())),
                ("member_position", _integer(projected.member_position)),
                ("direct_kind", _enumeration(projected.direct_kind.value())),
                (
                    "canonical_kind",
                    _enumeration(projected.canonical_kind.value()),
                ),
                ("canonical_name", _text(&projected.canonical_name)),
                (
                    "canonical_target_module_path",
                    _optional_text(target.map(|t| &t.module_path)),
                ),
                (
                    "canonical_target_declared_name",
                    _optional_text(target.map(|t| t.declared_name.as_str())),
                ),
                ("alias_chain", _integer(projected.alias_chain.len() as i64)),
            ],
        );
        for (alias_ordinal, alias) in projected.alias_chain.iter().enumerate() {
            _record(
                emitted,
                "type_resolution_alias",
                vec![
                    ("module", module.clone()),
                    ("resolution", resolution.clone()),
                    ("alias", _integer(alias_ordinal as i64)),
                    ("module_path", _text(&alias.module_path)),
                    ("namespace", _enumeration(alias.namespace.value())),
                    (
                        "declaration_kind",
                        _enumeration(alias.declaration_kind.value()),
                    ),
                    ("declared_name", _text(&alias.declared_name)),
                ],
            );
        }
    }
    for (ordinal, resolution) in record.source_shape_resolutions.iter().enumerate() {
        _record(
            emitted,
            "source_shape_resolution",
            vec![
                ("module", module.clone()),
                ("resolution", _integer(ordinal as i64)),
                (
                    "owner_declaration_position",
                    _integer(resolution.owner_declaration_position),
                ),
                (
                    "target_module_path",
                    _text(&resolution.target_identity.module_path),
                ),
                (
                    "target_declared_name",
                    _text(&resolution.target_identity.declared_name),
                ),
            ],
        );
    }
}

/// py: `_project/module_inspection.py:2634`
pub fn _serialize_relation_resolutions(
    emitted: &mut Emitted,
    module: &ProjectPureValue,
    record: &ProjectModuleInspectionRecord,
) {
    for (ordinal, projected) in record.relation_resolutions.iter().enumerate() {
        _record(
            emitted,
            "relation_resolution",
            vec![
                ("module", module.clone()),
                ("resolution", _integer(ordinal as i64)),
                (
                    "owner_declaration_position",
                    _integer(projected.owner_declaration_position),
                ),
                ("local_name", _text(&projected.local_name)),
                (
                    "target_module_path",
                    _text(&projected.target_identity.module_path),
                ),
                (
                    "target_declared_name",
                    _text(&projected.target_identity.declared_name),
                ),
            ],
        );
    }
}

/// py: `_project/module_inspection.py:2663`
pub fn _serialize_semantic_facts(
    emitted: &mut Emitted,
    module: &ProjectPureValue,
    record: &ProjectModuleInspectionRecord,
) {
    for (ordinal, projected) in record.semantic_facts.iter().enumerate() {
        let facts = _integer(ordinal as i64);
        _record(
            emitted,
            "semantic_facts",
            vec![
                ("module", module.clone()),
                ("facts", facts.clone()),
                (
                    "owner_declaration_position",
                    _integer(projected.owner_declaration_position),
                ),
                ("status", _enumeration(projected.status.value())),
                ("reason", _enumeration(projected.reason.value())),
                (
                    "let_bindings",
                    _integer(projected.let_bindings.len() as i64),
                ),
                ("selects", _integer(projected.selects.len() as i64)),
                (
                    "clause_dependencies",
                    _integer(projected.clause_dependencies.len() as i64),
                ),
                (
                    "window_outputs",
                    _integer(projected.window_outputs.len() as i64),
                ),
            ],
        );
        for (binding_ordinal, binding) in projected.let_bindings.iter().enumerate() {
            _record(
                emitted,
                "semantic_let_binding",
                vec![
                    ("module", module.clone()),
                    ("facts", facts.clone()),
                    ("binding", _integer(binding_ordinal as i64)),
                    ("binding_ordinal", _integer(binding.binding_ordinal)),
                    ("has_value_type", _boolean(binding.has_value_type)),
                ],
            );
        }
        for (select_ordinal, select) in projected.selects.iter().enumerate() {
            _record(
                emitted,
                "semantic_select",
                vec![
                    ("module", module.clone()),
                    ("facts", facts.clone()),
                    ("select", _integer(select_ordinal as i64)),
                    (
                        "selected_output_ordinal",
                        _integer(select.selected_output_ordinal),
                    ),
                    ("output_name", _optional_text(select.output_name.as_deref())),
                ],
            );
        }
        for (clause_ordinal, clause) in projected.clause_dependencies.iter().enumerate() {
            _record(
                emitted,
                "semantic_clause_dependency",
                vec![
                    ("module", module.clone()),
                    ("facts", facts.clone()),
                    ("dependency", _integer(clause_ordinal as i64)),
                    ("role", _enumeration(clause.role.value())),
                    ("source_ordinal", _integer(clause.source_ordinal)),
                    ("status", _enumeration(clause.status.value())),
                ],
            );
        }
        for (output_ordinal, output) in projected.window_outputs.iter().enumerate() {
            _record(
                emitted,
                "semantic_window_output",
                vec![
                    ("module", module.clone()),
                    ("facts", facts.clone()),
                    ("output", _integer(output_ordinal as i64)),
                    (
                        "selected_output_ordinal",
                        _integer(output.selected_output_ordinal),
                    ),
                    ("output_name", _optional_text(output.output_name.as_deref())),
                    ("status", _enumeration(output.status.value())),
                ],
            );
        }
    }
}

/// py: `_project/module_inspection.py:2741`
pub fn _serialize_issues(
    emitted: &mut Emitted,
    module: &ProjectPureValue,
    record: &ProjectModuleInspectionRecord,
) {
    for (ordinal, projected) in record.issues.iter().enumerate() {
        _record(
            emitted,
            "issue",
            vec![
                ("module", module.clone()),
                ("issue", _integer(ordinal as i64)),
                ("family", _enumeration(projected.family.value())),
                ("status", _text(&projected.status)),
                (
                    "local_name",
                    _optional_text(projected.local_name.as_deref()),
                ),
            ],
        );
    }
}

/// py: `_project/module_inspection.py:2760`
pub fn _record(emitted: &mut Emitted, kind: &str, pairs: Vec<(&str, ProjectPureValue)>) {
    emitted.push(ProjectPureRecord {
        kind: kind.into(),
        fields: pairs
            .into_iter()
            .map(|(key, value)| ProjectPureField {
                key: key.into(),
                value,
            })
            .collect(),
    });
}

/// py: `_project/module_inspection.py:2777`
pub fn _text(value: impl Into<pyvalue::PyStr>) -> ProjectPureValue {
    pure_text(value.into())
}

/// py: `_project/module_inspection.py:2785`
pub fn _integer(value: i64) -> ProjectPureValue {
    if value < 0 {
        panic!("ValueError: Canonical integer payload must be a non-negative integer.");
    }
    pure_integer(i128::from(value))
}

/// py: `_project/module_inspection.py:2793`
pub fn _boolean(value: bool) -> ProjectPureValue {
    pure_boolean(value)
}

/// py: `_project/module_inspection.py:2801` (takes the enumeration's declared value)
pub fn _enumeration(value: &str) -> ProjectPureValue {
    pure_enumeration(value.into())
}

/// py: `_project/module_inspection.py:2809`
pub fn _optional_text<T: Into<pyvalue::PyStr>>(value: Option<T>) -> ProjectPureValue {
    value.map_or(PURE_ABSENT, _text)
}

/// py: `_project/module_inspection.py:2815`
pub fn _optional_integer(value: Option<i64>) -> ProjectPureValue {
    value.map_or(PURE_ABSENT, _integer)
}

/// py: `_project/module_inspection.py:2821`
pub fn _optional_enumeration(value: Option<&str>) -> ProjectPureValue {
    value.map_or(PURE_ABSENT, _enumeration)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::_project::module_package_neutral_identity::ProjectLayeredOwnerKind;

    /// Expected values from `stage2/prep/pcore3/inspection_dump.py` (oracle venv-191f0eed).
    #[test]
    fn empty_project_payload_and_issue_vocabulary_match_python() {
        let inspection = ProjectModuleInspection {
            format: ProjectInspectionFormat::ModuleInspectionV1,
            owner: ProjectLayeredOwnerIdentity::new(
                ProjectLayeredOwnerKind::LocalProjectRoot,
                &pyvalue::PyStr::new(),
            ),
            modules: Vec::new(),
        };
        assert_eq!(
            String::from_utf8(_serialize_inspection(&inspection)).unwrap(),
            "inspection\tformat=e:pietto.module-inspection.v1\tmodules=i:0\n\
             owner\tkind=e:local_project_root\tnamespace=s:\tname=s:\n"
        );
        let vocabulary: Vec<String> = _INSPECTION_ISSUE_STATUS_VALUES
            .iter()
            .map(|(family, values)| {
                format!(
                    "{} {}",
                    family.value(),
                    values.iter().cloned().collect::<Vec<_>>().join(" ")
                )
            })
            .collect();
        assert_eq!(
            vocabulary,
            [
                "graph duplicate_or_conflicting_module_identity module_import_cycle \
                 unresolved_target_module unsupported_explicit_module_reference",
                "type_source ambiguous_local_source_name ambiguous_local_type_name \
                 incompatible_source_shape_kind module_diagnostic_blocked module_graph_cycle_blocked \
                 type_alias_cycle unknown_source_shape_reference unknown_type_reference",
                "relation ambiguous_local_relation_name let_relation_name_collision \
                 let_relation_nesting_limit let_relation_unread local_relation_cycle \
                 module_diagnostic_blocked module_graph_cycle_blocked relation_expression_read_position \
                 type_source_diagnostic_blocked unknown_direct_field unknown_join_input \
                 unknown_relation_expression_read unknown_relation_reference",
            ]
        );
    }

    #[test]
    #[should_panic(expected = "ValueError: Inspection issue status must belong to its family.")]
    fn issue_status_outside_its_family_is_rejected() {
        ProjectInspectionIssue::new(
            ProjectInspectionIssueFamily::Graph,
            "type_alias_cycle",
            None,
        );
    }
}
