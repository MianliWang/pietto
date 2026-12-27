//! Mirror of `pietto._project.module_exports` (`src/pietto/_project/module_exports.py`, 774 lines; Pietto 191f0eed).
#![allow(clippy::upper_case_acronyms, clippy::enum_variant_names)] // Python names kept (RS-6)

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use pietto_ast::ast_nodes::{
    Ast, ExportItem, ExportStatement, Id, ModuleDeclarationKind, ModuleStatement, Span,
};
use pyvalue::{PyError, PyErrorKind};

use crate::_project::model::{
    ProjectNominalDeclarationIdentity, ProjectSymbolKind, ProjectSymbolNamespace,
};
use crate::_project::module_carrier::{
    ProjectCompilationMode, ProjectLogicalModule, ProjectModuleIdentity,
};
use crate::_project::module_catalog::{ProjectDeclarationOccurrence, ProjectModuleCatalogSet};
use crate::py::ProjectDeclarationOccurrenceOrProjectImportedExportCandidate as ResolvedFrom;

fn value_error(message: &str) -> PyError {
    PyError {
        kind: PyErrorKind::ValueError,
        message: message.to_owned(),
    }
}

/// py: `_project/module_exports.py:29`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectModuleExportEntryOrigin {
    /// `LOCAL_DECLARATION`
    LocalDeclaration,
    /// `EXPLICIT_REEXPORT`
    ExplicitReexport,
}
impl ProjectModuleExportEntryOrigin {
    pub const ALL: &'static [Self] = &[Self::LocalDeclaration, Self::ExplicitReexport];
    pub fn value(self) -> &'static str {
        match self {
            Self::LocalDeclaration => "local_declaration",
            Self::ExplicitReexport => "explicit_reexport",
        }
    }
}
impl PartialOrd for ProjectModuleExportEntryOrigin {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectModuleExportEntryOrigin {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/module_exports.py:36`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectImportedBindingCandidateProof {
    /// `EXPLICIT_NAMED_IMPORT`
    ExplicitNamedImport,
}
impl ProjectImportedBindingCandidateProof {
    pub const ALL: &'static [Self] = &[Self::ExplicitNamedImport];
    pub fn value(self) -> &'static str {
        match self {
            Self::ExplicitNamedImport => "explicit_named_import",
        }
    }
}
impl PartialOrd for ProjectImportedBindingCandidateProof {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectImportedBindingCandidateProof {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/module_exports.py:42`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectModuleExportIssueStatus {
    /// `UNRESOLVED_EXPORT_BINDING`
    UnresolvedExportBinding,
    /// `AMBIGUOUS_LOCAL_DECLARATION`
    AmbiguousLocalDeclaration,
    /// `AMBIGUOUS_CANDIDATE_SET`
    AmbiguousCandidateSet,
    /// `INELIGIBLE_OR_INCONSISTENT_CANDIDATE`
    IneligibleOrInconsistentCandidate,
    /// `DUPLICATE_SOURCE_REQUEST`
    DuplicateSourceRequest,
}
impl ProjectModuleExportIssueStatus {
    pub const ALL: &'static [Self] = &[
        Self::UnresolvedExportBinding,
        Self::AmbiguousLocalDeclaration,
        Self::AmbiguousCandidateSet,
        Self::IneligibleOrInconsistentCandidate,
        Self::DuplicateSourceRequest,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::UnresolvedExportBinding => "unresolved_export_binding",
            Self::AmbiguousLocalDeclaration => "ambiguous_local_declaration",
            Self::AmbiguousCandidateSet => "ambiguous_candidate_set",
            Self::IneligibleOrInconsistentCandidate => "ineligible_or_inconsistent_candidate",
            Self::DuplicateSourceRequest => "duplicate_source_request",
        }
    }
}
impl PartialOrd for ProjectModuleExportIssueStatus {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectModuleExportIssueStatus {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/module_exports.py:52`
pub fn _eligible_export_kind(
    kind: ModuleDeclarationKind,
) -> (ProjectSymbolNamespace, ProjectSymbolKind) {
    use ModuleDeclarationKind as M;
    use ProjectSymbolKind as K;
    use ProjectSymbolNamespace as N;
    match kind {
        M::Type => (N::Type, K::TypeAlias),
        M::Enum => (N::Type, K::Enum),
        M::Shape => (N::Type, K::Shape),
        M::Source => (N::Relation, K::Source),
        M::Table => (N::Relation, K::Table),
        M::Query => (N::Relation, K::Query),
        // A def or relationship is bound only before its calls are inlined or
        // bound, in a view of the modules that later readers never see.
        M::Def => (N::Callable, K::Def),
        M::Relationship => (N::Callable, K::Relationship),
        // As a def: each read of it is its literal before a later reader sees it.
        M::Constant => (N::Callable, K::Constant),
        M::Model => (N::Model, K::Model),
    }
}

/// py: `_project/module_exports.py:89` (`_ELIGIBLE_NAMESPACE_KIND_PAIRS`)
pub fn _is_eligible_namespace_kind(
    namespace: ProjectSymbolNamespace,
    kind: ProjectSymbolKind,
) -> bool {
    use ModuleDeclarationKind as M;
    [
        M::Type,
        M::Enum,
        M::Shape,
        M::Source,
        M::Table,
        M::Query,
        M::Def,
        M::Relationship,
        M::Constant,
        M::Model,
    ]
    .into_iter()
    .any(|m| _eligible_export_kind(m) == (namespace, kind))
}

/// py: `_project/module_exports.py:93`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectModuleExportRequest {
    pub owning_module_path: pyvalue::PyStr,
    pub namespace: ProjectSymbolNamespace,
    pub declaration_kind: ProjectSymbolKind,
    pub local_name: String,
    pub module_statement_position: i64,
    pub item_position: i64,
    pub source_item: Id<ExportItem>,
}
impl ProjectModuleExportRequest {
    /// py: line 105
    pub fn __post_init__(&self, ast: &Ast) -> Result<(), PyError> {
        ProjectModuleIdentity::new(&self.owning_module_path)?;
        if self.local_name.is_empty() {
            return Err(value_error(
                "Module export request requires a non-empty local name.",
            ));
        }
        if self.module_statement_position < 0 {
            return Err(value_error(
                "Module export statement position must be a non-negative integer.",
            ));
        }
        if self.item_position < 0 {
            return Err(value_error(
                "Module export item position must be a non-negative integer.",
            ));
        }
        let item = ast.get(self.source_item);
        if _eligible_export_kind(item.declaration_kind) != (self.namespace, self.declaration_kind)
            || item.local_name != self.local_name
        {
            return Err(value_error(
                "Module export request must match its retained export item.",
            ));
        }
        Ok(())
    }
}

/// py: `_project/module_exports.py:138`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectImportedExportCandidate {
    pub owning_module_path: pyvalue::PyStr,
    pub namespace: ProjectSymbolNamespace,
    pub declaration_kind: ProjectSymbolKind,
    pub local_binding_name: String,
    pub target_identity: Arc<ProjectNominalDeclarationIdentity>,
    pub proof: ProjectImportedBindingCandidateProof,
    pub module_statement_position: i64,
    pub item_position: i64,
    pub source_span: Span,
}
impl ProjectImportedExportCandidate {
    /// py: line 151
    pub fn __post_init__(&self) -> Result<(), PyError> {
        ProjectModuleIdentity::new(&self.owning_module_path)?;
        if !_is_eligible_namespace_kind(self.namespace, self.declaration_kind) {
            return Err(value_error(
                "Imported export candidate requires an eligible kind.",
            ));
        }
        if self.local_binding_name.is_empty() {
            return Err(value_error(
                "Imported export candidate requires a non-empty local binding name.",
            ));
        }
        if self.module_statement_position < 0 {
            return Err(value_error(
                "Imported binding statement position must be non-negative.",
            ));
        }
        if self.item_position < 0 {
            return Err(value_error(
                "Imported binding item position must be non-negative.",
            ));
        }
        Ok(())
    }
    /// The candidate's exact kind matches its target's.
    fn exact(&self, namespace: ProjectSymbolNamespace, kind: ProjectSymbolKind) -> bool {
        self.namespace == namespace
            && self.declaration_kind == kind
            && self.target_identity.namespace == self.namespace
            && self.target_identity.declaration_kind == self.declaration_kind
    }
}

/// py: `_project/module_exports.py:188`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectModuleExportEntry {
    pub owning_module_path: pyvalue::PyStr,
    pub namespace: ProjectSymbolNamespace,
    pub declaration_kind: ProjectSymbolKind,
    pub exposed_name: String,
    pub origin: ProjectModuleExportEntryOrigin,
    pub target_identity: Arc<ProjectNominalDeclarationIdentity>,
    pub request: Arc<ProjectModuleExportRequest>,
    pub resolved_from: ResolvedFrom,
}
impl ProjectModuleExportEntry {
    /// py: line 200
    pub fn __post_init__(&self) -> Result<(), PyError> {
        ProjectModuleIdentity::new(&self.owning_module_path)?;
        if self.exposed_name.is_empty() {
            return Err(value_error("Module export entry requires an exposed name."));
        }
        let request = &self.request;
        if self.owning_module_path != request.owning_module_path
            || self.namespace != request.namespace
            || self.declaration_kind != request.declaration_kind
            || self.exposed_name != request.local_name
        {
            return Err(value_error(
                "Module export entry must match its source request.",
            ));
        }
        let type_error = |message: &str| PyError {
            kind: PyErrorKind::TypeError,
            message: message.to_owned(),
        };
        match (self.origin, &self.resolved_from) {
            (
                ProjectModuleExportEntryOrigin::LocalDeclaration,
                ResolvedFrom::ProjectDeclarationOccurrence(o),
            ) => {
                let expected = ProjectNominalDeclarationIdentity {
                    module_path: self.owning_module_path.clone(),
                    namespace: self.namespace,
                    declaration_kind: self.declaration_kind,
                    declared_name: request.local_name.clone(),
                };
                expected.__post_init__()?;
                if o.identity != self.target_identity || *self.target_identity != expected {
                    return Err(value_error(
                        "Local module export entry must retain its local identity.",
                    ));
                }
            }
            (ProjectModuleExportEntryOrigin::LocalDeclaration, _) => {
                return Err(type_error(
                    "Local module export entry requires a declaration occurrence.",
                ));
            }
            (_, ResolvedFrom::ProjectImportedExportCandidate(c)) => {
                if c.owning_module_path != self.owning_module_path
                    || c.namespace != self.namespace
                    || c.declaration_kind != self.declaration_kind
                    || c.local_binding_name != request.local_name
                    || c.target_identity != self.target_identity
                    || self.target_identity.namespace != self.namespace
                    || self.target_identity.declaration_kind != self.declaration_kind
                {
                    return Err(value_error(
                        "Explicit re-export entry must retain its imported target.",
                    ));
                }
            }
            (_, _) => {
                return Err(type_error(
                    "Explicit re-export entry requires an imported candidate.",
                ));
            }
        }
        Ok(())
    }
}

/// py: `_project/module_exports.py:262`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectModuleExportIssue {
    pub status: ProjectModuleExportIssueStatus,
    pub request: Arc<ProjectModuleExportRequest>,
    pub local_occurrences: Vec<Arc<ProjectDeclarationOccurrence>>,
    pub imported_candidates: Vec<Arc<ProjectImportedExportCandidate>>,
    pub prior_requests: Vec<Arc<ProjectModuleExportRequest>>,
}
impl ProjectModuleExportIssue {
    /// py: line 272
    pub fn __post_init__(&self) -> Result<(), PyError> {
        let r = &self.request;
        let expected = ProjectNominalDeclarationIdentity {
            module_path: r.owning_module_path.clone(),
            namespace: r.namespace,
            declaration_kind: r.declaration_kind,
            declared_name: r.local_name.clone(),
        };
        expected.__post_init__()?;
        if self
            .local_occurrences
            .iter()
            .any(|o| *o.identity != expected)
        {
            return Err(value_error(
                "Module export issue local evidence must match its request.",
            ));
        }
        if self.imported_candidates.iter().any(|c| {
            c.owning_module_path != r.owning_module_path || c.local_binding_name != r.local_name
        }) {
            return Err(value_error(
                "Module export issue imported evidence must match its request owner and name.",
            ));
        }
        let position = (r.module_statement_position, r.item_position);
        if self.prior_requests.iter().any(|p| {
            p.owning_module_path != r.owning_module_path
                || p.namespace != r.namespace
                || p.declaration_kind != r.declaration_kind
                || p.local_name != r.local_name
                || (p.module_statement_position, p.item_position) >= position
        }) {
            return Err(value_error(
                "Duplicate export evidence must contain only earlier exact requests.",
            ));
        }
        let exact = self
            .imported_candidates
            .iter()
            .filter(|c| c.exact(r.namespace, r.declaration_kind))
            .count();
        let (local, imported, prior) = (
            self.local_occurrences.len(),
            self.imported_candidates.len(),
            !self.prior_requests.is_empty(),
        );
        use ProjectModuleExportIssueStatus as S;
        let valid = match self.status {
            S::UnresolvedExportBinding => local == 0 && imported == 0 && !prior,
            S::AmbiguousLocalDeclaration => local > 1 && !prior,
            S::AmbiguousCandidateSet => {
                local <= 1 && local + exact > 1 && exact == imported && !prior
            }
            S::IneligibleOrInconsistentCandidate => {
                imported > 0 && local <= 1 && exact < imported && !prior
            }
            S::DuplicateSourceRequest => prior && local == 0 && imported == 0,
        };
        if !valid {
            return Err(value_error(
                "Module export issue evidence must prove its exact status.",
            ));
        }
        Ok(())
    }
}

/// The export statements of a module's script, with their module-statement positions.
fn export_statements(
    ast: &Ast,
    module: &ProjectLogicalModule,
) -> Vec<(usize, Id<ExportStatement>)> {
    let parsed = module
        .parsed_input
        .as_ref()
        .expect("an export surface module is parsed");
    ast.get(parsed.script)
        .module_statements
        .iter()
        .enumerate()
        .filter_map(|(position, statement)| match statement {
            ModuleStatement::ExportStatement(id) => Some((position, *id)),
            ModuleStatement::ImportStatement(_) => None,
        })
        .collect()
}

fn source_requests(
    ast: &Ast,
    module: &ProjectLogicalModule,
) -> Result<Vec<Arc<ProjectModuleExportRequest>>, PyError> {
    let mut requests = Vec::new();
    for (statement_position, statement) in export_statements(ast, module) {
        for (item_position, source_item) in ast.get(statement).items.iter().enumerate() {
            let item = ast.get(*source_item);
            let (namespace, declaration_kind) = _eligible_export_kind(item.declaration_kind);
            let request = ProjectModuleExportRequest {
                owning_module_path: module.path.clone(),
                namespace,
                declaration_kind,
                local_name: item.local_name.clone(),
                module_statement_position: statement_position as i64,
                item_position: item_position as i64,
                source_item: *source_item,
            };
            request.__post_init__(ast)?;
            requests.push(Arc::new(request));
        }
    }
    Ok(requests)
}

/// The rank `ProjectModuleExportSurface.__post_init__` orders a request's issues by.
fn issue_rank(status: ProjectModuleExportIssueStatus) -> u8 {
    use ProjectModuleExportIssueStatus as S;
    match status {
        S::DuplicateSourceRequest => 0,
        S::AmbiguousLocalDeclaration => 1,
        S::IneligibleOrInconsistentCandidate => 2,
        S::AmbiguousCandidateSet => 3,
        S::UnresolvedExportBinding => 4,
    }
}

/// py: `_project/module_exports.py:377`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectModuleExportSurface {
    pub module: Arc<ProjectLogicalModule>,
    pub requests: Vec<Arc<ProjectModuleExportRequest>>,
    pub entries: Vec<Arc<ProjectModuleExportEntry>>,
    pub issues: Vec<Arc<ProjectModuleExportIssue>>,
}
impl ProjectModuleExportSurface {
    /// py: line 385
    pub fn __post_init__(&self, ast: &Ast) -> Result<(), PyError> {
        if self.module.compilation_mode != ProjectCompilationMode::ExplicitModules {
            return Err(value_error(
                "Module export surface requires explicit-module mode.",
            ));
        }
        if self.module.parsed_input.is_none() {
            return Err(value_error(
                "Module export surface requires a parsed module.",
            ));
        }
        if self.requests != source_requests(ast, &self.module)? {
            return Err(value_error(
                "Module export surface must retain every source-ordered request.",
            ));
        }
        let position = |request: &Arc<ProjectModuleExportRequest>| {
            self.requests.iter().position(|r| r == request)
        };
        if self
            .entries
            .iter()
            .any(|e| e.owning_module_path != self.module.path || position(&e.request).is_none())
        {
            return Err(value_error(
                "Module export surface entries must belong to its module.",
            ));
        }
        if self.issues.iter().any(|i| {
            i.request.owning_module_path != self.module.path || position(&i.request).is_none()
        }) {
            return Err(value_error(
                "Module export surface issues must belong to its module.",
            ));
        }
        let entry_positions: Vec<usize> = self
            .entries
            .iter()
            .filter_map(|e| position(&e.request))
            .collect();
        if entry_positions.windows(2).any(|w| w[0] >= w[1]) {
            return Err(value_error(
                "Module export surface entries must be unique and request ordered.",
            ));
        }
        let issue_keys: Vec<(usize, u8)> = self
            .issues
            .iter()
            .filter_map(|i| Some((position(&i.request)?, issue_rank(i.status))))
            .collect();
        if issue_keys.windows(2).any(|w| w[0] >= w[1]) {
            return Err(value_error(
                "Module export surface issues must be unique and request ordered.",
            ));
        }
        for request in &self.requests {
            let resolved = self.entries.iter().any(|e| e.request == *request) as usize;
            let resolutions = self
                .issues
                .iter()
                .filter(|i| {
                    i.request == *request
                        && i.status != ProjectModuleExportIssueStatus::DuplicateSourceRequest
                })
                .count();
            if resolved + resolutions != 1 {
                return Err(value_error(
                    "Each module export request requires one exact resolution outcome.",
                ));
            }
        }
        Ok(())
    }
    /// py: line 474
    pub fn export_statements(&self, ast: &Ast) -> Vec<Id<ExportStatement>> {
        export_statements(ast, &self.module)
            .into_iter()
            .map(|(_, id)| id)
            .collect()
    }
    /// py: line 484
    pub fn find_namespace_kind_name(
        &self,
        namespace: ProjectSymbolNamespace,
        declaration_kind: ProjectSymbolKind,
        exposed_name: &str,
    ) -> Vec<Arc<ProjectModuleExportEntry>> {
        self.entries
            .iter()
            .filter(|e| {
                e.namespace == namespace
                    && e.declaration_kind == declaration_kind
                    && e.exposed_name == exposed_name
            })
            .cloned()
            .collect()
    }
    /// py: line 506
    pub fn find_target_identity(
        &self,
        identity: &ProjectNominalDeclarationIdentity,
    ) -> Vec<Arc<ProjectModuleExportEntry>> {
        self.entries
            .iter()
            .filter(|e| *e.target_identity == *identity)
            .cloned()
            .collect()
    }
    /// py: line 519
    pub fn is_local_declaration_visible(
        &self,
        identity: &ProjectNominalDeclarationIdentity,
    ) -> bool {
        self.entries.iter().any(|e| {
            e.origin == ProjectModuleExportEntryOrigin::LocalDeclaration
                && *e.target_identity == *identity
        })
    }
}

/// py: `_project/module_exports.py:548`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectModuleExportSurfaceSet {
    pub surfaces: Vec<Arc<ProjectModuleExportSurface>>,
    // What a scan of `surfaces` finds for each module path, in its order.
    _surfaces_by_path: BTreeMap<pyvalue::PyStr, Vec<Arc<ProjectModuleExportSurface>>>,
}
impl ProjectModuleExportSurfaceSet {
    /// native: the set of `surfaces`, with the lookup of `find_module_path`.
    pub fn new(surfaces: Vec<Arc<ProjectModuleExportSurface>>) -> Self {
        let mut surfaces_by_path: BTreeMap<_, Vec<_>> = BTreeMap::new();
        for surface in &surfaces {
            surfaces_by_path
                .entry(surface.module.path.clone())
                .or_default()
                .push(surface.clone());
        }
        Self {
            surfaces,
            _surfaces_by_path: surfaces_by_path,
        }
    }
    /// py: line 553
    pub fn __post_init__(&self) -> Result<(), PyError> {
        let mut module_paths = std::collections::HashSet::new();
        for (position, surface) in self.surfaces.iter().enumerate() {
            if surface.module.position != position as i64 {
                return Err(value_error(
                    "Project export surfaces must retain selected-input order.",
                ));
            }
            if !module_paths.insert(&surface.module.path) {
                return Err(value_error("Project export surface paths must be unique."));
            }
        }
        Ok(())
    }
    /// py: line 570
    pub fn find_module_path(
        &self,
        module_path: &pyvalue::PyStr,
    ) -> Vec<Arc<ProjectModuleExportSurface>> {
        if ProjectModuleIdentity::new(module_path).is_err() {
            return Vec::new();
        }
        self._surfaces_by_path
            .get(module_path)
            .cloned()
            .unwrap_or_default()
    }
    /// py: line 584
    pub fn find_target_identity(
        &self,
        identity: &ProjectNominalDeclarationIdentity,
    ) -> Vec<Arc<ProjectModuleExportEntry>> {
        self.surfaces
            .iter()
            .flat_map(|s| s.entries.iter())
            .filter(|e| *e.target_identity == *identity)
            .cloned()
            .collect()
    }
}

/// py: `_project/module_exports.py:600`
pub fn _build_project_module_export_surface_set(
    ast: &Ast,
    catalogs: &ProjectModuleCatalogSet,
    imported_binding_candidates: &[Arc<ProjectImportedExportCandidate>],
) -> Result<Arc<ProjectModuleExportSurfaceSet>, PyError> {
    use ProjectModuleExportIssueStatus as S;
    let mut candidates_by_name: HashMap<(&pyvalue::PyStr, &str), Vec<_>> = HashMap::new();
    for candidate in imported_binding_candidates {
        candidates_by_name
            .entry((&candidate.owning_module_path, &candidate.local_binding_name))
            .or_default()
            .push(candidate);
    }
    let mut surfaces = Vec::new();
    for catalog in &catalogs.catalogs {
        let module = &catalog.module;
        let requests = source_requests(ast, module)?;
        let (mut entries, mut issues) = (Vec::new(), Vec::new());
        let mut prior_by_key: HashMap<
            (ProjectSymbolNamespace, ProjectSymbolKind, String),
            Vec<Arc<ProjectModuleExportRequest>>,
        > = HashMap::new();
        let mut issue = |status,
                         request: &Arc<ProjectModuleExportRequest>,
                         local: Vec<_>,
                         imported: Vec<_>,
                         prior: Vec<_>| {
            let issue = ProjectModuleExportIssue {
                status,
                request: request.clone(),
                local_occurrences: local,
                imported_candidates: imported,
                prior_requests: prior,
            };
            issue.__post_init__()?;
            issues.push(Arc::new(issue));
            Ok::<(), PyError>(())
        };
        for request in &requests {
            let (namespace, kind) = (request.namespace, request.declaration_kind);
            let prior = prior_by_key
                .entry((namespace, kind, request.local_name.clone()))
                .or_default();
            if !prior.is_empty() {
                issue(
                    S::DuplicateSourceRequest,
                    request,
                    Vec::new(),
                    Vec::new(),
                    prior.clone(),
                )?;
            }
            prior.push(request.clone());

            let identity = ProjectNominalDeclarationIdentity::new(
                &module.path,
                namespace,
                kind,
                &request.local_name,
            )?;
            let local_occurrences = catalogs.find_identity(&identity);
            // A module's own def, relationship or model meets only an import of that kind,
            // as its import bindings do (`_collides`).
            let same_owner_name: Vec<Arc<ProjectImportedExportCandidate>> = candidates_by_name
                .get(&(&module.path, request.local_name.as_str()))
                .into_iter()
                .flatten()
                .filter(|c| {
                    local_occurrences.is_empty()
                        || !matches!(
                            namespace,
                            ProjectSymbolNamespace::Callable | ProjectSymbolNamespace::Model
                        )
                        || c.namespace == namespace
                })
                .map(|c| Arc::clone(c))
                .collect();
            let exact: Vec<Arc<ProjectImportedExportCandidate>> = same_owner_name
                .iter()
                .filter(|c| c.exact(namespace, kind))
                .cloned()
                .collect();
            let inconsistent = same_owner_name.iter().any(|c| !exact.contains(c));

            if local_occurrences.len() > 1 {
                issue(
                    S::AmbiguousLocalDeclaration,
                    request,
                    local_occurrences,
                    same_owner_name,
                    Vec::new(),
                )?;
                continue;
            }
            if inconsistent {
                issue(
                    S::IneligibleOrInconsistentCandidate,
                    request,
                    local_occurrences,
                    same_owner_name,
                    Vec::new(),
                )?;
                continue;
            }
            let candidate_count = local_occurrences.len() + exact.len();
            if candidate_count == 0 {
                issue(
                    S::UnresolvedExportBinding,
                    request,
                    Vec::new(),
                    Vec::new(),
                    Vec::new(),
                )?;
                continue;
            }
            if candidate_count > 1 {
                issue(
                    S::AmbiguousCandidateSet,
                    request,
                    local_occurrences,
                    exact,
                    Vec::new(),
                )?;
                continue;
            }
            let (origin, target_identity, resolved_from) = match local_occurrences.first() {
                Some(occurrence) => (
                    ProjectModuleExportEntryOrigin::LocalDeclaration,
                    occurrence.identity.clone(),
                    ResolvedFrom::ProjectDeclarationOccurrence(occurrence.clone()),
                ),
                None => (
                    ProjectModuleExportEntryOrigin::ExplicitReexport,
                    exact[0].target_identity.clone(),
                    ResolvedFrom::ProjectImportedExportCandidate(exact[0].clone()),
                ),
            };
            let entry = ProjectModuleExportEntry {
                owning_module_path: module.path.clone(),
                namespace,
                declaration_kind: kind,
                exposed_name: request.local_name.clone(),
                origin,
                target_identity,
                request: request.clone(),
                resolved_from,
            };
            entry.__post_init__()?;
            entries.push(Arc::new(entry));
        }
        let surface = ProjectModuleExportSurface {
            module: module.clone(),
            requests,
            entries,
            issues,
        };
        surface.__post_init__(ast)?;
        surfaces.push(Arc::new(surface));
    }
    let set = ProjectModuleExportSurfaceSet::new(surfaces);
    set.__post_init__()?;
    Ok(Arc::new(set))
}
