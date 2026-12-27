//! Mirror of `pietto._project.module_resolution` (`src/pietto/_project/module_resolution.py`, 1782 lines; Pietto 191f0eed).
#![cfg_attr(
    not(test),
    deny(
        clippy::panic,
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::indexing_slicing
    )
)]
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
use std::sync::Arc;

use indexmap::{IndexMap, IndexSet};
use pietto_ast::ast_nodes::{Ast, Definition, FieldDef, Id, ShapeDef, TypeDef, TypeExpr};
use pietto_diag::errors::{Diagnostic, Severity, SourceLocation};
use pyvalue::{PyError, PyErrorKind};

use crate::_project::model::{
    _PROJECT_BUILTIN_TYPE_NAMES, ProjectNominalDeclarationIdentity, ProjectResolvedTypeKind,
    ProjectSymbolKind, ProjectSymbolNamespace,
};
use crate::_project::module_bindings::{
    ProjectModuleBindingIssue, ProjectModuleBindingIssueStatus, ProjectModuleImportRequest,
};
use crate::_project::module_carrier::{
    ProjectCompilationMode, ProjectLogicalModule, ProjectModuleIdentity,
};
use crate::_project::module_catalog::{ProjectDeclarationOccurrence, occ_def_raw};
use crate::_project::module_exports::{
    ProjectModuleExportIssue, ProjectModuleExportIssueStatus, ProjectModuleExportSurface,
};
use crate::_project::module_graph::{
    _import_binding_span, ProjectModuleCycle, ProjectModuleGraphVertex,
};
use crate::py::DefinitionOrValuesRelationDefEtcab6652 as OccDef;

/// py: `_project/module_resolution.py:51`
pub const _TYPE_KINDS: &[ProjectSymbolKind] = &[
    ProjectSymbolKind::TypeAlias,
    ProjectSymbolKind::Enum,
    ProjectSymbolKind::Shape,
];

/// py: `_project/module_resolution.py:58`
pub const _COLLISION_ISSUE_STATUSES: &[ProjectModuleBindingIssueStatus] = &[
    ProjectModuleBindingIssueStatus::LocalDeclarationCollision,
    ProjectModuleBindingIssueStatus::ImportBindingCollision,
];

/// py: `_project/module_resolution.py:68`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectModuleTypeReferenceRole {
    /// `TYPE_ALIAS_BASE`
    TypeAliasBase,
    /// `SHAPE_FIELD_TYPE`
    ShapeFieldType,
}
impl ProjectModuleTypeReferenceRole {
    pub const ALL: &'static [Self] = &[Self::TypeAliasBase, Self::ShapeFieldType];
    pub fn value(self) -> &'static str {
        match self {
            Self::TypeAliasBase => "type_alias_base",
            Self::ShapeFieldType => "shape_field_type",
        }
    }
}
impl PartialOrd for ProjectModuleTypeReferenceRole {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectModuleTypeReferenceRole {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/module_resolution.py:75`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectTypeSourceResolutionIssueStatus {
    /// `AMBIGUOUS_LOCAL_TYPE_NAME`
    AmbiguousLocalTypeName,
    /// `AMBIGUOUS_LOCAL_SOURCE_NAME`
    AmbiguousLocalSourceName,
    /// `UNKNOWN_TYPE_REFERENCE`
    UnknownTypeReference,
    /// `TYPE_ALIAS_CYCLE`
    TypeAliasCycle,
    /// `UNKNOWN_SOURCE_SHAPE_REFERENCE`
    UnknownSourceShapeReference,
    /// `INCOMPATIBLE_SOURCE_SHAPE_KIND`
    IncompatibleSourceShapeKind,
    /// `MODULE_GRAPH_CYCLE_BLOCKED`
    ModuleGraphCycleBlocked,
    /// `MODULE_DIAGNOSTIC_BLOCKED`
    ModuleDiagnosticBlocked,
}
impl ProjectTypeSourceResolutionIssueStatus {
    pub const ALL: &'static [Self] = &[
        Self::AmbiguousLocalTypeName,
        Self::AmbiguousLocalSourceName,
        Self::UnknownTypeReference,
        Self::TypeAliasCycle,
        Self::UnknownSourceShapeReference,
        Self::IncompatibleSourceShapeKind,
        Self::ModuleGraphCycleBlocked,
        Self::ModuleDiagnosticBlocked,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::AmbiguousLocalTypeName => "ambiguous_local_type_name",
            Self::AmbiguousLocalSourceName => "ambiguous_local_source_name",
            Self::UnknownTypeReference => "unknown_type_reference",
            Self::TypeAliasCycle => "type_alias_cycle",
            Self::UnknownSourceShapeReference => "unknown_source_shape_reference",
            Self::IncompatibleSourceShapeKind => "incompatible_source_shape_kind",
            Self::ModuleGraphCycleBlocked => "module_graph_cycle_blocked",
            Self::ModuleDiagnosticBlocked => "module_diagnostic_blocked",
        }
    }
}
impl PartialOrd for ProjectTypeSourceResolutionIssueStatus {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectTypeSourceResolutionIssueStatus {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/module_resolution.py:89`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectResolvedNominalSymbol {
    pub owning_module_path: pyvalue::PyStr,
    pub local_name: String,
    pub target_identity: std::sync::Arc<crate::_project::model::ProjectNominalDeclarationIdentity>,
    pub target_occurrence:
        std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
    pub local_occurrence:
        Option<std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>>,
    pub imported_binding:
        Option<std::sync::Arc<crate::_project::module_bindings::ProjectResolvedImportedBinding>>,
}

/// py: `_project/module_resolution.py:157`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectModuleTypeReference {
    pub owner: std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
    pub role: crate::_project::module_resolution::ProjectModuleTypeReferenceRole,
    pub member_position: i64,
    pub type_expr: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::TypeExpr>,
}

/// py: `_project/module_resolution.py:196`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectResolvedModuleTypeReference {
    pub reference: std::sync::Arc<crate::_project::module_resolution::ProjectModuleTypeReference>,
    pub direct_kind: crate::_project::model::ProjectResolvedTypeKind,
    pub direct_symbol:
        Option<std::sync::Arc<crate::_project::module_resolution::ProjectResolvedNominalSymbol>>,
    pub canonical_kind: crate::_project::model::ProjectResolvedTypeKind,
    pub canonical_name: String,
    pub canonical_target_identity:
        Option<std::sync::Arc<crate::_project::model::ProjectNominalDeclarationIdentity>>,
    pub alias_chain: Arc<[Arc<ProjectNominalDeclarationIdentity>]>,
}

/// py: `_project/module_resolution.py:277`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectModuleSourceShapeReference {
    pub owner: std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
    pub source: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SourceDef>,
}

/// py: `_project/module_resolution.py:299`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectResolvedModuleSourceShapeReference {
    pub reference:
        std::sync::Arc<crate::_project::module_resolution::ProjectModuleSourceShapeReference>,
    pub target_symbol:
        std::sync::Arc<crate::_project::module_resolution::ProjectResolvedNominalSymbol>,
}

/// py: `_project/module_resolution.py:321`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectTypeSourceResolutionIssue {
    pub status: crate::_project::module_resolution::ProjectTypeSourceResolutionIssueStatus,
    pub owning_module_path: pyvalue::PyStr,
    pub local_name: Option<String>,
    pub location: std::sync::Arc<pietto_diag::errors::SourceLocation>,
    pub related_locations: Vec<std::sync::Arc<pietto_diag::errors::SourceLocation>>,
    pub diagnostic: Option<std::sync::Arc<pietto_diag::errors::Diagnostic>>,
    pub occurrences:
        Vec<std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>>,
    pub type_reference:
        Option<std::sync::Arc<crate::_project::module_resolution::ProjectModuleTypeReference>>,
    pub source_reference: Option<
        std::sync::Arc<crate::_project::module_resolution::ProjectModuleSourceShapeReference>,
    >,
    pub binding_issues:
        Vec<std::sync::Arc<crate::_project::module_bindings::ProjectModuleBindingIssue>>,
    pub cycle: Option<std::sync::Arc<crate::_project::module_graph::ProjectModuleCycle>>,
    pub alias_cycle: Vec<std::sync::Arc<crate::_project::model::ProjectNominalDeclarationIdentity>>,
    pub suppressing_diagnostics: Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>>,
}

/// py: `_project/module_resolution.py:391`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectModuleTypeSourceResolutionEnvironment {
    pub module: std::sync::Arc<crate::_project::module_carrier::ProjectLogicalModule>,
    pub symbols:
        Vec<std::sync::Arc<crate::_project::module_resolution::ProjectResolvedNominalSymbol>>,
    pub type_resolutions:
        Vec<std::sync::Arc<crate::_project::module_resolution::ProjectResolvedModuleTypeReference>>,
    pub source_shape_references:
        Vec<std::sync::Arc<crate::_project::module_resolution::ProjectModuleSourceShapeReference>>,
    pub source_shape_resolutions: Vec<
        std::sync::Arc<
            crate::_project::module_resolution::ProjectResolvedModuleSourceShapeReference,
        >,
    >,
    pub issues:
        Vec<std::sync::Arc<crate::_project::module_resolution::ProjectTypeSourceResolutionIssue>>,
    pub blocked_type_names: std::collections::BTreeSet<String>,
    pub _type_symbols_by_name: indexmap::IndexMap<
        String,
        Vec<std::sync::Arc<crate::_project::module_resolution::ProjectResolvedNominalSymbol>>,
    >,
    pub _source_symbols_by_name: indexmap::IndexMap<
        String,
        Vec<std::sync::Arc<crate::_project::module_resolution::ProjectResolvedNominalSymbol>>,
    >,
    pub _type_resolutions_by_expr: indexmap::IndexMap<
        pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::TypeExpr>,
        Vec<std::sync::Arc<crate::_project::module_resolution::ProjectResolvedModuleTypeReference>>,
    >,
    pub _source_resolutions_by_source: indexmap::IndexMap<
        pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SourceDef>,
        Vec<
            std::sync::Arc<
                crate::_project::module_resolution::ProjectResolvedModuleSourceShapeReference,
            >,
        >,
    >,
}

/// py: `_project/module_resolution.py:561`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectTypeSourceResolutionSet {
    pub dependency_order:
        Vec<std::sync::Arc<crate::_project::module_carrier::ProjectModuleIdentity>>,
    pub environments: Vec<
        std::sync::Arc<
            crate::_project::module_resolution::ProjectModuleTypeSourceResolutionEnvironment,
        >,
    >,
    pub issues:
        Vec<std::sync::Arc<crate::_project::module_resolution::ProjectTypeSourceResolutionIssue>>,
    pub diagnostics: Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>>,
    pub _environments_by_path: indexmap::IndexMap<
        pyvalue::PyStr,
        std::sync::Arc<
            crate::_project::module_resolution::ProjectModuleTypeSourceResolutionEnvironment,
        >,
    >,
}

/// py: `_project/module_resolution.py:626`
#[derive(Debug, Clone, PartialEq)]
pub struct _ModuleResolutionDraft {
    pub module: std::sync::Arc<crate::_project::module_carrier::ProjectLogicalModule>,
    pub catalog: std::sync::Arc<crate::_project::module_catalog::ProjectModuleCatalog>,
    pub symbols:
        Vec<std::sync::Arc<crate::_project::module_resolution::ProjectResolvedNominalSymbol>>,
    pub type_references:
        Vec<std::sync::Arc<crate::_project::module_resolution::ProjectModuleTypeReference>>,
    pub source_references:
        Vec<std::sync::Arc<crate::_project::module_resolution::ProjectModuleSourceShapeReference>>,
    pub issues:
        Vec<std::sync::Arc<crate::_project::module_resolution::ProjectTypeSourceResolutionIssue>>,
    pub blocked_type_names: std::collections::BTreeSet<String>,
    pub blocked_source_names: std::collections::BTreeSet<String>,
    pub ambiguous_type_names: std::collections::BTreeSet<String>,
    pub ambiguous_source_names: std::collections::BTreeSet<String>,
}

/// py: `_project/module_resolution.py:640`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct _DirectTypeResolution {
    pub reference: std::sync::Arc<crate::_project::module_resolution::ProjectModuleTypeReference>,
    pub kind: crate::_project::model::ProjectResolvedTypeKind,
    pub symbol:
        Option<std::sync::Arc<crate::_project::module_resolution::ProjectResolvedNominalSymbol>>,
}

impl _DirectTypeResolution {
    fn alias_target(&self) -> Result<&Arc<ProjectNominalDeclarationIdentity>, PyError> {
        self.symbol
            .as_ref()
            .map(|symbol| &symbol.target_identity)
            .ok_or_else(|| type_error("Nominal direct type requires a resolved symbol."))
    }
}

/// py: `_project/module_resolution.py:647`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct _CanonicalType {
    pub kind: crate::_project::model::ProjectResolvedTypeKind,
    pub name: String,
    pub target_identity:
        Option<std::sync::Arc<crate::_project::model::ProjectNominalDeclarationIdentity>>,
}

fn type_error(message: &str) -> PyError {
    PyError {
        kind: PyErrorKind::TypeError,
        message: message.to_owned(),
    }
}

fn value_error(message: &str) -> PyError {
    PyError {
        kind: PyErrorKind::ValueError,
        message: message.to_owned(),
    }
}

fn check(valid: bool, message: &str) -> Result<(), PyError> {
    if valid {
        Ok(())
    } else {
        Err(value_error(message))
    }
}

fn is_type_kind(kind: ProjectSymbolKind) -> bool {
    _TYPE_KINDS.contains(&kind)
}

fn definition_location(
    ast: &Ast,
    occurrence: &ProjectDeclarationOccurrence,
    module_path: &pyvalue::PyStr,
) -> Result<Arc<SourceLocation>, PyError> {
    let span = ast
        .node(occ_def_raw(&occurrence.definition))
        .span()
        .ok_or_else(|| type_error("A declaration requires a definition span."))?;
    Ok(_location(span, module_path))
}

fn type_def(occurrence: &ProjectDeclarationOccurrence) -> Option<Id<TypeDef>> {
    match occurrence.definition {
        OccDef::Definition(Definition::TypeDef(id)) => Some(id),
        _ => None,
    }
}

impl ProjectResolvedNominalSymbol {
    /// py: line 99
    pub fn __post_init__(&self) -> Result<(), PyError> {
        ProjectModuleIdentity::new(&self.owning_module_path)?;
        check(
            !self.local_name.is_empty(),
            "Resolved nominal symbol requires a local name.",
        )?;
        check(
            *self.target_occurrence.identity == *self.target_identity,
            "Resolved nominal target occurrence must match identity.",
        )?;
        match (&self.local_occurrence, &self.imported_binding) {
            (Some(local), None) => check(
                Arc::ptr_eq(local, &self.target_occurrence)
                    && *local.identity == *self.target_identity
                    && self.target_identity.module_path == self.owning_module_path
                    && self.target_identity.declared_name == self.local_name,
                "Local nominal symbol must retain local identity.",
            )?,
            (None, Some(imported)) => check(
                imported.identity.owning_module_path == self.owning_module_path
                    && imported.identity.local_binding_name == self.local_name
                    && *imported.target_identity == *self.target_identity
                    && imported.identity.namespace == self.target_identity.namespace
                    && imported.identity.declaration_kind == self.target_identity.declaration_kind,
                "Imported nominal symbol must preserve local and target identity.",
            )?,
            _ => {
                return Err(value_error(
                    "Resolved nominal symbol requires exactly one local binding source.",
                ));
            }
        }
        _validate_slice9_identity(&self.target_identity)
    }
    /// py: line 144
    pub fn namespace(&self) -> crate::_project::model::ProjectSymbolNamespace {
        self.target_identity.namespace
    }
    /// py: line 150
    pub fn declaration_kind(&self) -> crate::_project::model::ProjectSymbolKind {
        self.target_identity.declaration_kind
    }
}

/// Member positions count fields only, even with interleaved shape constraints.
pub(super) fn shape_fields(ast: &Ast, definition: &OccDef) -> Vec<Id<FieldDef>> {
    match definition {
        OccDef::Definition(Definition::ShapeDef(id)) => ast.get(*id).fields(),
        _ => Vec::new(),
    }
}

/// A standalone check has no field list from the enclosing occurrence walk.
pub(super) fn shape_type_at(
    ast: &Ast,
    shape: Id<ShapeDef>,
    fields: Option<&[Id<FieldDef>]>,
    position: usize,
) -> Option<Id<TypeExpr>> {
    let field = match fields {
        Some(fields) => *fields.get(position)?,
        None => *ast.get(shape).fields().get(position)?,
    };
    Some(ast.get(field).type_expr)
}

impl ProjectModuleTypeReference {
    /// py: line 165
    pub fn __post_init__(&self, ast: &Ast) -> Result<(), PyError> {
        self.validate(ast, None)
    }

    fn validate(&self, ast: &Ast, fields: Option<&[Id<FieldDef>]>) -> Result<(), PyError> {
        check(
            self.member_position >= 0,
            "Module type reference position must be non-negative.",
        )?;
        let kind = self.owner.identity.declaration_kind;
        let valid = match (self.role, &self.owner.definition) {
            (
                ProjectModuleTypeReferenceRole::TypeAliasBase,
                OccDef::Definition(Definition::TypeDef(id)),
            ) => {
                kind == ProjectSymbolKind::TypeAlias
                    && self.member_position == 0
                    && ast.get(*id).base == self.type_expr
            }
            (
                ProjectModuleTypeReferenceRole::ShapeFieldType,
                OccDef::Definition(Definition::ShapeDef(id)),
            ) => {
                kind == ProjectSymbolKind::Shape
                    && usize::try_from(self.member_position)
                        .ok()
                        .and_then(|position| shape_type_at(ast, *id, fields, position))
                        == Some(self.type_expr)
            }
            _ => false,
        };
        check(
            valid,
            "Module type reference must match its retained AST site.",
        )
    }
}

impl ProjectResolvedModuleTypeReference {
    /// py: line 207
    pub fn __post_init__(&self) -> Result<(), PyError> {
        use ProjectResolvedTypeKind as K;
        check(
            !self.canonical_name.is_empty(),
            "Resolved module type requires a canonical name.",
        )?;
        check(
            self.alias_chain.iter().collect::<HashSet<_>>().len() == self.alias_chain.len()
                && self.alias_chain.iter().all(|identity| {
                    identity.namespace == ProjectSymbolNamespace::Type
                        && identity.declaration_kind == ProjectSymbolKind::TypeAlias
                }),
            "Resolved module alias chain must be unique aliases.",
        )?;
        if matches!(self.direct_kind, K::TypeAlias | K::Enum | K::Shape) {
            let symbol = self
                .direct_symbol
                .as_ref()
                .ok_or_else(|| type_error("Nominal direct type requires a resolved symbol."))?;
            check(
                _resolved_kind(symbol.declaration_kind())? == self.direct_kind,
                "Direct type kind must match its nominal symbol.",
            )?;
        } else {
            check(
                self.direct_symbol.is_none(),
                "Builtin and unknown direct types forbid a symbol.",
            )?;
        }
        if self.direct_kind == K::TypeAlias {
            check(
                self.alias_chain.first().is_some_and(|first| {
                    self.direct_symbol
                        .as_ref()
                        .is_some_and(|symbol| *first == symbol.target_identity)
                }),
                "Direct alias resolution requires its exact chain.",
            )?;
        } else {
            check(
                self.alias_chain.is_empty(),
                "Only a direct alias may carry an alias chain.",
            )?;
        }
        check(
            self.canonical_kind != K::TypeAlias,
            "Canonical module type cannot terminate at an alias.",
        )?;
        if matches!(self.canonical_kind, K::Enum | K::Shape) {
            let identity = self
                .canonical_target_identity
                .as_ref()
                .ok_or_else(|| type_error("Canonical nominal type requires a target identity."))?;
            check(
                _resolved_kind(identity.declaration_kind)? == self.canonical_kind
                    && identity.declared_name == self.canonical_name,
                "Canonical target must match kind and name.",
            )?;
        } else {
            check(
                self.canonical_target_identity.is_none(),
                "Builtin and unknown canonical types forbid a target.",
            )?;
        }
        match self.canonical_kind {
            K::Unknown => check(
                self.canonical_name == "<unknown>",
                "Unknown canonical module type uses <unknown>.",
            ),
            K::Builtin => check(
                _PROJECT_BUILTIN_TYPE_NAMES.contains(&self.canonical_name.as_str()),
                "Canonical builtin must use a builtin name.",
            ),
            _ => Ok(()),
        }
    }
}

impl ProjectModuleSourceShapeReference {
    fn shape_name<'a>(&self, ast: &'a Ast) -> Result<&'a str, PyError> {
        ast.get(self.source)
            .shape_name
            .as_deref()
            .ok_or_else(|| value_error("Source shape reference must match a shaped source."))
    }

    /// py: line 283
    pub fn __post_init__(&self, ast: &Ast) -> Result<(), PyError> {
        check(
            self.owner.definition == OccDef::Definition(Definition::SourceDef(self.source))
                && self.owner.identity.declaration_kind == ProjectSymbolKind::Source
                && ast.get(self.source).shape_name.is_some(),
            "Source shape reference must match a shaped source.",
        )
    }
}

impl ProjectResolvedModuleSourceShapeReference {
    /// py: line 305
    pub fn __post_init__(&self, ast: &Ast) -> Result<(), PyError> {
        check(
            self.target_symbol.namespace() == ProjectSymbolNamespace::Type
                && self.target_symbol.declaration_kind() == ProjectSymbolKind::Shape
                && ast.get(self.reference.source).shape_name.as_deref()
                    == Some(self.target_symbol.local_name.as_str()),
            "Resolved source shape requires the direct local shape.",
        )
    }
}

impl ProjectTypeSourceResolutionIssue {
    /// py: line 338
    pub fn __post_init__(&self) -> Result<(), PyError> {
        ProjectModuleIdentity::new(&self.owning_module_path)?;
        check(
            self.local_name.as_ref().is_none_or(|name| !name.is_empty()),
            "Type/source issue local name must be non-empty.",
        )?;
        match &self.diagnostic {
            Some(diagnostic) => check(
                diagnostic.severity == Severity::Error
                    && diagnostic.location == self.location
                    && diagnostic.suggestion.is_none()
                    && self.suppressing_diagnostics.is_empty(),
                "Emitted type/source diagnostic must be exact.",
            )?,
            None => check(
                !self.suppressing_diagnostics.is_empty(),
                "Suppressed type/source issue requires its root.",
            )?,
        }
        _validate_issue_evidence(self)
    }
}

/// A `ProjectTypeSourceResolutionIssue` with its required fields and empty evidence.
fn blank_issue(
    status: ProjectTypeSourceResolutionIssueStatus,
    owning_module_path: &pyvalue::PyStr,
    local_name: Option<&str>,
    location: Arc<SourceLocation>,
) -> ProjectTypeSourceResolutionIssue {
    ProjectTypeSourceResolutionIssue {
        status,
        owning_module_path: owning_module_path.to_owned(),
        local_name: local_name.map(str::to_owned),
        location,
        related_locations: Vec::new(),
        diagnostic: None,
        occurrences: Vec::new(),
        type_reference: None,
        source_reference: None,
        binding_issues: Vec::new(),
        cycle: None,
        alias_cycle: Vec::new(),
        suppressing_diagnostics: Vec::new(),
    }
}

fn checked_issue(
    issue: ProjectTypeSourceResolutionIssue,
) -> Result<Arc<ProjectTypeSourceResolutionIssue>, PyError> {
    issue.__post_init__()?;
    Ok(Arc::new(issue))
}

impl ProjectModuleTypeSourceResolutionEnvironment {
    /// The environment with empty lookups; `__post_init__` fills them.
    pub fn new(
        module: Arc<ProjectLogicalModule>,
        symbols: Vec<Arc<ProjectResolvedNominalSymbol>>,
        type_resolutions: Vec<Arc<ProjectResolvedModuleTypeReference>>,
        source_shape_references: Vec<Arc<ProjectModuleSourceShapeReference>>,
        source_shape_resolutions: Vec<Arc<ProjectResolvedModuleSourceShapeReference>>,
        issues: Vec<Arc<ProjectTypeSourceResolutionIssue>>,
        blocked_type_names: BTreeSet<String>,
    ) -> Result<Self, PyError> {
        let mut environment = Self {
            module,
            symbols,
            type_resolutions,
            source_shape_references,
            source_shape_resolutions,
            issues,
            blocked_type_names,
            _type_symbols_by_name: IndexMap::new(),
            _source_symbols_by_name: IndexMap::new(),
            _type_resolutions_by_expr: IndexMap::new(),
            _source_resolutions_by_source: IndexMap::new(),
        };
        environment.__post_init__()?;
        Ok(environment)
    }
    /// py: line 417
    pub fn __post_init__(&mut self) -> Result<(), PyError> {
        let path = &self.module.path;
        check(
            self.module.compilation_mode == ProjectCompilationMode::ExplicitModules
                && self.module.parsed_input.is_some(),
            "Type/source environment requires a parsed module.",
        )?;
        check(
            self.symbols
                .iter()
                .all(|symbol| symbol.owning_module_path == *path),
            "Environment symbols must use its local module path.",
        )?;
        check(
            self.type_resolutions
                .iter()
                .all(|resolution| resolution.reference.owner.identity.module_path == *path),
            "Environment type resolutions must be module-local.",
        )?;
        check(
            self.source_shape_references
                .iter()
                .all(|reference| reference.owner.identity.module_path == *path),
            "Environment source references must be module-local.",
        )?;
        check(
            self.source_shape_resolutions
                .iter()
                .all(|resolution| self.source_shape_references.contains(&resolution.reference)),
            "Source resolutions require retained references.",
        )?;
        check(
            self.issues
                .iter()
                .all(|issue| issue.owning_module_path == *path),
            "Environment issues must be module-local.",
        )?;
        let mut type_symbols: IndexMap<String, Vec<Arc<ProjectResolvedNominalSymbol>>> =
            IndexMap::new();
        let mut source_symbols: IndexMap<String, Vec<Arc<ProjectResolvedNominalSymbol>>> =
            IndexMap::new();
        for symbol in &self.symbols {
            let bucket = if is_type_kind(symbol.declaration_kind()) {
                &mut type_symbols
            } else {
                &mut source_symbols
            };
            bucket
                .entry(symbol.local_name.clone())
                .or_default()
                .push(symbol.clone());
        }
        check(
            type_symbols
                .values()
                .chain(source_symbols.values())
                .all(|items| items.len() == 1),
            "Environment symbol buckets cannot select a winner.",
        )?;
        let mut type_resolutions: IndexMap<_, Vec<_>> = IndexMap::new();
        for resolution in &self.type_resolutions {
            type_resolutions
                .entry(resolution.reference.type_expr)
                .or_default()
                .push(resolution.clone());
        }
        let mut source_resolutions: IndexMap<_, Vec<_>> = IndexMap::new();
        for resolution in &self.source_shape_resolutions {
            source_resolutions
                .entry(resolution.reference.source)
                .or_default()
                .push(resolution.clone());
        }
        self._type_symbols_by_name = type_symbols;
        self._source_symbols_by_name = source_symbols;
        self._type_resolutions_by_expr = type_resolutions;
        self._source_resolutions_by_source = source_resolutions;
        Ok(())
    }
    /// py: line 523
    pub fn find_type_name(
        &self,
        local_name: &str,
    ) -> Vec<std::sync::Arc<crate::_project::module_resolution::ProjectResolvedNominalSymbol>> {
        self._type_symbols_by_name
            .get(local_name)
            .cloned()
            .unwrap_or_default()
    }
    /// py: line 532
    pub fn find_source_name(
        &self,
        local_name: &str,
    ) -> Vec<std::sync::Arc<crate::_project::module_resolution::ProjectResolvedNominalSymbol>> {
        self._source_symbols_by_name
            .get(local_name)
            .cloned()
            .unwrap_or_default()
    }
    /// py: line 541
    ///
    /// shortcut: looks the node up by arena identity; Python's dict compares
    /// `TypeExpr`s by value, so an equal copy would also hit. Upgrade with an
    /// Ast-level structural equality once a lane adds one.
    pub fn find_type_expr(
        &self,
        _ast: &pietto_ast::ast_nodes::Ast,
        type_expr: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::TypeExpr>,
    ) -> Vec<std::sync::Arc<crate::_project::module_resolution::ProjectResolvedModuleTypeReference>>
    {
        self._type_resolutions_by_expr
            .get(&type_expr)
            .cloned()
            .unwrap_or_default()
    }
    /// py: line 550 (the same identity shortcut as `find_type_expr`)
    pub fn find_source(
        &self,
        _ast: &pietto_ast::ast_nodes::Ast,
        source: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SourceDef>,
    ) -> Vec<
        std::sync::Arc<
            crate::_project::module_resolution::ProjectResolvedModuleSourceShapeReference,
        >,
    > {
        self._source_resolutions_by_source
            .get(&source)
            .cloned()
            .unwrap_or_default()
    }
}

impl ProjectTypeSourceResolutionSet {
    /// py: line 572
    pub fn __post_init__(&mut self) -> Result<(), PyError> {
        check(
            self.environments
                .iter()
                .map(|item| &item.module.path)
                .eq(self.dependency_order.iter().map(|item| &item.path)),
            "Type/source environments must follow dependency order.",
        )?;
        check(
            self.environments
                .iter()
                .map(|item| &item.module.path)
                .collect::<HashSet<_>>()
                .len()
                == self.environments.len(),
            "Type/source environment paths must be unique.",
        )?;
        check(
            self.diagnostics.iter().eq(self
                .issues
                .iter()
                .filter_map(|issue| issue.diagnostic.as_ref())),
            "Type/source diagnostics must project exact issues.",
        )?;
        self._environments_by_path = self
            .environments
            .iter()
            .map(|item| (item.module.path.clone(), item.clone()))
            .collect();
        Ok(())
    }
    /// py: line 612
    pub fn find_module_path(
        &self,
        module_path: &pyvalue::PyStr,
    ) -> Vec<
        std::sync::Arc<
            crate::_project::module_resolution::ProjectModuleTypeSourceResolutionEnvironment,
        >,
    > {
        if ProjectModuleIdentity::new(module_path).is_err() {
            return Vec::new();
        }
        self._environments_by_path
            .get(module_path)
            .cloned()
            .into_iter()
            .collect()
    }
}

/// py: `_project/module_resolution.py:653`
pub static _UNKNOWN_CANONICAL: std::sync::LazyLock<
    std::sync::Arc<crate::_project::module_resolution::_CanonicalType>,
> = std::sync::LazyLock::new(|| {
    Arc::new(_CanonicalType {
        kind: ProjectResolvedTypeKind::Unknown,
        name: "<unknown>".to_owned(),
        target_identity: None,
    })
});

/// py: `_project/module_resolution.py:660`
pub fn _build_project_type_source_resolution_set(
    ast: &Ast,
    modules: &[std::sync::Arc<crate::_project::module_carrier::ProjectLogicalModule>],
    catalogs: &std::sync::Arc<crate::_project::module_catalog::ProjectModuleCatalogSet>,
    exports: &std::sync::Arc<crate::_project::module_exports::ProjectModuleExportSurfaceSet>,
    bindings: &std::sync::Arc<crate::_project::module_bindings::ProjectModuleBindingEnvironmentSet>,
    graph: &std::sync::Arc<crate::_project::module_graph::ProjectModuleGraph>,
    module_diagnostics: &std::sync::Arc<crate::_project::module_graph::ProjectModuleDiagnosticSet>,
) -> Result<
    std::sync::Arc<crate::_project::module_resolution::ProjectTypeSourceResolutionSet>,
    PyError,
> {
    _validate_builder_inputs(
        modules,
        catalogs,
        exports,
        bindings,
        graph,
        module_diagnostics,
    )?;
    let dependency_vertices = _dependency_first_vertices(graph)?;
    let mut cyclic_paths: BTreeSet<pyvalue::PyStr> = BTreeSet::new();
    let mut cycle_by_path: IndexMap<pyvalue::PyStr, Arc<ProjectModuleCycle>> = IndexMap::new();
    for cycle in &graph.cycles {
        for member in &cycle.component.members {
            cyclic_paths.insert(member.identity.path.clone());
            cycle_by_path.insert(member.identity.path.clone(), cycle.clone());
        }
    }
    let surface_by_path: IndexMap<pyvalue::PyStr, Arc<ProjectModuleExportSurface>> = exports
        .surfaces
        .iter()
        .map(|surface| (surface.module.path.clone(), surface.clone()))
        .collect();

    let mut processed_paths: BTreeSet<pyvalue::PyStr> = BTreeSet::new();
    let mut drafts: Vec<_ModuleResolutionDraft> = Vec::new();
    for vertex in &dependency_vertices {
        let module = &vertex.module;
        // _validate_builder_inputs checked the exact module at each position.
        let (catalog, binding_environment) = usize::try_from(module.position)
            .ok()
            .and_then(|i| catalogs.catalogs.get(i).zip(bindings.environments.get(i)))
            .ok_or_else(|| value_error("Type/source resolver inputs must cover every module."))?;
        let mut draft = _ModuleResolutionDraft {
            module: module.clone(),
            catalog: catalog.clone(),
            symbols: Vec::new(),
            type_references: _collect_type_references(ast, catalog)?,
            source_references: _collect_source_references(ast, catalog)?,
            issues: Vec::new(),
            blocked_type_names: BTreeSet::new(),
            blocked_source_names: BTreeSet::new(),
            ambiguous_type_names: BTreeSet::new(),
            ambiguous_source_names: BTreeSet::new(),
        };
        _collect_module_diagnostic_blockers(
            ast,
            &mut draft,
            &binding_environment.issues,
            module_diagnostics,
        )?;
        _collect_local_symbols(ast, &mut draft)?;
        _collect_imported_symbols(
            ast,
            &mut draft,
            &binding_environment.bindings,
            catalogs,
            &surface_by_path,
            &processed_paths,
            &cyclic_paths,
            &cycle_by_path,
            module_diagnostics,
        )?;
        processed_paths.insert(module.path.clone());
        drafts.push(draft);
    }

    let mut direct_by_reference: HashMap<
        Arc<ProjectModuleTypeReference>,
        Arc<_DirectTypeResolution>,
    > = HashMap::new();
    for draft in &mut drafts {
        for reference in draft.type_references.clone() {
            let direct = _resolve_direct_type(ast, draft, &reference)?;
            direct_by_reference.insert(reference, direct);
        }
    }
    let direct = |reference: &Arc<ProjectModuleTypeReference>| {
        direct_by_reference
            .get(reference)
            .ok_or_else(|| value_error("Missing direct type resolution."))
    };
    let mut alias_base_by_identity: IndexMap<
        Arc<ProjectNominalDeclarationIdentity>,
        Arc<_DirectTypeResolution>,
    > = IndexMap::new();
    let mut alias_occurrence_by_identity: IndexMap<
        Arc<ProjectNominalDeclarationIdentity>,
        Arc<ProjectDeclarationOccurrence>,
    > = IndexMap::new();
    for draft in &drafts {
        let local_symbol_identities: HashSet<&Arc<ProjectNominalDeclarationIdentity>> = draft
            .symbols
            .iter()
            .filter(|symbol| {
                symbol.local_occurrence.is_some()
                    && symbol.declaration_kind() == ProjectSymbolKind::TypeAlias
            })
            .map(|symbol| &symbol.target_identity)
            .collect();
        for reference in &draft.type_references {
            if reference.role == ProjectModuleTypeReferenceRole::TypeAliasBase
                && local_symbol_identities.contains(&reference.owner.identity)
            {
                alias_base_by_identity
                    .insert(reference.owner.identity.clone(), direct(reference)?.clone());
                alias_occurrence_by_identity
                    .insert(reference.owner.identity.clone(), reference.owner.clone());
            }
        }
    }
    let (canonical_by_alias, cycle_issues) =
        _expand_aliases(ast, &alias_base_by_identity, &alias_occurrence_by_identity)?;
    for issue in cycle_issues {
        let draft = drafts
            .iter_mut()
            .rev()
            .find(|draft| draft.module.path == issue.owning_module_path)
            .ok_or_else(|| value_error("Alias cycle requires its owning module."))?;
        draft.issues.push(issue);
    }

    let mut environments = Vec::new();
    let mut all_issues: Vec<Arc<ProjectTypeSourceResolutionIssue>> = Vec::new();
    for draft in &mut drafts {
        let type_resolutions = draft
            .type_references
            .iter()
            .map(|reference| {
                _resolved_type_reference(
                    ast,
                    direct(reference)?,
                    &alias_base_by_identity,
                    &canonical_by_alias,
                )
            })
            .collect::<Result<Vec<_>, PyError>>()?;
        let source_resolutions = _resolve_source_shapes(ast, draft)?;
        let mut ordered_issues = draft.issues.clone();
        ordered_issues.sort_by_key(|issue| _issue_source_key(issue));
        let blocked: BTreeSet<String> = draft
            .blocked_type_names
            .union(&draft.ambiguous_type_names)
            .cloned()
            .collect();
        environments.push(Arc::new(ProjectModuleTypeSourceResolutionEnvironment::new(
            draft.module.clone(),
            draft.symbols.clone(),
            type_resolutions,
            draft.source_references.clone(),
            source_resolutions,
            ordered_issues.clone(),
            blocked,
        )?));
        all_issues.extend(ordered_issues);
    }
    all_issues.extend(_cycle_member_issues(graph, module_diagnostics)?);
    let diagnostics = all_issues
        .iter()
        .filter_map(|issue| issue.diagnostic.clone())
        .collect();
    let mut set = ProjectTypeSourceResolutionSet {
        dependency_order: dependency_vertices
            .iter()
            .map(|vertex| vertex.identity.clone())
            .collect(),
        environments,
        issues: all_issues,
        diagnostics,
        _environments_by_path: IndexMap::new(),
    };
    set.__post_init__()?;
    Ok(Arc::new(set))
}

/// py: `_project/module_resolution.py:811`
pub fn _dependency_first_vertices(
    graph: &std::sync::Arc<crate::_project::module_graph::ProjectModuleGraph>,
) -> Result<Vec<std::sync::Arc<crate::_project::module_graph::ProjectModuleGraphVertex>>, PyError> {
    // Each import cycle is one position before those of the other modules, and is not returned.
    // A module may import, through a facade in a cycle, a declaration of a module behind it:
    // that module comes first.
    let cycles = graph.cycles.len();
    let mut index: HashMap<&Arc<ProjectModuleGraphVertex>, usize> = HashMap::new();
    for (position, cycle) in graph.cycles.iter().enumerate() {
        index.extend(cycle.component.members.iter().map(|m| (m, position)));
    }
    let valid: Vec<&Arc<ProjectModuleGraphVertex>> = graph
        .vertices
        .iter()
        .filter(|vertex| !index.contains_key(vertex))
        .collect();
    // Python scans the vertices of `valid` in order, each step, for the first that is not
    // emitted and whose targets all are: cubic in their number. The heap gives the same order.
    let failed = || value_error("Acyclic module graph must have a dependency-first order.");
    index.extend((valid.iter().enumerate()).map(|(position, vertex)| (*vertex, cycles + position)));
    if index.len() != graph.vertices.len() {
        // Equal vertices: the scan takes one for the other and never emits both.
        return Err(failed());
    }
    let mut targets: Vec<Vec<usize>> = vec![Vec::new(); cycles + valid.len()];
    for vertex in &graph.vertices {
        let &position = index.get(vertex).ok_or_else(failed)?;
        let wanted = targets.get_mut(position).ok_or_else(failed)?;
        for edge in graph.outgoing(vertex) {
            // An edge inside a cycle is no order.
            wanted.extend(
                index
                    .get(&edge.target)
                    .filter(|&&target| target != position),
            );
        }
    }
    _dependency_first_positions(&targets)
        .ok_or_else(failed)?
        .into_iter()
        .filter_map(|position| position.checked_sub(cycles))
        .map(|position| {
            valid
                .get(position)
                .map(|vertex| Arc::clone(vertex))
                .ok_or_else(failed)
        })
        .collect()
}

/// The order of Python's scan in `_dependency_first_vertices`: at each step the lowest position
/// that is not emitted and whose targets all are. `targets[p]` holds the positions that `p`
/// waits for, repeats included. `None` when some position never becomes ready.
fn _dependency_first_positions(targets: &[Vec<usize>]) -> Option<Vec<usize>> {
    use std::cmp::Reverse;
    let mut waiting: Vec<usize> = targets.iter().map(Vec::len).collect();
    let mut dependents: Vec<Vec<usize>> = vec![Vec::new(); targets.len()];
    for (position, wanted) in targets.iter().enumerate() {
        for &target in wanted {
            dependents.get_mut(target)?.push(position);
        }
    }
    let mut ready: std::collections::BinaryHeap<Reverse<usize>> = waiting
        .iter()
        .enumerate()
        .filter(|(_, count)| **count == 0)
        .map(|(position, _)| Reverse(position))
        .collect();
    let mut emitted = Vec::with_capacity(targets.len());
    while let Some(Reverse(position)) = ready.pop() {
        emitted.push(position);
        for &dependent in dependents.get(position)? {
            let count = waiting.get_mut(dependent)?;
            *count -= 1;
            if *count == 0 {
                ready.push(Reverse(dependent));
            }
        }
    }
    (emitted.len() == targets.len()).then_some(emitted)
}

/// py: `_project/module_resolution.py:845`
pub fn _collect_module_diagnostic_blockers(
    ast: &Ast,
    draft: &mut crate::_project::module_resolution::_ModuleResolutionDraft,
    binding_issues: &[std::sync::Arc<
        crate::_project::module_bindings::ProjectModuleBindingIssue,
    >],
    module_diagnostics: &std::sync::Arc<crate::_project::module_graph::ProjectModuleDiagnosticSet>,
) -> Result<(), PyError> {
    let path = draft.module.path.clone();
    // A collision on such an import is reported in place of the import's own
    // error, so it joins the import's type bucket as its root.
    let type_requests: Vec<&Arc<ProjectModuleImportRequest>> = binding_issues
        .iter()
        .filter(|issue| _imports_type_as_other_kind(draft, issue))
        .map(|issue| &issue.request)
        .collect();
    let mut buckets: IndexMap<
        (ProjectSymbolNamespace, String),
        Vec<Arc<ProjectModuleBindingIssue>>,
    > = IndexMap::new();
    for issue in binding_issues {
        if issue.status == ProjectModuleBindingIssueStatus::DuplicateSourceRequest {
            continue;
        }
        let kind = issue.request.identity.declaration_kind;
        let local_name = &issue.request.identity.local_binding_name;
        let mut namespaces = Vec::new();
        if is_type_kind(kind) || type_requests.contains(&&issue.request) {
            namespaces.push(ProjectSymbolNamespace::Type);
        }
        if kind == ProjectSymbolKind::Source
            || (_COLLISION_ISSUE_STATUSES.contains(&issue.status)
                && issue.request.identity.namespace == ProjectSymbolNamespace::Relation)
        {
            namespaces.push(ProjectSymbolNamespace::Relation);
        }
        for namespace in namespaces {
            buckets
                .entry((namespace, local_name.clone()))
                .or_default()
                .push(issue.clone());
        }
    }
    for ((namespace, local_name), issues) in buckets {
        let roots = _suppressing_diagnostics_for_binding_issues(&issues, module_diagnostics);
        check(
            !roots.is_empty(),
            "Blocked module binding requires a Slice 8 root.",
        )?;
        let request = issues
            .iter()
            .map(|issue| &issue.request)
            .min_by_key(|item| (item.module_statement_position, item.item_position))
            .ok_or_else(|| value_error("Blocked module binding requires a binding issue."))?;
        let location = _location(&_import_binding_span(ast, request), &path);
        let related = _ordered_related_locations(
            &location,
            &roots
                .iter()
                .map(|root| root.location.clone())
                .collect::<Vec<_>>(),
        );
        let collision = issues
            .iter()
            .any(|item| _COLLISION_ISSUE_STATUSES.contains(&item.status));
        draft
            .issues
            .push(checked_issue(ProjectTypeSourceResolutionIssue {
                related_locations: related,
                binding_issues: issues,
                suppressing_diagnostics: roots,
                ..blank_issue(
                    ProjectTypeSourceResolutionIssueStatus::ModuleDiagnosticBlocked,
                    &path,
                    Some(&local_name),
                    location,
                )
            })?);
        if collision {
            draft.blocked_type_names.insert(local_name.clone());
            draft.blocked_source_names.insert(local_name);
        } else if namespace == ProjectSymbolNamespace::Type {
            draft.blocked_type_names.insert(local_name);
        } else {
            draft.blocked_source_names.insert(local_name);
        }
    }

    let mut export_buckets: IndexMap<
        (ProjectSymbolNamespace, String),
        Vec<Arc<ProjectModuleExportIssue>>,
    > = IndexMap::new();
    for fact in &module_diagnostics.facts {
        for issue in &fact.export_issues {
            if issue.request.owning_module_path != path
                || issue.status != ProjectModuleExportIssueStatus::AmbiguousLocalDeclaration
            {
                continue;
            }
            let kind = issue.request.declaration_kind;
            let namespace = if is_type_kind(kind) {
                ProjectSymbolNamespace::Type
            } else if kind == ProjectSymbolKind::Source {
                ProjectSymbolNamespace::Relation
            } else {
                continue;
            };
            export_buckets
                .entry((namespace, issue.request.local_name.clone()))
                .or_default()
                .push(issue.clone());
        }
    }
    for ((namespace, local_name), issues) in export_buckets {
        let roots = _suppressing_diagnostics_for_export_issues(&issues, module_diagnostics);
        let occurrences: Vec<Arc<ProjectDeclarationOccurrence>> = issues
            .iter()
            .flat_map(|issue| issue.local_occurrences.iter().cloned())
            .collect();
        let root = roots
            .first()
            .filter(|_| occurrences.len() >= 2)
            .ok_or_else(|| value_error("Blocked local ambiguity requires its Slice 8 root."))?;
        let location = root.location.clone();
        let related = _ordered_related_locations(
            &location,
            &occurrences
                .iter()
                .map(|occurrence| definition_location(ast, occurrence, &path))
                .collect::<Result<Vec<_>, _>>()?,
        );
        draft
            .issues
            .push(checked_issue(ProjectTypeSourceResolutionIssue {
                related_locations: related,
                occurrences,
                suppressing_diagnostics: roots,
                ..blank_issue(
                    ProjectTypeSourceResolutionIssueStatus::ModuleDiagnosticBlocked,
                    &path,
                    Some(&local_name),
                    location,
                )
            })?);
        if namespace == ProjectSymbolNamespace::Type {
            draft.blocked_type_names.insert(local_name);
        } else {
            draft.blocked_source_names.insert(local_name);
        }
    }
    Ok(())
}

/// py: `_project/module_resolution.py:991`
pub fn _imports_type_as_other_kind(
    draft: &crate::_project::module_resolution::_ModuleResolutionDraft,
    issue: &std::sync::Arc<crate::_project::module_bindings::ProjectModuleBindingIssue>,
) -> bool {
    let name = &issue.request.identity.local_binding_name;
    issue.request.identity.namespace == ProjectSymbolNamespace::Relation
        && issue.asks_for(ProjectSymbolNamespace::Type)
        && !draft.catalog.occurrences.iter().any(|item| {
            item.identity.declared_name == *name && is_type_kind(item.identity.declaration_kind)
        })
}

/// py: `_project/module_resolution.py:1011`
pub fn _collect_local_symbols(
    ast: &Ast,
    draft: &mut crate::_project::module_resolution::_ModuleResolutionDraft,
) -> Result<(), PyError> {
    let mut type_buckets: IndexMap<String, Vec<Arc<ProjectDeclarationOccurrence>>> =
        IndexMap::new();
    let mut source_buckets: IndexMap<String, Vec<Arc<ProjectDeclarationOccurrence>>> =
        IndexMap::new();
    for occurrence in &draft.catalog.occurrences {
        let identity = &occurrence.identity;
        if identity.namespace == ProjectSymbolNamespace::Type
            && is_type_kind(identity.declaration_kind)
        {
            type_buckets
                .entry(identity.declared_name.clone())
                .or_default()
                .push(occurrence.clone());
        } else if identity.declaration_kind == ProjectSymbolKind::Source {
            source_buckets
                .entry(identity.declared_name.clone())
                .or_default()
                .push(occurrence.clone());
        }
    }
    let path = draft.module.path.clone();
    for (type_namespace, buckets) in [(true, type_buckets), (false, source_buckets)] {
        for (local_name, occurrences) in buckets {
            let blocked = if type_namespace {
                &draft.blocked_type_names
            } else {
                &draft.blocked_source_names
            }
            .contains(&local_name);
            if occurrences.len() > 1 {
                if !blocked {
                    draft.issues.push(_duplicate_issue(
                        ast,
                        &path,
                        &local_name,
                        &occurrences,
                        type_namespace,
                    )?);
                }
                if type_namespace {
                    draft.ambiguous_type_names.insert(local_name);
                } else {
                    draft.ambiguous_source_names.insert(local_name);
                }
                continue;
            }
            if !blocked {
                let occurrence = occurrences
                    .first()
                    .ok_or_else(|| value_error("A local symbol requires its occurrence."))?;
                draft.symbols.push(_local_symbol(&path, occurrence)?);
            }
        }
    }
    Ok(())
}

/// py: `_project/module_resolution.py:1055`
pub fn _collect_imported_symbols(
    ast: &Ast,
    draft: &mut crate::_project::module_resolution::_ModuleResolutionDraft,
    imported_bindings: &[std::sync::Arc<
        crate::_project::module_bindings::ProjectResolvedImportedBinding,
    >],
    catalogs: &std::sync::Arc<crate::_project::module_catalog::ProjectModuleCatalogSet>,
    target_surface_by_path: &indexmap::IndexMap<
        pyvalue::PyStr,
        std::sync::Arc<crate::_project::module_exports::ProjectModuleExportSurface>,
    >,
    processed_paths: &std::collections::BTreeSet<pyvalue::PyStr>,
    cyclic_paths: &std::collections::BTreeSet<pyvalue::PyStr>,
    cycle_by_path: &indexmap::IndexMap<
        pyvalue::PyStr,
        std::sync::Arc<crate::_project::module_graph::ProjectModuleCycle>,
    >,
    module_diagnostics: &std::sync::Arc<crate::_project::module_graph::ProjectModuleDiagnosticSet>,
) -> Result<(), PyError> {
    let path = draft.module.path.clone();
    for binding in imported_bindings {
        let kind = binding.identity.declaration_kind;
        let type_namespace = if is_type_kind(kind) {
            true
        } else if kind == ProjectSymbolKind::Source {
            false
        } else {
            continue;
        };
        let local_name = &binding.identity.local_binding_name;
        let blocked = if type_namespace {
            &draft.blocked_type_names
        } else {
            &draft.blocked_source_names
        };
        if blocked.contains(local_name) {
            continue;
        }
        let direct_facade_path = &binding.target_module_path;
        check(
            target_surface_by_path
                .get(direct_facade_path)
                .is_some_and(|surface| surface.entries.contains(&binding.resolved_entry)),
            "Imported resolution requires its exact target facade.",
        )?;
        let nominal_target_path = &binding.target_identity.module_path;
        let cycle_path = if cyclic_paths.contains(direct_facade_path) {
            Some(direct_facade_path)
        } else if cyclic_paths.contains(nominal_target_path) {
            Some(nominal_target_path)
        } else {
            None
        };
        if let Some(cycle_path) = cycle_path {
            let cycle = cycle_by_path
                .get(cycle_path)
                .ok_or_else(|| value_error("Cyclic module requires a graph cycle."))?;
            let roots = _suppressing_diagnostics_for_cycle(cycle, module_diagnostics);
            check(
                !roots.is_empty(),
                "Cyclic imported target requires PIE-S2703.",
            )?;
            let location = _location(&_import_binding_span(ast, &binding.request), &path);
            let related = _ordered_related_locations(
                &location,
                &roots
                    .iter()
                    .map(|root| root.location.clone())
                    .collect::<Vec<_>>(),
            );
            draft
                .issues
                .push(checked_issue(ProjectTypeSourceResolutionIssue {
                    related_locations: related,
                    cycle: Some(cycle.clone()),
                    suppressing_diagnostics: roots,
                    ..blank_issue(
                        ProjectTypeSourceResolutionIssueStatus::ModuleGraphCycleBlocked,
                        &path,
                        Some(local_name),
                        location,
                    )
                })?);
            if type_namespace {
                draft.blocked_type_names.insert(local_name.clone());
            } else {
                draft.blocked_source_names.insert(local_name.clone());
            }
            continue;
        }
        check(
            processed_paths.contains(nominal_target_path),
            "Imported nominal target must precede its importer.",
        )?;
        let occurrences = catalogs.find_identity(&binding.target_identity);
        let [target] = occurrences.as_slice() else {
            return Err(value_error(
                "Imported nominal target must have one exact occurrence.",
            ));
        };
        let symbol = ProjectResolvedNominalSymbol {
            owning_module_path: path.clone(),
            local_name: local_name.clone(),
            target_identity: binding.target_identity.clone(),
            target_occurrence: target.clone(),
            local_occurrence: None,
            imported_binding: Some(binding.clone()),
        };
        symbol.__post_init__()?;
        draft.symbols.push(Arc::new(symbol));
    }
    Ok(())
}

/// py: `_project/module_resolution.py:1121`
pub fn _collect_type_references(
    ast: &Ast,
    catalog: &std::sync::Arc<crate::_project::module_catalog::ProjectModuleCatalog>,
) -> Result<
    Vec<std::sync::Arc<crate::_project::module_resolution::ProjectModuleTypeReference>>,
    PyError,
> {
    let mut references = Vec::new();
    for occurrence in &catalog.occurrences {
        let fields = shape_fields(ast, &occurrence.definition);
        let mut push = |role, member_position, type_expr| -> Result<(), PyError> {
            let reference = ProjectModuleTypeReference {
                owner: occurrence.clone(),
                role,
                member_position,
                type_expr,
            };
            reference.validate(ast, Some(&fields))?;
            references.push(Arc::new(reference));
            Ok(())
        };
        if let OccDef::Definition(Definition::TypeDef(id)) = occurrence.definition {
            push(
                ProjectModuleTypeReferenceRole::TypeAliasBase,
                0,
                ast.get(id).base,
            )?;
        }
        for (position, field) in fields.iter().enumerate() {
            push(
                ProjectModuleTypeReferenceRole::ShapeFieldType,
                position as i64,
                ast.get(*field).type_expr,
            )?;
        }
    }
    Ok(references)
}

/// py: `_project/module_resolution.py:1146`
pub fn _collect_source_references(
    ast: &Ast,
    catalog: &std::sync::Arc<crate::_project::module_catalog::ProjectModuleCatalog>,
) -> Result<
    Vec<std::sync::Arc<crate::_project::module_resolution::ProjectModuleSourceShapeReference>>,
    PyError,
> {
    let mut references = Vec::new();
    for occurrence in &catalog.occurrences {
        if let OccDef::Definition(Definition::SourceDef(source)) = occurrence.definition
            && ast.get(source).shape_name.is_some()
        {
            let reference = ProjectModuleSourceShapeReference {
                owner: occurrence.clone(),
                source,
            };
            reference.__post_init__(ast)?;
            references.push(Arc::new(reference));
        }
    }
    Ok(references)
}

/// Whether the module declares or imports a type under the built-in `name`, which then means it.
fn replaced(draft: &_ModuleResolutionDraft, name: &str) -> bool {
    pietto_semantic::semantic::catalog::REPLACEABLE_TYPE_NAMES.contains(&name)
        && (draft.blocked_type_names.contains(name)
            || draft.ambiguous_type_names.contains(name)
            || draft
                .symbols
                .iter()
                .any(|symbol| is_type_kind(symbol.declaration_kind()) && symbol.local_name == name))
}

/// py: `_project/module_resolution.py:1159`
pub fn _resolve_direct_type(
    ast: &Ast,
    draft: &mut crate::_project::module_resolution::_ModuleResolutionDraft,
    reference: &std::sync::Arc<crate::_project::module_resolution::ProjectModuleTypeReference>,
) -> Result<std::sync::Arc<crate::_project::module_resolution::_DirectTypeResolution>, PyError> {
    let direct = |kind, symbol| {
        Ok(Arc::new(_DirectTypeResolution {
            reference: reference.clone(),
            kind,
            symbol,
        }))
    };
    let type_expr = ast.get(reference.type_expr);
    let name = type_expr.name.as_str();
    if _PROJECT_BUILTIN_TYPE_NAMES.contains(&name) && !replaced(draft, name) {
        return direct(ProjectResolvedTypeKind::Builtin, None);
    }
    if draft.blocked_type_names.contains(name) || draft.ambiguous_type_names.contains(name) {
        return direct(ProjectResolvedTypeKind::Unknown, None);
    }
    let candidates: Vec<&Arc<ProjectResolvedNominalSymbol>> = draft
        .symbols
        .iter()
        .filter(|symbol| is_type_kind(symbol.declaration_kind()) && symbol.local_name == name)
        .collect();
    check(
        candidates.len() <= 1,
        "Type lookup cannot choose among candidates.",
    )?;
    if let Some(symbol) = candidates.first() {
        return direct(
            _resolved_kind(symbol.declaration_kind())?,
            Some((*symbol).clone()),
        );
    }
    let location = _location(&type_expr.span, &draft.module.path);
    let diagnostic = _diagnostic("PIE-S2002", &format!("Unknown type: {name}"), &location);
    draft
        .issues
        .push(checked_issue(ProjectTypeSourceResolutionIssue {
            diagnostic: Some(diagnostic),
            type_reference: Some(reference.clone()),
            ..blank_issue(
                ProjectTypeSourceResolutionIssueStatus::UnknownTypeReference,
                &draft.module.path,
                Some(name),
                location,
            )
        })?);
    direct(ProjectResolvedTypeKind::Unknown, None)
}

/// py: `_project/module_resolution.py:1201`
pub fn _expand_aliases(
    ast: &Ast,
    alias_bases: &indexmap::IndexMap<
        std::sync::Arc<crate::_project::model::ProjectNominalDeclarationIdentity>,
        std::sync::Arc<crate::_project::module_resolution::_DirectTypeResolution>,
    >,
    occurrences: &indexmap::IndexMap<
        std::sync::Arc<crate::_project::model::ProjectNominalDeclarationIdentity>,
        std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
    >,
) -> Result<
    (
        indexmap::IndexMap<
            std::sync::Arc<crate::_project::model::ProjectNominalDeclarationIdentity>,
            std::sync::Arc<crate::_project::module_resolution::_CanonicalType>,
        >,
        Vec<std::sync::Arc<crate::_project::module_resolution::ProjectTypeSourceResolutionIssue>>,
    ),
    PyError,
> {
    type Identity = Arc<ProjectNominalDeclarationIdentity>;
    let locate = |identity: &Identity| {
        let occurrence = occurrences
            .get(identity)
            .ok_or_else(|| value_error("Type alias requires its declaration occurrence."))?;
        Ok::<_, PyError>((
            (occurrence.module_position, occurrence.declaration_position),
            occurrence,
        ))
    };
    let mut canonical: IndexMap<Identity, Arc<_CanonicalType>> = IndexMap::new();
    let mut reported_cycles: HashSet<Vec<(i64, i64)>> = HashSet::new();
    let mut issues = Vec::new();
    let mut starts = alias_bases
        .keys()
        .map(|id| locate(id).map(|(position, _)| (position, id)))
        .collect::<Result<Vec<_>, _>>()?;
    starts.sort_by_key(|(position, _)| *position);
    for (_, start) in starts {
        if canonical.contains_key(start) {
            continue;
        }
        let mut path: Vec<Identity> = Vec::new();
        let mut positions: HashMap<Identity, usize> = HashMap::new();
        let mut cursor = start.clone();
        let terminal: Arc<_CanonicalType> = loop {
            if let Some(existing) = canonical.get(&cursor) {
                break existing.clone();
            }
            if let Some(&cycle_start) = positions.get(&cursor) {
                let cycle = path
                    .get(cycle_start..)
                    .ok_or_else(|| value_error("Alias cycle requires its first occurrence."))?;
                let terminal = _UNKNOWN_CANONICAL.clone();
                let mut ordered = Vec::with_capacity(cycle.len());
                for identity in cycle {
                    canonical.insert(identity.clone(), terminal.clone());
                    let (position, occurrence) = locate(identity)?;
                    ordered.push((position, identity, occurrence));
                }
                ordered.sort_by_key(|(position, _, _)| *position);
                let cycle_key = ordered.iter().map(|(position, _, _)| *position).collect();
                if reported_cycles.insert(cycle_key) {
                    let related_all = ordered
                        .iter()
                        .map(|(_, identity, occurrence)| {
                            Ok(_location(
                                &_type_alias_base_span(ast, occurrence)?,
                                &identity.module_path,
                            ))
                        })
                        .collect::<Result<Vec<_>, PyError>>()?;
                    let ((_, anchor, _), location) = ordered
                        .first()
                        .zip(related_all.first())
                        .ok_or_else(|| value_error("Alias cycle requires its first occurrence."))?;
                    let related = _ordered_related_locations(location, &related_all);
                    let diagnostic = _diagnostic(
                        "PIE-S2003",
                        &format!("Type alias cycle involving {}", anchor.declared_name),
                        location,
                    );
                    issues.push(checked_issue(ProjectTypeSourceResolutionIssue {
                        related_locations: related,
                        diagnostic: Some(diagnostic),
                        occurrences: ordered
                            .iter()
                            .map(|(_, _, occurrence)| Arc::clone(occurrence))
                            .collect(),
                        alias_cycle: ordered.iter().map(|(_, id, _)| Arc::clone(id)).collect(),
                        ..blank_issue(
                            ProjectTypeSourceResolutionIssueStatus::TypeAliasCycle,
                            &anchor.module_path,
                            Some(&anchor.declared_name),
                            location.clone(),
                        )
                    })?);
                }
                break terminal;
            }
            positions.insert(cursor.clone(), path.len());
            path.push(cursor.clone());
            let Some(direct) = alias_bases.get(&cursor) else {
                break _UNKNOWN_CANONICAL.clone();
            };
            if direct.kind == ProjectResolvedTypeKind::TypeAlias {
                cursor = direct.alias_target()?.clone();
                continue;
            }
            break _canonical_from_direct(ast, direct);
        };
        for identity in path.iter().rev() {
            canonical
                .entry(identity.clone())
                .or_insert_with(|| terminal.clone());
        }
    }
    issues.sort_by_key(|issue| _issue_source_key(issue));
    Ok((canonical, issues))
}

/// py: `_project/module_resolution.py:1296`
pub fn _resolved_type_reference(
    ast: &Ast,
    direct: &std::sync::Arc<crate::_project::module_resolution::_DirectTypeResolution>,
    alias_bases: &indexmap::IndexMap<
        std::sync::Arc<crate::_project::model::ProjectNominalDeclarationIdentity>,
        std::sync::Arc<crate::_project::module_resolution::_DirectTypeResolution>,
    >,
    canonical_by_alias: &indexmap::IndexMap<
        std::sync::Arc<crate::_project::model::ProjectNominalDeclarationIdentity>,
        std::sync::Arc<crate::_project::module_resolution::_CanonicalType>,
    >,
) -> Result<
    std::sync::Arc<crate::_project::module_resolution::ProjectResolvedModuleTypeReference>,
    PyError,
> {
    let (canonical, alias_chain) = if direct.kind == ProjectResolvedTypeKind::TypeAlias {
        let target = direct.alias_target()?;
        (
            canonical_by_alias
                .get(target)
                .cloned()
                .unwrap_or_else(|| _UNKNOWN_CANONICAL.clone()),
            _alias_chain(target, alias_bases)?,
        )
    } else {
        (_canonical_from_direct(ast, direct), Arc::default())
    };
    let resolved = ProjectResolvedModuleTypeReference {
        reference: direct.reference.clone(),
        direct_kind: direct.kind,
        direct_symbol: direct.symbol.clone(),
        canonical_kind: canonical.kind,
        canonical_name: canonical.name.clone(),
        canonical_target_identity: canonical.target_identity.clone(),
        alias_chain,
    };
    resolved.__post_init__()?;
    Ok(Arc::new(resolved))
}

/// py: `_project/module_resolution.py:1323`
///
/// shortcut: every alias keeps its whole chain, a pointer for each later alias; share the ends of
/// the chains when files chain thousands of aliases.
pub fn _alias_chain(
    start: &std::sync::Arc<crate::_project::model::ProjectNominalDeclarationIdentity>,
    alias_bases: &indexmap::IndexMap<
        std::sync::Arc<crate::_project::model::ProjectNominalDeclarationIdentity>,
        std::sync::Arc<crate::_project::module_resolution::_DirectTypeResolution>,
    >,
) -> Result<Arc<[Arc<ProjectNominalDeclarationIdentity>]>, PyError> {
    let mut chain: IndexSet<Arc<ProjectNominalDeclarationIdentity>> = IndexSet::new();
    let mut cursor = start.clone();
    while chain.insert(cursor.clone()) {
        match alias_bases.get(&cursor) {
            Some(direct) if direct.kind == ProjectResolvedTypeKind::TypeAlias => {
                cursor = direct.alias_target()?.clone();
            }
            _ => break,
        }
    }
    Ok(chain.into_iter().collect())
}

/// py: `_project/module_resolution.py:1345`
pub fn _resolve_source_shapes(
    ast: &Ast,
    draft: &mut crate::_project::module_resolution::_ModuleResolutionDraft,
) -> Result<
    Vec<
        std::sync::Arc<
            crate::_project::module_resolution::ProjectResolvedModuleSourceShapeReference,
        >,
    >,
    PyError,
> {
    let mut resolutions = Vec::new();
    for reference in draft.source_references.clone() {
        let name = reference.shape_name(ast)?;
        if draft.blocked_type_names.contains(name) || draft.ambiguous_type_names.contains(name) {
            continue;
        }
        if _PROJECT_BUILTIN_TYPE_NAMES.contains(&name) && !replaced(draft, name) {
            _append_source_issue(ast, draft, &reference, true)?;
            continue;
        }
        let candidates: Vec<Arc<ProjectResolvedNominalSymbol>> = draft
            .symbols
            .iter()
            .filter(|symbol| is_type_kind(symbol.declaration_kind()) && symbol.local_name == name)
            .cloned()
            .collect();
        check(
            candidates.len() <= 1,
            "Source shape lookup cannot choose among candidates.",
        )?;
        match candidates.first() {
            None => _append_source_issue(ast, draft, &reference, false)?,
            Some(symbol) if symbol.declaration_kind() != ProjectSymbolKind::Shape => {
                _append_source_issue(ast, draft, &reference, true)?
            }
            Some(symbol) => {
                let resolution = ProjectResolvedModuleSourceShapeReference {
                    reference: reference.clone(),
                    target_symbol: symbol.clone(),
                };
                resolution.__post_init__(ast)?;
                resolutions.push(Arc::new(resolution));
            }
        }
    }
    Ok(resolutions)
}

/// py: `_project/module_resolution.py:1381`
pub fn _append_source_issue(
    ast: &Ast,
    draft: &mut crate::_project::module_resolution::_ModuleResolutionDraft,
    reference: &std::sync::Arc<
        crate::_project::module_resolution::ProjectModuleSourceShapeReference,
    >,
    incompatible: bool,
) -> Result<(), PyError> {
    let source = ast.get(reference.source);
    let name = reference.shape_name(ast)?;
    let location = _location(&source.span, &draft.module.path);
    let (status, message) = if incompatible {
        (
            ProjectTypeSourceResolutionIssueStatus::IncompatibleSourceShapeKind,
            format!("Source shape must refer to a shape: {name}"),
        )
    } else {
        (
            ProjectTypeSourceResolutionIssueStatus::UnknownSourceShapeReference,
            format!("Unknown source shape: {name}"),
        )
    };
    draft
        .issues
        .push(checked_issue(ProjectTypeSourceResolutionIssue {
            diagnostic: Some(_diagnostic("PIE-S2303", &message, &location)),
            source_reference: Some(reference.clone()),
            ..blank_issue(status, &draft.module.path, Some(name), location)
        })?);
    Ok(())
}

/// py: `_project/module_resolution.py:1415`
pub fn _duplicate_issue(
    ast: &Ast,
    module_path: &pyvalue::PyStr,
    local_name: &str,
    occurrences: &[std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>],
    type_namespace: bool,
) -> Result<
    std::sync::Arc<crate::_project::module_resolution::ProjectTypeSourceResolutionIssue>,
    PyError,
> {
    let [_, second, ..] = occurrences else {
        return Err(value_error(
            "Duplicate declarations require at least two occurrences.",
        ));
    };
    let location = definition_location(ast, second, module_path)?;
    let (namespace, status) = if type_namespace {
        (
            "type",
            ProjectTypeSourceResolutionIssueStatus::AmbiguousLocalTypeName,
        )
    } else {
        (
            "relation",
            ProjectTypeSourceResolutionIssueStatus::AmbiguousLocalSourceName,
        )
    };
    let related = _ordered_related_locations(
        &location,
        &occurrences
            .iter()
            .map(|occurrence| definition_location(ast, occurrence, module_path))
            .collect::<Result<Vec<_>, _>>()?,
    );
    checked_issue(ProjectTypeSourceResolutionIssue {
        related_locations: related,
        diagnostic: Some(_diagnostic(
            "PIE-S2001",
            &format!("Duplicate symbol name in {namespace} namespace: {local_name}"),
            &location,
        )),
        occurrences: occurrences.to_vec(),
        ..blank_issue(status, module_path, Some(local_name), location)
    })
}

/// py: `_project/module_resolution.py:1455`
pub fn _cycle_member_issues(
    graph: &std::sync::Arc<crate::_project::module_graph::ProjectModuleGraph>,
    module_diagnostics: &std::sync::Arc<crate::_project::module_graph::ProjectModuleDiagnosticSet>,
) -> Result<
    Vec<std::sync::Arc<crate::_project::module_resolution::ProjectTypeSourceResolutionIssue>>,
    PyError,
> {
    let mut issues = Vec::new();
    for cycle in &graph.cycles {
        let roots = _suppressing_diagnostics_for_cycle(cycle, module_diagnostics);
        let root = roots
            .first()
            .ok_or_else(|| value_error("Cyclic module requires one PIE-S2703 root."))?;
        for member in &cycle.component.members {
            let location = root.location.clone();
            let related = _ordered_related_locations(
                &location,
                &roots
                    .iter()
                    .map(|root| root.location.clone())
                    .collect::<Vec<_>>(),
            );
            let issue = checked_issue(ProjectTypeSourceResolutionIssue {
                related_locations: related,
                cycle: Some(cycle.clone()),
                suppressing_diagnostics: roots.clone(),
                ..blank_issue(
                    ProjectTypeSourceResolutionIssueStatus::ModuleGraphCycleBlocked,
                    &member.identity.path,
                    None,
                    location,
                )
            })?;
            let vertices = graph.find_path(&issue.owning_module_path);
            let [vertex] = vertices.as_slice() else {
                return Err(value_error("Cyclic module requires its graph vertex."));
            };
            issues.push((vertex.position, issue));
        }
    }
    issues.sort_by_key(|(position, _)| *position);
    Ok(issues.into_iter().map(|(_, issue)| issue).collect())
}

/// py: `_project/module_resolution.py:1483`
pub fn _suppressing_diagnostics_for_binding_issues(
    issues: &[std::sync::Arc<crate::_project::module_bindings::ProjectModuleBindingIssue>],
    module_diagnostics: &std::sync::Arc<crate::_project::module_graph::ProjectModuleDiagnosticSet>,
) -> Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>> {
    let target_export_issues: Vec<&Arc<ProjectModuleExportIssue>> = issues
        .iter()
        .flat_map(|issue| &issue.target_surfaces)
        .flat_map(|surface| &surface.issues)
        .collect();
    let mut roots: Vec<Arc<Diagnostic>> = Vec::new();
    for fact in &module_diagnostics.facts {
        let direct = issues
            .iter()
            .any(|issue| fact.binding_issues.contains(issue));
        let graph = fact.graph_issues.iter().any(|graph_issue| {
            issues
                .iter()
                .any(|issue| graph_issue.binding_issues.contains(issue))
        });
        let export = target_export_issues
            .iter()
            .any(|export_issue| fact.export_issues.contains(export_issue));
        if (direct || graph || export) && !roots.contains(&fact.diagnostic) {
            roots.push(fact.diagnostic.clone());
        }
    }
    roots
}

/// py: `_project/module_resolution.py:1508`
pub fn _suppressing_diagnostics_for_export_issues(
    issues: &[std::sync::Arc<crate::_project::module_exports::ProjectModuleExportIssue>],
    module_diagnostics: &std::sync::Arc<crate::_project::module_graph::ProjectModuleDiagnosticSet>,
) -> Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>> {
    module_diagnostics
        .facts
        .iter()
        .filter(|fact| {
            issues
                .iter()
                .any(|issue| fact.export_issues.contains(issue))
        })
        .map(|fact| fact.diagnostic.clone())
        .collect()
}

/// py: `_project/module_resolution.py:1519`
pub fn _suppressing_diagnostics_for_cycle(
    cycle: &std::sync::Arc<crate::_project::module_graph::ProjectModuleCycle>,
    module_diagnostics: &std::sync::Arc<crate::_project::module_graph::ProjectModuleDiagnosticSet>,
) -> Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>> {
    module_diagnostics
        .facts
        .iter()
        .filter(|fact| {
            fact.graph_issues
                .iter()
                .any(|issue| issue.cycle.as_ref() == Some(cycle))
        })
        .map(|fact| fact.diagnostic.clone())
        .collect()
}

/// py: `_project/module_resolution.py:1530` (the `TypeError`s are Rust types)
pub fn _validate_builder_inputs(
    modules: &[std::sync::Arc<crate::_project::module_carrier::ProjectLogicalModule>],
    catalogs: &std::sync::Arc<crate::_project::module_catalog::ProjectModuleCatalogSet>,
    exports: &std::sync::Arc<crate::_project::module_exports::ProjectModuleExportSurfaceSet>,
    bindings: &std::sync::Arc<crate::_project::module_bindings::ProjectModuleBindingEnvironmentSet>,
    graph: &std::sync::Arc<crate::_project::module_graph::ProjectModuleGraph>,
    module_diagnostics: &std::sync::Arc<crate::_project::module_graph::ProjectModuleDiagnosticSet>,
) -> Result<(), PyError> {
    let _ = module_diagnostics;
    let count = modules.len();
    check(
        [
            catalogs.catalogs.len(),
            exports.surfaces.len(),
            bindings.environments.len(),
            graph.vertices.len(),
        ]
        .iter()
        .all(|length| *length == count),
        "Type/source resolver inputs must cover every module.",
    )?;
    for (position, module) in modules.iter().enumerate() {
        check(
            module.compilation_mode == ProjectCompilationMode::ExplicitModules
                && module.position == position as i64
                && module.parsed_input.is_some()
                && catalogs
                    .catalogs
                    .get(position)
                    .is_some_and(|c| Arc::ptr_eq(&c.module, module))
                && exports
                    .surfaces
                    .get(position)
                    .is_some_and(|s| Arc::ptr_eq(&s.module, module))
                && bindings
                    .environments
                    .get(position)
                    .is_some_and(|e| Arc::ptr_eq(&e.module, module))
                && graph
                    .vertices
                    .get(position)
                    .is_some_and(|v| Arc::ptr_eq(&v.module, module)),
            "Type/source resolver inputs must retain module order.",
        )?;
    }
    Ok(())
}

/// py: `_project/module_resolution.py:1586`
pub fn _validate_slice9_identity(
    identity: &std::sync::Arc<crate::_project::model::ProjectNominalDeclarationIdentity>,
) -> Result<(), PyError> {
    check(
        (identity.namespace == ProjectSymbolNamespace::Type
            && is_type_kind(identity.declaration_kind))
            || (identity.namespace == ProjectSymbolNamespace::Relation
                && identity.declaration_kind == ProjectSymbolKind::Source),
        "Resolved nominal identity is outside Slice 9 kinds.",
    )
}

/// py: `_project/module_resolution.py:1601`
pub fn _validate_issue_evidence(
    issue: &crate::_project::module_resolution::ProjectTypeSourceResolutionIssue,
) -> Result<(), PyError> {
    use ProjectTypeSourceResolutionIssueStatus as S;
    let emitted_code = issue.diagnostic.as_ref().map(|d| d.code.as_str());
    let plain = issue.type_reference.is_none()
        && issue.source_reference.is_none()
        && issue.binding_issues.is_empty()
        && issue.cycle.is_none();
    let valid = match issue.status {
        S::AmbiguousLocalTypeName | S::AmbiguousLocalSourceName => {
            issue.occurrences.len() > 1
                && plain
                && issue.alias_cycle.is_empty()
                && emitted_code == Some("PIE-S2001")
        }
        S::UnknownTypeReference => {
            issue.type_reference.is_some()
                && issue.source_reference.is_none()
                && issue.occurrences.is_empty()
                && issue.binding_issues.is_empty()
                && issue.cycle.is_none()
                && issue.alias_cycle.is_empty()
                && emitted_code == Some("PIE-S2002")
        }
        S::TypeAliasCycle => {
            !issue.alias_cycle.is_empty()
                && issue.occurrences.len() == issue.alias_cycle.len()
                && plain
                && emitted_code == Some("PIE-S2003")
        }
        S::UnknownSourceShapeReference | S::IncompatibleSourceShapeKind => {
            issue.source_reference.is_some()
                && issue.type_reference.is_none()
                && issue.occurrences.is_empty()
                && issue.binding_issues.is_empty()
                && issue.cycle.is_none()
                && issue.alias_cycle.is_empty()
                && emitted_code == Some("PIE-S2303")
        }
        S::ModuleDiagnosticBlocked => {
            issue.local_name.is_some()
                && (!issue.binding_issues.is_empty() != !issue.occurrences.is_empty())
                && issue.type_reference.is_none()
                && issue.source_reference.is_none()
                && issue.cycle.is_none()
                && issue.alias_cycle.is_empty()
                && issue.diagnostic.is_none()
                && !issue.suppressing_diagnostics.is_empty()
        }
        S::ModuleGraphCycleBlocked => {
            issue.cycle.is_some()
                && issue.binding_issues.is_empty()
                && issue.type_reference.is_none()
                && issue.source_reference.is_none()
                && issue.occurrences.is_empty()
                && issue.alias_cycle.is_empty()
                && issue.diagnostic.is_none()
                && issue
                    .suppressing_diagnostics
                    .iter()
                    .map(|diagnostic| diagnostic.code.as_str())
                    .eq(["PIE-S2703"])
        }
    };
    check(
        valid,
        "Type/source issue evidence must prove its exact status.",
    )
}

/// py: `_project/module_resolution.py:1677`
pub fn _local_symbol(
    module_path: &pyvalue::PyStr,
    occurrence: &std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
) -> Result<std::sync::Arc<crate::_project::module_resolution::ProjectResolvedNominalSymbol>, PyError>
{
    let symbol = ProjectResolvedNominalSymbol {
        owning_module_path: module_path.to_owned(),
        local_name: occurrence.identity.declared_name.clone(),
        target_identity: occurrence.identity.clone(),
        target_occurrence: occurrence.clone(),
        local_occurrence: Some(occurrence.clone()),
        imported_binding: None,
    };
    symbol.__post_init__()?;
    Ok(Arc::new(symbol))
}

/// py: `_project/module_resolution.py:1691`
pub fn _resolved_kind(
    kind: crate::_project::model::ProjectSymbolKind,
) -> Result<crate::_project::model::ProjectResolvedTypeKind, PyError> {
    match kind {
        ProjectSymbolKind::TypeAlias => Ok(ProjectResolvedTypeKind::TypeAlias),
        ProjectSymbolKind::Enum => Ok(ProjectResolvedTypeKind::Enum),
        ProjectSymbolKind::Shape => Ok(ProjectResolvedTypeKind::Shape),
        _ => Err(value_error("Declaration kind is not a logical type.")),
    }
}

/// py: `_project/module_resolution.py:1701`
pub fn _canonical_from_direct(ast: &Ast, direct: &_DirectTypeResolution) -> Arc<_CanonicalType> {
    match (&direct.kind, &direct.symbol) {
        (ProjectResolvedTypeKind::Builtin, _) => Arc::new(_CanonicalType {
            kind: direct.kind,
            name: ast.get(direct.reference.type_expr).name.clone(),
            target_identity: None,
        }),
        (ProjectResolvedTypeKind::Enum | ProjectResolvedTypeKind::Shape, Some(symbol)) => {
            Arc::new(_CanonicalType {
                kind: direct.kind,
                name: symbol.target_identity.declared_name.clone(),
                target_identity: Some(symbol.target_identity.clone()),
            })
        }
        _ => _UNKNOWN_CANONICAL.clone(),
    }
}

/// py: `_project/module_resolution.py:1717`
pub fn _type_alias_base_span(
    ast: &Ast,
    occurrence: &std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
) -> Result<pietto_ast::ast_nodes::Span, PyError> {
    let definition =
        type_def(occurrence).ok_or_else(|| type_error("Alias occurrence requires a TypeDef."))?;
    Ok(ast.get(ast.get(definition).base).span.clone())
}

/// py: `_project/module_resolution.py:1724`
pub fn _diagnostic(
    code: &str,
    message: &str,
    location: &std::sync::Arc<pietto_diag::errors::SourceLocation>,
) -> std::sync::Arc<pietto_diag::errors::Diagnostic> {
    crate::_project::module_graph::_diagnostic(code, message, location)
}

/// py: `_project/module_resolution.py:1733`
pub fn _location(
    span: &pietto_ast::ast_nodes::Span,
    fallback_path: &pyvalue::PyStr,
) -> std::sync::Arc<pietto_diag::errors::SourceLocation> {
    crate::_project::module_graph::_location(span, fallback_path)
}

/// py: `_project/module_resolution.py:1743`
pub fn _ordered_related_locations(
    primary: &std::sync::Arc<pietto_diag::errors::SourceLocation>,
    locations: &[std::sync::Arc<pietto_diag::errors::SourceLocation>],
) -> Vec<std::sync::Arc<pietto_diag::errors::SourceLocation>> {
    // A dict by key: a later equal-keyed location replaces the value in place.
    let mut unique: IndexMap<(pyvalue::PyStr, i64, i64, i64, i64), Arc<SourceLocation>> =
        IndexMap::new();
    for location in locations.iter().filter(|location| *location != primary) {
        unique.insert(
            crate::_project::module_graph::_location_order(location),
            location.clone(),
        );
    }
    unique.sort_keys();
    unique.into_values().collect()
}

/// py: `_project/module_resolution.py:1758`
pub fn _issue_source_key(
    issue: &crate::_project::module_resolution::ProjectTypeSourceResolutionIssue,
) -> (i64, i64, i64, i64, usize, String) {
    let location = &issue.location;
    (
        location.line,
        location.column,
        location.end_line.unwrap_or(-1),
        location.end_column.unwrap_or(-1),
        // Diagnostics use declaration order, whereas Ord compares the status text.
        issue.status as usize,
        issue.local_name.clone().unwrap_or_default(),
    )
}

// py: `_project/module_resolution.py:1774` `_tuple_mapping` and 1780 `_require_tuple_items`:
// Rust's lookups already hold `Vec`s, and the `TypeError` is a Rust type; not ported.

#[cfg(test)]
mod tests {
    use super::_dependency_first_positions;

    /// Python's scan, the oracle of the order.
    fn scan(targets: &[Vec<usize>]) -> Option<Vec<usize>> {
        let mut emitted: Vec<usize> = Vec::new();
        while emitted.len() < targets.len() {
            let chosen = (0..targets.len()).find(|position| {
                !emitted.contains(position)
                    && targets[*position]
                        .iter()
                        .all(|target| emitted.contains(target))
            })?;
            emitted.push(chosen);
        }
        Some(emitted)
    }

    /// The heap emits what the scan emits, and refuses what the scan refuses: graphs with
    /// repeated edges, self edges and cycles included.
    #[test]
    fn the_heap_gives_the_order_of_the_scan() {
        let mut state = 7_u64;
        let mut next = |below: usize| {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            ((state >> 33) % below as u64) as usize
        };
        let (mut ordered, mut refused) = (0, 0);
        for _ in 0..4000 {
            let size = next(10);
            // A hidden order makes most graphs acyclic; one edge in eight ignores it.
            let mut rank: Vec<usize> = (0..size).collect();
            for position in (1..size).rev() {
                rank.swap(position, next(position + 1));
            }
            let targets: Vec<Vec<usize>> = (0..size)
                .map(|position| {
                    let mut wanted = Vec::new();
                    for _ in 0..next(4) {
                        let target = next(size);
                        if rank[target] < rank[position] || next(8) == 0 {
                            wanted.push(target);
                        }
                    }
                    wanted
                })
                .collect();
            let order = _dependency_first_positions(&targets);
            assert_eq!(order, scan(&targets), "{targets:?}");
            match order {
                Some(_) => ordered += 1,
                None => refused += 1,
            }
        }
        assert!(
            ordered > 1000 && refused > 300,
            "{ordered} ordered, {refused} refused"
        );
    }
}
