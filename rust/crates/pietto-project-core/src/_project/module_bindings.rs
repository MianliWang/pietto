//! Mirror of `pietto._project.module_bindings` (`src/pietto/_project/module_bindings.py`, 1186 lines; Pietto 191f0eed).

#![allow(clippy::upper_case_acronyms, clippy::enum_variant_names)] // Python names kept (RS-6)

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{Ast, Id, ImportItem, ImportStatement, ModuleStatement};
use pyvalue::{PyError, PyErrorKind};

use crate::_project::model::{
    ProjectNominalDeclarationIdentity, ProjectSymbolKind, ProjectSymbolNamespace,
};
use crate::_project::module_carrier::{
    ProjectCompilationMode, ProjectLogicalModule, ProjectModuleIdentity,
};
use crate::_project::module_catalog::{
    ProjectDeclarationOccurrence, ProjectModuleCatalogSet, occ_def_name, occ_def_raw,
    script_definitions,
};
use crate::_project::module_exports::{
    _build_project_module_export_surface_set, _eligible_export_kind, _is_eligible_namespace_kind,
    ProjectImportedBindingCandidateProof, ProjectImportedExportCandidate, ProjectModuleExportEntry,
    ProjectModuleExportSurface, ProjectModuleExportSurfaceSet,
};
use crate::_project::module_package_compilation::{ProjectPackageCompilation, TargetResolution};
use crate::_project::selected_input_index::ProjectSelectedInputIndex;

fn value_error(message: &str) -> PyError {
    PyError {
        kind: PyErrorKind::ValueError,
        message: message.to_owned(),
    }
}

/// Native only (PC3): the module path an import of `target` written in the module `importer`
/// requests, through the one resolution seam. Without a package compilation it is `target`
/// itself (schema 2, byte for byte). With one it is the resolved K or, for a target that does not
/// resolve, `/` + `target`: no module path is absolute, so it never equals a K and every lookup
/// refuses it before searching (`ProjectModuleIdentity` validation).
pub fn _import_target_path(
    compilation: Option<&ProjectPackageCompilation>,
    importer: &pyvalue::PyStr,
    target: &str,
) -> String {
    let Some(compilation) = compilation else {
        return target.to_owned();
    };
    // Every K is built from manifest text: a path that is not UTF-8 is no module of the tree.
    match importer
        .as_str()
        .map(|importer| compilation.resolve(importer, target))
    {
        Some(TargetResolution::Resolved(module)) => module
            .path
            .as_str()
            .expect("a K is built from manifest text")
            .to_owned(),
        _ => format!("/{target}"),
    }
}

/// py: `_project/module_bindings.py:41` (the same map as `module_exports`)
pub fn _import_kind(
    kind: pietto_ast::ast_nodes::ModuleDeclarationKind,
) -> (ProjectSymbolNamespace, ProjectSymbolKind) {
    _eligible_export_kind(kind)
}

/// py: `_project/module_bindings.py:81`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectModuleBindingIssueStatus {
    /// `UNRESOLVED_TARGET_MODULE`
    UnresolvedTargetModule,
    /// `UNKNOWN_EXPORTED_NAME`
    UnknownExportedName,
    /// `PRIVATE_OR_UNEXPORTED_DECLARATION`
    PrivateOrUnexportedDeclaration,
    /// `INCONSISTENT_TARGET_FACADE`
    InconsistentTargetFacade,
    /// `AMBIGUOUS_TARGET_FACADE`
    AmbiguousTargetFacade,
    /// `LOCAL_DECLARATION_COLLISION`
    LocalDeclarationCollision,
    /// `IMPORT_BINDING_COLLISION`
    ImportBindingCollision,
    /// `DUPLICATE_SOURCE_REQUEST`
    DuplicateSourceRequest,
}
impl ProjectModuleBindingIssueStatus {
    pub const ALL: &'static [Self] = &[
        Self::UnresolvedTargetModule,
        Self::UnknownExportedName,
        Self::PrivateOrUnexportedDeclaration,
        Self::InconsistentTargetFacade,
        Self::AmbiguousTargetFacade,
        Self::LocalDeclarationCollision,
        Self::ImportBindingCollision,
        Self::DuplicateSourceRequest,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::UnresolvedTargetModule => "unresolved_target_module",
            Self::UnknownExportedName => "unknown_exported_name",
            Self::PrivateOrUnexportedDeclaration => "private_or_unexported_declaration",
            Self::InconsistentTargetFacade => "inconsistent_target_facade",
            Self::AmbiguousTargetFacade => "ambiguous_target_facade",
            Self::LocalDeclarationCollision => "local_declaration_collision",
            Self::ImportBindingCollision => "import_binding_collision",
            Self::DuplicateSourceRequest => "duplicate_source_request",
        }
    }
}
impl PartialOrd for ProjectModuleBindingIssueStatus {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectModuleBindingIssueStatus {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/module_bindings.py:95`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectImportedBindingIdentity {
    pub owning_module_path: pyvalue::PyStr,
    pub namespace: ProjectSymbolNamespace,
    pub declaration_kind: ProjectSymbolKind,
    pub local_binding_name: String,
}
impl ProjectImportedBindingIdentity {
    /// py: line 103
    pub fn __post_init__(&self) -> Result<(), PyError> {
        ProjectModuleIdentity::new(&self.owning_module_path)?;
        if !_is_eligible_namespace_kind(self.namespace, self.declaration_kind) {
            return Err(value_error(
                "Imported binding identity requires an eligible kind.",
            ));
        }
        if self.local_binding_name.is_empty() {
            return Err(value_error(
                "Imported binding identity requires a non-empty local name.",
            ));
        }
        Ok(())
    }
}

/// py: `_project/module_bindings.py:123`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectModuleImportRequest {
    pub identity: Arc<ProjectImportedBindingIdentity>,
    /// The resolution of the statement's target ([`_import_target_path`]); messages print the
    /// authored target, the statement's.
    pub target_module_path: String,
    pub exported_name: String,
    pub module_statement_position: i64,
    pub item_position: i64,
    pub source_statement: Id<ImportStatement>,
    pub source_item: Id<ImportItem>,
}
impl ProjectModuleImportRequest {
    /// py: line 135; native: `compilation`, the package compilation the target resolves in (PC3).
    pub fn __post_init__(
        &self,
        ast: &Ast,
        compilation: Option<&ProjectPackageCompilation>,
    ) -> Result<(), PyError> {
        if self.exported_name.is_empty() {
            return Err(value_error(
                "Module import request requires an exported name.",
            ));
        }
        if self.module_statement_position < 0 {
            return Err(value_error(
                "Module import statement position must be a non-negative integer.",
            ));
        }
        if self.item_position < 0 {
            return Err(value_error(
                "Module import item position must be a non-negative integer.",
            ));
        }
        let (statement, item) = (ast.get(self.source_statement), ast.get(self.source_item));
        let (namespace, kind) = _import_kind(item.declaration_kind);
        let local = item.local_name.as_ref().unwrap_or(&item.exported_name);
        let resolved = _import_target_path(
            compilation,
            &self.identity.owning_module_path,
            &statement.target,
        );
        if resolved != self.target_module_path
            || statement.items.get(self.item_position as usize) != Some(&self.source_item)
            || namespace != self.identity.namespace
            || kind != self.identity.declaration_kind
            || item.exported_name != self.exported_name
            || *local != self.identity.local_binding_name
        {
            return Err(value_error(
                "Module import request must match its retained AST item.",
            ));
        }
        Ok(())
    }
}

/// py: `_project/module_bindings.py:179`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectResolvedImportedBinding {
    pub identity: Arc<ProjectImportedBindingIdentity>,
    pub target_module_path: pyvalue::PyStr,
    pub target_identity: Arc<ProjectNominalDeclarationIdentity>,
    pub request: Arc<ProjectModuleImportRequest>,
    pub resolved_entry: Arc<ProjectModuleExportEntry>,
}
impl ProjectResolvedImportedBinding {
    /// py: line 188
    pub fn __post_init__(&self) -> Result<(), PyError> {
        ProjectModuleIdentity::new(&self.target_module_path)?;
        let (e, i) = (&self.resolved_entry, &self.identity);
        if *i != self.request.identity
            || self.target_module_path != self.request.target_module_path.as_str()
            || e.owning_module_path != self.target_module_path
            || e.namespace != i.namespace
            || e.declaration_kind != i.declaration_kind
            || e.exposed_name != self.request.exported_name
            || e.target_identity != self.target_identity
            || self.target_identity.namespace != i.namespace
            || self.target_identity.declaration_kind != i.declaration_kind
        {
            return Err(value_error(
                "Resolved import must retain its exact identities.",
            ));
        }
        Ok(())
    }
}

/// py: `_project/module_bindings.py:217`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectModuleBindingIssue {
    pub status: ProjectModuleBindingIssueStatus,
    pub request: Arc<ProjectModuleImportRequest>,
    pub target_surfaces: Vec<Arc<ProjectModuleExportSurface>>,
    pub target_entries: Vec<Arc<ProjectModuleExportEntry>>,
    pub target_occurrences: Vec<Arc<ProjectDeclarationOccurrence>>,
    pub local_occurrences: Vec<Arc<ProjectDeclarationOccurrence>>,
    pub competing_requests: Vec<Arc<ProjectModuleImportRequest>>,
    pub prior_requests: Vec<Arc<ProjectModuleImportRequest>>,
}
impl ProjectModuleBindingIssue {
    fn new(
        status: ProjectModuleBindingIssueStatus,
        request: &Arc<ProjectModuleImportRequest>,
    ) -> Self {
        Self {
            status,
            request: request.clone(),
            target_surfaces: Vec::new(),
            target_entries: Vec::new(),
            target_occurrences: Vec::new(),
            local_occurrences: Vec::new(),
            competing_requests: Vec::new(),
            prior_requests: Vec::new(),
        }
    }
    /// py: line 229
    pub fn __post_init__(&self) -> Result<(), PyError> {
        use ProjectModuleBindingIssueStatus as S;
        let r = &self.request;
        let id = &r.identity;
        if self
            .target_surfaces
            .iter()
            .any(|s| s.module.path != r.target_module_path.as_str())
        {
            return Err(value_error(
                "Target surfaces must match the requested module.",
            ));
        }
        if self.target_entries.iter().any(|e| {
            e.owning_module_path != r.target_module_path.as_str()
                || e.exposed_name != r.exported_name
        }) {
            return Err(value_error(
                "Target entries must match the requested module and name.",
            ));
        }
        if self
            .target_occurrences
            .iter()
            .any(|o| o.identity.module_path != r.target_module_path.as_str())
        {
            return Err(value_error(
                "Target occurrences must match the requested module.",
            ));
        }
        if self.local_occurrences.iter().any(|o| {
            o.identity.module_path != id.owning_module_path
                || o.identity.declared_name != id.local_binding_name
        }) {
            return Err(value_error(
                "Local occurrences must match the importing binding.",
            ));
        }
        if self.competing_requests.iter().any(|c| {
            c.identity.owning_module_path != id.owning_module_path
                || c.identity.local_binding_name != id.local_binding_name
                || c == r
        }) {
            return Err(value_error(
                "Competing requests must prove one local-name collision.",
            ));
        }
        let position = (r.module_statement_position, r.item_position);
        if self.prior_requests.iter().any(|p| {
            _request_exact_key(p) != _request_exact_key(r)
                || (p.module_statement_position, p.item_position) >= position
        }) {
            return Err(value_error(
                "Prior requests must be earlier exact duplicates.",
            ));
        }
        let surface_entries: Vec<&Arc<ProjectModuleExportEntry>> = self
            .target_surfaces
            .iter()
            .flat_map(|s| s.entries.iter())
            .collect();
        if self
            .target_entries
            .iter()
            .any(|e| !surface_entries.contains(&e))
        {
            return Err(value_error(
                "Target entries must belong to the retained surfaces.",
            ));
        }
        let no_target = self.target_surfaces.is_empty()
            && self.target_entries.is_empty()
            && self.target_occurrences.is_empty();
        let rest = |local: bool, competing: bool, prior: bool| {
            self.local_occurrences.is_empty() != local
                && self.competing_requests.is_empty() != competing
                && self.prior_requests.is_empty() != prior
        };
        let none = rest(false, false, false);
        let surface = (self.target_surfaces.len() == 1).then(|| &self.target_surfaces[0]);
        let exact_kind = |ns: ProjectSymbolNamespace, kind: ProjectSymbolKind| {
            ns == id.namespace && kind == id.declaration_kind
        };
        let unexported = |s: &ProjectModuleExportSurface| {
            !s.entries.iter().any(|e| e.exposed_name == r.exported_name)
        };
        let valid = match self.status {
            S::UnresolvedTargetModule => no_target && none,
            S::UnknownExportedName => {
                surface.is_some_and(|s| unexported(s))
                    && self.target_entries.is_empty()
                    && self.target_occurrences.is_empty()
                    && none
            }
            S::PrivateOrUnexportedDeclaration => {
                surface.is_some_and(|s| unexported(s))
                    && self.target_entries.is_empty()
                    && !self.target_occurrences.is_empty()
                    && self.target_occurrences.iter().all(|o| {
                        o.identity.declared_name == r.exported_name
                            && exact_kind(o.identity.namespace, o.identity.declaration_kind)
                    })
                    && none
            }
            S::InconsistentTargetFacade => {
                let inconsistent = match surface {
                    Some(s) => {
                        let names: Vec<&Arc<ProjectModuleExportEntry>> = s
                            .entries
                            .iter()
                            .filter(|e| e.exposed_name == r.exported_name)
                            .collect();
                        let exact_entries = names
                            .iter()
                            .any(|e| exact_kind(e.namespace, e.declaration_kind));
                        let named = self
                            .target_occurrences
                            .iter()
                            .all(|o| o.identity.declared_name == r.exported_name);
                        let exact_occurrences = self
                            .target_occurrences
                            .iter()
                            .any(|o| exact_kind(o.identity.namespace, o.identity.declaration_kind));
                        self.target_entries.iter().eq(names.iter().copied())
                            && !exact_entries
                            && named
                            && (!names.is_empty()
                                || (!self.target_occurrences.is_empty() && !exact_occurrences))
                    }
                    None => self.target_surfaces.len() > 1 || !self.target_occurrences.is_empty(),
                };
                inconsistent && none
            }
            S::AmbiguousTargetFacade => {
                let exact_entries: Vec<&Arc<ProjectModuleExportEntry>> =
                    surface.map_or(Vec::new(), |s| {
                        s.entries
                            .iter()
                            .filter(|e| {
                                e.exposed_name == r.exported_name
                                    && exact_kind(e.namespace, e.declaration_kind)
                            })
                            .collect()
                    });
                exact_entries.len() > 1
                    && self.target_entries.iter().eq(exact_entries.iter().copied())
                    && self.target_occurrences.is_empty()
                    && none
            }
            S::LocalDeclarationCollision => no_target && rest(true, false, false),
            S::ImportBindingCollision => no_target && rest(false, true, false),
            S::DuplicateSourceRequest => no_target && rest(false, false, true),
        };
        if !valid {
            return Err(value_error(
                "Module binding issue evidence must prove its status.",
            ));
        }
        Ok(())
    }
    /// py: line 461
    pub fn asks_for(&self, namespace: ProjectSymbolNamespace) -> bool {
        let identity = &self.request.identity;
        if identity.namespace == namespace {
            return true;
        }
        let found: HashSet<ProjectSymbolNamespace> = self
            .target_entries
            .iter()
            .map(|e| e.namespace)
            .chain(self.target_occurrences.iter().map(|o| o.identity.namespace))
            .collect();
        !found.contains(&identity.namespace) && found.contains(&namespace)
    }
}

/// The import statements of a module's script, with their module-statement positions.
fn import_statements(
    ast: &Ast,
    module: &ProjectLogicalModule,
) -> Vec<(usize, Id<ImportStatement>)> {
    let parsed = module
        .parsed_input
        .as_ref()
        .expect("a binding module is parsed");
    ast.get(parsed.script)
        .module_statements
        .iter()
        .enumerate()
        .filter_map(|(position, statement)| match statement {
            ModuleStatement::ImportStatement(id) => Some((position, *id)),
            ModuleStatement::ExportStatement(_) => None,
        })
        .collect()
}

fn issue_rank(status: ProjectModuleBindingIssueStatus) -> usize {
    ProjectModuleBindingIssueStatus::ALL
        .iter()
        .position(|s| *s == status)
        .expect("a member")
}

/// py: `_project/module_bindings.py:487`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectModuleBindingEnvironment {
    pub module: Arc<ProjectLogicalModule>,
    pub requests: Vec<Arc<ProjectModuleImportRequest>>,
    pub bindings: Vec<Arc<ProjectResolvedImportedBinding>>,
    pub issues: Vec<Arc<ProjectModuleBindingIssue>>,
    pub _bindings_by_identity:
        IndexMap<Arc<ProjectImportedBindingIdentity>, Vec<Arc<ProjectResolvedImportedBinding>>>,
}
impl ProjectModuleBindingEnvironment {
    /// `ProjectModuleBindingEnvironment(...)`, validated, with its lookup map.
    pub fn new(
        ast: &Ast,
        compilation: Option<&ProjectPackageCompilation>,
        module: Arc<ProjectLogicalModule>,
        requests: Vec<Arc<ProjectModuleImportRequest>>,
        bindings: Vec<Arc<ProjectResolvedImportedBinding>>,
        issues: Vec<Arc<ProjectModuleBindingIssue>>,
    ) -> Result<Self, PyError> {
        let mut environment = Self {
            module,
            requests,
            bindings,
            issues,
            _bindings_by_identity: IndexMap::new(),
        };
        environment.__post_init__(ast, compilation)?;
        Ok(environment)
    }
    /// py: line 501; native: `compilation`, as the builder's.
    pub fn __post_init__(
        &mut self,
        ast: &Ast,
        compilation: Option<&ProjectPackageCompilation>,
    ) -> Result<(), PyError> {
        if self.module.compilation_mode != ProjectCompilationMode::ExplicitModules {
            return Err(value_error(
                "Module binding environment requires explicit mode.",
            ));
        }
        if self.module.parsed_input.is_none() {
            return Err(value_error(
                "Module binding environment requires a parsed module.",
            ));
        }
        if self.requests != _build_import_requests(ast, &self.module, compilation)? {
            return Err(value_error(
                "Module binding environment must retain every request.",
            ));
        }
        let position = |request: &Arc<ProjectModuleImportRequest>| {
            self.requests.iter().position(|r| r == request)
        };
        if self.bindings.iter().any(|b| {
            position(&b.request).is_none() || b.identity.owning_module_path != self.module.path
        }) {
            return Err(value_error(
                "Module bindings must belong to their environment.",
            ));
        }
        if self.issues.iter().any(|i| {
            position(&i.request).is_none()
                || i.request.identity.owning_module_path != self.module.path
        }) {
            return Err(value_error(
                "Module binding issues must belong to their environment.",
            ));
        }
        let binding_positions: Vec<usize> = self
            .bindings
            .iter()
            .filter_map(|b| position(&b.request))
            .collect();
        if binding_positions.windows(2).any(|w| w[0] >= w[1]) {
            return Err(value_error(
                "Module bindings must be unique and request ordered.",
            ));
        }
        let issue_keys: Vec<(usize, usize)> = self
            .issues
            .iter()
            .filter_map(|i| Some((position(&i.request)?, issue_rank(i.status))))
            .collect();
        if issue_keys.windows(2).any(|w| w[0] >= w[1]) {
            return Err(value_error(
                "Module binding issues must be unique and request ordered.",
            ));
        }
        let bound: Vec<usize> = binding_positions;
        let blocked: HashSet<usize> = self
            .issues
            .iter()
            .filter(|i| i.status != ProjectModuleBindingIssueStatus::DuplicateSourceRequest)
            .filter_map(|i| position(&i.request))
            .collect();
        if bound.iter().any(|p| blocked.contains(p)) {
            return Err(value_error(
                "A colliding or unresolved request cannot have a winner.",
            ));
        }
        if bound.len() + blocked.len() != self.requests.len() {
            return Err(value_error(
                "Every import request requires one resolution outcome.",
            ));
        }
        self._check_collision_evidence(ast, &bound)?;
        let mut by_identity: IndexMap<
            Arc<ProjectImportedBindingIdentity>,
            Vec<Arc<ProjectResolvedImportedBinding>>,
        > = IndexMap::new();
        for binding in &self.bindings {
            by_identity
                .entry(binding.identity.clone())
                .or_default()
                .push(binding.clone());
        }
        if by_identity.values().any(|items| items.len() != 1) {
            return Err(value_error(
                "Binding lookup buckets cannot select among candidates.",
            ));
        }
        self._bindings_by_identity = by_identity;
        Ok(())
    }
    /// py: lines 574-678: re-derive every request's local, import and duplicate collision
    /// evidence from the module's own definitions and requests (`bound`: the bindings' request
    /// positions).
    fn _check_collision_evidence(&self, ast: &Ast, bound: &[usize]) -> Result<(), PyError> {
        use ProjectModuleBindingIssueStatus as S;
        type Local = (i64, pietto_ast::ast_nodes::NodeId);
        let parsed = self.module.parsed_input.as_ref().expect("checked above");
        let mut local_definitions_by_name: HashMap<&str, Vec<Local>> = HashMap::new();
        for (position, definition) in script_definitions(ast, parsed).iter().enumerate() {
            if let Some(name) = occ_def_name(ast, definition) {
                (local_definitions_by_name.entry(name).or_default())
                    .push((position as i64, occ_def_raw(definition)));
            }
        }
        let mut prior_requests_by_exact_key: HashMap<
            RequestKey,
            Vec<Arc<ProjectModuleImportRequest>>,
        > = HashMap::new();
        let mut collision_positions: HashSet<usize> = HashSet::new();
        for (index, request) in self.requests.iter().enumerate() {
            let request_issues: Vec<&Arc<ProjectModuleBindingIssue>> = self
                .issues
                .iter()
                .filter(|i| i.request == *request)
                .collect();
            let of_status = |status: S| -> Vec<&Arc<ProjectModuleBindingIssue>> {
                (request_issues.iter())
                    .filter(|i| i.status == status)
                    .copied()
                    .collect()
            };
            let local_definitions: Vec<Local> = (local_definitions_by_name
                .get(request.identity.local_binding_name.as_str()))
            .into_iter()
            .flatten()
            .filter(|(_, definition)| _collides(ast, request, *definition))
            .copied()
            .collect();
            let local_issues = of_status(S::LocalDeclarationCollision);
            if local_definitions.is_empty() != local_issues.is_empty() {
                return Err(value_error(
                    "Local declaration collisions require exact evidence.",
                ));
            }
            if !local_definitions.is_empty() {
                collision_positions.insert(index);
                if local_issues.len() != 1
                    || local_issues[0].local_occurrences.len() != local_definitions.len()
                {
                    return Err(value_error(
                        "Local declaration collisions require complete evidence.",
                    ));
                }
                for (occurrence, (position, definition)) in
                    (local_issues[0].local_occurrences.iter()).zip(&local_definitions)
                {
                    if occurrence.module_position != self.module.position
                        || occurrence.declaration_position != *position
                        || occurrence.authored() != *definition
                    {
                        return Err(value_error(
                            "Local collision evidence must retain source definitions.",
                        ));
                    }
                }
            }
            let competing_requests: Vec<Arc<ProjectModuleImportRequest>> = (self.requests.iter())
                .filter(|item| {
                    item.identity.local_binding_name == request.identity.local_binding_name
                        && *item != request
                })
                .cloned()
                .collect();
            let competing_issues = of_status(S::ImportBindingCollision);
            if competing_requests.is_empty() != competing_issues.is_empty() {
                return Err(value_error(
                    "Import binding collisions require exact evidence.",
                ));
            }
            if !competing_requests.is_empty() {
                collision_positions.insert(index);
                if competing_issues.len() != 1
                    || competing_issues[0].competing_requests != competing_requests
                {
                    return Err(value_error(
                        "Import binding collisions require complete evidence.",
                    ));
                }
            }
            let prior_requests =
                (prior_requests_by_exact_key.entry(_request_exact_key(request))).or_default();
            let duplicate_issues = of_status(S::DuplicateSourceRequest);
            if prior_requests.is_empty() != duplicate_issues.is_empty() {
                return Err(value_error(
                    "Duplicate requests require exact prior evidence.",
                ));
            }
            if !prior_requests.is_empty()
                && (duplicate_issues.len() != 1
                    || duplicate_issues[0].prior_requests != *prior_requests)
            {
                return Err(value_error(
                    "Duplicate requests require complete prior evidence.",
                ));
            }
            prior_requests.push(request.clone());
        }
        if bound
            .iter()
            .any(|position| collision_positions.contains(position))
        {
            return Err(value_error(
                "A colliding local binding cannot have a winner.",
            ));
        }
        Ok(())
    }
    /// py: line 698
    pub fn import_statements(&self, ast: &Ast) -> Vec<Id<ImportStatement>> {
        import_statements(ast, &self.module)
            .into_iter()
            .map(|(_, id)| id)
            .collect()
    }
    /// py: line 708
    pub fn find_identity(
        &self,
        identity: &ProjectImportedBindingIdentity,
    ) -> Vec<Arc<ProjectResolvedImportedBinding>> {
        self._bindings_by_identity
            .iter()
            .find(|(key, _)| ***key == *identity)
            .map_or_else(Vec::new, |(_, items)| items.clone())
    }
}

/// py: `_project/module_bindings.py:720`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectModuleBindingEnvironmentSet {
    pub environments: Vec<Arc<ProjectModuleBindingEnvironment>>,
    pub imported_export_candidates: Vec<Arc<ProjectImportedExportCandidate>>,
    /// Native only (PC3): the package compilation every request's target resolved in; the
    /// diagnostics and hints spell targets through it.
    pub package_compilation: Option<Arc<ProjectPackageCompilation>>,
    // What a scan of `environments`, whose paths are unique, finds for each module path.
    _environments_by_path: BTreeMap<pyvalue::PyStr, Arc<ProjectModuleBindingEnvironment>>,
}
impl ProjectModuleBindingEnvironmentSet {
    /// py: line 733
    pub fn __post_init__(&self, ast: &Ast) -> Result<(), PyError> {
        let mut paths = HashSet::new();
        for (position, environment) in self.environments.iter().enumerate() {
            if environment.module.position != position as i64 {
                return Err(value_error(
                    "Project binding environments must retain selected-input order.",
                ));
            }
            if !paths.insert(&environment.module.path) {
                return Err(value_error(
                    "Project binding environment paths must be unique.",
                ));
            }
        }
        let expected: Vec<ProjectImportedExportCandidate> = self
            .environments
            .iter()
            .flat_map(|e| e.bindings.iter())
            .map(|b| _export_candidate(ast, b).map(|c| (*c).clone()))
            .collect::<Result<_, _>>()?;
        if !self
            .imported_export_candidates
            .iter()
            .map(|c| &**c)
            .eq(expected.iter())
        {
            return Err(value_error(
                "Project binding environments must retain exact Slice 6 candidates.",
            ));
        }
        Ok(())
    }
    /// py: line 768
    pub fn find_module_path(
        &self,
        module_path: &pyvalue::PyStr,
    ) -> Vec<Arc<ProjectModuleBindingEnvironment>> {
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

/// py: `_project/module_bindings.py:783`; native: `compilation`, the admitted package
/// compilation the targets resolve in (PC3; `None` resolves each target to itself).
pub fn _build_project_module_binding_environment_set(
    ast: &Ast,
    selected_input_index: &ProjectSelectedInputIndex,
    modules: &[Arc<ProjectLogicalModule>],
    catalogs: &ProjectModuleCatalogSet,
    compilation: Option<&Arc<ProjectPackageCompilation>>,
) -> Result<Arc<ProjectModuleBindingEnvironmentSet>, PyError> {
    _validate_builder_inputs(selected_input_index, modules, catalogs)?;
    let facades = _build_project_module_export_surface_set(ast, catalogs, &[])?;
    let mut environments = _resolve_binding_environments(
        ast,
        selected_input_index,
        modules,
        catalogs,
        &facades,
        compilation,
    )?;
    loop {
        let facades = _build_project_module_export_surface_set(
            ast,
            catalogs,
            &environments.imported_export_candidates,
        )?;
        let backfilled = _resolve_binding_environments(
            ast,
            selected_input_index,
            modules,
            catalogs,
            &facades,
            compilation,
        )?;
        let (before, after) = (
            &environments.imported_export_candidates,
            &backfilled.imported_export_candidates,
        );
        if after == before {
            return Ok(backfilled);
        }
        let (before_set, after_set): (HashSet<_>, HashSet<_>) =
            (before.iter().collect(), after.iter().collect());
        if !(before_set.is_subset(&after_set) && before_set.len() < after_set.len()) {
            return Err(value_error(
                "Imported export candidates must grow to a fixpoint.",
            ));
        }
        environments = backfilled;
    }
}

/// py: `_project/module_bindings.py:825`; native: `compilation`, as the builder's.
pub fn _resolve_binding_environments(
    ast: &Ast,
    selected_input_index: &ProjectSelectedInputIndex,
    modules: &[Arc<ProjectLogicalModule>],
    catalogs: &ProjectModuleCatalogSet,
    facades: &ProjectModuleExportSurfaceSet,
    compilation: Option<&Arc<ProjectPackageCompilation>>,
) -> Result<Arc<ProjectModuleBindingEnvironmentSet>, PyError> {
    use ProjectModuleBindingIssueStatus as S;
    let mut environments = Vec::new();
    for module in modules {
        let requests = _build_import_requests(ast, module, compilation.map(|c| &**c))?;
        let mut exact_prior: HashMap<RequestKey, Vec<Arc<ProjectModuleImportRequest>>> =
            HashMap::new();
        let mut by_local_name: HashMap<&str, Vec<Arc<ProjectModuleImportRequest>>> = HashMap::new();
        let mut resolution: Vec<Option<Arc<ProjectModuleExportEntry>>> = vec![None; requests.len()];
        let mut issues: Vec<Vec<ProjectModuleBindingIssue>> = vec![Vec::new(); requests.len()];

        let module_catalogs = catalogs.find_module_path(&module.path);
        if module_catalogs.len() != 1 {
            return Err(value_error(
                "Binding builder requires one exact owner catalog.",
            ));
        }
        let owner_catalog = &module_catalogs[0];

        for (index, request) in requests.iter().enumerate() {
            by_local_name
                .entry(request.identity.local_binding_name.as_str())
                .or_default()
                .push(request.clone());
            let prior = exact_prior.entry(_request_exact_key(request)).or_default();
            if !prior.is_empty() {
                let mut issue = ProjectModuleBindingIssue::new(S::DuplicateSourceRequest, request);
                issue.prior_requests = prior.clone();
                issues[index].push(issue);
            }
            prior.push(request.clone());

            // An unresolved target (`/` + T) is no module identity: `find_path` refuses it
            // before any search.
            if selected_input_index
                .find_path(&pyvalue::PyStr::from(&request.target_module_path))
                .is_none()
            {
                issues[index].push(ProjectModuleBindingIssue::new(
                    S::UnresolvedTargetModule,
                    request,
                ));
                continue;
            }
            let target_surfaces =
                facades.find_module_path(&pyvalue::PyStr::from(&request.target_module_path));
            let target_catalogs =
                catalogs.find_module_path(&pyvalue::PyStr::from(&request.target_module_path));
            if target_surfaces.len() != 1 || target_catalogs.len() != 1 {
                let mut issue =
                    ProjectModuleBindingIssue::new(S::InconsistentTargetFacade, request);
                issue.target_occurrences = target_catalogs
                    .iter()
                    .flat_map(|c| c.occurrences.iter().cloned())
                    .collect();
                issue.target_surfaces = target_surfaces;
                issues[index].push(issue);
                continue;
            }
            let (surface, catalog) = (&target_surfaces[0], &target_catalogs[0]);
            let id = &request.identity;
            let name_entries: Vec<_> = surface
                .entries
                .iter()
                .filter(|e| e.exposed_name == request.exported_name)
                .cloned()
                .collect();
            let exact_entries: Vec<_> = name_entries
                .iter()
                .filter(|e| {
                    e.namespace == id.namespace && e.declaration_kind == id.declaration_kind
                })
                .cloned()
                .collect();
            let name_occurrences: Vec<_> = catalog
                .occurrences
                .iter()
                .filter(|o| o.identity.declared_name == request.exported_name)
                .cloned()
                .collect();
            let exact_occurrences: Vec<_> = name_occurrences
                .iter()
                .filter(|o| {
                    o.identity.namespace == id.namespace
                        && o.identity.declaration_kind == id.declaration_kind
                })
                .cloned()
                .collect();
            let issue = |status| {
                let mut issue = ProjectModuleBindingIssue::new(status, request);
                issue.target_surfaces = target_surfaces.clone();
                issue
            };
            if exact_entries.len() > 1 {
                let mut issue = issue(S::AmbiguousTargetFacade);
                issue.target_entries = exact_entries;
                issues[index].push(issue);
            } else if exact_entries.len() == 1 {
                resolution[index] = Some(exact_entries[0].clone());
            } else if !name_entries.is_empty()
                || (!name_occurrences.is_empty() && exact_occurrences.is_empty())
            {
                let mut issue = issue(S::InconsistentTargetFacade);
                issue.target_entries = name_entries;
                issue.target_occurrences = name_occurrences;
                issues[index].push(issue);
            } else if !exact_occurrences.is_empty() {
                let mut issue = issue(S::PrivateOrUnexportedDeclaration);
                issue.target_occurrences = exact_occurrences;
                issues[index].push(issue);
            } else {
                issues[index].push(issue(S::UnknownExportedName));
            }
        }

        let mut bindings = Vec::new();
        for (index, request) in requests.iter().enumerate() {
            let local: Vec<_> = owner_catalog
                .occurrences
                .iter()
                .filter(|o| {
                    o.identity.declared_name == request.identity.local_binding_name
                        && _collides(ast, request, o.authored())
                })
                .cloned()
                .collect();
            if !local.is_empty() {
                let mut issue =
                    ProjectModuleBindingIssue::new(S::LocalDeclarationCollision, request);
                issue.local_occurrences = local;
                issues[index].push(issue);
            }
            let competing: Vec<_> = by_local_name[request.identity.local_binding_name.as_str()]
                .iter()
                .filter(|item| *item != request)
                .cloned()
                .collect();
            if !competing.is_empty() {
                let mut issue = ProjectModuleBindingIssue::new(S::ImportBindingCollision, request);
                issue.competing_requests = competing;
                issues[index].push(issue);
            }
            let blocking = issues[index]
                .iter()
                .any(|i| i.status != S::DuplicateSourceRequest);
            if let (Some(entry), false) = (&resolution[index], blocking) {
                let binding = ProjectResolvedImportedBinding {
                    identity: request.identity.clone(),
                    target_module_path: pyvalue::PyStr::from(&request.target_module_path),
                    target_identity: entry.target_identity.clone(),
                    request: request.clone(),
                    resolved_entry: entry.clone(),
                };
                binding.__post_init__()?;
                bindings.push(Arc::new(binding));
            }
        }
        let mut ordered = Vec::new();
        for mut request_issues in issues {
            request_issues.sort_by_key(|issue| issue_rank(issue.status));
            for issue in request_issues {
                issue.__post_init__()?;
                ordered.push(Arc::new(issue));
            }
        }
        let environment = ProjectModuleBindingEnvironment::new(
            ast,
            compilation.map(|c| &**c),
            module.clone(),
            requests,
            bindings,
            ordered,
        )?;
        environments.push(Arc::new(environment));
    }
    let candidates = environments
        .iter()
        .flat_map(|e| e.bindings.iter())
        .map(|binding| _export_candidate(ast, binding))
        .collect::<Result<Vec<_>, _>>()?;
    let set = ProjectModuleBindingEnvironmentSet {
        _environments_by_path: environments
            .iter()
            .map(|e| (e.module.path.clone(), e.clone()))
            .collect(),
        environments,
        imported_export_candidates: candidates,
        package_compilation: compilation.cloned(),
    };
    set.__post_init__(ast)?;
    Ok(Arc::new(set))
}

/// py: `_project/module_bindings.py:1049`; native: `compilation`, the package compilation the
/// targets resolve in (PC3): each request's `target_module_path` is [`_import_target_path`].
pub fn _build_import_requests(
    ast: &Ast,
    module: &ProjectLogicalModule,
    compilation: Option<&ProjectPackageCompilation>,
) -> Result<Vec<Arc<ProjectModuleImportRequest>>, PyError> {
    if module.compilation_mode != ProjectCompilationMode::ExplicitModules {
        return Err(value_error(
            "Module import request builder rejects legacy modules.",
        ));
    }
    if module.parsed_input.is_none() {
        return Err(value_error(
            "Module import request builder requires a parsed module.",
        ));
    }
    let mut requests = Vec::new();
    for (statement_position, statement) in import_statements(ast, module) {
        let s = ast.get(statement);
        for (item_position, source_item) in s.items.iter().enumerate() {
            let item = ast.get(*source_item);
            let (namespace, declaration_kind) = _import_kind(item.declaration_kind);
            let identity = ProjectImportedBindingIdentity {
                owning_module_path: module.path.clone(),
                namespace,
                declaration_kind,
                local_binding_name: item
                    .local_name
                    .clone()
                    .unwrap_or_else(|| item.exported_name.clone()),
            };
            identity.__post_init__()?;
            let request = ProjectModuleImportRequest {
                identity: Arc::new(identity),
                target_module_path: _import_target_path(compilation, &module.path, &s.target),
                exported_name: item.exported_name.clone(),
                module_statement_position: statement_position as i64,
                item_position: item_position as i64,
                source_statement: statement,
                source_item: *source_item,
            };
            request.__post_init__(ast, compilation)?;
            requests.push(Arc::new(request));
        }
    }
    Ok(requests)
}

/// py: `_project/module_bindings.py:1091`
pub fn _export_candidate(
    ast: &Ast,
    binding: &ProjectResolvedImportedBinding,
) -> Result<Arc<ProjectImportedExportCandidate>, PyError> {
    let item = ast.get(binding.request.source_item);
    let source_span = item
        .local_name_span
        .clone()
        .unwrap_or_else(|| item.exported_name_span.clone());
    let candidate = ProjectImportedExportCandidate {
        owning_module_path: binding.identity.owning_module_path.clone(),
        namespace: binding.identity.namespace,
        declaration_kind: binding.identity.declaration_kind,
        local_binding_name: binding.identity.local_binding_name.clone(),
        target_identity: binding.target_identity.clone(),
        proof: ProjectImportedBindingCandidateProof::ExplicitNamedImport,
        module_statement_position: binding.request.module_statement_position,
        item_position: binding.request.item_position,
        source_span,
    };
    candidate.__post_init__()?;
    Ok(Arc::new(candidate))
}

/// py: `_project/module_bindings.py:1112`
pub fn _validate_builder_inputs(
    selected_input_index: &ProjectSelectedInputIndex,
    modules: &[Arc<ProjectLogicalModule>],
    catalogs: &ProjectModuleCatalogSet,
) -> Result<(), PyError> {
    if modules.len() != catalogs.catalogs.len()
        || modules.len() != selected_input_index.entries.len()
    {
        return Err(value_error(
            "Module binding builder inputs must cover the same modules.",
        ));
    }
    for (position, ((module, catalog), entry)) in modules
        .iter()
        .zip(&catalogs.catalogs)
        .zip(&selected_input_index.entries)
        .enumerate()
    {
        if module.compilation_mode != ProjectCompilationMode::ExplicitModules
            || module.position != position as i64
            || module.parsed_input.is_none()
            || !Arc::ptr_eq(&catalog.module, module)
            || entry.position != position as i64
            || entry.identity.path != module.path
        {
            return Err(value_error(
                "Module binding builder inputs must retain selected-input order.",
            ));
        }
    }
    Ok(())
}

/// py: `_project/module_bindings.py:1150`: whether a local definition named as `request`
/// binds collides with it: a module's own def, relationship or constant meets only an
/// import of one of these kinds.
pub fn _collides(
    ast: &Ast,
    request: &ProjectModuleImportRequest,
    definition: pietto_ast::ast_nodes::NodeId,
) -> bool {
    use pietto_ast::ast_nodes::NodeKind;
    if ast.kind(definition) == NodeKind::ModelDef {
        // A model stands beside its relation, which its module may import.
        return request.identity.declaration_kind == ProjectSymbolKind::Model;
    }
    !matches!(
        ast.kind(definition),
        NodeKind::FunctionDef | NodeKind::RelationshipTemplate | NodeKind::ConstantDef
    ) || matches!(
        request.identity.declaration_kind,
        ProjectSymbolKind::Def | ProjectSymbolKind::Relationship | ProjectSymbolKind::Constant
    )
}

/// `_request_exact_key`'s tuple.
pub type RequestKey = (
    pyvalue::PyStr,
    String,
    ProjectSymbolNamespace,
    ProjectSymbolKind,
    String,
    String,
);

/// py: `_project/module_bindings.py:1165`
pub fn _request_exact_key(request: &ProjectModuleImportRequest) -> RequestKey {
    (
        request.identity.owning_module_path.clone(),
        request.target_module_path.clone(),
        request.identity.namespace,
        request.identity.declaration_kind,
        request.exported_name.clone(),
        request.identity.local_binding_name.clone(),
    )
}
