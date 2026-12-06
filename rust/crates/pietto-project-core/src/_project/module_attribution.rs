//! Mirror of `pietto._project.module_attribution` (`src/pietto/_project/module_attribution.py`, 3555 lines; Pietto 191f0eed).
//!
//! Python's exact-type checks (`TypeError`) hold by construction; value invariants
//! (`ValueError`) panic with the Python message (blueprint 2.5). Builders validate each
//! carrier where Python constructs it.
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
use pietto_ast::ast_nodes::{
    Ast, Definition, Expr, FromClause, Id, LetClause, SelectItem, SourceDef, TypeExpr,
};
use pietto_project_base::_project::project_compiled_schema::{
    Address, CompiledError, SchemaError, Value,
};

use crate::_project::model::{
    _PROJECT_BUILTIN_TYPE_NAMES, CompiledProjectInput, ProjectDeclarationOccurrenceIdentity,
    ProjectModuleRowFieldIdentity, ProjectModuleRowFieldKind, ProjectNominalDeclarationIdentity,
    ProjectParseCheckResult, ProjectRelationRowSchemaReason, ProjectRelationRowSchemaStatus,
    ProjectResolvedTypeKind, ProjectRowField, ProjectSymbolKind, ProjectSymbolNamespace,
    project_declaration_occurrence_identity,
};
use crate::_project::module_bindings::{
    ProjectImportedBindingIdentity, ProjectModuleBindingEnvironmentSet, ProjectModuleImportRequest,
    ProjectResolvedImportedBinding,
};
use crate::_project::module_carrier::{ProjectLogicalModule, ProjectModuleIdentity};
use crate::_project::module_catalog::{ProjectDeclarationOccurrence, ProjectModuleCatalogSet};
use crate::_project::module_exports::{
    ProjectImportedExportCandidate, ProjectModuleExportEntry, ProjectModuleExportEntryOrigin,
    ProjectModuleExportSurfaceSet,
};
use crate::_project::module_graph::{ProjectModuleDiagnosticSet, ProjectModuleGraph};
use crate::_project::module_relation_resolution::{
    ProjectModuleRelationReference, ProjectModuleRelationResolutionSet,
    ProjectModuleRelationRowFact, ProjectResolvedModuleRelationReference,
    ProjectResolvedModuleRelationSymbol,
};
use crate::_project::module_resolution::{
    ProjectModuleSourceShapeReference, ProjectModuleTypeReference, ProjectModuleTypeReferenceRole,
    ProjectResolvedModuleTypeReference, ProjectResolvedNominalSymbol,
    ProjectTypeSourceResolutionSet,
};
use crate::_project::module_semantic_fact_preservation::{
    ProjectModuleRelationSemanticFacts, ProjectModuleSemanticFactSet,
};
use crate::_project::project_ir::py_eq;
use crate::_project::selected_input_index::ProjectSelectedInputIndex;
use crate::_project::trusted_source::ProjectSource;
use crate::py::DefinitionOrValuesRelationDefEtcab6652 as OccDef;
use crate::py::ProjectDeclarationOccurrenceOrProjectImportedExportCandidate as ResolvedFrom;

/// py: `_project/module_attribution.py:103`
pub const _RELATION_KINDS: &[ProjectSymbolKind] = &[
    ProjectSymbolKind::Source,
    ProjectSymbolKind::Table,
    ProjectSymbolKind::Query,
];

/// py: `_project/module_attribution.py:110`
pub type _ProjectModuleAttributionFactCollections = (
    Vec<Arc<ProjectModuleDeclarationAttribution>>,
    Vec<Arc<ProjectModuleImportAttribution>>,
    Vec<Arc<ProjectModuleFacadeAttribution>>,
    Vec<Arc<ProjectModuleReferenceAttribution>>,
    Vec<Arc<ProjectModuleOriginPath>>,
    Vec<Arc<ProjectModuleReferenceProvenance>>,
    Vec<Arc<ProjectModuleImportDependencyFact>>,
    Vec<Arc<ProjectModuleDependencyFact>>,
    Vec<Arc<ProjectModuleSourceFieldOrigin>>,
    Vec<Arc<ProjectModuleRelationOutputFieldAttribution>>,
    Vec<Arc<ProjectModuleRelationLineage>>,
);

/// py: `_project/module_attribution.py:123`
pub const _ATTRIBUTION_FACT_COLLECTION_FIELD_NAMES: &[&str] = &[
    "declarations",
    "imports",
    "facades",
    "references",
    "origins",
    "reference_provenance",
    "module_dependencies",
    "dependencies",
    "source_field_origins",
    "relation_output_fields",
    "row_lineages",
];

/// py: `_project/module_attribution.py:138`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectModuleReferenceRole {
    /// `TYPE_ALIAS_BASE`
    TypeAliasBase,
    /// `SHAPE_FIELD_TYPE`
    ShapeFieldType,
    /// `SOURCE_SHAPE`
    SourceShape,
    /// `RELATION_FROM`
    RelationFrom,
    /// `ROW_FIELD`
    RowField,
}
impl ProjectModuleReferenceRole {
    pub const ALL: &'static [Self] = &[
        Self::TypeAliasBase,
        Self::ShapeFieldType,
        Self::SourceShape,
        Self::RelationFrom,
        Self::RowField,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::TypeAliasBase => "type_alias_base",
            Self::ShapeFieldType => "shape_field_type",
            Self::SourceShape => "source_shape",
            Self::RelationFrom => "relation_from",
            Self::RowField => "row_field",
        }
    }
}
impl PartialOrd for ProjectModuleReferenceRole {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectModuleReferenceRole {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/module_attribution.py:148`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectModuleDependencyKind {
    /// `TYPE_REFERENCE`
    TypeReference,
    /// `SOURCE_SHAPE_REFERENCE`
    SourceShapeReference,
    /// `RELATION_REFERENCE`
    RelationReference,
    /// `ROW_FIELD_REFERENCE`
    RowFieldReference,
}
impl ProjectModuleDependencyKind {
    pub const ALL: &'static [Self] = &[
        Self::TypeReference,
        Self::SourceShapeReference,
        Self::RelationReference,
        Self::RowFieldReference,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::TypeReference => "type_reference",
            Self::SourceShapeReference => "source_shape_reference",
            Self::RelationReference => "relation_reference",
            Self::RowFieldReference => "row_field_reference",
        }
    }
}
impl PartialOrd for ProjectModuleDependencyKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectModuleDependencyKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/module_attribution.py:157`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectModuleProjectionKind {
    /// `DIRECT`
    Direct,
    /// `RENAMED`
    Renamed,
}
impl ProjectModuleProjectionKind {
    pub const ALL: &'static [Self] = &[Self::Direct, Self::Renamed];
    pub fn value(self) -> &'static str {
        match self {
            Self::Direct => "direct",
            Self::Renamed => "renamed",
        }
    }
}
impl PartialOrd for ProjectModuleProjectionKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectModuleProjectionKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

fn _position(value: i64, label: &str) {
    _validate_position(value, label);
}

fn _module_path(path: &pyvalue::PyStr) {
    if let Err(error) = ProjectModuleIdentity::new(path) {
        panic!("{error:?}");
    }
}

/// py: `_project/module_attribution.py:165`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectModuleImportOccurrenceIdentity {
    pub binding_identity: Arc<ProjectImportedBindingIdentity>,
    pub target_module_path: String,
    pub exported_name: String,
    pub module_statement_position: i64,
    pub item_position: i64,
}
impl ProjectModuleImportOccurrenceIdentity {
    /// py: line 174
    pub fn __post_init__(&self) {
        if self.exported_name.is_empty() {
            panic!("ValueError: Import occurrence requires an exported name.");
        }
        _position(self.module_statement_position, "import statement");
        _position(self.item_position, "import item");
    }
}

/// py: `_project/module_attribution.py:188`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectModuleFacadeOccurrenceIdentity {
    pub owning_module_path: pyvalue::PyStr,
    pub namespace: ProjectSymbolNamespace,
    pub declaration_kind: ProjectSymbolKind,
    pub exposed_name: String,
    pub module_statement_position: i64,
    pub item_position: i64,
}
impl ProjectModuleFacadeOccurrenceIdentity {
    /// py: line 198
    pub fn __post_init__(&self) {
        _module_path(&self.owning_module_path);
        if self.exposed_name.is_empty() {
            panic!("ValueError: Facade occurrence requires an exposed name.");
        }
        _position(self.module_statement_position, "export statement");
        _position(self.item_position, "export item");
    }
}

/// py: `_project/module_attribution.py:211`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectModuleReferenceOccurrenceIdentity {
    pub owner: Arc<ProjectDeclarationOccurrenceIdentity>,
    pub role: ProjectModuleReferenceRole,
    pub member_position: i64,
}
impl ProjectModuleReferenceOccurrenceIdentity {
    pub fn new(
        owner: Arc<ProjectDeclarationOccurrenceIdentity>,
        role: ProjectModuleReferenceRole,
        member_position: i64,
    ) -> Arc<Self> {
        let value = Self {
            owner,
            role,
            member_position,
        };
        value.__post_init__();
        Arc::new(value)
    }
    /// py: line 218
    pub fn __post_init__(&self) {
        _position(self.member_position, "reference member");
    }
}

/// py: `_project/module_attribution.py:227`
#[derive(Clone)]
pub struct ProjectModuleRelationOutputFieldAttribution {
    pub identity: Arc<ProjectModuleRowFieldIdentity>,
    pub relation: Arc<ProjectModuleRelationSemanticFacts>,
    pub semantic_field: Arc<ProjectRowField>,
}
py_eq!(ProjectModuleRelationOutputFieldAttribution; hash; identity, semantic_field);
impl ProjectModuleRelationOutputFieldAttribution {
    pub fn new(
        identity: Arc<ProjectModuleRowFieldIdentity>,
        relation: Arc<ProjectModuleRelationSemanticFacts>,
        semantic_field: Arc<ProjectRowField>,
    ) -> Arc<Self> {
        let value = Self {
            identity,
            relation,
            semantic_field,
        };
        value.__post_init__();
        Arc::new(value)
    }
    /// py: line 238
    pub fn __post_init__(&self) {
        if self.identity.kind != ProjectModuleRowFieldKind::RelationOutput {
            panic!("TypeError: Relation output attribution requires an exact output identity.");
        }
        let schema = self.relation.state.schema.as_ref();
        let (true, ProjectRelationRowSchemaStatus::Concrete, Some(schema), true) = (
            _is_table_or_query(&self.relation.owner.definition),
            self.relation.state.status,
            schema,
            _declaration_identity(&self.relation.owner) == self.identity.owner,
        ) else {
            panic!("ValueError: Relation output attribution requires one concrete relation owner.");
        };
        let position = self.identity.field_position as usize;
        if !schema
            .fields
            .get_index(position)
            .is_some_and(|(_, field)| Arc::ptr_eq(field, &self.semantic_field))
            || self.identity.name != self.semantic_field.name
        {
            panic!("ValueError: Relation output identity must retain exact semantic field order.");
        }
    }
}

/// py: `_project/module_attribution.py:277`
#[derive(Debug, Clone)]
pub struct ProjectModuleDeclarationAttribution {
    pub identity: Arc<ProjectDeclarationOccurrenceIdentity>,
    pub occurrence: Arc<ProjectDeclarationOccurrence>,
}
py_eq!(ProjectModuleDeclarationAttribution; hash; identity);
impl ProjectModuleDeclarationAttribution {
    /// py: line 287 (holds by construction: the identity is derived from the occurrence)
    pub fn new(occurrence: &Arc<ProjectDeclarationOccurrence>) -> Arc<Self> {
        Arc::new(Self {
            identity: _declaration_identity(occurrence),
            occurrence: occurrence.clone(),
        })
    }
}

/// py: `_project/module_attribution.py:297`
#[derive(Debug, Clone)]
pub struct ProjectModuleImportAttribution {
    pub identity: Arc<ProjectModuleImportOccurrenceIdentity>,
    pub request: Arc<ProjectModuleImportRequest>,
}
py_eq!(ProjectModuleImportAttribution; hash; identity);
impl ProjectModuleImportAttribution {
    /// py: line 307 (holds by construction)
    pub fn new(request: &Arc<ProjectModuleImportRequest>) -> Arc<Self> {
        Arc::new(Self {
            identity: _import_identity(request),
            request: request.clone(),
        })
    }
}

/// py: `_project/module_attribution.py:317`
#[derive(Debug, Clone)]
pub struct ProjectModuleFacadeAttribution {
    pub identity: Arc<ProjectModuleFacadeOccurrenceIdentity>,
    pub origin: ProjectModuleExportEntryOrigin,
    pub target_identity: Arc<ProjectNominalDeclarationIdentity>,
    pub target_occurrence: Arc<ProjectDeclarationOccurrenceIdentity>,
    pub entry: Arc<ProjectModuleExportEntry>,
}
py_eq!(ProjectModuleFacadeAttribution; hash; identity, origin, target_identity, target_occurrence);
impl ProjectModuleFacadeAttribution {
    /// py: line 330
    pub fn __post_init__(&self) {
        if *_facade_identity(&self.entry) != *self.identity
            || self.entry.origin != self.origin
            || self.entry.target_identity != self.target_identity
            || self.target_occurrence.identity != self.target_identity
        {
            panic!("ValueError: Facade attribution evidence does not match.");
        }
    }
}

/// py: `_project/module_attribution.py:350`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum _ReferenceSite {
    TypeExpr(Id<TypeExpr>),
    SourceDef(Id<SourceDef>),
    FromClause(Id<FromClause>),
    SelectItem(Id<SelectItem>),
}

/// py: `_project/module_attribution.py:354`
#[derive(Debug, Clone)]
pub struct ProjectModuleReferenceAttribution {
    pub identity: Arc<ProjectModuleReferenceOccurrenceIdentity>,
    pub owner_occurrence: Arc<ProjectDeclarationOccurrence>,
    pub site: _ReferenceSite,
}
py_eq!(ProjectModuleReferenceAttribution; hash; identity);
impl ProjectModuleReferenceAttribution {
    pub fn new(
        ast: &Ast,
        owner: &Arc<ProjectDeclarationOccurrenceIdentity>,
        role: ProjectModuleReferenceRole,
        member_position: i64,
        owner_occurrence: &Arc<ProjectDeclarationOccurrence>,
        site: _ReferenceSite,
    ) -> Arc<Self> {
        let value = Self {
            identity: ProjectModuleReferenceOccurrenceIdentity::new(
                owner.clone(),
                role,
                member_position,
            ),
            owner_occurrence: owner_occurrence.clone(),
            site,
        };
        value.__post_init__(ast);
        Arc::new(value)
    }
    /// py: line 365
    pub fn __post_init__(&self, ast: &Ast) {
        if _declaration_identity(&self.owner_occurrence) != self.identity.owner {
            panic!("ValueError: Reference attribution owner evidence does not match.");
        }
        _validate_reference_site(ast, &self.identity, &self.owner_occurrence, &self.site);
    }
}

/// py: `_project/module_attribution.py:380`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectModuleAccessHop {
    pub import_occurrence: Arc<ProjectModuleImportOccurrenceIdentity>,
    pub facade_occurrence: Arc<ProjectModuleFacadeOccurrenceIdentity>,
    pub facade_origin: ProjectModuleExportEntryOrigin,
    pub target_identity: Arc<ProjectNominalDeclarationIdentity>,
}
impl ProjectModuleAccessHop {
    /// py: line 388
    pub fn __post_init__(&self) {
        let binding = &self.import_occurrence.binding_identity;
        let facade = &self.facade_occurrence;
        if facade.owning_module_path != self.import_occurrence.target_module_path.as_str()
            || self.import_occurrence.exported_name != facade.exposed_name
            || binding.namespace != facade.namespace
            || binding.declaration_kind != facade.declaration_kind
            || self.target_identity.namespace != facade.namespace
            || self.target_identity.declaration_kind != facade.declaration_kind
        {
            panic!("ValueError: Access hop identities do not form one direct route.");
        }
    }
}

/// py: `_project/module_attribution.py:411`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectModuleOriginPath {
    pub owning_module_path: pyvalue::PyStr,
    pub namespace: ProjectSymbolNamespace,
    pub declaration_kind: ProjectSymbolKind,
    pub local_name: String,
    pub target_occurrence: Arc<ProjectDeclarationOccurrenceIdentity>,
    pub local_occurrence: Option<Arc<ProjectDeclarationOccurrenceIdentity>>,
    pub import_occurrence: Option<Arc<ProjectModuleImportOccurrenceIdentity>>,
    pub hops: Vec<Arc<ProjectModuleAccessHop>>,
}
impl ProjectModuleOriginPath {
    /// py: line 423
    pub fn __post_init__(&self) {
        _module_path(&self.owning_module_path);
        if self.local_name.is_empty() {
            panic!("ValueError: Origin path requires a local lookup name.");
        }
        if self.local_occurrence.is_none() == self.import_occurrence.is_none() {
            panic!("ValueError: Origin path requires exactly one local source.");
        }
        let target = &self.target_occurrence.identity;
        if target.namespace != self.namespace || target.declaration_kind != self.declaration_kind {
            panic!("ValueError: Origin path target namespace or kind mismatch.");
        }
        if let Some(local) = &self.local_occurrence {
            if *local != self.target_occurrence
                || target.module_path != self.owning_module_path
                || target.declared_name != self.local_name
                || !self.hops.is_empty()
            {
                panic!("ValueError: Local origin path must be one exact self path.");
            }
            return;
        }
        let imported = self.import_occurrence.as_ref().expect("checked above");
        let binding = &imported.binding_identity;
        if binding.owning_module_path != self.owning_module_path
            || binding.namespace != self.namespace
            || binding.declaration_kind != self.declaration_kind
            || binding.local_binding_name != self.local_name
            || self.hops.is_empty()
            || self.hops[0].import_occurrence != *imported
            || self.hops.iter().any(|hop| hop.target_identity != *target)
        {
            panic!("ValueError: Imported origin path does not match its local binding.");
        }
        for pair in self.hops.windows(2) {
            let (current, following) = (&pair[0], &pair[1]);
            if current.facade_origin != ProjectModuleExportEntryOrigin::ExplicitReexport
                || following
                    .import_occurrence
                    .binding_identity
                    .owning_module_path
                    != current.facade_occurrence.owning_module_path
                || following
                    .import_occurrence
                    .binding_identity
                    .local_binding_name
                    != current.facade_occurrence.exposed_name
            {
                panic!("ValueError: Origin path re-export hops are not contiguous.");
            }
        }
        let last = self.hops.last().expect("checked above");
        if last.facade_origin != ProjectModuleExportEntryOrigin::LocalDeclaration
            || last.facade_occurrence.owning_module_path != target.module_path
        {
            panic!("ValueError: Imported origin path must terminate at a local facade.");
        }
    }
}

/// py: `_project/module_attribution.py:485`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectModuleReferenceProvenanceHop {
    pub reference: Arc<ProjectModuleReferenceOccurrenceIdentity>,
    pub target: Arc<ProjectDeclarationOccurrenceIdentity>,
    pub origin: Arc<ProjectModuleOriginPath>,
}
impl ProjectModuleReferenceProvenanceHop {
    pub fn new(
        reference: Arc<ProjectModuleReferenceOccurrenceIdentity>,
        target: Arc<ProjectDeclarationOccurrenceIdentity>,
        origin: Arc<ProjectModuleOriginPath>,
    ) -> Arc<Self> {
        let value = Self {
            reference,
            target,
            origin,
        };
        value.__post_init__();
        Arc::new(value)
    }
    /// py: line 492
    pub fn __post_init__(&self) {
        if self.origin.target_occurrence != self.target
            || self.origin.owning_module_path != self.reference.owner.identity.module_path
        {
            panic!("ValueError: Provenance hop target and origin disagree.");
        }
    }
}

/// py: `_project/module_attribution.py:508`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectModuleReferenceProvenancePath {
    pub reference: Arc<ProjectModuleReferenceOccurrenceIdentity>,
    pub hops: Vec<Arc<ProjectModuleReferenceProvenanceHop>>,
    pub terminal_builtin: Option<String>,
    pub terminal_reference: Option<Arc<ProjectModuleReferenceOccurrenceIdentity>>,
    pub terminal_target: Option<Arc<ProjectDeclarationOccurrenceIdentity>>,
}
impl ProjectModuleReferenceProvenancePath {
    pub fn new(
        reference: Arc<ProjectModuleReferenceOccurrenceIdentity>,
        hops: Vec<Arc<ProjectModuleReferenceProvenanceHop>>,
        terminal_builtin: Option<String>,
        terminal_reference: Option<Arc<ProjectModuleReferenceOccurrenceIdentity>>,
        terminal_target: Option<Arc<ProjectDeclarationOccurrenceIdentity>>,
    ) -> Arc<Self> {
        let value = Self {
            reference,
            hops,
            terminal_builtin,
            terminal_reference,
            terminal_target,
        };
        value.__post_init__();
        Arc::new(value)
    }
    /// py: line 517
    pub fn __post_init__(&self) {
        if self.terminal_builtin.is_none() == self.terminal_target.is_none() {
            panic!("ValueError: Provenance path requires exactly one terminal.");
        }
        if let Some(builtin) = &self.terminal_builtin {
            if !_PROJECT_BUILTIN_TYPE_NAMES.contains(&builtin.as_str()) {
                panic!("ValueError: Provenance builtin terminal must be canonical.");
            }
            if self.terminal_reference.is_none() {
                panic!("TypeError: Builtin provenance requires its terminal reference.");
            }
        } else if self.terminal_reference.is_some() {
            panic!("ValueError: Nominal provenance forbids a builtin reference.");
        }
        if let (Some(first), Some(last)) = (self.hops.first(), self.hops.last()) {
            if first.reference != self.reference {
                panic!("ValueError: Provenance path must start at its reference.");
            }
            if self
                .hops
                .windows(2)
                .any(|pair| pair[1].reference.owner != pair[0].target)
            {
                panic!("ValueError: Provenance alias hops are not contiguous.");
            }
            if self
                .terminal_target
                .as_ref()
                .is_some_and(|target| last.target != *target)
            {
                panic!("ValueError: Provenance nominal terminal is not the final hop.");
            }
            if self
                .terminal_reference
                .as_ref()
                .is_some_and(|reference| reference.owner != last.target)
            {
                panic!("ValueError: Builtin provenance terminal is not contiguous.");
            }
        } else if self.terminal_target.is_some() {
            panic!("ValueError: Nominal provenance terminal requires a hop.");
        } else if self.terminal_reference.as_ref() != Some(&self.reference) {
            panic!("ValueError: Direct builtin provenance must retain its reference.");
        }
    }
}

/// py: `_project/module_attribution.py:564`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectModuleReferenceProvenance {
    pub reference: Arc<ProjectModuleReferenceOccurrenceIdentity>,
    pub paths: Vec<Arc<ProjectModuleReferenceProvenancePath>>,
}
impl ProjectModuleReferenceProvenance {
    /// One single-path provenance (every builder path is single).
    pub fn single(path: Arc<ProjectModuleReferenceProvenancePath>) -> Arc<Self> {
        Arc::new(Self {
            reference: path.reference.clone(),
            paths: vec![path],
        })
    }
}

/// py: `_project/module_attribution.py:587`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectModuleImportDependencyFact {
    pub import_occurrence: Arc<ProjectModuleImportOccurrenceIdentity>,
    pub origin: Arc<ProjectModuleIdentity>,
    pub target: Arc<ProjectModuleIdentity>,
}
impl ProjectModuleImportDependencyFact {
    /// py: line 594
    pub fn __post_init__(&self) {
        if self.import_occurrence.binding_identity.owning_module_path != self.origin.path
            || self.target.path != self.import_occurrence.target_module_path.as_str()
        {
            panic!("ValueError: Module dependency endpoints do not match evidence.");
        }
    }
}

/// py: `_project/module_attribution.py:611`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectModuleDependencyFact {
    pub kind: ProjectModuleDependencyKind,
    pub reference: Arc<ProjectModuleReferenceOccurrenceIdentity>,
    pub target_declaration: Option<Arc<ProjectDeclarationOccurrenceIdentity>>,
    pub target_row_field: Option<Arc<ProjectModuleRowFieldIdentity>>,
    pub origin_path: Option<Arc<ProjectModuleOriginPath>>,
}
impl ProjectModuleDependencyFact {
    pub fn new(
        kind: ProjectModuleDependencyKind,
        reference: Arc<ProjectModuleReferenceOccurrenceIdentity>,
        target_declaration: Option<Arc<ProjectDeclarationOccurrenceIdentity>>,
        target_row_field: Option<Arc<ProjectModuleRowFieldIdentity>>,
        origin_path: Arc<ProjectModuleOriginPath>,
    ) -> Arc<Self> {
        let value = Self {
            kind,
            reference,
            target_declaration,
            target_row_field,
            origin_path: Some(origin_path),
        };
        value.__post_init__();
        Arc::new(value)
    }
    /// py: line 620
    pub fn __post_init__(&self) {
        if self.target_declaration.is_none() == self.target_row_field.is_none() {
            panic!("ValueError: Dependency fact requires exactly one target domain.");
        }
        if self.kind == ProjectModuleDependencyKind::RowFieldReference {
            if self.target_row_field.is_none() {
                panic!("ValueError: Row dependency requires a row-field target.");
            }
        } else if self.target_declaration.is_none() {
            panic!("ValueError: Nominal dependency requires a declaration target.");
        }
        let Some(origin_path) = &self.origin_path else {
            panic!("ValueError: Concrete dependency requires its exact origin path.");
        };
        let target_owner = match (&self.target_declaration, &self.target_row_field) {
            (Some(declaration), _) => declaration,
            (None, Some(field)) => &field.owner,
            (None, None) => unreachable!(),
        };
        if origin_path.target_occurrence != *target_owner
            || origin_path.owning_module_path != self.reference.owner.identity.module_path
        {
            panic!("ValueError: Dependency target and origin path disagree.");
        }
    }
}

/// py: `_project/module_attribution.py:648`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectModuleSourceFieldOrigin {
    pub source_field: Arc<ProjectModuleRowFieldIdentity>,
    pub shape_field: Arc<ProjectModuleRowFieldIdentity>,
    pub source_shape_provenance: Arc<ProjectModuleReferenceProvenancePath>,
}
impl ProjectModuleSourceFieldOrigin {
    /// py: line 655
    pub fn __post_init__(&self) {
        if self.source_field.kind != ProjectModuleRowFieldKind::SourceField {
            panic!("TypeError: Source field origin requires a source-row field.");
        }
        if self.shape_field.kind != ProjectModuleRowFieldKind::ShapeField {
            panic!("TypeError: Source field origin requires a shape field.");
        }
        let provenance = &self.source_shape_provenance;
        if provenance.reference.owner != self.source_field.owner
            || provenance.reference.role != ProjectModuleReferenceRole::SourceShape
            || provenance.terminal_target.as_ref() != Some(&self.shape_field.owner)
            || self.source_field.field_position != self.shape_field.field_position
            || self.source_field.name != self.shape_field.name
        {
            panic!("ValueError: Source and shape field origin facts do not align.");
        }
    }
}

/// py: `_project/module_attribution.py:681`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectModuleRowLineageHop {
    pub reference: Arc<ProjectModuleReferenceOccurrenceIdentity>,
    pub projection_kind: ProjectModuleProjectionKind,
    pub output_field: Arc<ProjectModuleRowFieldIdentity>,
    pub upstream_field: Arc<ProjectModuleRowFieldIdentity>,
    pub relation_origin: Arc<ProjectModuleOriginPath>,
}
impl ProjectModuleRowLineageHop {
    /// py: line 690
    pub fn __post_init__(&self) {
        if self.reference.role != ProjectModuleReferenceRole::RowField {
            panic!("TypeError: Row lineage hop requires a row-field reference.");
        }
        if self.output_field.kind != ProjectModuleRowFieldKind::RelationOutput {
            panic!("TypeError: Row lineage hop requires a relation output.");
        }
        if self.reference.owner != self.output_field.owner
            || self.reference.member_position != self.output_field.field_position
            || self.relation_origin.target_occurrence != self.upstream_field.owner
            || self.relation_origin.owning_module_path != self.reference.owner.identity.module_path
        {
            panic!("ValueError: Row lineage hop occurrence identities do not align.");
        }
    }
}

/// py: `_project/module_attribution.py:716`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectModuleRowLineagePath {
    pub output_field: Arc<ProjectModuleRowFieldIdentity>,
    pub root_field: Arc<ProjectModuleRowFieldIdentity>,
    pub hops: Vec<Arc<ProjectModuleRowLineageHop>>,
}
impl ProjectModuleRowLineagePath {
    /// py: line 723
    pub fn __post_init__(&self) {
        if self.root_field.kind != ProjectModuleRowFieldKind::SourceField {
            panic!("TypeError: Row lineage path requires a source-field root.");
        }
        let (Some(first), Some(last)) = (self.hops.first(), self.hops.last()) else {
            if self.output_field != self.root_field {
                panic!("ValueError: Zero-hop lineage must be its source-field root.");
            }
            return;
        };
        if first.output_field != self.output_field {
            panic!("ValueError: Row lineage path must start at its output field.");
        }
        if self
            .hops
            .windows(2)
            .any(|pair| pair[0].upstream_field != pair[1].output_field)
        {
            panic!("ValueError: Row lineage hops are not contiguous.");
        }
        if last.upstream_field != self.root_field {
            panic!("ValueError: Row lineage path must terminate at its root field.");
        }
    }
}

/// py: `_project/module_attribution.py:745`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectModuleRowFieldLineage {
    pub field: Arc<ProjectModuleRowFieldIdentity>,
    pub paths: Vec<Arc<ProjectModuleRowLineagePath>>,
}
impl ProjectModuleRowFieldLineage {
    /// py: line 751
    pub fn __post_init__(&self) {
        if self.paths.is_empty()
            || self
                .paths
                .iter()
                .any(|path| path.output_field != self.field)
        {
            panic!("ValueError: Concrete row field lineage requires complete paths.");
        }
        if self.paths.iter().collect::<HashSet<_>>().len() != self.paths.len() {
            panic!("ValueError: Row field lineage forbids duplicate exact paths.");
        }
    }
}

/// py: `_project/module_attribution.py:764`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectModuleRelationLineage {
    pub owner: Arc<ProjectDeclarationOccurrenceIdentity>,
    pub status: ProjectRelationRowSchemaStatus,
    pub reason: ProjectRelationRowSchemaReason,
    pub fields: Vec<Arc<ProjectModuleRowFieldLineage>>,
}
impl ProjectModuleRelationLineage {
    /// py: line 772
    pub fn __post_init__(&self) {
        if !_RELATION_KINDS.contains(&self.owner.identity.declaration_kind) {
            panic!("TypeError: Relation lineage requires a relation occurrence.");
        }
        if self.status != ProjectRelationRowSchemaStatus::Concrete {
            if !self.fields.is_empty() {
                panic!("ValueError: Non-concrete relation lineage must be empty.");
            }
            return;
        }
        if self
            .fields
            .iter()
            .any(|field| field.field.owner != self.owner)
        {
            panic!("ValueError: Relation lineage fields must belong to its owner.");
        }
        if self
            .fields
            .windows(2)
            .any(|pair| pair[0].field.field_position >= pair[1].field.field_position)
        {
            panic!("ValueError: Relation lineage fields must be unique and ordered.");
        }
    }
}

/// py: `_project/module_attribution.py:796`
///
/// The retained exact roots and the canonical products derived from them (`__post_init__`).
/// Python compares no field of it (every field is `compare=False`).
#[derive(Clone)]
pub struct _ProjectModuleAttributionAuthority {
    pub parse_result: Arc<ProjectParseCheckResult>,
    pub selected_input_index: Arc<ProjectSelectedInputIndex>,
    pub trusted_source_snapshots: Vec<ProjectSource>,
    pub binding_authority: Arc<ProjectModuleBindingEnvironmentSet>,
    pub modules: Vec<Arc<ProjectLogicalModule>>,
    pub catalogs: Arc<ProjectModuleCatalogSet>,
    pub exports: Arc<ProjectModuleExportSurfaceSet>,
    pub graph: Arc<ProjectModuleGraph>,
    pub module_diagnostic_facts: Arc<ProjectModuleDiagnosticSet>,
    pub type_source_resolutions: Arc<ProjectTypeSourceResolutionSet>,
    pub relation_resolutions: Arc<ProjectModuleRelationResolutionSet>,
    pub semantic_facts: Arc<ProjectModuleSemanticFactSet>,
    pub collections: _ProjectModuleAttributionFactCollections,
}
impl PartialEq for _ProjectModuleAttributionAuthority {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}
impl Eq for _ProjectModuleAttributionAuthority {}

/// py: `_project/module_attribution.py:947`
#[derive(Clone)]
pub struct ProjectModuleAttributionFactSet {
    pub binding_authority: Arc<ProjectModuleBindingEnvironmentSet>,
    pub _authority: Arc<_ProjectModuleAttributionAuthority>,
    pub declarations: Vec<Arc<ProjectModuleDeclarationAttribution>>,
    pub imports: Vec<Arc<ProjectModuleImportAttribution>>,
    pub facades: Vec<Arc<ProjectModuleFacadeAttribution>>,
    pub references: Vec<Arc<ProjectModuleReferenceAttribution>>,
    pub origins: Vec<Arc<ProjectModuleOriginPath>>,
    pub reference_provenance: Vec<Arc<ProjectModuleReferenceProvenance>>,
    pub module_dependencies: Vec<Arc<ProjectModuleImportDependencyFact>>,
    pub dependencies: Vec<Arc<ProjectModuleDependencyFact>>,
    pub source_field_origins: Vec<Arc<ProjectModuleSourceFieldOrigin>>,
    pub relation_output_fields: Vec<Arc<ProjectModuleRelationOutputFieldAttribution>>,
    pub row_lineages: Vec<Arc<ProjectModuleRelationLineage>>,
    pub _origins_by_target:
        IndexMap<Arc<ProjectNominalDeclarationIdentity>, Vec<Arc<ProjectModuleOriginPath>>>,
    pub _provenance_by_reference: IndexMap<
        Arc<ProjectModuleReferenceOccurrenceIdentity>,
        Vec<Arc<ProjectModuleReferenceProvenance>>,
    >,
    pub _dependencies_by_reference: IndexMap<
        Arc<ProjectModuleReferenceOccurrenceIdentity>,
        Vec<Arc<ProjectModuleDependencyFact>>,
    >,
    pub _source_origins_by_field:
        IndexMap<Arc<ProjectModuleRowFieldIdentity>, Vec<Arc<ProjectModuleSourceFieldOrigin>>>,
    pub _relation_output_fields_by_owner: IndexMap<
        Arc<ProjectDeclarationOccurrenceIdentity>,
        Vec<Arc<ProjectModuleRelationOutputFieldAttribution>>,
    >,
    pub _relation_output_fields_by_identity: IndexMap<
        Arc<ProjectModuleRowFieldIdentity>,
        Vec<Arc<ProjectModuleRelationOutputFieldAttribution>>,
    >,
    pub _row_lineages_by_owner:
        IndexMap<Arc<ProjectDeclarationOccurrenceIdentity>, Vec<Arc<ProjectModuleRelationLineage>>>,
}
py_eq!(
    ProjectModuleAttributionFactSet;
    declarations,
    imports,
    facades,
    references,
    origins,
    reference_provenance,
    module_dependencies,
    dependencies,
    source_field_origins,
    relation_output_fields,
    row_lineages
);
impl ProjectModuleAttributionFactSet {
    /// py: line 1003. The fact set takes the authority's canonical collections (the only
    /// constructor, `_build_project_module_attribution_fact_set`), so Python's re-verification
    /// of those collections against the same authority is not repeated; the lookup indexes
    /// are built here.
    pub fn new(
        binding_authority: Arc<ProjectModuleBindingEnvironmentSet>,
        authority: Arc<_ProjectModuleAttributionAuthority>,
    ) -> Arc<Self> {
        let (
            declarations,
            imports,
            facades,
            references,
            origins,
            reference_provenance,
            module_dependencies,
            dependencies,
            source_field_origins,
            relation_output_fields,
            row_lineages,
        ) = authority.collections.clone();
        if !Arc::ptr_eq(&authority.binding_authority, &binding_authority) {
            panic!("ValueError: Attribution fact set must retain exact binding authority.");
        }
        Arc::new(Self {
            _origins_by_target: _bucket(&origins, |item| item.target_occurrence.identity.clone()),
            _provenance_by_reference: _bucket(&reference_provenance, |item| item.reference.clone()),
            _dependencies_by_reference: _bucket(&dependencies, |item| item.reference.clone()),
            _source_origins_by_field: _bucket(&source_field_origins, |item| {
                item.source_field.clone()
            }),
            _relation_output_fields_by_owner: _bucket(&relation_output_fields, |item| {
                item.identity.owner.clone()
            }),
            _relation_output_fields_by_identity: _bucket(&relation_output_fields, |item| {
                item.identity.clone()
            }),
            _row_lineages_by_owner: _bucket(&row_lineages, |item| item.owner.clone()),
            binding_authority,
            _authority: authority,
            declarations,
            imports,
            facades,
            references,
            origins,
            reference_provenance,
            module_dependencies,
            dependencies,
            source_field_origins,
            relation_output_fields,
            row_lineages,
        })
    }
    /// py: line 1332
    pub fn find_origin_target(
        &self,
        identity: &Arc<ProjectNominalDeclarationIdentity>,
    ) -> Vec<Arc<ProjectModuleOriginPath>> {
        self._origins_by_target
            .get(identity)
            .cloned()
            .unwrap_or_default()
    }
    /// py: line 1342
    pub fn find_reference_provenance(
        &self,
        reference: &Arc<ProjectModuleReferenceOccurrenceIdentity>,
    ) -> Vec<Arc<ProjectModuleReferenceProvenance>> {
        self._provenance_by_reference
            .get(reference)
            .cloned()
            .unwrap_or_default()
    }
    /// py: line 1352
    pub fn find_reference_dependencies(
        &self,
        reference: &Arc<ProjectModuleReferenceOccurrenceIdentity>,
    ) -> Vec<Arc<ProjectModuleDependencyFact>> {
        self._dependencies_by_reference
            .get(reference)
            .cloned()
            .unwrap_or_default()
    }
    /// py: line 1362
    pub fn find_source_field_origin(
        &self,
        field_identity: &Arc<ProjectModuleRowFieldIdentity>,
    ) -> Vec<Arc<ProjectModuleSourceFieldOrigin>> {
        self._source_origins_by_field
            .get(field_identity)
            .cloned()
            .unwrap_or_default()
    }
    /// py: line 1372
    pub fn find_row_lineage(
        &self,
        owner: &Arc<ProjectDeclarationOccurrenceIdentity>,
    ) -> Vec<Arc<ProjectModuleRelationLineage>> {
        self._row_lineages_by_owner
            .get(owner)
            .cloned()
            .unwrap_or_default()
    }
    /// py: line 1382
    pub fn find_relation_output_fields(
        &self,
        owner: &Arc<ProjectDeclarationOccurrenceIdentity>,
    ) -> Vec<Arc<ProjectModuleRelationOutputFieldAttribution>> {
        self._relation_output_fields_by_owner
            .get(owner)
            .cloned()
            .unwrap_or_default()
    }
    /// py: line 1392
    pub fn find_relation_output_field(
        &self,
        identity: &Arc<ProjectModuleRowFieldIdentity>,
    ) -> Vec<Arc<ProjectModuleRelationOutputFieldAttribution>> {
        self._relation_output_fields_by_identity
            .get(identity)
            .cloned()
            .unwrap_or_default()
    }
}

type _LocalOrigins =
    IndexMap<Arc<ProjectDeclarationOccurrenceIdentity>, Arc<ProjectModuleOriginPath>>;
type _ImportedOrigins =
    IndexMap<Arc<ProjectModuleImportOccurrenceIdentity>, Arc<ProjectModuleOriginPath>>;
type _ProvenanceByReference =
    IndexMap<Arc<ProjectModuleReferenceOccurrenceIdentity>, Arc<ProjectModuleReferenceProvenance>>;

/// py: `_project/module_attribution.py:1403`. The builder-input validators
/// (`_validate_builder_inputs` and the identity-closure checks that rebuild the module
/// diagnostic, type/source and relation resolution sets) are not ported: they re-check that
/// the one in-process caller passed its own canonical roots (a defect if not, blueprint 2.5).
pub fn _derive_project_module_attribution_fact_collections(
    ast: &Ast,
    catalogs: &Arc<ProjectModuleCatalogSet>,
    exports: &Arc<ProjectModuleExportSurfaceSet>,
    bindings: &Arc<ProjectModuleBindingEnvironmentSet>,
    graph: &Arc<ProjectModuleGraph>,
    type_source_resolutions: &Arc<ProjectTypeSourceResolutionSet>,
    relation_resolutions: &Arc<ProjectModuleRelationResolutionSet>,
    semantic_facts: &Arc<ProjectModuleSemanticFactSet>,
) -> _ProjectModuleAttributionFactCollections {
    let declarations: Vec<_> = catalogs
        .catalogs
        .iter()
        .flat_map(|catalog| catalog.occurrences.iter())
        .map(ProjectModuleDeclarationAttribution::new)
        .collect();
    let imports: Vec<_> = bindings
        .environments
        .iter()
        .flat_map(|environment| environment.requests.iter())
        .map(ProjectModuleImportAttribution::new)
        .collect();
    let facades: Vec<_> = exports
        .surfaces
        .iter()
        .flat_map(|surface| surface.entries.iter())
        .map(|entry| _facade_attribution(entry, catalogs))
        .collect();
    let references = _collect_reference_attributions(ast, catalogs);

    // A relation let is reached only through its own scope: one self path.
    let local_identities = declarations
        .iter()
        .map(|attribution| attribution.identity.clone())
        .chain(catalogs.catalogs.iter().flat_map(|catalog| {
            catalog
                .lets
                .iter()
                .chain(&catalog.table_functions)
                .chain(&catalog.unnests)
                .map(_declaration_identity)
        }));
    let local_origins: Vec<Arc<ProjectModuleOriginPath>> = local_identities
        .map(|identity| {
            let origin = ProjectModuleOriginPath {
                owning_module_path: identity.identity.module_path.clone(),
                namespace: identity.identity.namespace,
                declaration_kind: identity.identity.declaration_kind,
                local_name: identity.identity.declared_name.clone(),
                target_occurrence: identity.clone(),
                local_occurrence: Some(identity),
                import_occurrence: None,
                hops: Vec::new(),
            };
            origin.__post_init__();
            Arc::new(origin)
        })
        .collect();
    let imported_origins: Vec<Arc<ProjectModuleOriginPath>> = bindings
        .environments
        .iter()
        .flat_map(|environment| environment.bindings.iter())
        .map(|binding| _binding_origin_path(ast, binding, catalogs, exports, bindings))
        .collect();
    let local_origin_by_occurrence: _LocalOrigins = local_origins
        .iter()
        .filter_map(|origin| Some((origin.local_occurrence.clone()?, origin.clone())))
        .collect();
    let imported_origin_by_occurrence: _ImportedOrigins = imported_origins
        .iter()
        .filter_map(|origin| Some((origin.import_occurrence.clone()?, origin.clone())))
        .collect();
    let origins: Vec<_> = local_origins.into_iter().chain(imported_origins).collect();

    let mut provenance_by_reference: _ProvenanceByReference = IndexMap::new();
    let alias_resolution_by_owner = _alias_resolution_index(type_source_resolutions);
    for environment in &type_source_resolutions.environments {
        for resolution in &environment.type_resolutions {
            if resolution.canonical_kind == ProjectResolvedTypeKind::Unknown {
                continue;
            }
            let path = _type_provenance_path(
                resolution,
                &alias_resolution_by_owner,
                &local_origin_by_occurrence,
                &imported_origin_by_occurrence,
            );
            _insert_one(
                &mut provenance_by_reference,
                path.reference.clone(),
                ProjectModuleReferenceProvenance::single(path),
                "type reference provenance",
            );
        }
        for resolution in &environment.source_shape_resolutions {
            let reference = _source_reference_identity(&resolution.reference);
            let symbol = &resolution.target_symbol;
            let origin = _origin_for_symbol(
                (
                    &symbol.local_occurrence,
                    &symbol.imported_binding,
                    &symbol.target_occurrence,
                ),
                &local_origin_by_occurrence,
                &imported_origin_by_occurrence,
                "Resolved nominal symbol lacks one exact origin path.",
            );
            _insert_one(
                &mut provenance_by_reference,
                reference.clone(),
                ProjectModuleReferenceProvenance::single(_one_hop_path(
                    reference,
                    &symbol.target_occurrence,
                    origin,
                )),
                "source-shape provenance",
            );
        }
    }
    for environment in &relation_resolutions.environments {
        for resolution in &environment.resolutions {
            let reference = _relation_reference_identity(&resolution.reference);
            let origin = _origin_for_relation_symbol(
                &resolution.target_symbol,
                &local_origin_by_occurrence,
                &imported_origin_by_occurrence,
            );
            _insert_one(
                &mut provenance_by_reference,
                reference.clone(),
                ProjectModuleReferenceProvenance::single(_one_hop_path(
                    reference,
                    &resolution.target_symbol.target_occurrence,
                    origin,
                )),
                "relation provenance",
            );
        }
    }
    let reference_provenance: Vec<_> = references
        .iter()
        .filter_map(|attribution| provenance_by_reference.get(&attribution.identity).cloned())
        .collect();

    let module_dependencies: Vec<_> = graph
        .evidence_edges
        .iter()
        .map(|edge| {
            let fact = ProjectModuleImportDependencyFact {
                import_occurrence: _import_identity(&edge.request),
                origin: edge.origin.identity.clone(),
                target: edge.target.identity.clone(),
            };
            fact.__post_init__();
            Arc::new(fact)
        })
        .collect();

    let mut dependencies: Vec<Arc<ProjectModuleDependencyFact>> = Vec::new();
    let mut dependency_seen = HashSet::new();
    for provenance in &reference_provenance {
        for path in &provenance.paths {
            for hop in &path.hops {
                let dependency = ProjectModuleDependencyFact::new(
                    _dependency_kind(hop.reference.role),
                    hop.reference.clone(),
                    Some(hop.target.clone()),
                    None,
                    hop.origin.clone(),
                );
                _append_exact_unique(&mut dependencies, &mut dependency_seen, dependency);
            }
        }
    }
    let (source_field_origins, row_lineages, row_dependencies) = _build_row_facts(
        ast,
        catalogs,
        relation_resolutions,
        &provenance_by_reference,
        &local_origin_by_occurrence,
        &imported_origin_by_occurrence,
    );
    for dependency in row_dependencies {
        _append_exact_unique(&mut dependencies, &mut dependency_seen, dependency);
    }
    let relation_output_fields =
        _build_relation_output_field_attributions(semantic_facts, &row_lineages);

    let reference_order: HashMap<&Arc<ProjectModuleReferenceOccurrenceIdentity>, usize> =
        references
            .iter()
            .enumerate()
            .map(|(position, attribution)| (&attribution.identity, position))
            .collect();
    dependencies.sort_by_key(|item| {
        *reference_order
            .get(&item.reference)
            .expect("ValueError: Concrete dependency lacks its raw reference attribution.")
    });

    (
        declarations,
        imports,
        facades,
        references,
        origins,
        reference_provenance,
        module_dependencies,
        dependencies,
        source_field_origins,
        relation_output_fields,
        row_lineages,
    )
}

fn _one_hop_path(
    reference: Arc<ProjectModuleReferenceOccurrenceIdentity>,
    target_occurrence: &Arc<ProjectDeclarationOccurrence>,
    origin: Arc<ProjectModuleOriginPath>,
) -> Arc<ProjectModuleReferenceProvenancePath> {
    let target = _declaration_identity(target_occurrence);
    ProjectModuleReferenceProvenancePath::new(
        reference.clone(),
        vec![ProjectModuleReferenceProvenanceHop::new(
            reference,
            target.clone(),
            origin,
        )],
        None,
        None,
        Some(target),
    )
}

/// py: `_project/module_attribution.py:1651`
pub fn _build_relation_output_field_attributions(
    semantic_facts: &Arc<ProjectModuleSemanticFactSet>,
    row_lineages: &[Arc<ProjectModuleRelationLineage>],
) -> Vec<Arc<ProjectModuleRelationOutputFieldAttribution>> {
    let lineage_by_owner: HashMap<_, _> = row_lineages
        .iter()
        .map(|item| (&item.owner, item))
        .collect();
    if lineage_by_owner.len() != row_lineages.len() {
        panic!("ValueError: Relation output fields require unique lineage owners.");
    }
    let mut attributions = Vec::new();
    for environment in &semantic_facts.environments {
        for relation in &environment.relation_facts {
            if !_is_table_or_query(&relation.owner.definition) {
                continue;
            }
            let owner = _declaration_identity(&relation.owner);
            let Some(lineage) = lineage_by_owner.get(&owner) else {
                panic!("ValueError: Relation output fields require one retained lineage state.");
            };
            if relation.state.status != ProjectRelationRowSchemaStatus::Concrete {
                continue;
            }
            let schema = match &relation.state.schema {
                Some(schema) if !schema.is_unknown => schema,
                _ => {
                    panic!("ValueError: Concrete relation output fields require a concrete schema.")
                }
            };
            let identities: Vec<Arc<ProjectModuleRowFieldIdentity>> =
                if lineage.status == ProjectRelationRowSchemaStatus::Concrete {
                    lineage
                        .fields
                        .iter()
                        .map(|item| item.field.clone())
                        .collect()
                } else {
                    schema
                        .fields
                        .values()
                        .enumerate()
                        .map(|(position, field)| {
                            _row_field(
                                &owner,
                                ProjectModuleRowFieldKind::RelationOutput,
                                position,
                                &field.name,
                            )
                        })
                        .collect()
                };
            if identities.len() != schema.fields.len() {
                panic!("ValueError: Concrete lineage must reconcile complete output identities.");
            }
            attributions.extend(identities.into_iter().zip(schema.fields.values()).map(
                |(identity, semantic_field)| {
                    ProjectModuleRelationOutputFieldAttribution::new(
                        identity,
                        relation.clone(),
                        semantic_field.clone(),
                    )
                },
            ));
        }
    }
    attributions
}

/// py: `_project/module_attribution.py:1717`
pub fn _build_project_module_attribution_fact_set(
    ast: &Ast,
    parse_result: &Arc<ProjectParseCheckResult>,
    modules: &[Arc<ProjectLogicalModule>],
    selected_input_index: &Arc<ProjectSelectedInputIndex>,
    trusted_source_snapshots: &[ProjectSource],
    catalogs: &Arc<ProjectModuleCatalogSet>,
    exports: &Arc<ProjectModuleExportSurfaceSet>,
    bindings: &Arc<ProjectModuleBindingEnvironmentSet>,
    graph: &Arc<ProjectModuleGraph>,
    module_diagnostic_facts: &Arc<ProjectModuleDiagnosticSet>,
    type_source_resolutions: &Arc<ProjectTypeSourceResolutionSet>,
    relation_resolutions: &Arc<ProjectModuleRelationResolutionSet>,
    semantic_facts: &Arc<ProjectModuleSemanticFactSet>,
) -> Arc<ProjectModuleAttributionFactSet> {
    let collections = _derive_project_module_attribution_fact_collections(
        ast,
        catalogs,
        exports,
        bindings,
        graph,
        type_source_resolutions,
        relation_resolutions,
        semantic_facts,
    );
    let authority = Arc::new(_ProjectModuleAttributionAuthority {
        parse_result: parse_result.clone(),
        selected_input_index: selected_input_index.clone(),
        trusted_source_snapshots: trusted_source_snapshots.to_vec(),
        binding_authority: bindings.clone(),
        modules: modules.to_vec(),
        catalogs: catalogs.clone(),
        exports: exports.clone(),
        graph: graph.clone(),
        module_diagnostic_facts: module_diagnostic_facts.clone(),
        type_source_resolutions: type_source_resolutions.clone(),
        relation_resolutions: relation_resolutions.clone(),
        semantic_facts: semantic_facts.clone(),
        collections,
    });
    ProjectModuleAttributionFactSet::new(bindings.clone(), authority)
}

/// `TableDef | QueryDef` parts: `(from_clause, select_items, let_clause)`.
fn _select_relation<'a>(
    ast: &'a Ast,
    definition: &OccDef,
) -> Option<(Id<FromClause>, &'a [Id<SelectItem>], Option<Id<LetClause>>)> {
    match definition {
        OccDef::Definition(Definition::TableDef(id)) => {
            let node = ast.get(*id);
            Some((node.from_clause, &node.select_items, node.let_clause))
        }
        OccDef::Definition(Definition::QueryDef(id)) => {
            let node = ast.get(*id);
            Some((node.from_clause, &node.select_items, node.let_clause))
        }
        _ => None,
    }
}

fn _is_table_or_query(definition: &OccDef) -> bool {
    matches!(
        definition,
        OccDef::Definition(Definition::TableDef(_) | Definition::QueryDef(_))
    )
}

fn _row_field(
    owner: &Arc<ProjectDeclarationOccurrenceIdentity>,
    kind: ProjectModuleRowFieldKind,
    position: usize,
    name: &str,
) -> Arc<ProjectModuleRowFieldIdentity> {
    Arc::new(ProjectModuleRowFieldIdentity {
        owner: owner.clone(),
        kind,
        field_position: position as i64,
        name: name.to_owned(),
    })
}

/// py: `_project/module_attribution.py:1784`
pub fn _collect_reference_attributions(
    ast: &Ast,
    catalogs: &Arc<ProjectModuleCatalogSet>,
) -> Vec<Arc<ProjectModuleReferenceAttribution>> {
    use ProjectModuleReferenceRole as Role;
    let mut attributions = Vec::new();
    for catalog in &catalogs.catalogs {
        for occurrence in catalog.relation_owners() {
            let owner = _declaration_identity(&occurrence);
            let mut push = |role, position: usize, site| {
                attributions.push(ProjectModuleReferenceAttribution::new(
                    ast,
                    &owner,
                    role,
                    position as i64,
                    &occurrence,
                    site,
                ));
            };
            match &occurrence.definition {
                OccDef::Definition(Definition::TypeDef(id)) => {
                    push(
                        Role::TypeAliasBase,
                        0,
                        _ReferenceSite::TypeExpr(ast.get(*id).base),
                    );
                }
                OccDef::Definition(Definition::ShapeDef(id)) => {
                    for (position, field_def) in ast.get(*id).fields().into_iter().enumerate() {
                        let site = _ReferenceSite::TypeExpr(ast.get(field_def).type_expr);
                        push(Role::ShapeFieldType, position, site);
                    }
                }
                OccDef::Definition(Definition::SourceDef(id))
                    if ast.get(*id).shape_name.is_some() =>
                {
                    push(Role::SourceShape, 0, _ReferenceSite::SourceDef(*id));
                }
                _ => {}
            }
            let Some((from_clause, select_items, let_clause)) =
                _select_relation(ast, &occurrence.definition)
            else {
                continue;
            };
            push(
                Role::RelationFrom,
                0,
                _ReferenceSite::FromClause(from_clause),
            );
            let let_names: HashSet<&str> = let_clause
                .map(|clause| {
                    ast.get(clause)
                        .bindings
                        .iter()
                        .map(|item| ast.get(*item).name.as_str())
                        .collect()
                })
                .unwrap_or_default();
            for (position, item) in select_items.iter().enumerate() {
                match ast.get(*item).expression {
                    Expr::NameExpr(name) if !let_names.contains(ast.get(name).name.as_str()) => {}
                    Expr::DottedNameExpr(_) => {}
                    _ => continue,
                }
                push(Role::RowField, position, _ReferenceSite::SelectItem(*item));
            }
        }
    }
    attributions
}

/// py: `_project/module_attribution.py:1871`
pub fn _facade_attribution(
    entry: &Arc<ProjectModuleExportEntry>,
    catalogs: &Arc<ProjectModuleCatalogSet>,
) -> Arc<ProjectModuleFacadeAttribution> {
    let occurrences = catalogs.find_identity(&entry.target_identity);
    if occurrences.len() != 1 {
        panic!("ValueError: Resolved facade target must have one exact occurrence.");
    }
    let value = ProjectModuleFacadeAttribution {
        identity: _facade_identity(entry),
        origin: entry.origin,
        target_identity: entry.target_identity.clone(),
        target_occurrence: _declaration_identity(&occurrences[0]),
        entry: entry.clone(),
    };
    value.__post_init__();
    Arc::new(value)
}

/// py: `_project/module_attribution.py:1887`
pub fn _binding_origin_path(
    ast: &Ast,
    initial: &Arc<ProjectResolvedImportedBinding>,
    catalogs: &Arc<ProjectModuleCatalogSet>,
    exports: &Arc<ProjectModuleExportSurfaceSet>,
    bindings: &Arc<ProjectModuleBindingEnvironmentSet>,
) -> Arc<ProjectModuleOriginPath> {
    let mut hops = Vec::new();
    let mut current = initial.clone();
    let mut visited = HashSet::new();
    loop {
        let import_occurrence = _import_identity(&current.request);
        if !visited.insert(import_occurrence.clone()) {
            panic!("ValueError: Explicit re-export origin path must be acyclic.");
        }
        let entry = _exact_facade_entry(&current, exports);
        let hop = ProjectModuleAccessHop {
            import_occurrence,
            facade_occurrence: _facade_identity(&entry),
            facade_origin: entry.origin,
            target_identity: current.target_identity.clone(),
        };
        hop.__post_init__();
        hops.push(Arc::new(hop));
        if entry.origin == ProjectModuleExportEntryOrigin::LocalDeclaration {
            break;
        }
        let ResolvedFrom::ProjectImportedExportCandidate(candidate) = &entry.resolved_from else {
            panic!("TypeError: Explicit re-export requires its imported candidate.");
        };
        let matches: Vec<_> = bindings
            .environments
            .iter()
            .flat_map(|environment| environment.bindings.iter())
            .filter(|binding| _candidate_matches_binding(ast, candidate, binding))
            .collect();
        if matches.len() != 1 {
            panic!("ValueError: Explicit re-export candidate requires one exact binding.");
        }
        current = matches[0].clone();
        if current.target_identity != initial.target_identity {
            panic!("ValueError: Re-export path cannot rewrite nominal target identity.");
        }
    }
    let occurrences = catalogs.find_identity(&initial.target_identity);
    if occurrences.len() != 1 {
        panic!("ValueError: Imported origin target must have one exact occurrence.");
    }
    let origin = ProjectModuleOriginPath {
        owning_module_path: initial.identity.owning_module_path.clone(),
        namespace: initial.identity.namespace,
        declaration_kind: initial.identity.declaration_kind,
        local_name: initial.identity.local_binding_name.clone(),
        target_occurrence: _declaration_identity(&occurrences[0]),
        local_occurrence: None,
        import_occurrence: Some(_import_identity(&initial.request)),
        hops,
    };
    origin.__post_init__();
    Arc::new(origin)
}

/// py: `_project/module_attribution.py:1940`
pub fn _exact_facade_entry(
    binding: &Arc<ProjectResolvedImportedBinding>,
    exports: &Arc<ProjectModuleExportSurfaceSet>,
) -> Arc<ProjectModuleExportEntry> {
    let surfaces = exports.find_module_path(&binding.target_module_path);
    if surfaces.len() != 1 {
        panic!("ValueError: Resolved binding requires one exact direct facade.");
    }
    let expected = &binding.resolved_entry;
    let matches: Vec<_> = surfaces[0]
        .entries
        .iter()
        .filter(|entry| {
            entry.namespace == binding.identity.namespace
                && entry.declaration_kind == binding.identity.declaration_kind
                && entry.exposed_name == binding.request.exported_name
                && entry.target_identity == binding.target_identity
                && entry.origin == expected.origin
                && entry.request.module_statement_position
                    == expected.request.module_statement_position
                && entry.request.item_position == expected.request.item_position
        })
        .collect();
    if matches.len() != 1 {
        panic!("ValueError: Resolved binding direct facade must have one exact entry.");
    }
    matches[0].clone()
}

/// py: `_project/module_attribution.py:1965`
pub fn _candidate_matches_binding(
    ast: &Ast,
    candidate: &Arc<ProjectImportedExportCandidate>,
    binding: &Arc<ProjectResolvedImportedBinding>,
) -> bool {
    let item = ast.get(binding.request.source_item);
    let expected_span = item
        .local_name_span
        .as_ref()
        .unwrap_or(&item.exported_name_span);
    candidate.owning_module_path == binding.identity.owning_module_path
        && candidate.namespace == binding.identity.namespace
        && candidate.declaration_kind == binding.identity.declaration_kind
        && candidate.local_binding_name == binding.identity.local_binding_name
        && candidate.target_identity == binding.target_identity
        && candidate.module_statement_position == binding.request.module_statement_position
        && candidate.item_position == binding.request.item_position
        && candidate.source_span == *expected_span
}

/// py: `_project/module_attribution.py:1986`
pub fn _alias_resolution_index(
    resolutions: &Arc<ProjectTypeSourceResolutionSet>,
) -> IndexMap<Arc<ProjectDeclarationOccurrenceIdentity>, Arc<ProjectResolvedModuleTypeReference>> {
    let mut result = IndexMap::new();
    for environment in &resolutions.environments {
        for resolution in &environment.type_resolutions {
            if resolution.reference.role != ProjectModuleTypeReferenceRole::TypeAliasBase {
                continue;
            }
            _insert_one(
                &mut result,
                _declaration_identity(&resolution.reference.owner),
                resolution.clone(),
                "type alias base resolution",
            );
        }
    }
    result
}

/// py: `_project/module_attribution.py:2012` (`active` is always empty at its only caller).
pub fn _type_provenance_path(
    resolution: &Arc<ProjectResolvedModuleTypeReference>,
    alias_resolution_by_owner: &IndexMap<
        Arc<ProjectDeclarationOccurrenceIdentity>,
        Arc<ProjectResolvedModuleTypeReference>,
    >,
    local_origins: &_LocalOrigins,
    imported_origins: &_ImportedOrigins,
) -> Arc<ProjectModuleReferenceProvenancePath> {
    let first_reference = _type_reference_identity(&resolution.reference);
    let mut current = resolution.clone();
    let mut visited = HashSet::new();
    let mut hops = Vec::new();
    loop {
        let reference = _type_reference_identity(&current.reference);
        if !visited.insert(reference.clone()) {
            panic!("ValueError: Concrete type provenance must be acyclic.");
        }
        if current.direct_kind == ProjectResolvedTypeKind::Builtin {
            return ProjectModuleReferenceProvenancePath::new(
                first_reference,
                hops,
                Some(current.canonical_name.clone()),
                Some(reference),
                None,
            );
        }
        let Some(symbol) = &current.direct_symbol else {
            panic!("ValueError: Concrete nominal type provenance requires a symbol.");
        };
        let target = _declaration_identity(&symbol.target_occurrence);
        let origin = _origin_for_nominal_symbol(symbol, local_origins, imported_origins);
        hops.push(ProjectModuleReferenceProvenanceHop::new(
            reference,
            target.clone(),
            origin,
        ));
        if current.direct_kind != ProjectResolvedTypeKind::TypeAlias {
            return ProjectModuleReferenceProvenancePath::new(
                first_reference,
                hops,
                None,
                None,
                Some(target),
            );
        }
        let Some(next_resolution) = alias_resolution_by_owner.get(&target) else {
            panic!("ValueError: Concrete alias provenance requires its base resolution.");
        };
        current = next_resolution.clone();
    }
}

fn _origin_for_symbol(
    (local_occurrence, imported_binding, target_occurrence): (
        &Option<Arc<ProjectDeclarationOccurrence>>,
        &Option<Arc<ProjectResolvedImportedBinding>>,
        &Arc<ProjectDeclarationOccurrence>,
    ),
    local_origins: &_LocalOrigins,
    imported_origins: &_ImportedOrigins,
    message: &str,
) -> Arc<ProjectModuleOriginPath> {
    let result = match (local_occurrence, imported_binding) {
        (Some(local), _) => local_origins.get(&_declaration_identity(local)),
        (None, Some(binding)) => imported_origins.get(&_import_identity(&binding.request)),
        (None, None) => panic!("AssertionError"),
    };
    match result {
        Some(origin) if origin.target_occurrence == _declaration_identity(target_occurrence) => {
            origin.clone()
        }
        _ => panic!("ValueError: {message}"),
    }
}

/// py: `_project/module_attribution.py:2069`
pub fn _origin_for_nominal_symbol(
    symbol: &Arc<ProjectResolvedNominalSymbol>,
    local_origins: &_LocalOrigins,
    imported_origins: &_ImportedOrigins,
) -> Arc<ProjectModuleOriginPath> {
    _origin_for_symbol(
        (
            &symbol.local_occurrence,
            &symbol.imported_binding,
            &symbol.target_occurrence,
        ),
        local_origins,
        imported_origins,
        "Resolved nominal symbol lacks one exact origin path.",
    )
}

/// py: `_project/module_attribution.py:2095`
pub fn _origin_for_relation_symbol(
    symbol: &Arc<ProjectResolvedModuleRelationSymbol>,
    local_origins: &_LocalOrigins,
    imported_origins: &_ImportedOrigins,
) -> Arc<ProjectModuleOriginPath> {
    _origin_for_symbol(
        (
            &symbol.local_occurrence,
            &symbol.imported_binding,
            &symbol.target_occurrence,
        ),
        local_origins,
        imported_origins,
        "Resolved relation symbol lacks one exact origin path.",
    )
}

/// py: `_project/module_attribution.py:2120`
pub fn _build_row_facts(
    ast: &Ast,
    catalogs: &Arc<ProjectModuleCatalogSet>,
    relation_resolutions: &Arc<ProjectModuleRelationResolutionSet>,
    provenance_by_reference: &_ProvenanceByReference,
    local_origins: &_LocalOrigins,
    imported_origins: &_ImportedOrigins,
) -> (
    Vec<Arc<ProjectModuleSourceFieldOrigin>>,
    Vec<Arc<ProjectModuleRelationLineage>>,
    Vec<Arc<ProjectModuleDependencyFact>>,
) {
    let facts: Vec<&Arc<ProjectModuleRelationRowFact>> = relation_resolutions
        .environments
        .iter()
        .flat_map(|environment| environment.row_facts.iter())
        .collect();
    let resolution_by_owner: HashMap<_, _> = relation_resolutions
        .environments
        .iter()
        .flat_map(|environment| environment.resolutions.iter())
        .map(|resolution| {
            (
                _declaration_identity(&resolution.reference.owner),
                resolution,
            )
        })
        .collect();
    let mut lineage_by_owner: HashMap<
        Arc<ProjectDeclarationOccurrenceIdentity>,
        Arc<ProjectModuleRelationLineage>,
    > = HashMap::new();
    let mut source_origins = Vec::new();
    let mut row_dependencies = Vec::new();
    let mut row_dependency_seen = HashSet::new();

    for fact in &facts {
        let owner = _declaration_identity(&fact.owner);
        if !matches!(
            fact.owner.definition,
            OccDef::Definition(Definition::SourceDef(_))
        ) {
            continue;
        }
        if fact.state.status != ProjectRelationRowSchemaStatus::Concrete {
            lineage_by_owner.insert(owner, _empty_lineage(fact));
            continue;
        }
        let schema = match &fact.state.schema {
            Some(schema) if !schema.is_unknown => schema,
            _ => panic!("ValueError: Concrete source row fact requires a concrete schema."),
        };
        let reference = ProjectModuleReferenceOccurrenceIdentity::new(
            owner.clone(),
            ProjectModuleReferenceRole::SourceShape,
            0,
        );
        let provenance = match provenance_by_reference.get(&reference) {
            Some(provenance) if provenance.paths.len() == 1 => provenance,
            _ => panic!("ValueError: Concrete source requires one exact shape provenance."),
        };
        let provenance_path = &provenance.paths[0];
        let Some(shape_owner) = &provenance_path.terminal_target else {
            panic!("ValueError: Concrete source shape must terminate nominally.");
        };
        let shape_occurrences = catalogs.find_identity(&shape_owner.identity);
        if shape_occurrences.len() != 1 {
            panic!("ValueError: Concrete source shape requires one occurrence.");
        }
        let OccDef::Definition(Definition::ShapeDef(shape)) = shape_occurrences[0].definition
        else {
            panic!("ValueError: Concrete source shape terminal must be a ShapeDef.");
        };
        let shape_fields = ast.get(shape).fields();
        if !schema.fields.keys().map(String::as_str).eq(shape_fields
            .iter()
            .map(|field| ast.get(*field).name.as_str()))
        {
            panic!("ValueError: Concrete source schema must retain exact shape order.");
        }
        let mut field_lineages = Vec::new();
        for (position, field_def) in shape_fields.iter().enumerate() {
            let name = &ast.get(*field_def).name;
            let source_field = _row_field(
                &owner,
                ProjectModuleRowFieldKind::SourceField,
                position,
                name,
            );
            let shape_field = _row_field(
                shape_owner,
                ProjectModuleRowFieldKind::ShapeField,
                position,
                name,
            );
            let origin = ProjectModuleSourceFieldOrigin {
                source_field: source_field.clone(),
                shape_field,
                source_shape_provenance: provenance_path.clone(),
            };
            origin.__post_init__();
            source_origins.push(Arc::new(origin));
            let path = ProjectModuleRowLineagePath {
                output_field: source_field.clone(),
                root_field: source_field.clone(),
                hops: Vec::new(),
            };
            path.__post_init__();
            let lineage = ProjectModuleRowFieldLineage {
                field: source_field,
                paths: vec![Arc::new(path)],
            };
            lineage.__post_init__();
            field_lineages.push(Arc::new(lineage));
        }
        let lineage = ProjectModuleRelationLineage {
            owner: owner.clone(),
            status: fact.state.status,
            reason: fact.state.reason,
            fields: field_lineages,
        };
        lineage.__post_init__();
        lineage_by_owner.insert(owner, Arc::new(lineage));
    }

    let mut pending: Vec<&Arc<ProjectModuleRelationRowFact>> = Vec::new();
    for fact in &facts {
        let definition = &fact.owner.definition;
        if matches!(
            definition,
            OccDef::Definition(Definition::SetRelationDef(_))
                | OccDef::ValuesRelationDef(_)
                | OccDef::TableFunctionRelationDef(_)
                | OccDef::UnnestRelationDef(_)
        ) {
            if fact.state.status == ProjectRelationRowSchemaStatus::Concrete {
                panic!("ValueError: Set syntax cannot publish concrete lineage.");
            }
            lineage_by_owner.insert(_declaration_identity(&fact.owner), _empty_lineage(fact));
            continue;
        }
        if !_is_table_or_query(definition) {
            continue;
        }
        if fact.state.status == ProjectRelationRowSchemaStatus::Concrete {
            pending.push(fact);
        } else {
            lineage_by_owner.insert(_declaration_identity(&fact.owner), _empty_lineage(fact));
        }
    }

    while !pending.is_empty() {
        let mut progressed = false;
        let mut next_pending = Vec::new();
        for fact in pending {
            let owner = _declaration_identity(&fact.owner);
            let Some(resolution) = resolution_by_owner.get(&owner) else {
                panic!("ValueError: Concrete relation row requires one exact resolution.");
            };
            let target_owner = _declaration_identity(&resolution.target_symbol.target_occurrence);
            let Some(upstream) = lineage_by_owner.get(&target_owner) else {
                next_pending.push(fact);
                continue;
            };
            if upstream.status != ProjectRelationRowSchemaStatus::Concrete {
                panic!("ValueError: Concrete relation row requires concrete upstream.");
            }
            let (lineage, dependencies) = _concrete_relation_lineage(
                ast,
                fact,
                resolution,
                upstream,
                local_origins,
                imported_origins,
            );
            lineage_by_owner.insert(owner, lineage);
            for dependency in dependencies {
                _append_exact_unique(&mut row_dependencies, &mut row_dependency_seen, dependency);
            }
            progressed = true;
        }
        if !progressed {
            panic!("ValueError: Concrete acyclic row lineage must make finite progress.");
        }
        pending = next_pending;
    }

    let mut expected_owners: Vec<_> = facts
        .iter()
        .map(|fact| _declaration_identity(&fact.owner))
        .collect();
    expected_owners.sort_by_key(|item| (item.module_position, item.declaration_position));
    let row_lineages = expected_owners
        .iter()
        .map(|owner| {
            lineage_by_owner
                .get(owner)
                .cloned()
                .expect("ValueError: Row lineage must cover every retained row fact.")
        })
        .collect();
    source_origins.sort_by_key(|item| {
        (
            item.source_field.owner.module_position,
            item.source_field.owner.declaration_position,
            item.source_field.field_position,
        )
    });
    (source_origins, row_lineages, row_dependencies)
}

/// py: `_project/module_attribution.py:2304`
pub fn _concrete_relation_lineage(
    ast: &Ast,
    fact: &Arc<ProjectModuleRelationRowFact>,
    resolution: &Arc<ProjectResolvedModuleRelationReference>,
    upstream: &Arc<ProjectModuleRelationLineage>,
    local_origins: &_LocalOrigins,
    imported_origins: &_ImportedOrigins,
) -> (
    Arc<ProjectModuleRelationLineage>,
    Vec<Arc<ProjectModuleDependencyFact>>,
) {
    let owner = _declaration_identity(&fact.owner);
    let Some((from_clause, select_items, _)) = _select_relation(ast, &fact.owner.definition) else {
        panic!("TypeError: Concrete relation lineage requires a table or query.");
    };
    let schema = match &fact.state.schema {
        Some(schema) if !schema.is_unknown => schema,
        _ => panic!("ValueError: Concrete relation lineage requires a concrete schema."),
    };
    let upstream_by_name: HashMap<&str, &Arc<ProjectModuleRowFieldLineage>> = upstream
        .fields
        .iter()
        .map(|item| (item.field.name.as_str(), item))
        .collect();
    if upstream_by_name.len() != upstream.fields.len() {
        panic!("ValueError: Concrete upstream lineage fields must have unique names.");
    }
    let relation_origin =
        _origin_for_relation_symbol(&resolution.target_symbol, local_origins, imported_origins);
    let from = ast.get(from_clause);
    let source_name = from
        .binding_name
        .as_deref()
        .filter(|name| !name.is_empty())
        .unwrap_or(&from.source_name);
    let mut fields = Vec::new();
    let mut dependencies = Vec::new();
    let mut dependency_seen = HashSet::new();
    let mut output_names = Vec::new();
    for (position, item) in select_items.iter().enumerate() {
        let Some((output_name, lookup_name)) = _direct_field_names(ast, *item, source_name) else {
            panic!("ValueError: Concrete Slice 11 lineage requires direct fields only.");
        };
        let Some(upstream_lineage) = upstream_by_name.get(lookup_name.as_str()) else {
            panic!("ValueError: Concrete lineage requires one upstream field.");
        };
        let output_field = _row_field(
            &owner,
            ProjectModuleRowFieldKind::RelationOutput,
            position,
            &output_name,
        );
        let reference = ProjectModuleReferenceOccurrenceIdentity::new(
            owner.clone(),
            ProjectModuleReferenceRole::RowField,
            position as i64,
        );
        let projection_kind = if output_name == lookup_name {
            ProjectModuleProjectionKind::Direct
        } else {
            ProjectModuleProjectionKind::Renamed
        };
        let paths = upstream_lineage
            .paths
            .iter()
            .map(|upstream_path| {
                let hop = ProjectModuleRowLineageHop {
                    reference: reference.clone(),
                    projection_kind,
                    output_field: output_field.clone(),
                    upstream_field: upstream_lineage.field.clone(),
                    relation_origin: relation_origin.clone(),
                };
                hop.__post_init__();
                let path = ProjectModuleRowLineagePath {
                    output_field: output_field.clone(),
                    root_field: upstream_path.root_field.clone(),
                    hops: std::iter::once(Arc::new(hop))
                        .chain(upstream_path.hops.iter().cloned())
                        .collect(),
                };
                path.__post_init__();
                Arc::new(path)
            })
            .collect();
        let field_lineage = ProjectModuleRowFieldLineage {
            field: output_field,
            paths,
        };
        field_lineage.__post_init__();
        fields.push(Arc::new(field_lineage));
        let dependency = ProjectModuleDependencyFact::new(
            ProjectModuleDependencyKind::RowFieldReference,
            reference,
            None,
            Some(upstream_lineage.field.clone()),
            relation_origin.clone(),
        );
        _append_exact_unique(&mut dependencies, &mut dependency_seen, dependency);
        output_names.push(output_name);
    }
    if !schema.fields.keys().eq(output_names.iter()) {
        panic!("ValueError: Concrete lineage outputs must retain exact schema order.");
    }
    let lineage = ProjectModuleRelationLineage {
        owner,
        status: fact.state.status,
        reason: fact.state.reason,
        fields,
    };
    lineage.__post_init__();
    (Arc::new(lineage), dependencies)
}

/// py: `_project/module_attribution.py:2412`
pub fn _empty_lineage(
    fact: &Arc<ProjectModuleRelationRowFact>,
) -> Arc<ProjectModuleRelationLineage> {
    if fact.state.status == ProjectRelationRowSchemaStatus::Concrete {
        panic!("ValueError: Concrete row facts require concrete lineage.");
    }
    let lineage = ProjectModuleRelationLineage {
        owner: _declaration_identity(&fact.owner),
        status: fact.state.status,
        reason: fact.state.reason,
        fields: Vec::new(),
    };
    lineage.__post_init__();
    Arc::new(lineage)
}

/// py: `_project/module_attribution.py:3256`
pub fn _declaration_identity(
    occurrence: &Arc<ProjectDeclarationOccurrence>,
) -> Arc<ProjectDeclarationOccurrenceIdentity> {
    project_declaration_occurrence_identity(occurrence)
}

/// py: `_project/module_attribution.py:3264`
pub fn _import_identity(
    request: &Arc<ProjectModuleImportRequest>,
) -> Arc<ProjectModuleImportOccurrenceIdentity> {
    let value = ProjectModuleImportOccurrenceIdentity {
        binding_identity: request.identity.clone(),
        target_module_path: request.target_module_path.clone(),
        exported_name: request.exported_name.clone(),
        module_statement_position: request.module_statement_position,
        item_position: request.item_position,
    };
    value.__post_init__();
    Arc::new(value)
}

/// py: `_project/module_attribution.py:3311`
pub fn _facade_identity(
    entry: &Arc<ProjectModuleExportEntry>,
) -> Arc<ProjectModuleFacadeOccurrenceIdentity> {
    let value = ProjectModuleFacadeOccurrenceIdentity {
        owning_module_path: entry.owning_module_path.clone(),
        namespace: entry.namespace,
        declaration_kind: entry.declaration_kind,
        exposed_name: entry.exposed_name.clone(),
        module_statement_position: entry.request.module_statement_position,
        item_position: entry.request.item_position,
    };
    value.__post_init__();
    Arc::new(value)
}

/// py: `_project/module_attribution.py:3326`
pub fn _type_reference_identity(
    reference: &Arc<ProjectModuleTypeReference>,
) -> Arc<ProjectModuleReferenceOccurrenceIdentity> {
    let role = match reference.role {
        ProjectModuleTypeReferenceRole::TypeAliasBase => ProjectModuleReferenceRole::TypeAliasBase,
        ProjectModuleTypeReferenceRole::ShapeFieldType => {
            ProjectModuleReferenceRole::ShapeFieldType
        }
    };
    ProjectModuleReferenceOccurrenceIdentity::new(
        _declaration_identity(&reference.owner),
        role,
        reference.member_position,
    )
}

/// py: `_project/module_attribution.py:3346`
pub fn _source_reference_identity(
    reference: &Arc<ProjectModuleSourceShapeReference>,
) -> Arc<ProjectModuleReferenceOccurrenceIdentity> {
    ProjectModuleReferenceOccurrenceIdentity::new(
        _declaration_identity(&reference.owner),
        ProjectModuleReferenceRole::SourceShape,
        0,
    )
}

/// py: `_project/module_attribution.py:3358`
pub fn _relation_reference_identity(
    reference: &Arc<ProjectModuleRelationReference>,
) -> Arc<ProjectModuleReferenceOccurrenceIdentity> {
    ProjectModuleReferenceOccurrenceIdentity::new(
        _declaration_identity(&reference.owner),
        ProjectModuleReferenceRole::RelationFrom,
        0,
    )
}

/// py: `_project/module_attribution.py:3370`
pub fn _dependency_kind(role: ProjectModuleReferenceRole) -> ProjectModuleDependencyKind {
    match role {
        ProjectModuleReferenceRole::TypeAliasBase | ProjectModuleReferenceRole::ShapeFieldType => {
            ProjectModuleDependencyKind::TypeReference
        }
        ProjectModuleReferenceRole::SourceShape => {
            ProjectModuleDependencyKind::SourceShapeReference
        }
        ProjectModuleReferenceRole::RelationFrom => ProjectModuleDependencyKind::RelationReference,
        ProjectModuleReferenceRole::RowField => {
            panic!("ValueError: Row-field dependencies are built from row lineage.")
        }
    }
}

/// py: `_project/module_attribution.py:3385`
pub fn _validate_reference_site(
    ast: &Ast,
    identity: &ProjectModuleReferenceOccurrenceIdentity,
    owner_occurrence: &ProjectDeclarationOccurrence,
    site: &_ReferenceSite,
) {
    let definition = &owner_occurrence.definition;
    let position = identity.member_position as usize;
    let valid = match (identity.role, definition, site) {
        (
            ProjectModuleReferenceRole::TypeAliasBase,
            OccDef::Definition(Definition::TypeDef(id)),
            _ReferenceSite::TypeExpr(site),
        ) => position == 0 && ast.get(*id).base == *site,
        (
            ProjectModuleReferenceRole::ShapeFieldType,
            OccDef::Definition(Definition::ShapeDef(id)),
            _ReferenceSite::TypeExpr(site),
        ) => ast
            .get(*id)
            .fields()
            .get(position)
            .is_some_and(|field| ast.get(*field).type_expr == *site),
        (
            ProjectModuleReferenceRole::SourceShape,
            OccDef::Definition(Definition::SourceDef(id)),
            _ReferenceSite::SourceDef(site),
        ) => ast.get(*id).shape_name.is_some() && position == 0 && id == site,
        (ProjectModuleReferenceRole::RelationFrom, _, _ReferenceSite::FromClause(site)) => {
            _select_relation(ast, definition)
                .is_some_and(|(from_clause, _, _)| position == 0 && from_clause == *site)
        }
        (ProjectModuleReferenceRole::RowField, _, _ReferenceSite::SelectItem(site)) => {
            _select_relation(ast, definition).is_some_and(|(_, select_items, _)| {
                select_items.get(position) == Some(site)
                    && matches!(
                        ast.get(*site).expression,
                        Expr::NameExpr(_) | Expr::DottedNameExpr(_)
                    )
            })
        }
        _ => false,
    };
    if !valid {
        panic!("ValueError: Reference attribution does not match its retained site.");
    }
}

/// py: `_project/module_attribution.py:3430`
pub fn _direct_field_names(
    ast: &Ast,
    item: Id<SelectItem>,
    source_name: &str,
) -> Option<(String, String)> {
    let item = ast.get(item);
    let alias = item.alias.as_deref().filter(|alias| !alias.is_empty());
    match item.expression {
        Expr::NameExpr(name) => {
            let name = &ast.get(name).name;
            Some((alias.unwrap_or(name).to_owned(), name.clone()))
        }
        Expr::DottedNameExpr(dotted) => match ast.get(dotted).parts.as_slice() {
            [first, second] if first == source_name => {
                Some((alias.unwrap_or(second).to_owned(), second.clone()))
            }
            _ => None,
        },
        _ => None,
    }
}

/// py: `_project/module_attribution.py:3445`
pub fn _validate_position(value: i64, label: &str) {
    if value < 0 {
        panic!("ValueError: {label} position must be a non-negative integer.");
    }
}

/// py: `_project/module_attribution.py:3465` (`_tuple_mapping` folded in)
pub fn _bucket<KeyT: std::hash::Hash + Eq, ValueT: Clone>(
    values: &[ValueT],
    key: impl Fn(&ValueT) -> KeyT,
) -> IndexMap<KeyT, Vec<ValueT>> {
    let mut buckets: IndexMap<KeyT, Vec<ValueT>> = IndexMap::new();
    for value in values {
        buckets.entry(key(value)).or_default().push(value.clone());
    }
    buckets
}

/// py: `_project/module_attribution.py:3481`
pub fn _insert_one<KeyT: std::hash::Hash + Eq, ValueT>(
    values: &mut IndexMap<KeyT, ValueT>,
    key: KeyT,
    value: ValueT,
    label: &str,
) {
    if values.contains_key(&key) {
        panic!("ValueError: Duplicate {label} occurrence.");
    }
    values.insert(key, value);
}

/// py: `_project/module_attribution.py:3492`
pub fn _append_exact_unique<ValueT: std::hash::Hash + Eq + Clone>(
    values: &mut Vec<ValueT>,
    seen: &mut HashSet<ValueT>,
    value: ValueT,
) {
    if seen.insert(value.clone()) {
        values.push(value);
    }
}

/// py: `_project/module_attribution.py:3504`
#[derive(Debug)]
pub struct CompiledDeclarationOccurrence {
    pub root: Arc<CompiledProjectInput>,
    pub address: Arc<Address>,
    pub module_path: pyvalue::PyStr,
    pub module_position: i64,
    pub declaration_position: i64,
    pub namespace: String,
    pub kind: String,
    pub name: String,
    pub let_position: Option<i64>,
}
impl PartialEq for CompiledDeclarationOccurrence {
    /// Python identity (`eq=False`).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for CompiledDeclarationOccurrence {}
impl std::hash::Hash for CompiledDeclarationOccurrence {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl CompiledDeclarationOccurrence {
    /// py: line 3517
    pub fn __post_init__(&self) -> Result<(), CompiledError> {
        let expected = [
            Value::Path(self.module_path.clone()),
            Value::Int(self.module_position),
            Value::Int(self.declaration_position),
            Value::Str(self.namespace.clone()),
            Value::Str(self.kind.clone()),
            Value::Str(self.name.clone()),
            self.let_position.map_or(Value::None, Value::Int),
        ];
        match self.root.records.get(&self.address) {
            Some(record) if self.address.kind == "declaration" && record.values == expected => {
                Ok(())
            }
            _ => Err(CompiledError::new("COMPILED_DECLARATION_CORRESPONDENCE")),
        }
    }
}

/// py: `_project/module_attribution.py:3544`
pub fn compiled_declarations(
    root: &Arc<CompiledProjectInput>,
) -> Result<Vec<Arc<CompiledDeclarationOccurrence>>, SchemaError> {
    root.verify()?;
    let text = |value: &Value| match value {
        Value::Str(text) => Ok(text.clone()),
        _ => Err(CompiledError::new("COMPILED_DECLARATION_CORRESPONDENCE")),
    };
    let int = |value: &Value| match value {
        Value::Int(number) => Ok(*number),
        _ => Err(CompiledError::new("COMPILED_DECLARATION_CORRESPONDENCE")),
    };
    let mut result = Vec::new();
    for (address, record) in &root.records {
        if record.address.kind != "declaration" {
            continue;
        }
        let [
            module_path,
            module_position,
            declaration_position,
            namespace,
            kind,
            name,
            let_position,
        ] = record.values.as_slice()
        else {
            return Err(CompiledError::new("COMPILED_DECLARATION_CORRESPONDENCE").into());
        };
        let occurrence = CompiledDeclarationOccurrence {
            root: root.clone(),
            address: address.clone(),
            module_path: match module_path {
                Value::Str(text) => pyvalue::PyStr::from(text),
                Value::Path(path) => path.clone(),
                _ => return Err(CompiledError::new("COMPILED_DECLARATION_CORRESPONDENCE").into()),
            },
            module_position: int(module_position)?,
            declaration_position: int(declaration_position)?,
            namespace: text(namespace)?,
            kind: text(kind)?,
            name: text(name)?,
            let_position: match let_position {
                Value::None => None,
                other => Some(int(other)?),
            },
        };
        occurrence.__post_init__()?;
        result.push(Arc::new(occurrence));
    }
    Ok(result)
}
