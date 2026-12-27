//! Attribute each reference, dependency and row lineage to its exact module evidence.
//! Invalid evidence returns through the same error path as the builder's root checks.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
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
    Ast, Definition, Expr, FieldDef, FromClause, Id, LetClause, SelectItem, ShapeDef, SourceDef,
    TypeExpr,
};
use pietto_diag::errors::Diagnostic;
use pietto_project_base::_project::project_compiled_schema::{
    Address, CompiledError, SchemaError, Value,
};
use pyvalue::PyStr;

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
use crate::_project::module_graph::{
    _build_project_module_diagnostic_set, ProjectModuleDiagnosticSet, ProjectModuleGraph,
};
use crate::_project::module_relation_resolution::{
    _build_project_module_relation_resolution_set, _exact_imported_target_blocker_roots,
    ProjectModuleRelationReference, ProjectModuleRelationResolutionIssueStatus,
    ProjectModuleRelationResolutionSet, ProjectModuleRelationRowFact,
    ProjectResolvedModuleRelationReference, ProjectResolvedModuleRelationSymbol,
};
use crate::_project::module_resolution::{
    _build_project_type_source_resolution_set, _dependency_first_vertices,
    ProjectModuleSourceShapeReference, ProjectModuleTypeReference, ProjectModuleTypeReferenceRole,
    ProjectResolvedModuleTypeReference, ProjectResolvedNominalSymbol,
    ProjectTypeSourceResolutionSet, shape_fields, shape_type_at,
};
use crate::_project::module_semantic_fact_preservation::{
    ProjectModuleRelationSemanticFacts, ProjectModuleSemanticFactSet,
};
use crate::_project::project_ir::py_eq;
use crate::_project::project_multifact::_same_arcs;
use crate::_project::selected_input_index::{ProjectSelectedInputEntry, ProjectSelectedInputIndex};
use crate::_project::trusted_source::ProjectSource;
use crate::py::DefinitionOrValuesRelationDefEtcab6652 as OccDef;
use crate::py::ProjectDeclarationOccurrenceOrProjectImportedExportCandidate as ResolvedFrom;
use pyvalue::{PyError, PyErrorKind};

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
    pub fn __post_init__(&self) -> Result<(), PyError> {
        if self.exported_name.is_empty() {
            return Err(attribution_error(
                "Import occurrence requires an exported name.",
            ));
        }
        _validate_position(self.module_statement_position, "import statement")?;
        _validate_position(self.item_position, "import item")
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
    pub fn __post_init__(&self) -> Result<(), PyError> {
        ProjectModuleIdentity::new(&self.owning_module_path)?;
        if self.exposed_name.is_empty() {
            return Err(attribution_error(
                "Facade occurrence requires an exposed name.",
            ));
        }
        _validate_position(self.module_statement_position, "export statement")?;
        _validate_position(self.item_position, "export item")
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
    ) -> Result<Arc<Self>, PyError> {
        let value = Self {
            owner,
            role,
            member_position,
        };
        value.__post_init__()?;
        Ok(Arc::new(value))
    }
    /// py: line 218
    pub fn __post_init__(&self) -> Result<(), PyError> {
        _validate_position(self.member_position, "reference member")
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
    ) -> Result<Arc<Self>, PyError> {
        let value = Self {
            identity,
            relation,
            semantic_field,
        };
        value.__post_init__()?;
        Ok(Arc::new(value))
    }
    /// py: line 238
    pub fn __post_init__(&self) -> Result<(), PyError> {
        if self.identity.kind != ProjectModuleRowFieldKind::RelationOutput {
            return Err(type_error(
                "Relation output attribution requires an exact output identity.",
            ));
        }
        let schema = self.relation.state.schema.as_ref();
        let (true, ProjectRelationRowSchemaStatus::Concrete, Some(schema), true) = (
            _is_table_or_query(&self.relation.owner.definition),
            self.relation.state.status,
            schema,
            _declaration_identity(&self.relation.owner) == self.identity.owner,
        ) else {
            return Err(attribution_error(
                "Relation output attribution requires one concrete relation owner.",
            ));
        };
        let position = self.identity.field_position as usize;
        if !schema
            .fields
            .get_index(position)
            .is_some_and(|(_, field)| Arc::ptr_eq(field, &self.semantic_field))
            || self.identity.name != self.semantic_field.name
        {
            return Err(attribution_error(
                "Relation output identity must retain exact semantic field order.",
            ));
        }
        Ok(())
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
    pub fn new(request: &Arc<ProjectModuleImportRequest>) -> Result<Arc<Self>, PyError> {
        Ok(Arc::new(Self {
            identity: _import_identity(request)?,
            request: request.clone(),
        }))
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
    pub fn __post_init__(&self) -> Result<(), PyError> {
        if *_facade_identity(&self.entry)? != *self.identity
            || self.entry.origin != self.origin
            || self.entry.target_identity != self.target_identity
            || self.target_occurrence.identity != self.target_identity
        {
            return Err(attribution_error(
                "Facade attribution evidence does not match.",
            ));
        }
        Ok(())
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

impl _ReferenceSite {
    /// The site's arena node.
    pub fn raw(&self) -> pietto_ast::ast_nodes::NodeId {
        match self {
            Self::TypeExpr(id) => id.raw(),
            Self::SourceDef(id) => id.raw(),
            Self::FromClause(id) => id.raw(),
            Self::SelectItem(id) => id.raw(),
        }
    }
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
    fn new(
        ast: &Ast,
        owner: &Arc<ProjectDeclarationOccurrenceIdentity>,
        role: ProjectModuleReferenceRole,
        member_position: i64,
        owner_occurrence: &Arc<ProjectDeclarationOccurrence>,
        site: _ReferenceSite,
        fields: &[Id<FieldDef>],
    ) -> Result<Arc<Self>, PyError> {
        let value = Self {
            identity: ProjectModuleReferenceOccurrenceIdentity::new(
                owner.clone(),
                role,
                member_position,
            )?,
            owner_occurrence: owner_occurrence.clone(),
            site,
        };
        value.validate(ast, Some(fields))?;
        Ok(Arc::new(value))
    }
    /// py: line 365
    pub fn __post_init__(&self, ast: &Ast) -> Result<(), PyError> {
        self.validate(ast, None)
    }
    fn validate(&self, ast: &Ast, fields: Option<&[Id<FieldDef>]>) -> Result<(), PyError> {
        if _declaration_identity(&self.owner_occurrence) != self.identity.owner {
            return Err(attribution_error(
                "Reference attribution owner evidence does not match.",
            ));
        }
        _validate_reference_site(
            ast,
            &self.identity,
            &self.owner_occurrence,
            &self.site,
            fields,
        )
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
    pub fn __post_init__(&self) -> Result<(), PyError> {
        let binding = &self.import_occurrence.binding_identity;
        let facade = &self.facade_occurrence;
        if facade.owning_module_path != self.import_occurrence.target_module_path.as_str()
            || self.import_occurrence.exported_name != facade.exposed_name
            || binding.namespace != facade.namespace
            || binding.declaration_kind != facade.declaration_kind
            || self.target_identity.namespace != facade.namespace
            || self.target_identity.declaration_kind != facade.declaration_kind
        {
            return Err(attribution_error(
                "Access hop identities do not form one direct route.",
            ));
        }
        Ok(())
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
    pub fn __post_init__(&self) -> Result<(), PyError> {
        ProjectModuleIdentity::new(&self.owning_module_path)?;
        if self.local_name.is_empty() {
            return Err(attribution_error(
                "Origin path requires a local lookup name.",
            ));
        }
        let target = &self.target_occurrence.identity;
        let imported = match (&self.local_occurrence, &self.import_occurrence) {
            (Some(_), Some(_)) | (None, None) => {
                return Err(attribution_error(
                    "Origin path requires exactly one local source.",
                ));
            }
            _ if target.namespace != self.namespace
                || target.declaration_kind != self.declaration_kind =>
            {
                return Err(attribution_error(
                    "Origin path target namespace or kind mismatch.",
                ));
            }
            (Some(local), None) => {
                if *local != self.target_occurrence
                    || target.module_path != self.owning_module_path
                    || target.declared_name != self.local_name
                    || !self.hops.is_empty()
                {
                    return Err(attribution_error(
                        "Local origin path must be one exact self path.",
                    ));
                }
                return Ok(());
            }
            (None, Some(imported)) => imported,
        };
        let binding = &imported.binding_identity;
        if binding.owning_module_path != self.owning_module_path
            || binding.namespace != self.namespace
            || binding.declaration_kind != self.declaration_kind
            || binding.local_binding_name != self.local_name
            || self
                .hops
                .first()
                .is_none_or(|first| first.import_occurrence != *imported)
            || self.hops.iter().any(|hop| hop.target_identity != *target)
        {
            return Err(attribution_error(
                "Imported origin path does not match its local binding.",
            ));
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
                return Err(attribution_error(
                    "Origin path re-export hops are not contiguous.",
                ));
            }
        }
        if self.hops.last().is_none_or(|last| {
            last.facade_origin != ProjectModuleExportEntryOrigin::LocalDeclaration
                || last.facade_occurrence.owning_module_path != target.module_path
        }) {
            return Err(attribution_error(
                "Imported origin path must terminate at a local facade.",
            ));
        }
        Ok(())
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
    ) -> Result<Arc<Self>, PyError> {
        let value = Self {
            reference,
            target,
            origin,
        };
        value.__post_init__()?;
        Ok(Arc::new(value))
    }
    /// py: line 492
    pub fn __post_init__(&self) -> Result<(), PyError> {
        if self.origin.target_occurrence != self.target
            || self.origin.owning_module_path != self.reference.owner.identity.module_path
        {
            return Err(attribution_error(
                "Provenance hop target and origin disagree.",
            ));
        }
        Ok(())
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
    ) -> Result<Arc<Self>, PyError> {
        let value = Self {
            reference,
            hops,
            terminal_builtin,
            terminal_reference,
            terminal_target,
        };
        value.__post_init__()?;
        Ok(Arc::new(value))
    }
    /// py: line 517
    pub fn __post_init__(&self) -> Result<(), PyError> {
        if self.terminal_builtin.is_none() == self.terminal_target.is_none() {
            return Err(attribution_error(
                "Provenance path requires exactly one terminal.",
            ));
        }
        if let Some(builtin) = &self.terminal_builtin {
            if !_PROJECT_BUILTIN_TYPE_NAMES.contains(&builtin.as_str()) {
                return Err(attribution_error(
                    "Provenance builtin terminal must be canonical.",
                ));
            }
            if self.terminal_reference.is_none() {
                return Err(type_error(
                    "Builtin provenance requires its terminal reference.",
                ));
            }
        } else if self.terminal_reference.is_some() {
            return Err(attribution_error(
                "Nominal provenance forbids a builtin reference.",
            ));
        }
        if let (Some(first), Some(last)) = (self.hops.first(), self.hops.last()) {
            if first.reference != self.reference {
                return Err(attribution_error(
                    "Provenance path must start at its reference.",
                ));
            }
            if self
                .hops
                .windows(2)
                .any(|pair| pair[1].reference.owner != pair[0].target)
            {
                return Err(attribution_error(
                    "Provenance alias hops are not contiguous.",
                ));
            }
            if self
                .terminal_target
                .as_ref()
                .is_some_and(|target| last.target != *target)
            {
                return Err(attribution_error(
                    "Provenance nominal terminal is not the final hop.",
                ));
            }
            if self
                .terminal_reference
                .as_ref()
                .is_some_and(|reference| reference.owner != last.target)
            {
                return Err(attribution_error(
                    "Builtin provenance terminal is not contiguous.",
                ));
            }
        } else if self.terminal_target.is_some() {
            return Err(attribution_error(
                "Nominal provenance terminal requires a hop.",
            ));
        } else if self.terminal_reference.as_ref() != Some(&self.reference) {
            return Err(attribution_error(
                "Direct builtin provenance must retain its reference.",
            ));
        }
        Ok(())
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
    pub fn __post_init__(&self) -> Result<(), PyError> {
        if self.import_occurrence.binding_identity.owning_module_path != self.origin.path
            || self.target.path != self.import_occurrence.target_module_path.as_str()
        {
            return Err(attribution_error(
                "Module dependency endpoints do not match evidence.",
            ));
        }
        Ok(())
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
    ) -> Result<Arc<Self>, PyError> {
        let value = Self {
            kind,
            reference,
            target_declaration,
            target_row_field,
            origin_path: Some(origin_path),
        };
        value.__post_init__()?;
        Ok(Arc::new(value))
    }
    /// py: line 620
    pub fn __post_init__(&self) -> Result<(), PyError> {
        let row = self.kind == ProjectModuleDependencyKind::RowFieldReference;
        let target_owner = match (&self.target_declaration, &self.target_row_field) {
            (Some(declaration), None) if !row => declaration,
            (None, Some(field)) if row => &field.owner,
            (Some(_), None) => {
                return Err(attribution_error(
                    "Row dependency requires a row-field target.",
                ));
            }
            (None, Some(_)) => {
                return Err(attribution_error(
                    "Nominal dependency requires a declaration target.",
                ));
            }
            _ => {
                return Err(attribution_error(
                    "Dependency fact requires exactly one target domain.",
                ));
            }
        };
        let Some(origin_path) = &self.origin_path else {
            return Err(attribution_error(
                "Concrete dependency requires its exact origin path.",
            ));
        };

        if origin_path.target_occurrence != *target_owner
            || origin_path.owning_module_path != self.reference.owner.identity.module_path
        {
            return Err(attribution_error(
                "Dependency target and origin path disagree.",
            ));
        }
        Ok(())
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
    pub fn __post_init__(&self) -> Result<(), PyError> {
        if self.source_field.kind != ProjectModuleRowFieldKind::SourceField {
            return Err(type_error(
                "Source field origin requires a source-row field.",
            ));
        }
        if self.shape_field.kind != ProjectModuleRowFieldKind::ShapeField {
            return Err(type_error("Source field origin requires a shape field."));
        }
        let provenance = &self.source_shape_provenance;
        if provenance.reference.owner != self.source_field.owner
            || provenance.reference.role != ProjectModuleReferenceRole::SourceShape
            || provenance.terminal_target.as_ref() != Some(&self.shape_field.owner)
            || self.source_field.field_position != self.shape_field.field_position
            || self.source_field.name != self.shape_field.name
        {
            return Err(attribution_error(
                "Source and shape field origin facts do not align.",
            ));
        }
        Ok(())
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
    pub fn __post_init__(&self) -> Result<(), PyError> {
        if self.reference.role != ProjectModuleReferenceRole::RowField {
            return Err(type_error(
                "Row lineage hop requires a row-field reference.",
            ));
        }
        if self.output_field.kind != ProjectModuleRowFieldKind::RelationOutput {
            return Err(type_error("Row lineage hop requires a relation output."));
        }
        if self.reference.owner != self.output_field.owner
            || self.reference.member_position != self.output_field.field_position
            || self.relation_origin.target_occurrence != self.upstream_field.owner
            || self.relation_origin.owning_module_path != self.reference.owner.identity.module_path
        {
            return Err(attribution_error(
                "Row lineage hop occurrence identities do not align.",
            ));
        }
        Ok(())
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
    pub fn __post_init__(&self) -> Result<(), PyError> {
        if self.root_field.kind != ProjectModuleRowFieldKind::SourceField {
            return Err(type_error("Row lineage path requires a source-field root."));
        }
        let (Some(first), Some(last)) = (self.hops.first(), self.hops.last()) else {
            if self.output_field != self.root_field {
                return Err(attribution_error(
                    "Zero-hop lineage must be its source-field root.",
                ));
            }
            return Ok(());
        };
        if first.output_field != self.output_field {
            return Err(attribution_error(
                "Row lineage path must start at its output field.",
            ));
        }
        if self
            .hops
            .windows(2)
            .any(|pair| pair[0].upstream_field != pair[1].output_field)
        {
            return Err(attribution_error("Row lineage hops are not contiguous."));
        }
        if last.upstream_field != self.root_field {
            return Err(attribution_error(
                "Row lineage path must terminate at its root field.",
            ));
        }
        Ok(())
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
    pub fn __post_init__(&self) -> Result<(), PyError> {
        if self.paths.is_empty()
            || self
                .paths
                .iter()
                .any(|path| path.output_field != self.field)
        {
            return Err(attribution_error(
                "Concrete row field lineage requires complete paths.",
            ));
        }
        if self.paths.iter().collect::<HashSet<_>>().len() != self.paths.len() {
            return Err(attribution_error(
                "Row field lineage forbids duplicate exact paths.",
            ));
        }
        Ok(())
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
    pub fn __post_init__(&self) -> Result<(), PyError> {
        if !_RELATION_KINDS.contains(&self.owner.identity.declaration_kind) {
            return Err(type_error(
                "Relation lineage requires a relation occurrence.",
            ));
        }
        if self.status != ProjectRelationRowSchemaStatus::Concrete {
            if !self.fields.is_empty() {
                return Err(attribution_error(
                    "Non-concrete relation lineage must be empty.",
                ));
            }
            return Ok(());
        }
        if self
            .fields
            .iter()
            .any(|field| field.field.owner != self.owner)
        {
            return Err(attribution_error(
                "Relation lineage fields must belong to its owner.",
            ));
        }
        if self
            .fields
            .windows(2)
            .any(|pair| pair[0].field.field_position >= pair[1].field.field_position)
        {
            return Err(attribution_error(
                "Relation lineage fields must be unique and ordered.",
            ));
        }
        Ok(())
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
    pub _provenance_by_reference: Arc<
        IndexMap<
            Arc<ProjectModuleReferenceOccurrenceIdentity>,
            Vec<Arc<ProjectModuleReferenceProvenance>>,
        >,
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
    // The source maps' lookups (pietto-plan `source_tables`), built once here instead of once per
    // emitted owner's source map (X1: per owner they made a batch quadratic).
    pub _declaration_occurrences:
        Arc<IndexMap<Arc<ProjectDeclarationOccurrenceIdentity>, Arc<ProjectDeclarationOccurrence>>>,
    pub _imports_by_identity: Arc<
        IndexMap<
            Arc<ProjectModuleImportOccurrenceIdentity>,
            Vec<Arc<ProjectModuleImportAttribution>>,
        >,
    >,
    pub _facades_by_identity: Arc<
        IndexMap<
            Arc<ProjectModuleFacadeOccurrenceIdentity>,
            Vec<Arc<ProjectModuleFacadeAttribution>>,
        >,
    >,
    pub _references_by_identity: Arc<
        IndexMap<
            Arc<ProjectModuleReferenceOccurrenceIdentity>,
            Arc<ProjectModuleReferenceAttribution>,
        >,
    >,
    pub _references_by_site:
        Arc<IndexMap<pietto_ast::ast_nodes::NodeId, Vec<Arc<ProjectModuleReferenceAttribution>>>>,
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
    fn new(authority: Arc<_ProjectModuleAttributionAuthority>) -> Arc<Self> {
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

        let mut declaration_occurrences = IndexMap::new();
        for value in &declarations {
            declaration_occurrences.insert(value.identity.clone(), value.occurrence.clone());
        }
        for catalog in &authority.catalogs.catalogs {
            for occurrence in (catalog.lets.iter())
                .chain(&catalog.table_functions)
                .chain(&catalog.unnests)
            {
                declaration_occurrences
                    .insert(_declaration_identity(occurrence), occurrence.clone());
            }
        }
        Arc::new(Self {
            _origins_by_target: _bucket(&origins, |item| item.target_occurrence.identity.clone()),
            _provenance_by_reference: Arc::new(_bucket(&reference_provenance, |item| {
                item.reference.clone()
            })),
            _declaration_occurrences: Arc::new(declaration_occurrences),
            _imports_by_identity: Arc::new(_bucket(&imports, |item| item.identity.clone())),
            _facades_by_identity: Arc::new(_bucket(&facades, |item| item.identity.clone())),
            _references_by_identity: Arc::new(
                (references.iter())
                    .map(|item| (item.identity.clone(), item.clone()))
                    .collect(),
            ),
            _references_by_site: Arc::new(_bucket(&references, |item| item.site.raw())),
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
            binding_authority: authority.binding_authority.clone(),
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
    /// py: line 1003, the checks `new` skips (its collections are the authority's canonical ones
    /// by construction): a copy with replaced fields (Python's `dataclasses.replace`) runs them.
    /// The exact-type checks (`_require_tuple`, the authority types) are the field types here.
    pub fn __post_init__(&self) -> Result<(), PyError> {
        if !Arc::ptr_eq(&self._authority.binding_authority, &self.binding_authority) {
            return Err(attribution_error(
                "Attribution fact set must retain exact binding authority.",
            ));
        }
        fn repeats<T: std::hash::Hash + Eq>(values: &[T]) -> bool {
            values.iter().collect::<HashSet<_>>().len() != values.len()
        }
        for (repeated, label) in [
            (repeats(&self.declarations), "declarations"),
            (repeats(&self.imports), "imports"),
            (repeats(&self.facades), "facades"),
            (repeats(&self.references), "references"),
            (repeats(&self.origins), "origins"),
            (repeats(&self.reference_provenance), "reference provenance"),
            (repeats(&self.module_dependencies), "module dependencies"),
            (repeats(&self.dependencies), "dependencies"),
            (repeats(&self.source_field_origins), "source field origins"),
            (
                repeats(&self.relation_output_fields),
                "relation output fields",
            ),
            (repeats(&self.row_lineages), "row lineages"),
        ] {
            if repeated {
                return Err(attribution_error(format!(
                    "Fact-set {label} must not repeat exact facts."
                )));
            }
        }
        fn keys<T, K>(values: &[Arc<T>], key: impl Fn(&T) -> &K) -> Vec<&K> {
            values.iter().map(|item| key(item)).collect()
        }
        for (repeated, label) in [
            (
                repeats(&keys(&self.declarations, |i| &i.identity)),
                "declarations",
            ),
            (repeats(&keys(&self.imports, |i| &i.identity)), "imports"),
            (repeats(&keys(&self.facades, |i| &i.identity)), "facades"),
            (
                repeats(&keys(&self.references, |i| &i.identity)),
                "references",
            ),
            (
                repeats(&keys(&self.reference_provenance, |i| &i.reference)),
                "reference provenance",
            ),
            (
                repeats(&keys(&self.source_field_origins, |i| &i.source_field)),
                "source field origins",
            ),
            (
                repeats(&keys(&self.relation_output_fields, |i| &i.identity)),
                "relation output fields",
            ),
            (
                repeats(&keys(&self.row_lineages, |i| &i.owner)),
                "row lineages",
            ),
        ] {
            if repeated {
                return Err(attribution_error(format!(
                    "Fact-set {label} identities must be unique."
                )));
            }
        }
        // Relation lets own references and outputs but are not declarations.
        let mut declaration_ids: HashSet<Arc<ProjectDeclarationOccurrenceIdentity>> = self
            .declarations
            .iter()
            .map(|item| item.identity.clone())
            .collect();
        for catalog in &self._authority.catalogs.catalogs {
            for occurrence in (catalog.lets.iter())
                .chain(&catalog.table_functions)
                .chain(&catalog.unnests)
            {
                declaration_ids.insert(_declaration_identity(occurrence));
            }
        }
        let import_ids: HashSet<_> = self.imports.iter().map(|item| &item.identity).collect();
        let facades_by_id: HashMap<_, _> = (self.facades.iter())
            .map(|item| (&item.identity, item))
            .collect();
        let reference_ids: HashSet<_> = self.references.iter().map(|item| &item.identity).collect();
        let origin_paths: HashSet<_> = self.origins.iter().collect();
        let lineage_by_field: HashMap<_, _> = (self.row_lineages.iter())
            .flat_map(|lineage| lineage.fields.iter())
            .map(|field_lineage| (&field_lineage.field, field_lineage))
            .collect();
        let source_origins_by_field: HashSet<_> = (self.source_field_origins.iter())
            .map(|item| &item.source_field)
            .collect();
        if (self.relation_output_fields.iter())
            .any(|item| !declaration_ids.contains(&item.identity.owner))
        {
            return Err(attribution_error(
                "Relation output field owner must be a declaration attribution.",
            ));
        }
        if (self.facades.iter()).any(|item| !declaration_ids.contains(&item.target_occurrence)) {
            return Err(attribution_error(
                "Facade attribution target must be a declaration.",
            ));
        }
        for origin in &self.origins {
            if !declaration_ids.contains(&origin.target_occurrence) {
                return Err(attribution_error(
                    "Origin target must be a declaration attribution.",
                ));
            }
            match &origin.local_occurrence {
                Some(local) => {
                    if !declaration_ids.contains(local) {
                        return Err(attribution_error(
                            "Local origin must use a declaration attribution.",
                        ));
                    }
                }
                None => {
                    if !(origin.import_occurrence.as_ref()).is_some_and(|i| import_ids.contains(i))
                    {
                        return Err(attribution_error(
                            "Imported origin must use an import attribution.",
                        ));
                    }
                }
            }
            for hop in &origin.hops {
                let facade = facades_by_id.get(&hop.facade_occurrence);
                let Some(facade) = facade.filter(|_| import_ids.contains(&hop.import_occurrence))
                else {
                    return Err(attribution_error(
                        "Origin hops require retained import and facade facts.",
                    ));
                };
                if facade.origin != hop.facade_origin
                    || facade.target_identity != hop.target_identity
                    || facade.target_occurrence != origin.target_occurrence
                {
                    return Err(attribution_error(
                        "Origin hop must match its retained facade attribution.",
                    ));
                }
            }
        }
        if (self.references.iter()).any(|item| !declaration_ids.contains(&item.identity.owner)) {
            return Err(attribution_error(
                "Reference owner must be a declaration attribution.",
            ));
        }
        let mut provenance_paths = HashSet::new();
        let mut relation_origins_by_owner: HashMap<_, HashSet<_>> = HashMap::new();
        for provenance in &self.reference_provenance {
            if !reference_ids.contains(&provenance.reference) {
                return Err(attribution_error(
                    "Provenance requires a raw reference attribution.",
                ));
            }
            for path in &provenance.paths {
                provenance_paths.insert(path);
                if (path.terminal_target.as_ref()).is_some_and(|t| !declaration_ids.contains(t)) {
                    return Err(attribution_error(
                        "Provenance terminal must be a declaration.",
                    ));
                }
                if (path.terminal_reference.as_ref()).is_some_and(|r| !reference_ids.contains(r)) {
                    return Err(attribution_error(
                        "Builtin terminal requires a raw reference.",
                    ));
                }
                if path.hops.iter().any(|hop| {
                    !reference_ids.contains(&hop.reference)
                        || !declaration_ids.contains(&hop.target)
                        || !origin_paths.contains(&hop.origin)
                }) {
                    return Err(attribution_error(
                        "Provenance hops must close over retained facts.",
                    ));
                }
                if provenance.reference.role == ProjectModuleReferenceRole::RelationFrom
                    && let Some(first) = path.hops.first()
                {
                    (relation_origins_by_owner.entry(&provenance.reference.owner))
                        .or_default()
                        .insert(&first.origin);
                }
            }
        }
        if (self.module_dependencies.iter())
            .any(|item| !import_ids.contains(&item.import_occurrence))
        {
            return Err(attribution_error(
                "Module dependency requires an import attribution.",
            ));
        }
        for dependency in &self.dependencies {
            if !reference_ids.contains(&dependency.reference) {
                return Err(attribution_error(
                    "Dependency requires a raw reference attribution.",
                ));
            }
            if !(dependency.origin_path.as_ref()).is_some_and(|path| origin_paths.contains(path)) {
                return Err(attribution_error(
                    "Dependency requires a retained origin path.",
                ));
            }
            if (dependency.target_declaration.as_ref())
                .is_some_and(|target| !declaration_ids.contains(target))
            {
                return Err(attribution_error(
                    "Dependency target must be a declaration attribution.",
                ));
            }
            if let Some(field) = &dependency.target_row_field {
                if !declaration_ids.contains(&field.owner) {
                    return Err(attribution_error(
                        "Row dependency owner must be a declaration.",
                    ));
                }
                if !lineage_by_field.contains_key(field) {
                    return Err(attribution_error(
                        "Row dependency target must be a retained row field.",
                    ));
                }
            }
        }
        for source_origin in &self.source_field_origins {
            if !declaration_ids.contains(&source_origin.source_field.owner)
                || !declaration_ids.contains(&source_origin.shape_field.owner)
            {
                return Err(attribution_error(
                    "Source-field origin owners must be declarations.",
                ));
            }
            if !provenance_paths.contains(&source_origin.source_shape_provenance) {
                return Err(attribution_error(
                    "Source-field origin provenance must be retained.",
                ));
            }
            let Some(source_lineage) = lineage_by_field.get(&source_origin.source_field) else {
                return Err(attribution_error(
                    "Source-field origin requires its retained row field.",
                ));
            };
            if source_lineage.paths.len() != 1
                || source_lineage.paths[0].root_field != source_origin.source_field
                || !source_lineage.paths[0].hops.is_empty()
            {
                return Err(attribution_error(
                    "Source-field origin requires one zero-hop retained lineage.",
                ));
            }
        }
        for lineage in &self.row_lineages {
            if !declaration_ids.contains(&lineage.owner) {
                return Err(attribution_error(
                    "Row lineage owner must be a declaration.",
                ));
            }
            for path in lineage.fields.iter().flat_map(|field| field.paths.iter()) {
                if !source_origins_by_field.contains(&path.root_field) {
                    return Err(attribution_error(
                        "Row lineage root requires a source-field origin.",
                    ));
                }
                if !lineage_by_field.contains_key(&path.output_field)
                    || path.hops.iter().any(|hop| {
                        !lineage_by_field.contains_key(&hop.output_field)
                            || !lineage_by_field.contains_key(&hop.upstream_field)
                    })
                {
                    return Err(attribution_error(
                        "Row lineage path fields must be retained.",
                    ));
                }
                if path.hops.iter().any(|hop| {
                    !reference_ids.contains(&hop.reference)
                        || !origin_paths.contains(&hop.relation_origin)
                }) {
                    return Err(attribution_error(
                        "Row lineage paths must close over retained facts.",
                    ));
                }
                if path.hops.iter().any(|hop| {
                    !(relation_origins_by_owner.get(&hop.reference.owner))
                        .is_some_and(|origins| origins.contains(&hop.relation_origin))
                }) {
                    return Err(attribution_error(
                        "Row lineage route must match retained relation provenance.",
                    ));
                }
            }
        }
        let mut expected_dependencies = HashSet::new();
        for hop in (self.reference_provenance.iter())
            .flat_map(|provenance| provenance.paths.iter())
            .flat_map(|path| path.hops.iter())
        {
            expected_dependencies.insert(ProjectModuleDependencyFact::new(
                _dependency_kind(hop.reference.role)?,
                hop.reference.clone(),
                Some(hop.target.clone()),
                None,
                hop.origin.clone(),
            )?);
        }
        for hop in (self.row_lineages.iter())
            .flat_map(|lineage| lineage.fields.iter())
            .flat_map(|field| field.paths.iter())
            .flat_map(|path| path.hops.iter())
        {
            expected_dependencies.insert(ProjectModuleDependencyFact::new(
                ProjectModuleDependencyKind::RowFieldReference,
                hop.reference.clone(),
                None,
                Some(hop.upstream_field.clone()),
                hop.relation_origin.clone(),
            )?);
        }
        if self.dependencies.iter().collect::<HashSet<_>>()
            != expected_dependencies.iter().collect()
        {
            return Err(attribution_error(
                "Dependencies must exactly match retained paths.",
            ));
        }
        let (expected_imports, expected_module_dependencies) =
            _binding_authority_attribution_projection(&self.binding_authority)?;
        if self.imports != expected_imports {
            return Err(attribution_error(
                "Imports must exactly match ordered binding authority requests.",
            ));
        }
        if self.module_dependencies != expected_module_dependencies {
            return Err(attribution_error(
                "Module dependencies must exactly match ordered binding authority.",
            ));
        }
        fn same<T>(supplied: &[Arc<T>], canonical: &[Arc<T>]) -> bool {
            supplied.len() == canonical.len()
                && supplied
                    .iter()
                    .zip(canonical)
                    .all(|(a, b)| Arc::ptr_eq(a, b))
        }
        let canonical = &self._authority.collections;
        if !(same(&self.declarations, &canonical.0)
            && same(&self.imports, &canonical.1)
            && same(&self.facades, &canonical.2)
            && same(&self.references, &canonical.3)
            && same(&self.origins, &canonical.4)
            && same(&self.reference_provenance, &canonical.5)
            && same(&self.module_dependencies, &canonical.6)
            && same(&self.dependencies, &canonical.7)
            && same(&self.source_field_origins, &canonical.8)
            && same(&self.relation_output_fields, &canonical.9)
            && same(&self.row_lineages, &canonical.10))
        {
            return Err(attribution_error(
                "Fact set must retain exact complete canonical authority facts.",
            ));
        }
        Ok(())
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

/// Derive the canonical products after validating the builder inputs and their resolution closure.
pub fn _derive_project_module_attribution_fact_collections(
    ast: &Ast,
    catalogs: &Arc<ProjectModuleCatalogSet>,
    exports: &Arc<ProjectModuleExportSurfaceSet>,
    bindings: &Arc<ProjectModuleBindingEnvironmentSet>,
    graph: &Arc<ProjectModuleGraph>,
    type_source_resolutions: &Arc<ProjectTypeSourceResolutionSet>,
    relation_resolutions: &Arc<ProjectModuleRelationResolutionSet>,
    semantic_facts: &Arc<ProjectModuleSemanticFactSet>,
) -> Result<_ProjectModuleAttributionFactCollections, PyError> {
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
        .collect::<Result<_, PyError>>()?;
    let facades: Vec<_> = exports
        .surfaces
        .iter()
        .flat_map(|surface| surface.entries.iter())
        .map(|entry| _facade_attribution(entry, catalogs))
        .collect::<Result<_, PyError>>()?;
    let references = _collect_reference_attributions(ast, catalogs)?;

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
            origin.__post_init__()?;
            Ok(Arc::new(origin))
        })
        .collect::<Result<_, PyError>>()?;
    let imported_origins: Vec<Arc<ProjectModuleOriginPath>> = bindings
        .environments
        .iter()
        .flat_map(|environment| environment.bindings.iter())
        .map(|binding| _binding_origin_path(ast, binding, catalogs, exports, bindings))
        .collect::<Result<_, PyError>>()?;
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
    let alias_resolution_by_owner = _alias_resolution_index(type_source_resolutions)?;
    let mut hop_by_resolution = _HopByResolution::new();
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
                &mut hop_by_resolution,
            )?;
            _insert_one(
                &mut provenance_by_reference,
                path.reference.clone(),
                ProjectModuleReferenceProvenance::single(path),
                "type reference provenance",
            )?;
        }
        for resolution in &environment.source_shape_resolutions {
            let reference = _source_reference_identity(&resolution.reference)?;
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
            )?;
            _insert_one(
                &mut provenance_by_reference,
                reference.clone(),
                ProjectModuleReferenceProvenance::single(_one_hop_path(
                    reference,
                    &symbol.target_occurrence,
                    origin,
                )?),
                "source-shape provenance",
            )?;
        }
    }
    for environment in &relation_resolutions.environments {
        for resolution in &environment.resolutions {
            let reference =
                _relation_reference_identity(_declaration_identity(&resolution.reference.owner));
            let origin = _origin_for_relation_symbol(
                &resolution.target_symbol,
                &local_origin_by_occurrence,
                &imported_origin_by_occurrence,
            )?;
            _insert_one(
                &mut provenance_by_reference,
                reference.clone(),
                ProjectModuleReferenceProvenance::single(_one_hop_path(
                    reference,
                    &resolution.target_symbol.target_occurrence,
                    origin,
                )?),
                "relation provenance",
            )?;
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
                import_occurrence: _import_identity(&edge.request)?,
                origin: edge.origin.identity.clone(),
                target: edge.target.identity.clone(),
            };
            fact.__post_init__()?;
            Ok(Arc::new(fact))
        })
        .collect::<Result<_, PyError>>()?;

    let mut dependencies: Vec<Arc<ProjectModuleDependencyFact>> = Vec::new();
    let mut dependency_seen = HashSet::new();
    let mut hops_seen = HashSet::new();
    for provenance in &reference_provenance {
        for path in &provenance.paths {
            for hop in &path.hops {
                if !hops_seen.insert(Arc::as_ptr(hop)) {
                    continue;
                }
                let dependency = ProjectModuleDependencyFact::new(
                    _dependency_kind(hop.reference.role)?,
                    hop.reference.clone(),
                    Some(hop.target.clone()),
                    None,
                    hop.origin.clone(),
                )?;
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
    )?;
    for dependency in row_dependencies {
        _append_exact_unique(&mut dependencies, &mut dependency_seen, dependency);
    }
    let relation_output_fields =
        _build_relation_output_field_attributions(semantic_facts, &row_lineages)?;

    let reference_order: HashMap<&Arc<ProjectModuleReferenceOccurrenceIdentity>, usize> =
        references
            .iter()
            .enumerate()
            .map(|(position, attribution)| (&attribution.identity, position))
            .collect();
    let mut ordered = Vec::with_capacity(dependencies.len());
    for dependency in dependencies {
        let position = reference_order.get(&dependency.reference).ok_or_else(|| {
            attribution_error("Concrete dependency lacks its raw reference attribution.")
        })?;
        ordered.push((*position, dependency));
    }
    ordered.sort_by_key(|(position, _)| *position);
    let dependencies = ordered
        .into_iter()
        .map(|(_, dependency)| dependency)
        .collect();

    Ok((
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
    ))
}

fn _one_hop_path(
    reference: Arc<ProjectModuleReferenceOccurrenceIdentity>,
    target_occurrence: &Arc<ProjectDeclarationOccurrence>,
    origin: Arc<ProjectModuleOriginPath>,
) -> Result<Arc<ProjectModuleReferenceProvenancePath>, PyError> {
    let target = _declaration_identity(target_occurrence);
    ProjectModuleReferenceProvenancePath::new(
        reference.clone(),
        vec![ProjectModuleReferenceProvenanceHop::new(
            reference,
            target.clone(),
            origin,
        )?],
        None,
        None,
        Some(target),
    )
}

/// py: `_project/module_attribution.py:1651`
pub fn _build_relation_output_field_attributions(
    semantic_facts: &Arc<ProjectModuleSemanticFactSet>,
    row_lineages: &[Arc<ProjectModuleRelationLineage>],
) -> Result<Vec<Arc<ProjectModuleRelationOutputFieldAttribution>>, PyError> {
    let lineage_by_owner: HashMap<_, _> = row_lineages
        .iter()
        .map(|item| (&item.owner, item))
        .collect();
    if lineage_by_owner.len() != row_lineages.len() {
        return Err(attribution_error(
            "Relation output fields require unique lineage owners.",
        ));
    }
    let mut attributions = Vec::new();
    for environment in &semantic_facts.environments {
        for relation in &environment.relation_facts {
            if !_is_table_or_query(&relation.owner.definition) {
                continue;
            }
            let owner = _declaration_identity(&relation.owner);
            let Some(lineage) = lineage_by_owner.get(&owner) else {
                return Err(attribution_error(
                    "Relation output fields require one retained lineage state.",
                ));
            };
            if relation.state.status != ProjectRelationRowSchemaStatus::Concrete {
                continue;
            }
            let schema = match &relation.state.schema {
                Some(schema) if !schema.is_unknown => schema,
                _ => {
                    return Err(attribution_error(
                        "Concrete relation output fields require a concrete schema.",
                    ));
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
                return Err(attribution_error(
                    "Concrete lineage must reconcile complete output identities.",
                ));
            }
            for (identity, semantic_field) in identities.into_iter().zip(schema.fields.values()) {
                attributions.push(ProjectModuleRelationOutputFieldAttribution::new(
                    identity,
                    relation.clone(),
                    semantic_field.clone(),
                )?);
            }
        }
    }
    Ok(attributions)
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
) -> Result<Arc<ProjectModuleAttributionFactSet>, PyError> {
    _validate_builder_inputs(
        ast,
        parse_result,
        modules,
        selected_input_index,
        trusted_source_snapshots,
        catalogs,
        exports,
        bindings,
        graph,
        module_diagnostic_facts,
        type_source_resolutions,
        relation_resolutions,
        semantic_facts,
    )?;
    let collections = _derive_project_module_attribution_fact_collections(
        ast,
        catalogs,
        exports,
        bindings,
        graph,
        type_source_resolutions,
        relation_resolutions,
        semantic_facts,
    )?;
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
    Ok(ProjectModuleAttributionFactSet::new(authority))
}

/// The allocations of `values` (Python's `_is_exact_member` authority tuples).
fn _exact_set<T>(values: &[Arc<T>]) -> HashSet<*const T> {
    values.iter().map(Arc::as_ptr).collect()
}

/// py: `_is_exact_member(value, values)`: `value` is one of the retained allocations.
fn _has<T>(values: &HashSet<*const T>, value: &Arc<T>) -> bool {
    values.contains(&Arc::as_ptr(value))
}

/// The snapshot's selected-input entry (both source kinds carry one).
fn _source_selected_input(source: &ProjectSource) -> &Arc<ProjectSelectedInputEntry> {
    match source {
        ProjectSource::ProjectTrustedSourceSnapshot(snapshot) => &snapshot.selected_input,
        ProjectSource::ProjectOverlaySource(overlay) => &overlay.selected_input,
    }
}

/// Python's `snapshots is trusted_source_snapshots`: every source the same allocation.
fn _same_sources(left: &[ProjectSource], right: &[ProjectSource]) -> bool {
    left.len() == right.len()
        && left.iter().zip(right).all(|pair| match pair {
            (
                ProjectSource::ProjectTrustedSourceSnapshot(a),
                ProjectSource::ProjectTrustedSourceSnapshot(b),
            ) => Arc::ptr_eq(a, b),
            (ProjectSource::ProjectOverlaySource(a), ProjectSource::ProjectOverlaySource(b)) => {
                Arc::ptr_eq(a, b)
            }
            _ => false,
        })
}

fn attribution_error(message: impl Into<String>) -> PyError {
    PyError {
        kind: PyErrorKind::ValueError,
        message: message.into(),
    }
}

fn type_error(message: &str) -> PyError {
    PyError {
        kind: PyErrorKind::TypeError,
        message: message.to_owned(),
    }
}

fn resolver_error() -> PyError {
    attribution_error("Attribution resolver facts must retain exact current roots.")
}

/// A resolved symbol (type/source or relation) retains its exact catalog occurrence, identity
/// and imported binding.
macro_rules! symbol_retains_roots {
    ($symbol:expr, $occurrences:expr, $bindings:expr) => {{
        let symbol = $symbol;
        _has($occurrences, &symbol.target_occurrence)
            && Arc::ptr_eq(&symbol.target_identity, &symbol.target_occurrence.identity)
            && (symbol.local_occurrence.as_ref()).is_none_or(|local| {
                Arc::ptr_eq(local, &symbol.target_occurrence) && _has($occurrences, local)
            })
            && (symbol.imported_binding.as_ref()).is_none_or(|binding| {
                ($bindings.get(&symbol.owning_module_path)).is_some_and(|set| _has(set, binding))
            })
    }};
}

/// py: `_project/module_attribution.py:2424`. The exact-type checks are the parameter types.
pub fn _validate_builder_inputs(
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
) -> Result<(), PyError> {
    use crate::_project::module_carrier::ProjectCompilationMode as Mode;
    use ProjectModuleReferenceRole as Role;
    if !parse_result.ok()
        || parse_result.root.is_none()
        || parse_result.config_path.is_none()
        || parse_result.compilation_mode != Mode::ExplicitModules
        || !_same_arcs(&parse_result.modules, modules)
        || !(parse_result.selected_input_index.as_ref())
            .is_some_and(|index| Arc::ptr_eq(index, selected_input_index))
        || !_same_sources(
            &parse_result.trusted_source_snapshots,
            trusted_source_snapshots,
        )
        || !(parse_result.pinned_root.as_ref())
            .is_some_and(|root| Arc::ptr_eq(root, &selected_input_index.pinned_root))
    {
        return Err(attribution_error(
            "Attribution builder inputs must retain exact parse result roots.",
        ));
    }
    let lengths: HashSet<usize> = [
        modules.len(),
        parse_result.inputs.len(),
        parse_result.parsed_inputs.len(),
        selected_input_index.entries.len(),
        trusted_source_snapshots.len(),
        catalogs.catalogs.len(),
        exports.surfaces.len(),
        bindings.environments.len(),
        graph.vertices.len(),
    ]
    .into_iter()
    .collect();
    if lengths.len() != 1 {
        return Err(attribution_error(
            "Attribution inputs must cover every selected module.",
        ));
    }
    for (position, module) in modules.iter().enumerate() {
        let selected_input = &selected_input_index.entries[position];
        if module.compilation_mode != Mode::ExplicitModules
            || module.position != position as i64
            || !(module.parsed_input.as_ref())
                .is_some_and(|parsed| Arc::ptr_eq(parsed, &parse_result.parsed_inputs[position]))
            || !Arc::ptr_eq(&module.project_input, &parse_result.inputs[position])
            || selected_input.position != position as i64
            || !(selected_input_index.find(&selected_input.identity))
                .is_some_and(|found| Arc::ptr_eq(&found, selected_input))
            || module.identity().ok().as_ref() != Some(&*selected_input.identity)
            || !Arc::ptr_eq(
                _source_selected_input(&trusted_source_snapshots[position]),
                selected_input,
            )
            || !Arc::ptr_eq(&catalogs.catalogs[position].module, module)
            || !Arc::ptr_eq(&exports.surfaces[position].module, module)
            || !Arc::ptr_eq(&bindings.environments[position].module, module)
            || !Arc::ptr_eq(&graph.vertices[position].module, module)
        {
            return Err(attribution_error(
                "Attribution inputs must retain exact ordered selected input authority.",
            ));
        }
    }
    if !Arc::ptr_eq(&graph.binding_authority, bindings) {
        return Err(attribution_error(
            "Attribution graph must retain the exact binding authority object.",
        ));
    }
    let expected_dependency_order = _dependency_first_identities(graph)?;
    if type_source_resolutions.dependency_order != expected_dependency_order
        || relation_resolutions.dependency_order != expected_dependency_order
    {
        return Err(attribution_error(
            "Attribution resolvers require the exact graph dependency order.",
        ));
    }
    let dependency_paths: Vec<&PyStr> = (type_source_resolutions.dependency_order.iter())
        .map(|identity| &identity.path)
        .collect();
    let paths = |environments: Vec<&PyStr>| dependency_paths == environments;
    if !paths(
        type_source_resolutions
            .environments
            .iter()
            .map(|e| &e.module.path)
            .collect(),
    ) || !paths(
        relation_resolutions
            .environments
            .iter()
            .map(|e| &e.module.path)
            .collect(),
    ) {
        return Err(attribution_error(
            "Attribution resolver environments must be dependency ordered.",
        ));
    }
    let cyclic_paths: HashSet<&PyStr> = (graph.cycles.iter())
        .flat_map(|cycle| cycle.component.members.iter())
        .map(|member| &member.identity.path)
        .collect();
    let expected_acyclic: HashSet<&PyStr> = (modules.iter())
        .map(|module| &module.path)
        .filter(|path| !cyclic_paths.contains(path))
        .collect();
    if dependency_paths.iter().copied().collect::<HashSet<_>>() != expected_acyclic {
        return Err(attribution_error(
            "Attribution resolvers must cover every acyclic module.",
        ));
    }
    let catalog_by_path: HashMap<&PyStr, _> = (catalogs.catalogs.iter())
        .map(|catalog| (&catalog.module.path, catalog))
        .collect();
    for (environment, type_environment) in relation_resolutions
        .environments
        .iter()
        .zip(&type_source_resolutions.environments)
    {
        let catalog = catalog_by_path
            .get(&environment.module.path)
            .ok_or_else(resolver_error)?;
        let mut expected_type_references = Vec::new();
        let mut expected_source_references = Vec::new();
        let mut expected_relation_references = Vec::new();
        for occurrence in catalog.relation_owners() {
            let owner = _declaration_identity(&occurrence);
            let reference = |role, position: usize| {
                ProjectModuleReferenceOccurrenceIdentity::new(owner.clone(), role, position as i64)
            };
            match &occurrence.definition {
                OccDef::Definition(Definition::TypeDef(_)) => {
                    expected_type_references.push(reference(Role::TypeAliasBase, 0)?);
                }
                OccDef::Definition(Definition::ShapeDef(id)) => {
                    for position in 0..ast.get(*id).fields().len() {
                        expected_type_references.push(reference(Role::ShapeFieldType, position)?);
                    }
                }
                OccDef::Definition(Definition::SourceDef(id))
                    if ast.get(*id).shape_name.is_some() =>
                {
                    expected_source_references.push(reference(Role::SourceShape, 0)?);
                }
                _ => {}
            }
            if _is_table_or_query(&occurrence.definition) {
                expected_relation_references.push(_relation_reference_identity(owner));
            }
        }
        // Compare untrusted positions before constructing a validated identity.
        if type_environment.type_resolutions.len() != expected_type_references.len()
            || type_environment
                .type_resolutions
                .iter()
                .zip(&expected_type_references)
                .any(|(resolution, expected)| {
                    let reference = &resolution.reference;
                    reference.member_position != expected.member_position
                        || _type_reference_role(reference) != expected.role
                        || _declaration_identity(&reference.owner) != expected.owner
                })
        {
            return Err(attribution_error(
                "Type resolutions must cover exact catalog references.",
            ));
        }
        let actual_source_references: Vec<_> = (type_environment.source_shape_references.iter())
            .map(_source_reference_identity)
            .collect::<Result<_, PyError>>()?;
        if actual_source_references != expected_source_references {
            return Err(attribution_error(
                "Source references must cover exact catalog references.",
            ));
        }
        let actual_relation_references: Vec<_> = (environment.references.iter())
            .map(|reference| _relation_reference_identity(_declaration_identity(&reference.owner)))
            .collect();
        if actual_relation_references != expected_relation_references {
            return Err(attribution_error(
                "Relation references must cover exact catalog references.",
            ));
        }
        let expected: Vec<_> = (catalog.relation_owners().into_iter())
            .filter(|occurrence| _RELATION_KINDS.contains(&occurrence.identity.declaration_kind))
            .collect();
        if environment.row_facts.len() != expected.len()
            || (environment.row_facts.iter().zip(&expected)).any(|(fact, item)| fact.owner != *item)
        {
            return Err(attribution_error(
                "Relation row facts must cover exact catalog occurrences.",
            ));
        }
    }
    let expected_pairs: HashSet<_> = (graph.evidence_edges.iter())
        .map(|evidence| (&evidence.origin, &evidence.target))
        .collect();
    let actual_pairs: HashSet<_> = (graph.edges.iter())
        .map(|edge| (&edge.origin, &edge.target))
        .collect();
    if actual_pairs != expected_pairs {
        return Err(attribution_error(
            "Module canonical edges must cover every evidence pair.",
        ));
    }
    for edge in &graph.edges {
        let expected_evidence: Vec<_> = (graph.evidence_edges.iter())
            .filter(|evidence| evidence.origin == edge.origin && evidence.target == edge.target)
            .cloned()
            .collect();
        if edge.evidence_edges != expected_evidence {
            return Err(attribution_error(
                "Module canonical edge evidence must be complete.",
            ));
        }
    }
    for component in &graph.components {
        let member_set: HashSet<_> = component.members.iter().collect();
        let expected_internal: Vec<_> = (graph.edges.iter())
            .filter(|edge| member_set.contains(&edge.origin) && member_set.contains(&edge.target))
            .cloned()
            .collect();
        if component.internal_edges != expected_internal {
            return Err(attribution_error(
                "Module component internal edges must be complete.",
            ));
        }
    }
    _validate_resolution_identity_closure(
        ast,
        modules,
        catalogs,
        exports,
        bindings,
        graph,
        module_diagnostic_facts,
        type_source_resolutions,
        relation_resolutions,
    )?;
    let semantic_authority = &semantic_facts.authority;
    if !_same_arcs(&semantic_authority.modules, modules)
        || !Arc::ptr_eq(&semantic_authority.catalogs, catalogs)
        || !Arc::ptr_eq(
            &semantic_authority.relation_resolutions,
            relation_resolutions,
        )
    {
        return Err(attribution_error(
            "Attribution builder requires exact semantic-fact authority roots.",
        ));
    }
    Ok(())
}

/// py: `_project/module_attribution.py:3222`: the graph's dependency-first module identities.
fn _dependency_first_identities(
    graph: &Arc<ProjectModuleGraph>,
) -> Result<Vec<Arc<ProjectModuleIdentity>>, PyError> {
    Ok(_dependency_first_vertices(graph)?
        .iter()
        .map(|vertex| vertex.identity.clone())
        .collect())
}

/// py: `_project/module_attribution.py:2671`: every resolver evidence leaf is bound to the exact
/// retained input roots. Rust's AST equality is arena identity, so the canonical-outcome
/// comparisons here also refuse a value-equal AST leaf of another parse in the same arena.
pub fn _validate_resolution_identity_closure(
    ast: &Ast,
    modules: &[Arc<ProjectLogicalModule>],
    catalogs: &Arc<ProjectModuleCatalogSet>,
    exports: &Arc<ProjectModuleExportSurfaceSet>,
    bindings: &Arc<ProjectModuleBindingEnvironmentSet>,
    graph: &Arc<ProjectModuleGraph>,
    module_diagnostic_facts: &Arc<ProjectModuleDiagnosticSet>,
    type_source_resolutions: &Arc<ProjectTypeSourceResolutionSet>,
    relation_resolutions: &Arc<ProjectModuleRelationResolutionSet>,
) -> Result<(), PyError> {
    let diagnostic_authority = &module_diagnostic_facts._canonical_authority;
    if !Arc::ptr_eq(&diagnostic_authority.graph, graph)
        || !Arc::ptr_eq(&diagnostic_authority.exports, exports)
        || !Arc::ptr_eq(&diagnostic_authority.binding_authority, bindings)
    {
        return Err(attribution_error(
            "Attribution diagnostics must retain exact canonical authority roots.",
        ));
    }
    let expected_module_diagnostic_facts =
        _build_project_module_diagnostic_set(ast, graph, exports, bindings)?;
    if **module_diagnostic_facts != *expected_module_diagnostic_facts {
        return Err(attribution_error(
            "Attribution diagnostics must match the canonical current outcome.",
        ));
    }
    let expected_type_source_resolutions = _build_project_type_source_resolution_set(
        ast,
        modules,
        catalogs,
        exports,
        bindings,
        graph,
        &expected_module_diagnostic_facts,
    )?;
    if **type_source_resolutions != *expected_type_source_resolutions {
        return Err(attribution_error(
            "Attribution resolvers must match canonical current resolution outcomes.",
        ));
    }
    let expected_relation_resolutions = _build_project_module_relation_resolution_set(
        ast,
        modules,
        catalogs,
        exports,
        bindings,
        graph,
        &expected_module_diagnostic_facts,
        &expected_type_source_resolutions,
    )?;
    if **relation_resolutions != *expected_relation_resolutions {
        return Err(attribution_error(
            "Attribution resolvers must match canonical current resolution outcomes.",
        ));
    }

    let module_by_path: HashMap<&PyStr, &Arc<ProjectLogicalModule>> = modules
        .iter()
        .map(|module| (&module.path, module))
        .collect();
    let relation_owners: Vec<Arc<ProjectDeclarationOccurrence>> = (catalogs.catalogs.iter())
        .flat_map(|catalog| catalog.relation_owners())
        .collect();
    let occurrences = _exact_set(&relation_owners);
    let occurrence_identities: HashSet<*const ProjectNominalDeclarationIdentity> =
        (relation_owners.iter())
            .map(|occurrence| Arc::as_ptr(&occurrence.identity))
            .collect();
    let select_items: HashSet<Id<SelectItem>> = (relation_owners.iter())
        .filter_map(|occurrence| _select_relation(ast, &occurrence.definition))
        .flat_map(|(_, items, _)| items.iter().copied())
        .collect();
    let fields_by_shape: HashMap<_, _> = (catalogs.catalogs.iter())
        .flat_map(|catalog| catalog.occurrences.iter())
        .filter_map(|occurrence| match &occurrence.definition {
            OccDef::Definition(Definition::ShapeDef(id)) => Some((*id, ast.get(*id).fields())),
            _ => None,
        })
        .collect();
    let shape_field_defs: HashSet<Id<FieldDef>> =
        fields_by_shape.values().flatten().copied().collect();
    let imported_bindings_by_path: HashMap<&PyStr, HashSet<*const ProjectResolvedImportedBinding>> =
        (bindings.environments.iter())
            .map(|environment| (&environment.module.path, _exact_set(&environment.bindings)))
            .collect();
    let binding_issues: HashSet<_> = (bindings.environments.iter())
        .flat_map(|environment| environment.issues.iter())
        .map(Arc::as_ptr)
        .collect();
    let graph_cycles = _exact_set(&graph.cycles);
    let module_diagnostic_list: Vec<Arc<Diagnostic>> = (module_diagnostic_facts.facts.iter())
        .map(|fact| fact.diagnostic.clone())
        .collect();
    if !_same_arcs(
        &module_diagnostic_facts.diagnostics,
        &module_diagnostic_list,
    ) {
        return Err(attribution_error(
            "Attribution diagnostic facts must retain exact current roots.",
        ));
    }
    let module_diagnostics = _exact_set(&module_diagnostic_list);
    let graph_issues = _exact_set(&graph.issues);
    let export_issues: HashSet<_> = (exports.surfaces.iter())
        .flat_map(|surface| surface.issues.iter())
        .map(Arc::as_ptr)
        .collect();
    for fact in &module_diagnostic_facts.facts {
        if !(fact
            .graph_issues
            .iter()
            .all(|issue| _has(&graph_issues, issue))
            && fact
                .export_issues
                .iter()
                .all(|issue| _has(&export_issues, issue))
            && fact
                .binding_issues
                .iter()
                .all(|issue| _has(&binding_issues, issue)))
        {
            return Err(attribution_error(
                "Attribution diagnostic facts must retain exact current roots.",
            ));
        }
    }
    let expected_dependency_order = _dependency_first_identities(graph)?;
    if !_same_arcs(
        &type_source_resolutions.dependency_order,
        &expected_dependency_order,
    ) || !_same_arcs(
        &relation_resolutions.dependency_order,
        &expected_dependency_order,
    ) {
        return Err(resolver_error());
    }

    // py: `_validate_type_source_identity_closure` (line 2820).
    let mut type_references = HashSet::new();
    let mut source_references = HashSet::new();
    let mut environment_issues = Vec::new();
    for environment in &type_source_resolutions.environments {
        if !(module_by_path.get(&environment.module.path))
            .is_some_and(|module| Arc::ptr_eq(module, &environment.module))
        {
            return Err(resolver_error());
        }
        let symbols = _exact_set(&environment.symbols);
        for symbol in &environment.symbols {
            if !symbol_retains_roots!(symbol, &occurrences, imported_bindings_by_path) {
                return Err(resolver_error());
            }
        }
        for resolution in &environment.type_resolutions {
            type_references.insert(Arc::as_ptr(&resolution.reference));
            if !_has(&occurrences, &resolution.reference.owner)
                || !_type_reference_retains_exact_ast(ast, &resolution.reference, &fields_by_shape)
                || (resolution.direct_symbol.as_ref()).is_some_and(|s| !_has(&symbols, s))
                || (resolution.canonical_target_identity.as_ref())
                    .is_some_and(|identity| !_has(&occurrence_identities, identity))
                || !(resolution.alias_chain.iter())
                    .all(|identity| _has(&occurrence_identities, identity))
            {
                return Err(resolver_error());
            }
        }
        let current_source_references = _exact_set(&environment.source_shape_references);
        source_references.extend(current_source_references.iter().copied());
        if (environment.source_shape_references.iter()).any(|reference| {
            !_has(&occurrences, &reference.owner)
                || !matches!(
                    reference.owner.definition,
                    OccDef::Definition(Definition::SourceDef(id)) if id == reference.source
                )
        }) || (environment.source_shape_resolutions.iter()).any(|resolution| {
            !_has(&current_source_references, &resolution.reference)
                || !_has(&symbols, &resolution.target_symbol)
        }) {
            return Err(resolver_error());
        }
        environment_issues.extend(environment.issues.iter().cloned());
    }
    for issue in &type_source_resolutions.issues {
        if !(issue
            .occurrences
            .iter()
            .all(|item| _has(&occurrences, item))
            && (issue.type_reference.as_ref()).is_none_or(|item| _has(&type_references, item))
            && (issue.source_reference.as_ref()).is_none_or(|item| _has(&source_references, item))
            && issue
                .binding_issues
                .iter()
                .all(|item| _has(&binding_issues, item))
            && (issue.cycle.as_ref()).is_none_or(|item| _has(&graph_cycles, item))
            && (issue.alias_cycle.iter()).all(|item| _has(&occurrence_identities, item))
            && (issue.suppressing_diagnostics.iter()).all(|item| _has(&module_diagnostics, item)))
        {
            return Err(resolver_error());
        }
    }
    let issues = &type_source_resolutions.issues;
    if issues.len() < environment_issues.len()
        || !_same_arcs(&issues[..environment_issues.len()], &environment_issues)
    {
        return Err(resolver_error());
    }
    let emitted: Vec<_> = issues
        .iter()
        .filter_map(|issue| issue.diagnostic.clone())
        .collect();
    if !_same_arcs(&type_source_resolutions.diagnostics, &emitted) {
        return Err(resolver_error());
    }

    // py: `_validate_relation_identity_closure` (line 2942).
    let mut references = HashSet::new();
    let mut environment_issues = Vec::new();
    for (environment, expected_environment) in
        (relation_resolutions.environments.iter()).zip(&expected_relation_resolutions.environments)
    {
        if !(module_by_path.get(&environment.module.path))
            .is_some_and(|module| Arc::ptr_eq(module, &environment.module))
        {
            return Err(resolver_error());
        }
        let all_symbols: Vec<_> = (environment.symbols.iter())
            .chain(&environment.let_symbols)
            .chain(&environment.table_function_symbols)
            .collect();
        let symbols: HashSet<_> = all_symbols
            .iter()
            .map(|symbol| Arc::as_ptr(symbol))
            .collect();
        for symbol in &all_symbols {
            if !symbol_retains_roots!(symbol, &occurrences, imported_bindings_by_path) {
                return Err(resolver_error());
            }
        }
        let current_references = _exact_set(&environment.references);
        references.extend(current_references.iter().copied());
        let row_fields_retain_exact_ast = environment.row_facts.len()
            == expected_environment.row_facts.len()
            && (environment
                .row_facts
                .iter()
                .zip(&expected_environment.row_facts))
            .all(|(fact, expected_fact)| {
                Arc::ptr_eq(&fact.owner, &expected_fact.owner)
                    && _row_state_retains_exact_ast(fact, expected_fact)
            });
        if (environment.references.iter()).any(|reference| {
            !_has(&occurrences, &reference.owner)
                || !_relation_reference_retains_exact_ast(ast, reference)
        }) || (environment.resolutions.iter()).any(|resolution| {
            !_has(&current_references, &resolution.reference)
                || !_has(&symbols, &resolution.target_symbol)
        }) || (environment.row_facts.iter()).any(|fact| {
            !_has(&occurrences, &fact.owner)
                || (fact.state.schema.as_ref()).is_some_and(|schema| {
                    (schema.fields.values()).any(|field| {
                        field
                            .field_def
                            .is_some_and(|item| !shape_field_defs.contains(&item))
                    })
                })
        }) || !row_fields_retain_exact_ast
        {
            return Err(resolver_error());
        }
        environment_issues.extend(environment.issues.iter().cloned());
    }
    let type_issues = _exact_set(&type_source_resolutions.issues);
    let relation_diagnostics = _exact_set(&relation_resolutions.diagnostics);
    let mut suppressing_diagnostics = module_diagnostics.clone();
    suppressing_diagnostics.extend(_exact_set(&type_source_resolutions.diagnostics));
    suppressing_diagnostics.extend(relation_diagnostics.iter().copied());
    let issues = &relation_resolutions.issues;
    for (position, (issue, expected_issue)) in issues
        .iter()
        .zip(&expected_relation_resolutions.issues)
        .enumerate()
    {
        let has_relation_roots =
            (issue.suppressing_diagnostics.iter()).any(|root| _has(&relation_diagnostics, root));
        let mut retains_exact_relation_roots = !has_relation_roots;
        if has_relation_roots
            && issue.status == ProjectModuleRelationResolutionIssueStatus::ModuleDiagnosticBlocked
            && let [target_occurrence] = issue.occurrences.as_slice()
        {
            let roots = _exact_imported_target_blocker_roots(
                &issues[..position],
                &target_occurrence.identity,
                target_occurrence,
            )?;
            retains_exact_relation_roots = _same_arcs(&issue.suppressing_diagnostics, &roots);
        }
        let select_item_retained = issue.select_item.is_none_or(|item| {
            select_items.contains(&item)
                && Some(item) == expected_issue.select_item
                && (issue.reference.as_ref()).is_some_and(|reference| {
                    _select_relation(ast, &reference.owner.definition)
                        .is_some_and(|(_, items, _)| items.contains(&item))
                })
        });
        if !(retains_exact_relation_roots
            && issue
                .occurrences
                .iter()
                .all(|item| _has(&occurrences, item))
            && (issue.reference.as_ref()).is_none_or(|item| _has(&references, item))
            && select_item_retained
            && issue
                .binding_issues
                .iter()
                .all(|item| _has(&binding_issues, item))
            && (issue.module_cycle.as_ref()).is_none_or(|item| _has(&graph_cycles, item))
            && issue
                .relation_cycle
                .iter()
                .all(|item| _has(&occurrences, item))
            && issue
                .type_source_issues
                .iter()
                .all(|item| _has(&type_issues, item))
            && (issue.suppressing_diagnostics.iter())
                .all(|item| _has(&suppressing_diagnostics, item)))
        {
            return Err(resolver_error());
        }
    }
    if issues.len() < environment_issues.len()
        || !_same_arcs(&issues[..environment_issues.len()], &environment_issues)
    {
        return Err(resolver_error());
    }
    let emitted: Vec<_> = issues
        .iter()
        .filter_map(|issue| issue.diagnostic.clone())
        .collect();
    if !_same_arcs(&relation_resolutions.diagnostics, &emitted) {
        return Err(resolver_error());
    }
    Ok(())
}

/// py: `_project/module_attribution.py:3131`
fn _type_reference_retains_exact_ast(
    ast: &Ast,
    reference: &ProjectModuleTypeReference,
    fields_by_shape: &HashMap<Id<ShapeDef>, Vec<Id<FieldDef>>>,
) -> bool {
    match (&reference.owner.definition, reference.role) {
        (
            OccDef::Definition(Definition::TypeDef(id)),
            ProjectModuleTypeReferenceRole::TypeAliasBase,
        ) => reference.type_expr == ast.get(*id).base,
        (
            OccDef::Definition(Definition::ShapeDef(id)),
            ProjectModuleTypeReferenceRole::ShapeFieldType,
        ) => (usize::try_from(reference.member_position).ok())
            .and_then(|position| fields_by_shape.get(id)?.get(position))
            .is_some_and(|field| ast.get(*field).type_expr == reference.type_expr),
        _ => false,
    }
}

/// py: `_project/module_attribution.py:3146`
fn _relation_reference_retains_exact_ast(
    ast: &Ast,
    reference: &ProjectModuleRelationReference,
) -> bool {
    _select_relation(ast, &reference.owner.definition)
        .is_some_and(|(from_clause, _, _)| from_clause == reference.from_clause)
}

/// py: `_project/module_attribution.py:3155`: only stable AST leaves, against a fresh rederive.
fn _row_state_retains_exact_ast(
    fact: &ProjectModuleRelationRowFact,
    expected_fact: &ProjectModuleRelationRowFact,
) -> bool {
    match (&fact.state.schema, &expected_fact.state.schema) {
        (None, None) => true,
        (Some(schema), Some(expected_schema)) => {
            schema.fields.keys().eq(expected_schema.fields.keys())
                && schema
                    .fields
                    .values()
                    .zip(expected_schema.fields.values())
                    .all(|(field, expected)| _row_field_retains_exact_ast(field, expected))
        }
        _ => false,
    }
}

/// py: `_project/module_attribution.py:3175`
fn _row_field_retains_exact_ast(field: &ProjectRowField, expected_field: &ProjectRowField) -> bool {
    let definition = |field: &ProjectRowField| {
        (field.resolved_type.symbol.as_ref()).map(|symbol| symbol.definition.clone())
    };
    let provenance_definition = |field: &ProjectRowField| {
        (field.provenance.as_ref())
            .and_then(|provenance| provenance.symbol.as_ref())
            .map(|symbol| symbol.definition.clone())
    };
    field.field_def == expected_field.field_def
        && definition(field) == definition(expected_field)
        && provenance_definition(field) == provenance_definition(expected_field)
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
) -> Result<Vec<Arc<ProjectModuleReferenceAttribution>>, PyError> {
    use ProjectModuleReferenceRole as Role;
    let mut attributions = Vec::new();
    for catalog in &catalogs.catalogs {
        for occurrence in catalog.relation_owners() {
            let owner = _declaration_identity(&occurrence);
            let fields = shape_fields(ast, &occurrence.definition);
            let mut push = |role, position: usize, site| -> Result<(), PyError> {
                attributions.push(ProjectModuleReferenceAttribution::new(
                    ast,
                    &owner,
                    role,
                    position as i64,
                    &occurrence,
                    site,
                    &fields,
                )?);
                Ok(())
            };
            match &occurrence.definition {
                OccDef::Definition(Definition::TypeDef(id)) => {
                    push(
                        Role::TypeAliasBase,
                        0,
                        _ReferenceSite::TypeExpr(ast.get(*id).base),
                    )?;
                }
                OccDef::Definition(Definition::ShapeDef(_)) => {
                    for (position, field_def) in fields.iter().enumerate() {
                        let site = _ReferenceSite::TypeExpr(ast.get(*field_def).type_expr);
                        push(Role::ShapeFieldType, position, site)?;
                    }
                }
                OccDef::Definition(Definition::SourceDef(id))
                    if ast.get(*id).shape_name.is_some() =>
                {
                    push(Role::SourceShape, 0, _ReferenceSite::SourceDef(*id))?;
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
            )?;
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
                push(Role::RowField, position, _ReferenceSite::SelectItem(*item))?;
            }
        }
    }
    Ok(attributions)
}

/// py: `_project/module_attribution.py:1871`
pub fn _facade_attribution(
    entry: &Arc<ProjectModuleExportEntry>,
    catalogs: &Arc<ProjectModuleCatalogSet>,
) -> Result<Arc<ProjectModuleFacadeAttribution>, PyError> {
    let occurrences = catalogs.find_identity(&entry.target_identity);
    let [occurrence] = occurrences.as_slice() else {
        return Err(attribution_error(
            "Resolved facade target must have one exact occurrence.",
        ));
    };
    let value = ProjectModuleFacadeAttribution {
        identity: _facade_identity(entry)?,
        origin: entry.origin,
        target_identity: entry.target_identity.clone(),
        target_occurrence: _declaration_identity(occurrence),
        entry: entry.clone(),
    };
    value.__post_init__()?;
    Ok(Arc::new(value))
}

/// py: `_project/module_attribution.py:1887`
pub fn _binding_origin_path(
    ast: &Ast,
    initial: &Arc<ProjectResolvedImportedBinding>,
    catalogs: &Arc<ProjectModuleCatalogSet>,
    exports: &Arc<ProjectModuleExportSurfaceSet>,
    bindings: &Arc<ProjectModuleBindingEnvironmentSet>,
) -> Result<Arc<ProjectModuleOriginPath>, PyError> {
    let mut hops = Vec::new();
    let mut current = initial.clone();
    let mut visited = HashSet::new();
    loop {
        let import_occurrence = _import_identity(&current.request)?;
        if !visited.insert(import_occurrence.clone()) {
            return Err(attribution_error(
                "Explicit re-export origin path must be acyclic.",
            ));
        }
        let entry = _exact_facade_entry(&current, exports)?;
        let hop = ProjectModuleAccessHop {
            import_occurrence,
            facade_occurrence: _facade_identity(&entry)?,
            facade_origin: entry.origin,
            target_identity: current.target_identity.clone(),
        };
        hop.__post_init__()?;
        hops.push(Arc::new(hop));
        if entry.origin == ProjectModuleExportEntryOrigin::LocalDeclaration {
            break;
        }
        let ResolvedFrom::ProjectImportedExportCandidate(candidate) = &entry.resolved_from else {
            return Err(type_error(
                "Explicit re-export requires its imported candidate.",
            ));
        };
        let mut matches = bindings
            .environments
            .iter()
            .flat_map(|environment| environment.bindings.iter())
            .filter(|binding| _candidate_matches_binding(ast, candidate, binding));
        let (Some(next), None) = (matches.next(), matches.next()) else {
            return Err(attribution_error(
                "Explicit re-export candidate requires one exact binding.",
            ));
        };
        current = next.clone();
        if current.target_identity != initial.target_identity {
            return Err(attribution_error(
                "Re-export path cannot rewrite nominal target identity.",
            ));
        }
    }
    let occurrences = catalogs.find_identity(&initial.target_identity);
    let [occurrence] = occurrences.as_slice() else {
        return Err(attribution_error(
            "Imported origin target must have one exact occurrence.",
        ));
    };
    let origin = ProjectModuleOriginPath {
        owning_module_path: initial.identity.owning_module_path.clone(),
        namespace: initial.identity.namespace,
        declaration_kind: initial.identity.declaration_kind,
        local_name: initial.identity.local_binding_name.clone(),
        target_occurrence: _declaration_identity(occurrence),
        local_occurrence: None,
        import_occurrence: Some(_import_identity(&initial.request)?),
        hops,
    };
    origin.__post_init__()?;
    Ok(Arc::new(origin))
}

/// py: `_project/module_attribution.py:1940`
pub fn _exact_facade_entry(
    binding: &Arc<ProjectResolvedImportedBinding>,
    exports: &Arc<ProjectModuleExportSurfaceSet>,
) -> Result<Arc<ProjectModuleExportEntry>, PyError> {
    let surfaces = exports.find_module_path(&binding.target_module_path);
    let [surface] = surfaces.as_slice() else {
        return Err(attribution_error(
            "Resolved binding requires one exact direct facade.",
        ));
    };
    let expected = &binding.resolved_entry;
    let mut matches = surface.entries.iter().filter(|entry| {
        entry.namespace == binding.identity.namespace
            && entry.declaration_kind == binding.identity.declaration_kind
            && entry.exposed_name == binding.request.exported_name
            && entry.target_identity == binding.target_identity
            && entry.origin == expected.origin
            && entry.request.module_statement_position == expected.request.module_statement_position
            && entry.request.item_position == expected.request.item_position
    });
    let (Some(entry), None) = (matches.next(), matches.next()) else {
        return Err(attribution_error(
            "Resolved binding direct facade must have one exact entry.",
        ));
    };
    Ok(entry.clone())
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
) -> Result<
    IndexMap<Arc<ProjectDeclarationOccurrenceIdentity>, Arc<ProjectResolvedModuleTypeReference>>,
    PyError,
> {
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
            )?;
        }
    }
    Ok(result)
}

/// The hop of each nominal type resolution, by the resolution's address: every path through an
/// alias shares the hop of the alias's base.
type _HopByResolution =
    HashMap<*const ProjectResolvedModuleTypeReference, Arc<ProjectModuleReferenceProvenanceHop>>;

/// py: `_project/module_attribution.py:2012` (`active` is always empty at its only caller).
pub fn _type_provenance_path(
    resolution: &Arc<ProjectResolvedModuleTypeReference>,
    alias_resolution_by_owner: &IndexMap<
        Arc<ProjectDeclarationOccurrenceIdentity>,
        Arc<ProjectResolvedModuleTypeReference>,
    >,
    local_origins: &_LocalOrigins,
    imported_origins: &_ImportedOrigins,
    hop_by_resolution: &mut _HopByResolution,
) -> Result<Arc<ProjectModuleReferenceProvenancePath>, PyError> {
    let first_reference = _type_reference_identity(&resolution.reference)?;
    let mut current = resolution;
    let mut hops: Vec<Arc<ProjectModuleReferenceProvenanceHop>> = Vec::new();
    loop {
        if current.direct_kind == ProjectResolvedTypeKind::Builtin {
            return ProjectModuleReferenceProvenancePath::new(
                first_reference,
                hops,
                Some(current.canonical_name.clone()),
                Some(_type_reference_identity(&current.reference)?),
                None,
            );
        }
        let hop = match hop_by_resolution.get(&Arc::as_ptr(current)) {
            Some(hop) => hop.clone(),
            None => {
                let Some(symbol) = &current.direct_symbol else {
                    return Err(attribution_error(
                        "Concrete nominal type provenance requires a symbol.",
                    ));
                };
                let hop = ProjectModuleReferenceProvenanceHop::new(
                    _type_reference_identity(&current.reference)?,
                    _declaration_identity(&symbol.target_occurrence),
                    _origin_for_nominal_symbol(symbol, local_origins, imported_origins)?,
                )?;
                hop_by_resolution.insert(Arc::as_ptr(current), hop.clone());
                hop
            }
        };
        hops.push(hop.clone());
        if current.direct_kind != ProjectResolvedTypeKind::TypeAlias {
            let target = hop.target.clone();
            return ProjectModuleReferenceProvenancePath::new(
                first_reference,
                hops,
                None,
                None,
                Some(target),
            );
        }
        let Some(next_resolution) = alias_resolution_by_owner.get(&hop.target) else {
            return Err(attribution_error(
                "Concrete alias provenance requires its base resolution.",
            ));
        };
        // A path with more aliases than there are goes through one twice.
        if hops.len() > alias_resolution_by_owner.len() {
            return Err(attribution_error(
                "Concrete type provenance must be acyclic.",
            ));
        }
        current = next_resolution;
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
) -> Result<Arc<ProjectModuleOriginPath>, PyError> {
    let result = match (local_occurrence, imported_binding) {
        (Some(local), None) => local_origins.get(&_declaration_identity(local)),
        (None, Some(binding)) => imported_origins.get(&_import_identity(&binding.request)?),
        _ => None,
    };
    match result {
        Some(origin) if origin.target_occurrence == _declaration_identity(target_occurrence) => {
            Ok(origin.clone())
        }
        _ => Err(attribution_error(message)),
    }
}

/// py: `_project/module_attribution.py:2069`
pub fn _origin_for_nominal_symbol(
    symbol: &Arc<ProjectResolvedNominalSymbol>,
    local_origins: &_LocalOrigins,
    imported_origins: &_ImportedOrigins,
) -> Result<Arc<ProjectModuleOriginPath>, PyError> {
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
) -> Result<Arc<ProjectModuleOriginPath>, PyError> {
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
) -> Result<
    (
        Vec<Arc<ProjectModuleSourceFieldOrigin>>,
        Vec<Arc<ProjectModuleRelationLineage>>,
        Vec<Arc<ProjectModuleDependencyFact>>,
    ),
    PyError,
> {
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
            lineage_by_owner.insert(owner, _empty_lineage(fact)?);
            continue;
        }
        let schema = match &fact.state.schema {
            Some(schema) if !schema.is_unknown => schema,
            _ => {
                return Err(attribution_error(
                    "Concrete source row fact requires a concrete schema.",
                ));
            }
        };
        let reference = ProjectModuleReferenceOccurrenceIdentity::new(
            owner.clone(),
            ProjectModuleReferenceRole::SourceShape,
            0,
        )?;
        let Some([provenance_path]) = provenance_by_reference
            .get(&reference)
            .map(|provenance| provenance.paths.as_slice())
        else {
            return Err(attribution_error(
                "Concrete source requires one exact shape provenance.",
            ));
        };
        let Some(shape_owner) = &provenance_path.terminal_target else {
            return Err(attribution_error(
                "Concrete source shape must terminate nominally.",
            ));
        };
        let shape_occurrences = catalogs.find_identity(&shape_owner.identity);
        let [shape_occurrence] = shape_occurrences.as_slice() else {
            return Err(attribution_error(
                "Concrete source shape requires one occurrence.",
            ));
        };
        let OccDef::Definition(Definition::ShapeDef(shape)) = shape_occurrence.definition else {
            return Err(attribution_error(
                "Concrete source shape terminal must be a ShapeDef.",
            ));
        };
        let shape_fields = ast.get(shape).fields();
        if !schema.fields.keys().map(String::as_str).eq(shape_fields
            .iter()
            .map(|field| ast.get(*field).name.as_str()))
        {
            return Err(attribution_error(
                "Concrete source schema must retain exact shape order.",
            ));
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
            origin.__post_init__()?;
            source_origins.push(Arc::new(origin));
            let path = ProjectModuleRowLineagePath {
                output_field: source_field.clone(),
                root_field: source_field.clone(),
                hops: Vec::new(),
            };
            path.__post_init__()?;
            let lineage = ProjectModuleRowFieldLineage {
                field: source_field,
                paths: vec![Arc::new(path)],
            };
            lineage.__post_init__()?;
            field_lineages.push(Arc::new(lineage));
        }
        let lineage = ProjectModuleRelationLineage {
            owner: owner.clone(),
            status: fact.state.status,
            reason: fact.state.reason,
            fields: field_lineages,
        };
        lineage.__post_init__()?;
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
                return Err(attribution_error(
                    "Set syntax cannot publish concrete lineage.",
                ));
            }
            lineage_by_owner.insert(_declaration_identity(&fact.owner), _empty_lineage(fact)?);
            continue;
        }
        if !_is_table_or_query(definition) {
            continue;
        }
        if fact.state.status == ProjectRelationRowSchemaStatus::Concrete {
            pending.push(fact);
        } else {
            lineage_by_owner.insert(_declaration_identity(&fact.owner), _empty_lineage(fact)?);
        }
    }

    while !pending.is_empty() {
        let mut progressed = false;
        let mut next_pending = Vec::new();
        for fact in pending {
            let owner = _declaration_identity(&fact.owner);
            let Some(resolution) = resolution_by_owner.get(&owner) else {
                return Err(attribution_error(
                    "Concrete relation row requires one exact resolution.",
                ));
            };
            let target_owner = _declaration_identity(&resolution.target_symbol.target_occurrence);
            let Some(upstream) = lineage_by_owner.get(&target_owner) else {
                next_pending.push(fact);
                continue;
            };
            if upstream.status != ProjectRelationRowSchemaStatus::Concrete {
                return Err(attribution_error(
                    "Concrete relation row requires concrete upstream.",
                ));
            }
            let (lineage, dependencies) = _concrete_relation_lineage(
                ast,
                fact,
                resolution,
                upstream,
                local_origins,
                imported_origins,
            )?;
            lineage_by_owner.insert(owner, lineage);
            for dependency in dependencies {
                _append_exact_unique(&mut row_dependencies, &mut row_dependency_seen, dependency);
            }
            progressed = true;
        }
        if !progressed {
            return Err(attribution_error(
                "Concrete acyclic row lineage must make finite progress.",
            ));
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
                .ok_or_else(|| attribution_error("Row lineage must cover every retained row fact."))
        })
        .collect::<Result<_, PyError>>()?;
    source_origins.sort_by_key(|item| {
        (
            item.source_field.owner.module_position,
            item.source_field.owner.declaration_position,
            item.source_field.field_position,
        )
    });
    Ok((source_origins, row_lineages, row_dependencies))
}

/// py: `_project/module_attribution.py:2304`
pub fn _concrete_relation_lineage(
    ast: &Ast,
    fact: &Arc<ProjectModuleRelationRowFact>,
    resolution: &Arc<ProjectResolvedModuleRelationReference>,
    upstream: &Arc<ProjectModuleRelationLineage>,
    local_origins: &_LocalOrigins,
    imported_origins: &_ImportedOrigins,
) -> Result<
    (
        Arc<ProjectModuleRelationLineage>,
        Vec<Arc<ProjectModuleDependencyFact>>,
    ),
    PyError,
> {
    let owner = _declaration_identity(&fact.owner);
    let Some((from_clause, select_items, _)) = _select_relation(ast, &fact.owner.definition) else {
        return Err(type_error(
            "Concrete relation lineage requires a table or query.",
        ));
    };
    let schema = match &fact.state.schema {
        Some(schema) if !schema.is_unknown => schema,
        _ => {
            return Err(attribution_error(
                "Concrete relation lineage requires a concrete schema.",
            ));
        }
    };
    let upstream_by_name: HashMap<&str, &Arc<ProjectModuleRowFieldLineage>> = upstream
        .fields
        .iter()
        .map(|item| (item.field.name.as_str(), item))
        .collect();
    if upstream_by_name.len() != upstream.fields.len() {
        return Err(attribution_error(
            "Concrete upstream lineage fields must have unique names.",
        ));
    }
    let relation_origin =
        _origin_for_relation_symbol(&resolution.target_symbol, local_origins, imported_origins)?;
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
            return Err(attribution_error(
                "Concrete Slice 11 lineage requires direct fields only.",
            ));
        };
        let Some(upstream_lineage) = upstream_by_name.get(lookup_name.as_str()) else {
            return Err(attribution_error(
                "Concrete lineage requires one upstream field.",
            ));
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
        )?;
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
                hop.__post_init__()?;
                let path = ProjectModuleRowLineagePath {
                    output_field: output_field.clone(),
                    root_field: upstream_path.root_field.clone(),
                    hops: std::iter::once(Arc::new(hop))
                        .chain(upstream_path.hops.iter().cloned())
                        .collect(),
                };
                path.__post_init__()?;
                Ok(Arc::new(path))
            })
            .collect::<Result<_, PyError>>()?;
        let field_lineage = ProjectModuleRowFieldLineage {
            field: output_field,
            paths,
        };
        field_lineage.__post_init__()?;
        fields.push(Arc::new(field_lineage));
        let dependency = ProjectModuleDependencyFact::new(
            ProjectModuleDependencyKind::RowFieldReference,
            reference,
            None,
            Some(upstream_lineage.field.clone()),
            relation_origin.clone(),
        )?;
        _append_exact_unique(&mut dependencies, &mut dependency_seen, dependency);
        output_names.push(output_name);
    }
    if !schema.fields.keys().eq(output_names.iter()) {
        return Err(attribution_error(
            "Concrete lineage outputs must retain exact schema order.",
        ));
    }
    let lineage = ProjectModuleRelationLineage {
        owner,
        status: fact.state.status,
        reason: fact.state.reason,
        fields,
    };
    lineage.__post_init__()?;
    Ok((Arc::new(lineage), dependencies))
}

/// py: `_project/module_attribution.py:2412`
pub fn _empty_lineage(
    fact: &Arc<ProjectModuleRelationRowFact>,
) -> Result<Arc<ProjectModuleRelationLineage>, PyError> {
    if fact.state.status == ProjectRelationRowSchemaStatus::Concrete {
        return Err(attribution_error(
            "Concrete row facts require concrete lineage.",
        ));
    }
    let lineage = ProjectModuleRelationLineage {
        owner: _declaration_identity(&fact.owner),
        status: fact.state.status,
        reason: fact.state.reason,
        fields: Vec::new(),
    };
    lineage.__post_init__()?;
    Ok(Arc::new(lineage))
}

/// py: `_project/module_attribution.py:3256`
pub fn _declaration_identity(
    occurrence: &Arc<ProjectDeclarationOccurrence>,
) -> Arc<ProjectDeclarationOccurrenceIdentity> {
    project_declaration_occurrence_identity(occurrence)
}

/// py: `_project/module_attribution.py:3278`: the complete ordered import and direct module
/// dependency facts of the binding authority.
pub fn _binding_authority_attribution_projection(
    binding_authority: &ProjectModuleBindingEnvironmentSet,
) -> Result<
    (
        Vec<Arc<ProjectModuleImportAttribution>>,
        Vec<Arc<ProjectModuleImportDependencyFact>>,
    ),
    PyError,
> {
    let mut imports = Vec::new();
    let mut module_dependencies = Vec::new();
    for environment in &binding_authority.environments {
        for request in &environment.requests {
            let import = ProjectModuleImportAttribution::new(request)?;
            let path = PyStr::from(request.target_module_path.as_str());
            let targets = binding_authority.find_module_path(&path);
            match targets.as_slice() {
                [] => {}
                [target] => {
                    let fact = ProjectModuleImportDependencyFact {
                        import_occurrence: import.identity.clone(),
                        origin: Arc::new(environment.module.identity()?),
                        target: Arc::new(target.module.identity()?),
                    };
                    fact.__post_init__()?;
                    module_dependencies.push(Arc::new(fact));
                }
                _ => {
                    return Err(attribution_error(
                        "Module dependency requires one exact target.",
                    ));
                }
            }
            imports.push(import);
        }
    }
    Ok((imports, module_dependencies))
}

/// py: `_project/module_attribution.py:3264`
pub fn _import_identity(
    request: &Arc<ProjectModuleImportRequest>,
) -> Result<Arc<ProjectModuleImportOccurrenceIdentity>, PyError> {
    let value = ProjectModuleImportOccurrenceIdentity {
        binding_identity: request.identity.clone(),
        target_module_path: request.target_module_path.clone(),
        exported_name: request.exported_name.clone(),
        module_statement_position: request.module_statement_position,
        item_position: request.item_position,
    };
    value.__post_init__()?;
    Ok(Arc::new(value))
}

/// py: `_project/module_attribution.py:3311`
pub fn _facade_identity(
    entry: &Arc<ProjectModuleExportEntry>,
) -> Result<Arc<ProjectModuleFacadeOccurrenceIdentity>, PyError> {
    let value = ProjectModuleFacadeOccurrenceIdentity {
        owning_module_path: entry.owning_module_path.clone(),
        namespace: entry.namespace,
        declaration_kind: entry.declaration_kind,
        exposed_name: entry.exposed_name.clone(),
        module_statement_position: entry.request.module_statement_position,
        item_position: entry.request.item_position,
    };
    value.__post_init__()?;
    Ok(Arc::new(value))
}

/// py: `_project/module_attribution.py:3326`
pub fn _type_reference_identity(
    reference: &Arc<ProjectModuleTypeReference>,
) -> Result<Arc<ProjectModuleReferenceOccurrenceIdentity>, PyError> {
    ProjectModuleReferenceOccurrenceIdentity::new(
        _declaration_identity(&reference.owner),
        _type_reference_role(reference),
        reference.member_position,
    )
}

fn _type_reference_role(reference: &ProjectModuleTypeReference) -> ProjectModuleReferenceRole {
    match reference.role {
        ProjectModuleTypeReferenceRole::TypeAliasBase => ProjectModuleReferenceRole::TypeAliasBase,
        ProjectModuleTypeReferenceRole::ShapeFieldType => {
            ProjectModuleReferenceRole::ShapeFieldType
        }
    }
}

/// py: `_project/module_attribution.py:3346`
pub fn _source_reference_identity(
    reference: &Arc<ProjectModuleSourceShapeReference>,
) -> Result<Arc<ProjectModuleReferenceOccurrenceIdentity>, PyError> {
    ProjectModuleReferenceOccurrenceIdentity::new(
        _declaration_identity(&reference.owner),
        ProjectModuleReferenceRole::SourceShape,
        0,
    )
}

/// A relation's FROM reference always occupies member zero. Each caller supplies
/// its own retained owner so the IR can check it against the resolved evidence.
pub fn _relation_reference_identity(
    owner: Arc<ProjectDeclarationOccurrenceIdentity>,
) -> Arc<ProjectModuleReferenceOccurrenceIdentity> {
    Arc::new(ProjectModuleReferenceOccurrenceIdentity {
        owner,
        role: ProjectModuleReferenceRole::RelationFrom,
        member_position: 0,
    })
}

/// py: `_project/module_attribution.py:3370`
pub fn _dependency_kind(
    role: ProjectModuleReferenceRole,
) -> Result<ProjectModuleDependencyKind, PyError> {
    Ok(match role {
        ProjectModuleReferenceRole::TypeAliasBase | ProjectModuleReferenceRole::ShapeFieldType => {
            ProjectModuleDependencyKind::TypeReference
        }
        ProjectModuleReferenceRole::SourceShape => {
            ProjectModuleDependencyKind::SourceShapeReference
        }
        ProjectModuleReferenceRole::RelationFrom => ProjectModuleDependencyKind::RelationReference,
        ProjectModuleReferenceRole::RowField => {
            return Err(attribution_error(
                "Row-field dependencies are built from row lineage.",
            ));
        }
    })
}

/// py: `_project/module_attribution.py:3385`
fn _validate_reference_site(
    ast: &Ast,
    identity: &ProjectModuleReferenceOccurrenceIdentity,
    owner_occurrence: &ProjectDeclarationOccurrence,
    site: &_ReferenceSite,
    fields: Option<&[Id<FieldDef>]>,
) -> Result<(), PyError> {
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
        ) => shape_type_at(ast, *id, fields, position) == Some(*site),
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
        return Err(attribution_error(
            "Reference attribution does not match its retained site.",
        ));
    }
    Ok(())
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
pub fn _validate_position(value: i64, label: &str) -> Result<(), PyError> {
    if value < 0 {
        return Err(attribution_error(format!(
            "{label} position must be a non-negative integer."
        )));
    }
    Ok(())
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
) -> Result<(), PyError> {
    match values.entry(key) {
        indexmap::map::Entry::Vacant(entry) => {
            entry.insert(value);
        }
        indexmap::map::Entry::Occupied(_) => {
            return Err(attribution_error(format!("Duplicate {label} occurrence.")));
        }
    }
    Ok(())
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
