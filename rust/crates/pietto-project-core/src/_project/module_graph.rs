//! Mirror of `pietto._project.module_graph` (`src/pietto/_project/module_graph.py`, 2438 lines; Pietto 191f0eed).
//!
//! `ValueError`s are `Err(PyError)` with Python's text; the `TypeError`s of the
//! `__post_init__` checks (and `_require_tuple_items`, py 2102) are Rust types. Functions
//! that read a span of an import or export item take the shared `ast` first.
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

use pyvalue::pycat;
use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{Ast, ModuleDeclarationKind, ModuleStatement, Span};
use pietto_diag::errors::{Diagnostic, Severity, SourceLocation};
use pyvalue::json::{self, DumpsOptions};
use pyvalue::{PyError, PyErrorKind, PyStr};

use crate::_project::model::{
    _classify_project_definition, ProjectParsedInput, ProjectSymbolKind, ProjectSymbolNamespace,
};
use crate::_project::module_bindings::{
    _import_target_path, ProjectModuleBindingEnvironment, ProjectModuleBindingEnvironmentSet,
    ProjectModuleBindingIssue, ProjectModuleBindingIssueStatus as BindingStatus,
    ProjectModuleImportRequest,
};
use crate::_project::module_carrier::{
    ProjectCompilationMode, ProjectLogicalModule, ProjectModuleIdentity,
};
use crate::_project::module_catalog::{
    RelationReadExpression, occ_def_name, occ_def_raw, relation_read_expressions,
    script_definitions,
};
use crate::_project::module_exports::{
    _eligible_export_kind, ProjectModuleExportIssue,
    ProjectModuleExportIssueStatus as ExportStatus, ProjectModuleExportSurface,
    ProjectModuleExportSurfaceSet,
};
use crate::_project::module_package_compilation::{
    ProjectPackageCompilation, TargetResolution, UnresolvedTarget,
};
use crate::py::DefinitionOrValuesRelationDefEtcab6652 as OccDef;
use crate::py::ProjectDeclarationOccurrenceOrProjectImportedExportCandidate as ResolvedFrom;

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

/// `keys == tuple(sorted(keys)) and len(set(keys)) == len(keys)`.
fn strictly_sorted<T: Ord>(keys: &[T]) -> bool {
    keys.windows(2).all(|pair| pair[0] < pair[1])
}

/// The span of an occurrence's definition (`occurrence.definition.span`).
fn definition_span(
    ast: &Ast,
    occurrence: &crate::_project::module_catalog::ProjectDeclarationOccurrence,
) -> Span {
    ast.node(occ_def_raw(&occurrence.definition))
        .span()
        .expect("a definition has a span")
        .clone()
}

fn target_span(ast: &Ast, request: &ProjectModuleImportRequest) -> Span {
    ast.get(request.source_statement).target_span.clone()
}

/// The target T as the import statement writes it, which every message prints (PC3); without a
/// package compilation it is the request's `target_module_path`.
fn authored_target<'a>(ast: &'a Ast, request: &ProjectModuleImportRequest) -> &'a str {
    &ast.get(request.source_statement).target
}

/// The module that holds the query of an `emit-sql --request`. No file holds it, so no message tells
/// its author to import a name there.
pub const REQUEST_MODULE: &str = "$request.pietto";

/// Native only (PC3): how the module `importer` writes the module `exporter` as an import
/// target, or `None` when it cannot import it; without a package compilation, the path itself.
fn spelled(
    compilation: Option<&ProjectPackageCompilation>,
    importer: Option<&PyStr>,
    exporter: &PyStr,
) -> Option<PyStr> {
    match compilation {
        None => Some(exporter.clone()),
        // Every K is built from manifest text: a path that is not UTF-8 is no module of the tree.
        Some(compilation) => compilation
            .spell(importer?.as_str()?, exporter.as_str()?)
            .map(PyStr::from),
    }
}

/// py: `_project/module_graph.py:48`
pub const _TARGET_CANDIDATE_LIMIT: i64 = 3;

/// py: `_project/module_graph.py:52`
#[derive(Debug, Clone)]
pub struct ProjectModuleGraphVertex {
    pub identity: std::sync::Arc<crate::_project::module_carrier::ProjectModuleIdentity>,
    pub position: i64,
    pub module: std::sync::Arc<crate::_project::module_carrier::ProjectLogicalModule>,
}
impl PartialEq for ProjectModuleGraphVertex {
    /// `module` takes no part in equality (`compare=False`).
    fn eq(&self, other: &Self) -> bool {
        self.identity == other.identity && self.position == other.position
    }
}
impl Eq for ProjectModuleGraphVertex {}
impl std::hash::Hash for ProjectModuleGraphVertex {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.identity.hash(state);
        self.position.hash(state);
    }
}
impl ProjectModuleGraphVertex {
    /// py: line 59
    pub fn __post_init__(&self) -> Result<(), PyError> {
        check(
            self.position >= 0,
            "Module graph vertex position must be non-negative.",
        )?;
        check(
            self.module.compilation_mode == ProjectCompilationMode::ExplicitModules
                && self.module.path == self.identity.path
                && self.module.position == self.position
                && self.module.parsed_input.is_some(),
            "Module graph vertex must match one parsed module.",
        )
    }
}

/// py: `_project/module_graph.py:78`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectModuleImportEvidenceEdge {
    pub origin: std::sync::Arc<crate::_project::module_graph::ProjectModuleGraphVertex>,
    pub target: std::sync::Arc<crate::_project::module_graph::ProjectModuleGraphVertex>,
    pub request: std::sync::Arc<crate::_project::module_bindings::ProjectModuleImportRequest>,
}
impl ProjectModuleImportEvidenceEdge {
    /// py: line 85
    pub fn __post_init__(&self) -> Result<(), PyError> {
        check(
            self.request.identity.owning_module_path == self.origin.identity.path
                && self.target.identity.path == self.request.target_module_path.as_str(),
            "Module evidence edge must retain exact endpoints.",
        )
    }
}

/// py: `_project/module_graph.py:103`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectModuleDependencyEdge {
    pub origin: std::sync::Arc<crate::_project::module_graph::ProjectModuleGraphVertex>,
    pub target: std::sync::Arc<crate::_project::module_graph::ProjectModuleGraphVertex>,
    pub evidence_edges:
        Vec<std::sync::Arc<crate::_project::module_graph::ProjectModuleImportEvidenceEdge>>,
}
impl ProjectModuleDependencyEdge {
    /// py: line 110
    pub fn __post_init__(&self) -> Result<(), PyError> {
        check(
            !self.evidence_edges.is_empty(),
            "Module dependency edge requires source evidence.",
        )?;
        check(
            self.evidence_edges
                .iter()
                .all(|item| item.origin == self.origin && item.target == self.target),
            "Module dependency evidence must match its endpoints.",
        )?;
        let keys: Vec<(i64, i64)> = self
            .evidence_edges
            .iter()
            .map(|item| _request_source_key(&item.request))
            .collect();
        check(
            strictly_sorted(&keys),
            "Module dependency evidence must be unique and ordered.",
        )
    }
}

/// py: `_project/module_graph.py:136`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectModuleStronglyConnectedComponent {
    pub members: Vec<std::sync::Arc<crate::_project::module_graph::ProjectModuleGraphVertex>>,
    pub internal_edges:
        Vec<std::sync::Arc<crate::_project::module_graph::ProjectModuleDependencyEdge>>,
}
impl ProjectModuleStronglyConnectedComponent {
    /// py: line 142
    pub fn __post_init__(&self) -> Result<(), PyError> {
        check(
            !self.members.is_empty(),
            "Module component requires at least one member.",
        )?;
        let positions: Vec<i64> = self.members.iter().map(|member| member.position).collect();
        check(
            strictly_sorted(&positions),
            "Module component members must be selected ordered.",
        )?;
        check(
            self.internal_edges.iter().all(|edge| {
                self.members.contains(&edge.origin) && self.members.contains(&edge.target)
            }),
            "Module component edges must be internal.",
        )?;
        let keys: Vec<(i64, i64)> = self
            .internal_edges
            .iter()
            .map(_dependency_edge_key)
            .collect();
        check(
            strictly_sorted(&keys),
            "Module component edges must be canonical ordered.",
        )
    }
    /// py: line 175
    pub fn is_cyclic(&self) -> bool {
        self.members.len() > 1
            || self
                .internal_edges
                .iter()
                .any(|edge| edge.origin == edge.target)
    }
}

/// py: `_project/module_graph.py:184`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectModuleCycleWitness {
    pub vertices: Vec<std::sync::Arc<crate::_project::module_graph::ProjectModuleGraphVertex>>,
    pub edges: Vec<std::sync::Arc<crate::_project::module_graph::ProjectModuleDependencyEdge>>,
}
impl ProjectModuleCycleWitness {
    /// py: line 190
    pub fn __post_init__(&self) -> Result<(), PyError> {
        let count = self.vertices.len();
        check(
            count != 0 && count == self.edges.len(),
            "Module cycle witness requires equal non-empty tuples.",
        )?;
        check(
            self.vertices.iter().collect::<HashSet<_>>().len() == count,
            "Module cycle witness vertices must be unique.",
        )?;
        check(
            self.edges.iter().enumerate().all(|(position, edge)| {
                edge.origin == self.vertices[position]
                    && edge.target == self.vertices[(position + 1) % count]
            }),
            "Module cycle witness edges must close exactly.",
        )
    }
}

/// py: `_project/module_graph.py:216`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectModuleCycle {
    pub component:
        std::sync::Arc<crate::_project::module_graph::ProjectModuleStronglyConnectedComponent>,
    pub witness: std::sync::Arc<crate::_project::module_graph::ProjectModuleCycleWitness>,
}
impl ProjectModuleCycle {
    /// py: line 222
    pub fn __post_init__(&self) -> Result<(), PyError> {
        check(
            self.component.is_cyclic()
                && self
                    .witness
                    .vertices
                    .iter()
                    .all(|vertex| self.component.members.contains(vertex)),
            "Module cycle witness must belong to a cyclic component.",
        )?;
        check(
            self.witness
                .edges
                .iter()
                .all(|edge| self.component.internal_edges.contains(edge)),
            "Module cycle witness edges must belong to its component.",
        )
    }
}

/// py: `_project/module_graph.py:239`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectModuleGraphIssueStatus {
    /// `UNRESOLVED_TARGET_MODULE`
    UnresolvedTargetModule,
    /// `DUPLICATE_OR_CONFLICTING_MODULE_IDENTITY`
    DuplicateOrConflictingModuleIdentity,
    /// `MODULE_IMPORT_CYCLE`
    ModuleImportCycle,
    /// `UNSUPPORTED_EXPLICIT_MODULE_REFERENCE`
    UnsupportedExplicitModuleReference,
}
impl ProjectModuleGraphIssueStatus {
    pub const ALL: &'static [Self] = &[
        Self::UnresolvedTargetModule,
        Self::DuplicateOrConflictingModuleIdentity,
        Self::ModuleImportCycle,
        Self::UnsupportedExplicitModuleReference,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::UnresolvedTargetModule => "unresolved_target_module",
            Self::DuplicateOrConflictingModuleIdentity => {
                "duplicate_or_conflicting_module_identity"
            }
            Self::ModuleImportCycle => "module_import_cycle",
            Self::UnsupportedExplicitModuleReference => "unsupported_explicit_module_reference",
        }
    }
}
impl PartialOrd for ProjectModuleGraphIssueStatus {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectModuleGraphIssueStatus {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/module_graph.py:251`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectModuleGraphIssue {
    pub status: crate::_project::module_graph::ProjectModuleGraphIssueStatus,
    pub owning_vertex: std::sync::Arc<crate::_project::module_graph::ProjectModuleGraphVertex>,
    pub requests: Vec<std::sync::Arc<crate::_project::module_bindings::ProjectModuleImportRequest>>,
    pub cycle: Option<std::sync::Arc<crate::_project::module_graph::ProjectModuleCycle>>,
    pub conflicting_vertices:
        Vec<std::sync::Arc<crate::_project::module_graph::ProjectModuleGraphVertex>>,
    pub binding_issues:
        Vec<std::sync::Arc<crate::_project::module_bindings::ProjectModuleBindingIssue>>,
}
impl ProjectModuleGraphIssue {
    /// py: line 261
    pub fn __post_init__(&self) -> Result<(), PyError> {
        use ProjectModuleGraphIssueStatus as S;
        let owner = &self.owning_vertex.identity.path;
        let only_requests = self.cycle.is_none() && self.conflicting_vertices.is_empty();
        let valid = match self.status {
            S::UnresolvedTargetModule => match self.requests.first() {
                None => false,
                Some(first) => {
                    only_requests
                        && !self.binding_issues.is_empty()
                        && self.requests.iter().all(|request| {
                            request.identity.owning_module_path == *owner
                                && request.target_module_path == first.target_module_path
                                && request.module_statement_position
                                    == first.module_statement_position
                        })
                        && self.binding_issues.iter().all(|issue| {
                            issue.status == BindingStatus::UnresolvedTargetModule
                                && self.requests.contains(&issue.request)
                        })
                }
            },
            S::DuplicateOrConflictingModuleIdentity => {
                self.requests.is_empty()
                    && self.cycle.is_none()
                    && self.conflicting_vertices.len() > 1
                    && self.binding_issues.is_empty()
                    && self
                        .conflicting_vertices
                        .iter()
                        .all(|vertex| vertex.identity == self.owning_vertex.identity)
            }
            S::ModuleImportCycle => {
                self.requests.is_empty()
                    && self
                        .cycle
                        .as_ref()
                        .is_some_and(|cycle| self.owning_vertex == cycle.component.members[0])
                    && self.conflicting_vertices.is_empty()
                    && self.binding_issues.is_empty()
            }
            S::UnsupportedExplicitModuleReference => {
                !self.requests.is_empty()
                    && only_requests
                    && self.binding_issues.is_empty()
                    && self
                        .requests
                        .iter()
                        .all(|request| request.identity.owning_module_path == *owner)
            }
        };
        check(valid, "Module graph issue evidence must prove its status.")
    }
}

/// py: `_project/module_graph.py:347`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct _ProjectModuleGraphCanonicalAuthority {
    pub binding_authority:
        std::sync::Arc<crate::_project::module_bindings::ProjectModuleBindingEnvironmentSet>,
    pub vertices: Vec<std::sync::Arc<crate::_project::module_graph::ProjectModuleGraphVertex>>,
    pub evidence_edges:
        Vec<std::sync::Arc<crate::_project::module_graph::ProjectModuleImportEvidenceEdge>>,
    pub edges: Vec<std::sync::Arc<crate::_project::module_graph::ProjectModuleDependencyEdge>>,
    pub components:
        Vec<std::sync::Arc<crate::_project::module_graph::ProjectModuleStronglyConnectedComponent>>,
    pub cycles: Vec<std::sync::Arc<crate::_project::module_graph::ProjectModuleCycle>>,
    pub issues: Vec<std::sync::Arc<crate::_project::module_graph::ProjectModuleGraphIssue>>,
}
impl _ProjectModuleGraphCanonicalAuthority {
    /// py: line 392 (`__post_init__`): derive every non-init graph product from the
    /// retained root only.
    pub fn new(
        binding_authority: &Arc<ProjectModuleBindingEnvironmentSet>,
    ) -> Result<Self, PyError> {
        let (vertices, evidence_edges, edges, components, cycles, issues) =
            _derive_binding_authority_graph(binding_authority)?;
        Ok(Self {
            binding_authority: binding_authority.clone(),
            vertices,
            evidence_edges,
            edges,
            components,
            cycles,
            issues,
        })
    }
}

/// py: `_project/module_graph.py:407`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectModuleGraph {
    pub binding_authority:
        std::sync::Arc<crate::_project::module_bindings::ProjectModuleBindingEnvironmentSet>,
    pub _canonical_authority:
        std::sync::Arc<crate::_project::module_graph::_ProjectModuleGraphCanonicalAuthority>,
    pub vertices: Vec<std::sync::Arc<crate::_project::module_graph::ProjectModuleGraphVertex>>,
    pub evidence_edges:
        Vec<std::sync::Arc<crate::_project::module_graph::ProjectModuleImportEvidenceEdge>>,
    pub edges: Vec<std::sync::Arc<crate::_project::module_graph::ProjectModuleDependencyEdge>>,
    pub components:
        Vec<std::sync::Arc<crate::_project::module_graph::ProjectModuleStronglyConnectedComponent>>,
    pub cycles: Vec<std::sync::Arc<crate::_project::module_graph::ProjectModuleCycle>>,
    pub issues: Vec<std::sync::Arc<crate::_project::module_graph::ProjectModuleGraphIssue>>,
    pub _vertices_by_path: indexmap::IndexMap<
        PyStr,
        std::sync::Arc<crate::_project::module_graph::ProjectModuleGraphVertex>,
    >,
    pub _outgoing_by_vertex: indexmap::IndexMap<
        std::sync::Arc<crate::_project::module_graph::ProjectModuleGraphVertex>,
        Vec<std::sync::Arc<crate::_project::module_graph::ProjectModuleDependencyEdge>>,
    >,
}
impl ProjectModuleGraph {
    /// py: line 437: validate coverage and canonical order, then fill the lookups.
    ///
    /// shortcut: the per-object identity checks (py 591-680) are left out: the exact
    /// canonical-authority check below refuses every graph they refuse that the one builder or
    /// a field rewrite can make; upgrade if a caller ever assembles a graph by hand.
    pub fn __post_init__(&mut self) -> Result<(), PyError> {
        check(
            Arc::ptr_eq(
                &self.binding_authority,
                &self._canonical_authority.binding_authority,
            ),
            "Module graph canonical authority must exactly match binding authority root.",
        )?;
        check(
            self.vertices
                .iter()
                .enumerate()
                .all(|(position, vertex)| vertex.position == position as i64),
            "Module graph vertices must retain selected order.",
        )?;
        check(
            self.vertices
                .iter()
                .map(|vertex| &vertex.identity)
                .collect::<HashSet<_>>()
                .len()
                == self.vertices.len(),
            "Module graph vertex identities must be unique.",
        )?;
        let environments = &self.binding_authority.environments;
        check(
            self.vertices.len() == environments.len()
                && self
                    .vertices
                    .iter()
                    .zip(environments)
                    .all(|(vertex, environment)| {
                        vertex.identity.path == environment.module.path
                            && Arc::ptr_eq(&vertex.module, &environment.module)
                    }),
            "Module graph vertices must exactly match binding authority.",
        )?;
        let evidence_keys: Vec<(i64, i64, i64)> =
            self.evidence_edges.iter().map(_evidence_edge_key).collect();
        check(
            strictly_sorted(&evidence_keys),
            "Module graph evidence must be source ordered.",
        )?;
        check(
            self.evidence_edges.iter().all(|edge| {
                self.vertices.contains(&edge.origin) && self.vertices.contains(&edge.target)
            }),
            "Module graph evidence endpoints must be vertices.",
        )?;
        let edge_keys: Vec<(i64, i64)> = self.edges.iter().map(_dependency_edge_key).collect();
        check(
            strictly_sorted(&edge_keys),
            "Module graph edges must be canonical ordered.",
        )?;
        check(
            self.edges.iter().all(|edge| {
                edge.evidence_edges
                    .iter()
                    .eq(self.evidence_edges.iter().filter(|evidence| {
                        evidence.origin == edge.origin && evidence.target == edge.target
                    }))
            }),
            "Module graph canonical edges require complete evidence.",
        )?;
        let members: Vec<&Arc<ProjectModuleGraphVertex>> = self
            .components
            .iter()
            .flat_map(|component| &component.members)
            .collect();
        check(
            members.len() == self.vertices.len()
                && members.iter().copied().collect::<HashSet<_>>()
                    == self.vertices.iter().collect::<HashSet<_>>(),
            "Module graph components must partition all vertices.",
        )?;
        check(
            self.components
                .iter()
                .map(|component| component.members[0].position)
                .is_sorted(),
            "Module graph components must be canonical ordered.",
        )?;
        check(
            self.cycles.iter().map(|cycle| &cycle.component).eq(self
                .components
                .iter()
                .filter(|component| component.is_cyclic())),
            "Module graph cycles must cover every cyclic component.",
        )?;
        check(
            self.issues.iter().map(_graph_issue_order).is_sorted(),
            "Module graph issues must be deterministic ordered.",
        )?;
        let (vertices, evidence_edges, edges, components, cycles, issues) =
            _derive_binding_authority_graph(&self.binding_authority)?;
        check(
            self.vertices == vertices,
            "Module graph vertices must exactly match binding authority.",
        )?;
        check(
            self.evidence_edges == evidence_edges
                && (self.evidence_edges.iter().zip(&evidence_edges))
                    .all(|(actual, expected)| Arc::ptr_eq(&actual.request, &expected.request)),
            "Module graph evidence must exactly match binding authority.",
        )?;
        check(
            self.edges == edges,
            "Module graph edges must exactly match binding authority evidence.",
        )?;
        check(
            self.components == components,
            "Module graph components must exactly match canonical graph edges.",
        )?;
        check(
            self.cycles == cycles,
            "Module graph cycles must exactly match canonical components.",
        )?;
        check(
            self.issues == issues,
            "Module graph issues must exactly match binding authority.",
        )?;
        let canonical = &self._canonical_authority;
        fn same<T>(actual: &[Arc<T>], retained: &[Arc<T>]) -> bool {
            actual.len() == retained.len()
                && actual
                    .iter()
                    .zip(retained)
                    .all(|(supplied, kept)| Arc::ptr_eq(supplied, kept))
        }
        check(
            same(&self.vertices, &canonical.vertices)
                && same(&self.evidence_edges, &canonical.evidence_edges)
                && same(&self.edges, &canonical.edges)
                && same(&self.components, &canonical.components)
                && same(&self.cycles, &canonical.cycles)
                && same(&self.issues, &canonical.issues),
            "Module graph values must retain exact canonical authority objects.",
        )?;
        self._vertices_by_path = self
            .vertices
            .iter()
            .map(|vertex| (vertex.identity.path.clone(), vertex.clone()))
            .collect();
        self._outgoing_by_vertex = self
            .vertices
            .iter()
            .map(|vertex| (vertex.clone(), Vec::new()))
            .collect();
        for edge in &self.edges {
            if let Some(outgoing) = self._outgoing_by_vertex.get_mut(&edge.origin) {
                outgoing.push(edge.clone());
            }
        }
        Ok(())
    }
    /// py: line 707
    pub fn find_path(
        &self,
        module_path: &pyvalue::PyStr,
    ) -> Vec<std::sync::Arc<crate::_project::module_graph::ProjectModuleGraphVertex>> {
        if ProjectModuleIdentity::new(module_path).is_err() {
            return Vec::new();
        }
        self._vertices_by_path
            .get(module_path)
            .cloned()
            .into_iter()
            .collect()
    }
    /// py: line 717
    pub fn outgoing(
        &self,
        vertex: &std::sync::Arc<crate::_project::module_graph::ProjectModuleGraphVertex>,
    ) -> Vec<std::sync::Arc<crate::_project::module_graph::ProjectModuleDependencyEdge>> {
        self._outgoing_by_vertex
            .get(vertex)
            .cloned()
            .unwrap_or_default()
    }
}

crate::project_str_enum! {
    /// py: `_project/module_graph.py:728`
    ProjectModuleDiagnosticOrigin {
        /// `GRAPH`
        Graph = "graph",
        /// `EXPORT`
        Export = "export",
        /// `BINDING`
        Binding = "binding",
    }
}

/// py: `_project/module_graph.py:737`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectModuleDiagnosticFact {
    pub origin: crate::_project::module_graph::ProjectModuleDiagnosticOrigin,
    pub diagnostic: std::sync::Arc<pietto_diag::errors::Diagnostic>,
    pub module_position: i64,
    pub module_statement_position: Option<i64>,
    pub item_position: Option<i64>,
    pub related_locations: Vec<std::sync::Arc<pietto_diag::errors::SourceLocation>>,
    pub graph_issues: Vec<std::sync::Arc<crate::_project::module_graph::ProjectModuleGraphIssue>>,
    pub export_issues:
        Vec<std::sync::Arc<crate::_project::module_exports::ProjectModuleExportIssue>>,
    pub binding_issues:
        Vec<std::sync::Arc<crate::_project::module_bindings::ProjectModuleBindingIssue>>,
}
impl ProjectModuleDiagnosticFact {
    /// py: line 750
    pub fn __post_init__(&self) -> Result<(), PyError> {
        check(
            self.module_position >= 0,
            "Module diagnostic position must be non-negative.",
        )?;
        check(
            [self.module_statement_position, self.item_position]
                .iter()
                .all(|value| value.is_none_or(|value| value >= 0)),
            "Module diagnostic source positions must be valid.",
        )?;
        let evidence = [
            !self.graph_issues.is_empty(),
            !self.export_issues.is_empty(),
            !self.binding_issues.is_empty(),
        ];
        check(
            evidence.iter().filter(|present| **present).count() == 1,
            "Module diagnostic fact requires one structured origin.",
        )?;
        let expected_origin = if evidence[0] {
            ProjectModuleDiagnosticOrigin::Graph
        } else if evidence[1] {
            ProjectModuleDiagnosticOrigin::Export
        } else {
            ProjectModuleDiagnosticOrigin::Binding
        };
        check(
            self.origin == expected_origin,
            "Module diagnostic origin must match its evidence.",
        )?;
        check(
            _DIAGNOSTIC_CODE_RANK.contains_key(&self.diagnostic.code),
            "Module diagnostic fact requires a Slice 8 code.",
        )?;
        check(
            self.diagnostic.severity == Severity::Error,
            "Module diagnostics are fail-closed errors.",
        )?;
        check(
            self.diagnostic.suggestion.is_none() || self.diagnostic.code == "PIE-S2705",
            "Only an unknown imported name carries a suggestion.",
        )?;
        check(
            self.related_locations == _ordered_locations(&self.related_locations),
            "Module diagnostic related locations must be ordered.",
        )
    }
}

fn checked_fact(
    fact: ProjectModuleDiagnosticFact,
) -> Result<Arc<ProjectModuleDiagnosticFact>, PyError> {
    fact.__post_init__()?;
    Ok(Arc::new(fact))
}

/// py: `_project/module_graph.py:812`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct _ProjectModuleDiagnosticCanonicalAuthority {
    pub graph: std::sync::Arc<crate::_project::module_graph::ProjectModuleGraph>,
    pub exports: std::sync::Arc<crate::_project::module_exports::ProjectModuleExportSurfaceSet>,
    pub binding_authority:
        std::sync::Arc<crate::_project::module_bindings::ProjectModuleBindingEnvironmentSet>,
    pub facts: Vec<std::sync::Arc<crate::_project::module_graph::ProjectModuleDiagnosticFact>>,
    pub diagnostics: Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>>,
}
impl _ProjectModuleDiagnosticCanonicalAuthority {
    /// py: line 839 (`__post_init__`): derive both products only from the retained roots.
    pub fn new(
        ast: &Ast,
        graph: &Arc<ProjectModuleGraph>,
        exports: &Arc<ProjectModuleExportSurfaceSet>,
        binding_authority: &Arc<ProjectModuleBindingEnvironmentSet>,
    ) -> Result<Self, PyError> {
        let (facts, diagnostics) =
            _derive_project_module_diagnostic_products(ast, graph, exports, binding_authority)?;
        Ok(Self {
            graph: graph.clone(),
            exports: exports.clone(),
            binding_authority: binding_authority.clone(),
            facts,
            diagnostics,
        })
    }
}

/// py: `_project/module_graph.py:852`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectModuleDiagnosticSet {
    pub _canonical_authority:
        std::sync::Arc<crate::_project::module_graph::_ProjectModuleDiagnosticCanonicalAuthority>,
    pub facts: Vec<std::sync::Arc<crate::_project::module_graph::ProjectModuleDiagnosticFact>>,
    pub diagnostics: Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>>,
}
impl ProjectModuleDiagnosticSet {
    /// py: line 864
    pub fn __post_init__(&self) -> Result<(), PyError> {
        check(
            self.facts.iter().map(_diagnostic_fact_order).is_sorted(),
            "Project module diagnostics must be canonical ordered.",
        )?;
        check(
            self.diagnostics
                .iter()
                .eq(self.facts.iter().map(|fact| &fact.diagnostic)),
            "Project module diagnostics must project exact facts.",
        )?;
        let canonical = &self._canonical_authority;
        check(
            self.facts.len() == canonical.facts.len()
                && self.diagnostics.len() == canonical.diagnostics.len()
                && self
                    .facts
                    .iter()
                    .zip(&canonical.facts)
                    .all(|(supplied, retained)| Arc::ptr_eq(supplied, retained))
                && self
                    .diagnostics
                    .iter()
                    .zip(&canonical.diagnostics)
                    .all(|(supplied, retained)| Arc::ptr_eq(supplied, retained)),
            "Project module diagnostics must retain exact canonical authority objects.",
        )
    }
}

/// py: `_project/module_graph.py:910`
pub fn _build_project_module_graph(
    selected_input_index: &std::sync::Arc<
        crate::_project::selected_input_index::ProjectSelectedInputIndex,
    >,
    modules: &[std::sync::Arc<crate::_project::module_carrier::ProjectLogicalModule>],
    bindings: &std::sync::Arc<crate::_project::module_bindings::ProjectModuleBindingEnvironmentSet>,
) -> Result<std::sync::Arc<crate::_project::module_graph::ProjectModuleGraph>, PyError> {
    _validate_graph_builder_inputs(selected_input_index, modules, bindings)?;
    let canonical_authority = Arc::new(_ProjectModuleGraphCanonicalAuthority::new(bindings)?);
    let mut graph = ProjectModuleGraph {
        binding_authority: bindings.clone(),
        vertices: canonical_authority.vertices.clone(),
        evidence_edges: canonical_authority.evidence_edges.clone(),
        edges: canonical_authority.edges.clone(),
        components: canonical_authority.components.clone(),
        cycles: canonical_authority.cycles.clone(),
        issues: canonical_authority.issues.clone(),
        _canonical_authority: canonical_authority,
        _vertices_by_path: IndexMap::new(),
        _outgoing_by_vertex: IndexMap::new(),
    };
    graph.__post_init__()?;
    Ok(Arc::new(graph))
}

/// py: `_project/module_graph.py:933`
pub fn _derive_project_module_diagnostic_products(
    ast: &Ast,
    graph: &std::sync::Arc<crate::_project::module_graph::ProjectModuleGraph>,
    exports: &std::sync::Arc<crate::_project::module_exports::ProjectModuleExportSurfaceSet>,
    bindings: &std::sync::Arc<crate::_project::module_bindings::ProjectModuleBindingEnvironmentSet>,
) -> Result<
    (
        Vec<std::sync::Arc<crate::_project::module_graph::ProjectModuleDiagnosticFact>>,
        Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>>,
    ),
    PyError,
> {
    check(
        Arc::ptr_eq(&graph.binding_authority, bindings),
        "Module diagnostic roots must retain exact graph binding authority.",
    )?;
    check(
        graph.vertices.len() == exports.surfaces.len()
            && graph.vertices.len() == bindings.environments.len(),
        "Module diagnostic inputs must cover the same modules.",
    )?;
    check(
        graph
            .vertices
            .iter()
            .zip(&exports.surfaces)
            .zip(&bindings.environments)
            .all(|((vertex, surface), environment)| {
                Arc::ptr_eq(&surface.module, &vertex.module)
                    && Arc::ptr_eq(&environment.module, &vertex.module)
            }),
        "Module diagnostic roots must retain exact selected module authority.",
    )?;

    let module_positions: HashMap<&PyStr, i64> = graph
        .vertices
        .iter()
        .map(|vertex| (&vertex.identity.path, vertex.position))
        .collect();
    let module_paths: Vec<PyStr> = graph
        .vertices
        .iter()
        .map(|vertex| vertex.identity.path.clone())
        .collect();
    let mut facts = graph
        .issues
        .iter()
        .map(|issue| {
            _diagnostic_fact_from_graph_issue(
                ast,
                issue,
                &module_paths,
                bindings.package_compilation.as_deref(),
            )
        })
        .collect::<Result<Vec<_>, PyError>>()?;
    let unresolved_requests: HashSet<&Arc<ProjectModuleImportRequest>> = graph
        .issues
        .iter()
        .filter(|issue| issue.status == ProjectModuleGraphIssueStatus::UnresolvedTargetModule)
        .flat_map(|issue| &issue.requests)
        .collect();

    let mut collision_buckets: IndexMap<(&PyStr, &str), Vec<Arc<ProjectModuleBindingIssue>>> =
        IndexMap::new();
    let mut blocking_import_names: HashSet<(&PyStr, &str)> = HashSet::new();
    for environment in &bindings.environments {
        for issue in &environment.issues {
            let key = (
                &issue.request.identity.owning_module_path,
                issue.request.identity.local_binding_name.as_str(),
            );
            if issue.status != BindingStatus::DuplicateSourceRequest {
                blocking_import_names.insert(key);
            }
            if matches!(
                issue.status,
                BindingStatus::LocalDeclarationCollision | BindingStatus::ImportBindingCollision
            ) {
                collision_buckets
                    .entry(key)
                    .or_default()
                    .push(issue.clone());
            }
        }
    }

    let mut collision_requests: HashSet<&Arc<ProjectModuleImportRequest>> = HashSet::new();
    for collision_issues in collision_buckets.values() {
        collision_requests.extend(collision_issues.iter().map(|issue| &issue.request));
        let owner_path = &collision_issues[0].request.identity.owning_module_path;
        facts.push(_diagnostic_fact_from_binding_collision(
            ast,
            collision_issues,
            module_positions[owner_path],
        )?);
    }

    let mut emitted_export_problem_keys = HashSet::new();
    for surface in &exports.surfaces {
        for request in &surface.requests {
            let request_issues: Vec<Arc<ProjectModuleExportIssue>> = surface
                .issues
                .iter()
                .filter(|issue| issue.request == *request)
                .cloned()
                .collect();
            if request_issues.is_empty() {
                continue;
            }
            let duplicate = request_issues
                .iter()
                .any(|issue| issue.status == ExportStatus::DuplicateSourceRequest);
            let resolution = request_issues
                .iter()
                .find(|issue| issue.status != ExportStatus::DuplicateSourceRequest);
            let fact = if duplicate {
                _diagnostic_fact_from_export_issues(
                    ast,
                    request,
                    &request_issues,
                    surface.module.position,
                    &[],
                )?
            } else if resolution.is_some_and(|issue| {
                matches!(
                    issue.status,
                    ExportStatus::UnresolvedExportBinding
                        | ExportStatus::IneligibleOrInconsistentCandidate
                )
            }) && blocking_import_names
                .contains(&(&request.owning_module_path, request.local_name.as_str()))
            {
                continue;
            } else {
                _diagnostic_fact_from_export_issues(
                    ast,
                    request,
                    &request_issues,
                    surface.module.position,
                    &_declared_kinds(ast, &surface.module, &request.local_name),
                )?
            };
            facts.push(fact);
            emitted_export_problem_keys.insert((
                request.owning_module_path.clone(),
                request.namespace,
                request.declaration_kind,
                request.local_name.as_str(),
            ));
        }
    }

    let mut environments_by_path: HashMap<&PyStr, &Arc<ProjectModuleBindingEnvironment>> =
        HashMap::new();
    for environment in &bindings.environments {
        environments_by_path.insert(&environment.module.path, environment);
    }
    for environment in &bindings.environments {
        for request in &environment.requests {
            if unresolved_requests.contains(request) || collision_requests.contains(request) {
                continue;
            }
            let request_issues: Vec<Arc<ProjectModuleBindingIssue>> = environment
                .issues
                .iter()
                .filter(|issue| {
                    issue.request == *request
                        && issue.status != BindingStatus::DuplicateSourceRequest
                })
                .cloned()
                .collect();
            if request_issues.is_empty() {
                continue;
            }
            let target_key = (
                PyStr::from(&request.target_module_path),
                request.identity.namespace,
                request.identity.declaration_kind,
                request.exported_name.as_str(),
            );
            if emitted_export_problem_keys.contains(&target_key) {
                continue;
            }
            facts.push(_diagnostic_fact_from_binding_issues(
                ast,
                &request_issues,
                environment.module.position,
                environments_by_path
                    .get(&PyStr::from(&request.target_module_path))
                    .copied(),
            )?);
        }
    }

    facts.sort_by_key(_diagnostic_fact_order);
    let diagnostics = facts.iter().map(|fact| fact.diagnostic.clone()).collect();
    Ok((facts, diagnostics))
}

/// py: `_project/module_graph.py:1121`
pub fn _build_project_module_diagnostic_set(
    ast: &Ast,
    graph: &std::sync::Arc<crate::_project::module_graph::ProjectModuleGraph>,
    exports: &std::sync::Arc<crate::_project::module_exports::ProjectModuleExportSurfaceSet>,
    bindings: &std::sync::Arc<crate::_project::module_bindings::ProjectModuleBindingEnvironmentSet>,
) -> Result<std::sync::Arc<crate::_project::module_graph::ProjectModuleDiagnosticSet>, PyError> {
    let canonical_authority = Arc::new(_ProjectModuleDiagnosticCanonicalAuthority::new(
        ast, graph, exports, bindings,
    )?);
    let set = ProjectModuleDiagnosticSet {
        facts: canonical_authority.facts.clone(),
        diagnostics: canonical_authority.diagnostics.clone(),
        _canonical_authority: canonical_authority,
    };
    set.__post_init__()?;
    Ok(Arc::new(set))
}

/// py: `_project/module_graph.py:1140`
pub fn _validate_graph_builder_inputs(
    selected_input_index: &std::sync::Arc<
        crate::_project::selected_input_index::ProjectSelectedInputIndex,
    >,
    modules: &[std::sync::Arc<crate::_project::module_carrier::ProjectLogicalModule>],
    bindings: &std::sync::Arc<crate::_project::module_bindings::ProjectModuleBindingEnvironmentSet>,
) -> Result<(), PyError> {
    check(
        modules.len() == selected_input_index.entries.len()
            && modules.len() == bindings.environments.len(),
        "Module graph inputs must cover the same modules.",
    )?;
    for (position, ((module, entry), environment)) in modules
        .iter()
        .zip(&selected_input_index.entries)
        .zip(&bindings.environments)
        .enumerate()
    {
        let position = position as i64;
        check(
            module.compilation_mode == ProjectCompilationMode::ExplicitModules
                && module.position == position
                && module.parsed_input.is_some()
                && entry.position == position
                && entry.identity.path == module.path
                && Arc::ptr_eq(&environment.module, module),
            "Module graph inputs must retain selected module order.",
        )?;
    }
    Ok(())
}

/// py: `_project/module_graph.py:1176`
pub fn _derive_binding_authority_graph(
    binding_authority: &std::sync::Arc<
        crate::_project::module_bindings::ProjectModuleBindingEnvironmentSet,
    >,
) -> Result<
    (
        Vec<std::sync::Arc<crate::_project::module_graph::ProjectModuleGraphVertex>>,
        Vec<std::sync::Arc<crate::_project::module_graph::ProjectModuleImportEvidenceEdge>>,
        Vec<std::sync::Arc<crate::_project::module_graph::ProjectModuleDependencyEdge>>,
        Vec<std::sync::Arc<crate::_project::module_graph::ProjectModuleStronglyConnectedComponent>>,
        Vec<std::sync::Arc<crate::_project::module_graph::ProjectModuleCycle>>,
        Vec<std::sync::Arc<crate::_project::module_graph::ProjectModuleGraphIssue>>,
    ),
    PyError,
> {
    let vertices = binding_authority
        .environments
        .iter()
        .map(|environment| {
            let vertex = ProjectModuleGraphVertex {
                identity: Arc::new(environment.module.identity()?),
                position: environment.module.position,
                module: environment.module.clone(),
            };
            vertex.__post_init__()?;
            Ok(Arc::new(vertex))
        })
        .collect::<Result<Vec<_>, PyError>>()?;

    let vertex_by_path: HashMap<&PyStr, &Arc<ProjectModuleGraphVertex>> = vertices
        .iter()
        .map(|vertex| (&vertex.identity.path, vertex))
        .collect();
    let mut evidence_edges = Vec::new();
    let mut unresolved_groups: IndexMap<
        (i64, i64, &str),
        (
            Vec<Arc<ProjectModuleImportRequest>>,
            Vec<Arc<ProjectModuleBindingIssue>>,
        ),
    > = IndexMap::new();
    for environment in &binding_authority.environments {
        let origin = vertex_by_path[&environment.module.path];
        for request in &environment.requests {
            let selected_targets =
                binding_authority.find_module_path(&PyStr::from(&request.target_module_path));
            let Some(selected) = selected_targets.first() else {
                let unresolved: Vec<Arc<ProjectModuleBindingIssue>> = environment
                    .issues
                    .iter()
                    .filter(|issue| {
                        issue.request == *request
                            && issue.status == BindingStatus::UnresolvedTargetModule
                    })
                    .cloned()
                    .collect();
                check(
                    unresolved.len() == 1,
                    "Unresolved graph targets require exact Slice 7 evidence.",
                )?;
                let (grouped_requests, grouped_issues) = unresolved_groups
                    .entry((
                        origin.position,
                        request.module_statement_position,
                        request.target_module_path.as_str(),
                    ))
                    .or_default();
                grouped_requests.push(request.clone());
                grouped_issues.extend(unresolved);
                continue;
            };
            let edge = ProjectModuleImportEvidenceEdge {
                origin: origin.clone(),
                target: vertex_by_path[&selected.module.path].clone(),
                request: request.clone(),
            };
            edge.__post_init__()?;
            evidence_edges.push(Arc::new(edge));
        }
    }

    let mut edge_buckets: IndexMap<
        (
            &Arc<ProjectModuleGraphVertex>,
            &Arc<ProjectModuleGraphVertex>,
        ),
        Vec<Arc<ProjectModuleImportEvidenceEdge>>,
    > = IndexMap::new();
    for evidence in &evidence_edges {
        edge_buckets
            .entry((&evidence.origin, &evidence.target))
            .or_default()
            .push(evidence.clone());
    }
    let mut pairs: Vec<_> = edge_buckets.into_iter().collect();
    pairs.sort_by_key(|((origin, target), _)| (origin.position, target.position));
    let edges = pairs
        .into_iter()
        .map(|((origin, target), evidence_edges)| {
            let edge = ProjectModuleDependencyEdge {
                origin: origin.clone(),
                target: target.clone(),
                evidence_edges,
            };
            edge.__post_init__()?;
            Ok(Arc::new(edge))
        })
        .collect::<Result<Vec<_>, PyError>>()?;
    let components = _strongly_connected_components(&vertices, &edges);
    let cycles = components
        .iter()
        .filter(|component| component.is_cyclic())
        .map(|component| {
            let cycle = ProjectModuleCycle {
                component: component.clone(),
                witness: _canonical_cycle_witness(component),
            };
            cycle.__post_init__()?;
            Ok(Arc::new(cycle))
        })
        .collect::<Result<Vec<_>, PyError>>()?;
    let unresolved = unresolved_groups.into_iter().map(
        |((origin_position, _statement_position, _target), (requests, binding_issues))| {
            ProjectModuleGraphIssue {
                status: ProjectModuleGraphIssueStatus::UnresolvedTargetModule,
                owning_vertex: vertices[origin_position as usize].clone(),
                requests,
                cycle: None,
                conflicting_vertices: Vec::new(),
                binding_issues,
            }
        },
    );
    let cyclic = cycles.iter().map(|cycle| ProjectModuleGraphIssue {
        status: ProjectModuleGraphIssueStatus::ModuleImportCycle,
        owning_vertex: cycle.component.members[0].clone(),
        requests: Vec::new(),
        cycle: Some(cycle.clone()),
        conflicting_vertices: Vec::new(),
        binding_issues: Vec::new(),
    });
    let mut graph_issues = unresolved
        .chain(cyclic)
        .map(|issue| {
            issue.__post_init__()?;
            Ok(Arc::new(issue))
        })
        .collect::<Result<Vec<_>, PyError>>()?;
    graph_issues.sort_by_key(_graph_issue_order);
    Ok((
        vertices,
        evidence_edges,
        edges,
        components,
        cycles,
        graph_issues,
    ))
}

/// Native only (Q17): the module at `path` and every module its imports reach, re-export chains
/// included, in the order of `modules`; empty when no parsed module has the path. It follows the
/// import statements, not the graph's edges: a def or relationship import has no edge, but the
/// parsed script keeps its statement.
pub fn module_import_closure<'a>(
    ast: &Ast,
    modules: &'a [Arc<ProjectLogicalModule>],
    path: &PyStr,
) -> Vec<&'a Arc<ProjectLogicalModule>> {
    let scripts: HashMap<&PyStr, _> = modules
        .iter()
        .filter_map(|module| Some((&module.path, module.parsed_input.as_ref()?.script)))
        .collect();
    let mut reached: HashSet<PyStr> = HashSet::new();
    let mut pending = vec![path.clone()];
    while let Some(path) = pending.pop() {
        let Some(&script) = scripts.get(&path) else {
            continue;
        };
        if !reached.insert(path) {
            continue;
        }
        for statement in &ast.get(script).module_statements {
            if let ModuleStatement::ImportStatement(id) = *statement {
                pending.push(PyStr::from(&ast.get(id).target));
            }
        }
    }
    modules
        .iter()
        .filter(|module| reached.contains(&module.path))
        .collect()
}

/// py: `_project/module_graph.py:1307`
pub fn _strongly_connected_components(
    vertices: &[std::sync::Arc<crate::_project::module_graph::ProjectModuleGraphVertex>],
    edges: &[std::sync::Arc<crate::_project::module_graph::ProjectModuleDependencyEdge>],
) -> Vec<std::sync::Arc<crate::_project::module_graph::ProjectModuleStronglyConnectedComponent>> {
    let mut adjacency: HashMap<
        &Arc<ProjectModuleGraphVertex>,
        Vec<&Arc<ProjectModuleDependencyEdge>>,
    > = vertices.iter().map(|vertex| (vertex, Vec::new())).collect();
    let mut reverse_adjacency = adjacency.clone();
    for edge in edges {
        adjacency.entry(&edge.origin).or_default().push(edge);
        reverse_adjacency
            .entry(&edge.target)
            .or_default()
            .push(edge);
    }
    for incoming in reverse_adjacency.values_mut() {
        incoming.sort_by_key(|edge| edge.origin.position);
    }
    let mut visited: HashSet<&ProjectModuleGraphVertex> = HashSet::new();
    let mut finish_order: Vec<&Arc<ProjectModuleGraphVertex>> = Vec::new();
    for root in vertices {
        if !visited.insert(root) {
            continue;
        }
        let mut walk_stack = vec![(root, 0usize)];
        while let Some(&(vertex, next_index)) = walk_stack.last() {
            let outgoing = &adjacency[vertex];
            if next_index < outgoing.len() {
                *walk_stack.last_mut().expect("a frame") = (vertex, next_index + 1);
                let target = &outgoing[next_index].target;
                if visited.insert(target) {
                    walk_stack.push((target, 0));
                }
            } else {
                finish_order.push(vertex);
                walk_stack.pop();
            }
        }
    }
    let mut assigned: HashSet<&ProjectModuleGraphVertex> = HashSet::new();
    let mut member_sets: Vec<Vec<Arc<ProjectModuleGraphVertex>>> = Vec::new();
    for root in finish_order.into_iter().rev() {
        if !assigned.insert(root) {
            continue;
        }
        let mut members = Vec::new();
        let mut reverse_stack = vec![root];
        while let Some(vertex) = reverse_stack.pop() {
            members.push(vertex.clone());
            for edge in reverse_adjacency[vertex].iter().rev() {
                if assigned.insert(&edge.origin) {
                    reverse_stack.push(&edge.origin);
                }
            }
        }
        members.sort_by_key(|item| item.position);
        member_sets.push(members);
    }
    member_sets.sort_by_key(|items| items[0].position);
    let component: HashMap<_, _> = (member_sets.iter().enumerate())
        .flat_map(|(index, members)| members.iter().map(move |member| (member, index)))
        .collect();
    let mut internal_edges = vec![Vec::new(); member_sets.len()];
    for edge in edges {
        if let Some(&index) = component.get(&edge.origin)
            && component.get(&edge.target) == Some(&index)
        {
            internal_edges[index].push(edge.clone());
        }
    }
    (member_sets.iter().zip(internal_edges))
        .map(|(members, internal_edges)| {
            Arc::new(ProjectModuleStronglyConnectedComponent {
                members: members.clone(),
                internal_edges,
            })
        })
        .collect()
}

/// py: `_project/module_graph.py:1376`
pub fn _canonical_cycle_witness(
    component: &std::sync::Arc<
        crate::_project::module_graph::ProjectModuleStronglyConnectedComponent,
    >,
) -> std::sync::Arc<crate::_project::module_graph::ProjectModuleCycleWitness> {
    // Python raises ValueError / AssertionError here; no caller passes an acyclic component.
    assert!(
        component.is_cyclic(),
        "Canonical cycle witness requires a cyclic component."
    );
    let start = &component.members[0];
    let adjacency: IndexMap<Arc<ProjectModuleGraphVertex>, Vec<Arc<ProjectModuleDependencyEdge>>> =
        component
            .members
            .iter()
            .map(|vertex| {
                let outgoing = component
                    .internal_edges
                    .iter()
                    .filter(|edge| {
                        edge.origin == *vertex && component.members.contains(&edge.target)
                    })
                    .cloned()
                    .collect();
                (vertex.clone(), outgoing)
            })
            .collect();
    let mut candidates: Vec<Vec<Arc<ProjectModuleDependencyEdge>>> = Vec::new();
    for first_edge in &adjacency[start] {
        if first_edge.target == *start {
            candidates.push(vec![first_edge.clone()]);
            continue;
        }
        let suffix = _shortest_dependency_path(&first_edge.target, start, &adjacency);
        if !suffix.is_empty() {
            candidates.push(std::iter::once(first_edge.clone()).chain(suffix).collect());
        }
    }
    // `min` keeps the first of equal keys.
    let edges = candidates
        .into_iter()
        .min_by_key(|items| {
            (
                items.len(),
                items
                    .iter()
                    .map(|edge| edge.target.position)
                    .collect::<Vec<_>>(),
            )
        })
        .expect("Cyclic component requires a canonical witness.");
    Arc::new(ProjectModuleCycleWitness {
        vertices: edges.iter().map(|edge| edge.origin.clone()).collect(),
        edges,
    })
}

/// py: `_project/module_graph.py:1418`
pub fn _shortest_dependency_path(
    origin: &std::sync::Arc<crate::_project::module_graph::ProjectModuleGraphVertex>,
    target: &std::sync::Arc<crate::_project::module_graph::ProjectModuleGraphVertex>,
    adjacency: &indexmap::IndexMap<
        std::sync::Arc<crate::_project::module_graph::ProjectModuleGraphVertex>,
        Vec<std::sync::Arc<crate::_project::module_graph::ProjectModuleDependencyEdge>>,
    >,
) -> Vec<std::sync::Arc<crate::_project::module_graph::ProjectModuleDependencyEdge>> {
    let mut queue = VecDeque::from([origin]);
    let mut visited: HashSet<&Arc<ProjectModuleGraphVertex>> = HashSet::from([origin]);
    let mut previous: HashMap<&Arc<ProjectModuleGraphVertex>, &Arc<ProjectModuleDependencyEdge>> =
        HashMap::new();
    while let Some(vertex) = queue.pop_front() {
        for edge in &adjacency[vertex] {
            let next_vertex = &edge.target;
            if !visited.insert(next_vertex) {
                continue;
            }
            previous.insert(next_vertex, edge);
            if next_vertex == target {
                let mut path = Vec::new();
                let mut cursor = target;
                while cursor != origin {
                    let previous_edge = previous[cursor];
                    path.push(previous_edge.clone());
                    cursor = &previous_edge.origin;
                }
                path.reverse();
                return path;
            }
            queue.push_back(next_vertex);
        }
    }
    Vec::new()
}

/// py: `_project/module_graph.py:1450`; native: `compilation`, through which the importer spells
/// the suggested targets (PC3).
pub fn _diagnostic_fact_from_graph_issue(
    ast: &Ast,
    issue: &std::sync::Arc<crate::_project::module_graph::ProjectModuleGraphIssue>,
    module_paths: &[PyStr],
    compilation: Option<&ProjectPackageCompilation>,
) -> Result<std::sync::Arc<crate::_project::module_graph::ProjectModuleDiagnosticFact>, PyError> {
    let owner = &issue.owning_vertex.identity.path;
    let request_location = |request: &ProjectModuleImportRequest, fallback: &PyStr| {
        _location(&target_span(ast, request), fallback)
    };
    let request_locations = || -> Vec<Arc<SourceLocation>> {
        issue
            .requests
            .iter()
            .map(|item| request_location(item, owner))
            .collect()
    };
    let (diagnostic, related, statement_position, item_position) = match issue.status {
        ProjectModuleGraphIssueStatus::UnresolvedTargetModule => {
            let request = &issue.requests[0];
            let primary = request_location(request, owner);
            let candidates = _unresolved_target_candidates(ast, request, module_paths, compilation);
            let target = authored_target(ast, request);
            let mut message = PyStr::from(format!(
                "Unresolved module import target: {}",
                _copyable_target(target)
            ));
            // PC5: an ambiguous `package:` target names every candidate, none chosen.
            if let Some(TargetResolution::Unresolved(UnresolvedTarget::Ambiguous(coordinates))) =
                compilation
                    .zip(owner.as_str())
                    .map(|(compilation, owner)| compilation.resolve(owner, target))
            {
                message = pycat!(
                    message,
                    "; more than one direct dependency has that module: ",
                    coordinates.join(" and ")
                );
            }
            if !candidates.is_empty() {
                let spelled: Vec<PyStr> = candidates.iter().map(_copyable_path).collect();
                let tail = if compilation.is_some() {
                    "An import path is the path of a module in the importing package, or \
                     package:NAMESPACE/NAME/PATH for a module of a direct dependency, with / \
                     separators"
                } else {
                    "An import path is the project-root-relative path of a selected source, with \
                     / separators"
                };
                message = pycat!(
                    message,
                    "; did you mean ",
                    PyStr::join(" or ", &spelled),
                    "? ",
                    tail
                );
            }
            (
                _diagnostic("PIE-S2701", message, &primary),
                _related_locations(&primary, &request_locations()),
                Some(request.module_statement_position),
                Some(request.item_position),
            )
        }
        ProjectModuleGraphIssueStatus::DuplicateOrConflictingModuleIdentity => {
            let line_one = |path: &pyvalue::PyStr| {
                Arc::new(SourceLocation::new(
                    Some(path.to_owned()),
                    1,
                    1,
                    Some(1),
                    Some(1),
                ))
            };
            let primary = line_one(owner);
            let conflicting: Vec<Arc<SourceLocation>> = issue
                .conflicting_vertices
                .iter()
                .map(|vertex| line_one(&vertex.identity.path))
                .collect();
            (
                _diagnostic(
                    "PIE-S2702",
                    pycat!("Duplicate or conflicting module identity: ", owner),
                    &primary,
                ),
                _related_locations(&primary, &conflicting),
                None,
                None,
            )
        }
        ProjectModuleGraphIssueStatus::ModuleImportCycle => {
            let cycle = issue
                .cycle
                .as_ref()
                .expect("AssertionError: a cycle issue has its cycle");
            let closing_edge = cycle.witness.edges.last().expect("a closed witness");
            let request = &closing_edge.evidence_edges[0].request;
            let primary = request_location(request, &closing_edge.origin.identity.path);
            let mut paths: Vec<&PyStr> = cycle
                .witness
                .vertices
                .iter()
                .map(|vertex| &vertex.identity.path)
                .collect();
            paths.push(paths[0]);
            let witnesses: Vec<Arc<SourceLocation>> = cycle
                .witness
                .edges
                .iter()
                .map(|edge| {
                    request_location(&edge.evidence_edges[0].request, &edge.origin.identity.path)
                })
                .collect();
            (
                _diagnostic(
                    "PIE-S2703",
                    pycat!(
                        "Module import cycle detected: ",
                        PyStr::join(" -> ", paths.iter().copied())
                    ),
                    &primary,
                ),
                _related_locations(&primary, &witnesses),
                Some(request.module_statement_position),
                Some(request.item_position),
            )
        }
        ProjectModuleGraphIssueStatus::UnsupportedExplicitModuleReference => {
            let request = &issue.requests[0];
            let primary = request_location(request, owner);
            (
                _diagnostic(
                    "PIE-S2707",
                    pycat!(
                        "Unsupported explicit-module reference: ",
                        _copyable_path(&PyStr::from(authored_target(ast, request)))
                    ),
                    &primary,
                ),
                _related_locations(&primary, &request_locations()),
                Some(request.module_statement_position),
                Some(request.item_position),
            )
        }
    };
    checked_fact(ProjectModuleDiagnosticFact {
        origin: ProjectModuleDiagnosticOrigin::Graph,
        diagnostic,
        module_position: issue.owning_vertex.position,
        module_statement_position: statement_position,
        item_position,
        related_locations: related,
        graph_issues: vec![issue.clone()],
        export_issues: Vec::new(),
        binding_issues: Vec::new(),
    })
}

/// py: `_project/module_graph.py:1587`
pub fn _diagnostic_fact_from_export_issues(
    ast: &Ast,
    request: &std::sync::Arc<crate::_project::module_exports::ProjectModuleExportRequest>,
    issues: &[std::sync::Arc<crate::_project::module_exports::ProjectModuleExportIssue>],
    module_position: i64,
    declared_kinds: &[crate::_project::model::ProjectSymbolKind],
) -> Result<std::sync::Arc<crate::_project::module_graph::ProjectModuleDiagnosticFact>, PyError> {
    check(
        !issues.is_empty() && issues.iter().all(|issue| issue.request == *request),
        "Export diagnostic adaptation requires one request.",
    )?;
    let issue = issues
        .iter()
        .find(|issue| issue.status == ExportStatus::DuplicateSourceRequest)
        .or_else(|| {
            issues
                .iter()
                .find(|item| item.status != ExportStatus::DuplicateSourceRequest)
        })
        .expect("StopIteration: an export issue");
    let item = ast.get(request.source_item);
    let name = &request.local_name;
    let kind_and_name = format!("{} {name}", item.declaration_kind.value());
    let (code, message) = match issue.status {
        ExportStatus::DuplicateSourceRequest => (
            "PIE-S2704",
            format!("Duplicate export request: {kind_and_name}"),
        ),
        ExportStatus::UnresolvedExportBinding => {
            let mut message = format!("Unknown export binding: {kind_and_name}");
            if !declared_kinds.is_empty() {
                // The module declares the name with another kind only.
                message += &format!("; {name} is {}", _kinds_text(declared_kinds));
            }
            ("PIE-S2704", message)
        }
        ExportStatus::AmbiguousLocalDeclaration => (
            "PIE-S2704",
            format!("Ambiguous local export declaration: {kind_and_name}"),
        ),
        ExportStatus::IneligibleOrInconsistentCandidate => {
            let mut message = format!("Invalid imported export candidate: {kind_and_name}");
            let imported_kinds: Vec<ProjectSymbolKind> = ProjectSymbolKind::ALL
                .iter()
                .copied()
                .filter(|kind| {
                    issue
                        .imported_candidates
                        .iter()
                        .any(|candidate| candidate.declaration_kind == *kind)
                })
                .collect();
            // StrEnum members compare by their str values.
            if !imported_kinds.is_empty()
                && !imported_kinds
                    .iter()
                    .any(|kind| kind.value() == item.declaration_kind.value())
            {
                // The module imports the name with another kind only.
                message += &format!("; {name} is {}", _kinds_text(&imported_kinds));
            }
            ("PIE-S2704", message)
        }
        ExportStatus::AmbiguousCandidateSet => (
            "PIE-S2706",
            format!("Export binding name is ambiguous: {name}"),
        ),
    };
    let primary = _location(&item.local_name_span, &request.owning_module_path);
    let related_spans: Vec<Span> = issues
        .iter()
        .flat_map(|source_issue| &source_issue.prior_requests)
        .map(|prior| ast.get(prior.source_item).local_name_span.clone())
        .chain(
            issues
                .iter()
                .flat_map(|source_issue| &source_issue.local_occurrences)
                .map(|occurrence| definition_span(ast, occurrence)),
        )
        .chain(
            issues
                .iter()
                .flat_map(|source_issue| &source_issue.imported_candidates)
                .map(|candidate| candidate.source_span.clone()),
        )
        .collect();
    let related: Vec<Arc<SourceLocation>> = related_spans
        .iter()
        .map(|span| _location(span, &request.owning_module_path))
        .collect();
    checked_fact(ProjectModuleDiagnosticFact {
        origin: ProjectModuleDiagnosticOrigin::Export,
        diagnostic: _diagnostic(code, &message, &primary),
        module_position,
        module_statement_position: Some(request.module_statement_position),
        item_position: Some(request.item_position),
        related_locations: _related_locations(&primary, &related),
        graph_issues: Vec::new(),
        export_issues: issues.to_vec(),
        binding_issues: Vec::new(),
    })
}

/// py: `_project/module_graph.py:1682`
pub fn _diagnostic_fact_from_binding_collision(
    ast: &Ast,
    issues: &[std::sync::Arc<crate::_project::module_bindings::ProjectModuleBindingIssue>],
    module_position: i64,
) -> Result<std::sync::Arc<crate::_project::module_graph::ProjectModuleDiagnosticFact>, PyError> {
    check(
        !issues.is_empty(),
        "Binding collision adaptation requires issue evidence.",
    )?;
    let mut requests: Vec<&Arc<ProjectModuleImportRequest>> = Vec::new();
    for issue in issues {
        if !requests.contains(&&issue.request) {
            requests.push(&issue.request);
        }
    }
    requests.sort_by_key(|request| _request_source_key(request));
    let request = requests[0];
    let binding_name = &request.identity.local_binding_name;
    let mut message = if issues
        .iter()
        .any(|issue| issue.status == BindingStatus::LocalDeclarationCollision)
    {
        format!("Import binding collides with a local declaration: {binding_name}")
    } else {
        format!("Import binding name is ambiguous: {binding_name}")
    };
    let owner = &request.identity.owning_module_path;
    let primary = _location(&_import_binding_span(ast, request), owner);
    let related: Vec<Arc<SourceLocation>> = issues
        .iter()
        .flat_map(|issue| &issue.local_occurrences)
        .map(|occurrence| definition_span(ast, occurrence))
        .chain(
            issues
                .iter()
                .flat_map(|issue| &issue.competing_requests)
                .map(|competing| _import_binding_span(ast, competing)),
        )
        .chain(requests.iter().map(|item| _import_binding_span(ast, item)))
        .map(|span| _location(&span, owner))
        .collect();
    let kind_of = |item: &ProjectModuleImportRequest| ast.get(item.source_item).declaration_kind;
    let model = (requests.iter()).find(|item| kind_of(item) == ModuleDeclarationKind::Model);
    let relation = (requests.iter()).find(|item| {
        matches!(
            kind_of(item),
            ModuleDeclarationKind::Source
                | ModuleDeclarationKind::Table
                | ModuleDeclarationKind::Query
        )
    });
    // The models and the relations that the module declares under the name.
    let (models, relations): (Vec<_>, Vec<_>) = (issues.iter())
        .flat_map(|issue| &issue.local_occurrences)
        .partition(|occurrence| occurrence.identity.namespace == ProjectSymbolNamespace::Model);
    if let Some(model) = model
        && relation.is_none()
        && relations.is_empty()
        && !models.is_empty()
    {
        // The local one names the relation that the imported one brings.
        message += &format!(
            "; a relation has one model: define the members in model {}, which {} exports",
            model.exported_name, model.target_module_path
        );
        requests.clear();
    } else if let Some((model, relation)) = model.zip(relation) {
        message += &format!(
            "; model {} brings its relation: import only the model if {} {} is that relation, else \
             import one of them as <name>",
            model.exported_name,
            kind_of(relation).value(),
            relation.exported_name
        );
        requests.clear();
    }
    // The hint names the first def, relationship, constant or model item of the bindings.
    for item in &requests {
        let kind = kind_of(item);
        if matches!(
            kind,
            ModuleDeclarationKind::Def
                | ModuleDeclarationKind::Relationship
                | ModuleDeclarationKind::Constant
                | ModuleDeclarationKind::Model
        ) {
            message += &format!("; import {} {} as <name>", kind.value(), item.exported_name);
            break;
        }
    }
    checked_fact(ProjectModuleDiagnosticFact {
        origin: ProjectModuleDiagnosticOrigin::Binding,
        diagnostic: _diagnostic("PIE-S2706", &message, &primary),
        module_position,
        module_statement_position: Some(request.module_statement_position),
        item_position: Some(request.item_position),
        related_locations: _related_locations(&primary, &related),
        graph_issues: Vec::new(),
        export_issues: Vec::new(),
        binding_issues: issues.to_vec(),
    })
}

/// py: `_project/module_graph.py:1751`
pub fn _diagnostic_fact_from_binding_issues(
    ast: &Ast,
    issues: &[std::sync::Arc<crate::_project::module_bindings::ProjectModuleBindingIssue>],
    module_position: i64,
    target_environment: Option<
        &std::sync::Arc<crate::_project::module_bindings::ProjectModuleBindingEnvironment>,
    >,
) -> Result<std::sync::Arc<crate::_project::module_graph::ProjectModuleDiagnosticFact>, PyError> {
    check(
        !issues.is_empty()
            && issues
                .iter()
                .all(|issue| issue.request == issues[0].request),
        "Binding diagnostic adaptation requires one request.",
    )?;
    let issue = &issues[0];
    let request = &issue.request;
    let item = ast.get(request.source_item);
    let kind = item.declaration_kind.value();
    let exported_name = &request.exported_name;
    let target = _copyable_target(authored_target(ast, request));
    let mut target_spans: Vec<Span> = Vec::new();
    let mut near = None;
    let (code, message, primary_span) = match issue.status {
        BindingStatus::UnknownExportedName => {
            let imported = format!("{kind} {exported_name} from {target}");
            let mut message = format!("Unknown imported declaration: {imported}");
            // The target module may hold the name only as imports of its own,
            // which it does not export, or re-exports while they fail.
            let held = _target_imports(request, target_environment);
            if let Some(target_environment) = target_environment
                && !held.is_empty()
                && issue.target_surfaces.len() == 1
            {
                let failed = target_environment.issues.iter().any(|item| {
                    held.contains(&item.request)
                        && item.status != BindingStatus::DuplicateSourceRequest
                });
                let exported = issue.target_surfaces[0].requests.iter().any(|item| {
                    item.namespace == request.identity.namespace
                        && item.declaration_kind == request.identity.declaration_kind
                        && item.local_name == *exported_name
                        && !item.hidden
                });
                if !exported || failed {
                    target_spans = held
                        .iter()
                        .map(|item| _import_binding_span(ast, item))
                        .collect();
                    message = if !exported {
                        format!("Imported declaration is private or not exported: {imported}")
                    } else {
                        format!(
                            "Imported declaration is unavailable: {imported}, whose own \
                             import of {exported_name} fails"
                        )
                    };
                }
            }
            if target_spans.is_empty()
                && let Some(mismatch) = target_environment
                    .and_then(|environment| environment.module.parsed_input.as_deref())
                    .and_then(|target| _callable_kind(ast, target, exported_name, &imported))
            {
                message = mismatch;
            } else if target_spans.is_empty() {
                near = pietto_semantic::semantic::expressions::near_name(
                    exported_name,
                    (issue.target_surfaces.iter())
                        .flat_map(|surface| &surface.requests)
                        .filter(|item| {
                            item.declaration_kind == request.identity.declaration_kind
                                && !item.hidden
                        })
                        .map(|item| item.local_name.as_str()),
                );
            }
            ("PIE-S2705", message, item.exported_name_span.clone())
        }
        BindingStatus::PrivateOrUnexportedDeclaration => (
            "PIE-S2705",
            format!(
                "Imported declaration is private or not exported: {kind} {exported_name} from {target}"
            ),
            item.exported_name_span.clone(),
        ),
        BindingStatus::InconsistentTargetFacade => match _kind_mismatch(ast, issue) {
            Some(mismatch) => {
                // A re-exported entry points at the import binding it re-exports.
                target_spans = issue
                    .target_entries
                    .iter()
                    .filter_map(|entry| match &entry.resolved_from {
                        ResolvedFrom::ProjectImportedExportCandidate(candidate) => {
                            Some(candidate.source_span.clone())
                        }
                        _ => None,
                    })
                    .collect();
                ("PIE-S2705", mismatch, item.exported_name_span.clone())
            }
            None => (
                "PIE-S2707",
                format!("Inconsistent explicit-module target facade: {target}"),
                target_span(ast, request),
            ),
        },
        BindingStatus::AmbiguousTargetFacade => (
            "PIE-S2707",
            format!("Ambiguous explicit-module target facade: {target}"),
            target_span(ast, request),
        ),
        _ => {
            return Err(value_error(
                "Binding issue requires collision or target adaptation.",
            ));
        }
    };
    let owner = &request.identity.owning_module_path;
    let primary = _location(&primary_span, owner);
    let related: Vec<Arc<SourceLocation>> = issues
        .iter()
        .flat_map(|source_issue| {
            source_issue
                .target_occurrences
                .iter()
                .chain(&source_issue.local_occurrences)
        })
        .map(|occurrence| definition_span(ast, occurrence))
        .chain(
            issues
                .iter()
                .flat_map(|source_issue| {
                    source_issue
                        .competing_requests
                        .iter()
                        .chain(&source_issue.prior_requests)
                })
                .map(|item| _import_binding_span(ast, item)),
        )
        .chain(target_spans)
        .map(|span| _location(&span, owner))
        .collect();
    let diagnostic = _diagnostic(code, &message, &primary);
    checked_fact(ProjectModuleDiagnosticFact {
        origin: ProjectModuleDiagnosticOrigin::Binding,
        diagnostic: match near {
            Some(near) => {
                pietto_semantic::semantic::expressions::with_near_name_hint(&diagnostic, near)
            }
            None => diagnostic,
        },
        module_position,
        module_statement_position: Some(request.module_statement_position),
        item_position: Some(request.item_position),
        related_locations: _related_locations(&primary, &related),
        graph_issues: Vec::new(),
        export_issues: Vec::new(),
        binding_issues: issues.to_vec(),
    })
}

/// py: `_project/module_graph.py:1868`
pub fn _graph_issue_order(
    issue: &std::sync::Arc<crate::_project::module_graph::ProjectModuleGraphIssue>,
) -> (i64, i64, i64, PyStr) {
    let status_rank = ProjectModuleGraphIssueStatus::ALL
        .iter()
        .position(|status| *status == issue.status)
        .expect("a graph issue status") as i64;
    let (statement_position, target) = match issue.requests.first() {
        Some(request) => (
            request.module_statement_position,
            PyStr::from(&request.target_module_path),
        ),
        None => (-1, issue.owning_vertex.identity.path.clone()),
    };
    (
        status_rank,
        issue.owning_vertex.position,
        statement_position,
        target,
    )
}

/// py: `_project/module_graph.py:1879`
pub static _DIAGNOSTIC_CODE_RANK: std::sync::LazyLock<IndexMap<String, i64>> =
    std::sync::LazyLock::new(|| {
        (1..8)
            .map(|position| (format!("PIE-S270{position}"), position))
            .collect()
    });

/// py: `_project/module_graph.py:1882`
pub fn _diagnostic_fact_order(
    fact: &std::sync::Arc<crate::_project::module_graph::ProjectModuleDiagnosticFact>,
) -> (i64, i64, i64, i64, PyStr, PyStr) {
    (
        *_DIAGNOSTIC_CODE_RANK
            .get(&fact.diagnostic.code)
            .expect("KeyError: a PIE-S2701..PIE-S2707 module diagnostic"),
        fact.module_position,
        fact.module_statement_position.unwrap_or(-1),
        fact.item_position.unwrap_or(-1),
        fact.diagnostic.location.path.clone().unwrap_or_default(),
        fact.diagnostic.message.clone(),
    )
}

/// py: `_project/module_graph.py:1897`
pub fn _request_source_key(
    request: &std::sync::Arc<crate::_project::module_bindings::ProjectModuleImportRequest>,
) -> (i64, i64) {
    (request.module_statement_position, request.item_position)
}

/// py: `_project/module_graph.py:1901`
pub fn _evidence_edge_key(
    edge: &std::sync::Arc<crate::_project::module_graph::ProjectModuleImportEvidenceEdge>,
) -> (i64, i64, i64) {
    (
        edge.origin.position,
        edge.request.module_statement_position,
        edge.request.item_position,
    )
}

/// py: `_project/module_graph.py:1911`
pub fn _dependency_edge_key(
    edge: &std::sync::Arc<crate::_project::module_graph::ProjectModuleDependencyEdge>,
) -> (i64, i64) {
    (edge.origin.position, edge.target.position)
}

/// py: `_project/module_graph.py:1915`
pub fn _target_imports(
    request: &std::sync::Arc<crate::_project::module_bindings::ProjectModuleImportRequest>,
    environment: Option<
        &std::sync::Arc<crate::_project::module_bindings::ProjectModuleBindingEnvironment>,
    >,
) -> Vec<std::sync::Arc<crate::_project::module_bindings::ProjectModuleImportRequest>> {
    let Some(environment) = environment else {
        return Vec::new();
    };
    environment
        .requests
        .iter()
        .filter(|item| {
            **item != *request
                && item.identity.local_binding_name == request.exported_name
                && item.identity.namespace == request.identity.namespace
                && item.identity.declaration_kind == request.identity.declaration_kind
        })
        .cloned()
        .collect()
}

/// py: `_project/module_graph.py:1935`
pub fn _import_binding_span(
    ast: &pietto_ast::ast_nodes::Ast,
    request: &std::sync::Arc<crate::_project::module_bindings::ProjectModuleImportRequest>,
) -> pietto_ast::ast_nodes::Span {
    let item = ast.get(request.source_item);
    item.local_name_span
        .clone()
        .unwrap_or_else(|| item.exported_name_span.clone())
}

/// py: `_project/module_graph.py:1943`
pub fn _location(
    span: &pietto_ast::ast_nodes::Span,
    fallback_path: &pyvalue::PyStr,
) -> std::sync::Arc<pietto_diag::errors::SourceLocation> {
    Arc::new(SourceLocation::new(
        Some(
            span.path
                .as_deref()
                .filter(|path| !path.is_empty())
                .unwrap_or(fallback_path)
                .clone(),
        ),
        i64::from(span.line),
        i64::from(span.column),
        Some(i64::from(span.end_line)),
        Some(i64::from(span.end_column)),
    ))
}

/// py: `_project/module_graph.py:1953`
pub fn _location_order(
    location: &std::sync::Arc<pietto_diag::errors::SourceLocation>,
) -> (PyStr, i64, i64, i64, i64) {
    (
        location.path.clone().unwrap_or_default(),
        location.line,
        location.column,
        location.end_line.unwrap_or(-1),
        location.end_column.unwrap_or(-1),
    )
}

/// py: `_project/module_graph.py:1965`
pub fn _ordered_locations(
    locations: &[std::sync::Arc<pietto_diag::errors::SourceLocation>],
) -> Vec<std::sync::Arc<pietto_diag::errors::SourceLocation>> {
    // `sorted(set(...))`: equal locations once; keys tie only for a `None`
    // and an empty path, kept here in first-seen order.
    let mut unique: Vec<Arc<SourceLocation>> = Vec::new();
    for location in locations {
        if !unique.contains(location) {
            unique.push(location.clone());
        }
    }
    unique.sort_by_key(_location_order);
    unique
}

/// py: `_project/module_graph.py:1971`
pub fn _related_locations(
    primary: &std::sync::Arc<pietto_diag::errors::SourceLocation>,
    locations: &[std::sync::Arc<pietto_diag::errors::SourceLocation>],
) -> Vec<std::sync::Arc<pietto_diag::errors::SourceLocation>> {
    let others: Vec<Arc<SourceLocation>> = locations
        .iter()
        .filter(|item| *item != primary)
        .cloned()
        .collect();
    _ordered_locations(&others)
}

/// py: `_project/module_graph.py:1978`
pub fn _copyable_path(path: &pyvalue::PyStr) -> PyStr {
    let options = DumpsOptions {
        ensure_ascii: false,
        ..DumpsOptions::default()
    };
    json::dumps(&json::Value::Str(path.clone()), &options).expect("a str always dumps")
}

/// `_copyable_path` of an import target, which source spells, so its dump is text.
fn _copyable_target(target: &str) -> String {
    _copyable_path(&PyStr::from(target))
        .as_str()
        .expect("an import target spelled in source")
        .to_owned()
}

/// py: `_project/module_graph.py:1987`
pub fn _kind_mismatch(
    ast: &Ast,
    issue: &std::sync::Arc<crate::_project::module_bindings::ProjectModuleBindingIssue>,
) -> Option<String> {
    let request = &issue.request;
    if issue.target_surfaces.len() != 1 {
        return None;
    }
    let imported = format!(
        "{} {} from {}",
        ast.get(request.source_item).declaration_kind.value(),
        request.exported_name,
        _copyable_target(authored_target(ast, request))
    );
    if issue.target_occurrences.iter().any(|occurrence| {
        occurrence.identity.namespace == request.identity.namespace
            && occurrence.identity.declaration_kind == request.identity.declaration_kind
    }) {
        return Some(format!(
            "Imported declaration is private or not exported: {imported}"
        ));
    }
    let exported: HashSet<ProjectSymbolKind> = issue
        .target_entries
        .iter()
        .map(|entry| entry.declaration_kind)
        .collect();
    let declared: HashSet<ProjectSymbolKind> = issue
        .target_occurrences
        .iter()
        .map(|occurrence| occurrence.identity.declaration_kind)
        .collect();
    _another_kind(&imported, &request.exported_name, &exported, &declared)
}

/// `Imported declaration has another kind`: the kinds that the target exports (`exported`) or
/// declares (`declared`) under the imported name, and the kind to write when it exports only that.
fn _another_kind(
    imported: &str,
    name: &str,
    exported: &HashSet<ProjectSymbolKind>,
    declared: &HashSet<ProjectSymbolKind>,
) -> Option<String> {
    let kinds: Vec<ProjectSymbolKind> = ProjectSymbolKind::ALL
        .iter()
        .copied()
        .filter(|kind| exported.contains(kind) || declared.contains(kind))
        .collect();
    if kinds.is_empty() {
        return None;
    }
    let mut message = format!(
        "Imported declaration has another kind: {imported} is {}",
        _kinds_text(&kinds)
    );
    if kinds.len() == 1 && exported.contains(&kinds[0]) {
        message += &format!("; write {} {name}", kinds[0].value());
    }
    Some(message)
}

/// [`_another_kind`] of a relation or type import of a def, relationship or constant of `target`,
/// which the binder's catalogs leave out (the callable view binds them), so it finds no entry.
fn _callable_kind(
    ast: &Ast,
    target: &ProjectParsedInput,
    name: &str,
    imported: &str,
) -> Option<String> {
    use ProjectSymbolKind::{Constant, Def, Model, Relationship};
    let found = |found: [(ProjectSymbolKind, bool); 4]| -> HashSet<ProjectSymbolKind> {
        found
            .into_iter()
            .filter_map(|(kind, found)| found.then_some(kind))
            .collect()
    };
    let declared = found([
        (
            Def,
            target
                .scalar_callables
                .iter()
                .any(|item| ast.get(*item).name == name),
        ),
        (
            Relationship,
            ast.get(target.script)
                .relationship_templates
                .iter()
                .any(|item| ast.get(*item).name == name),
        ),
        (
            Constant,
            target
                .constants
                .iter()
                .any(|(item, _)| ast.get(*item).name == name),
        ),
        (
            Model,
            (target.models.iter()).any(|(item, _)| ast.get(*item).name == name),
        ),
    ]);
    let exported = found([
        (Def, target.exported_defs.iter().any(|item| item == name)),
        (
            Relationship,
            target
                .exported_relationships
                .iter()
                .any(|item| item == name),
        ),
        (
            Constant,
            target
                .constants
                .iter()
                .any(|(item, exported)| *exported && ast.get(*item).name == name),
        ),
        (
            Model,
            (target.models.iter()).any(|(item, exported)| *exported && ast.get(*item).name == name),
        ),
    ]);
    _another_kind(imported, name, &exported, &declared)
}

/// py: `_project/module_graph.py:2020`
pub fn _kinds_text(kinds: &[crate::_project::model::ProjectSymbolKind]) -> String {
    let words: Vec<String> = kinds
        .iter()
        .map(|item| {
            let value = item.value();
            let article = if value.starts_with(['a', 'e', 'i', 'o', 'u']) {
                "an"
            } else {
                "a"
            };
            format!("{article} {value}")
        })
        .collect();
    match &words[..] {
        [word] => word.clone(),
        [head @ .., last] => format!("{} and {last}", head.join(", ")),
        [] => panic!("IndexError: tuple index out of range"),
    }
}

/// py: `_project/module_graph.py:2029`
pub fn _declared_kinds(
    ast: &Ast,
    module: &std::sync::Arc<crate::_project::module_carrier::ProjectLogicalModule>,
    name: &str,
) -> Vec<crate::_project::model::ProjectSymbolKind> {
    let parsed = module
        .parsed_input
        .as_ref()
        .expect("AssertionError: a parsed module");
    let kinds: HashSet<ProjectSymbolKind> = script_definitions(ast, parsed)
        .iter()
        .filter(|definition| occ_def_name(ast, definition) == Some(name))
        .map(|definition| match definition {
            // The block's view (`_block_view_of`) is a table or query of the block's own
            // kind, which is `table` or `query`; building it would grow the arena.
            OccDef::Definition(pietto_ast::ast_nodes::Definition::BlockRelationDef(id)) => {
                _eligible_export_kind(ast.get(*id).kind).1
            }
            _ => _classify_project_definition(ast, definition).1,
        })
        .collect();
    ProjectSymbolKind::ALL
        .iter()
        .copied()
        .filter(|kind| kinds.contains(kind))
        .collect()
}

/// `posixpath.normpath` (CPython 3.13), on the surrogatepass bytes (the separators are ASCII).
fn posix_normpath(path: &PyStr) -> PyStr {
    let bytes = path.as_surrogatepass_bytes();
    if bytes.is_empty() {
        return PyStr::from(".");
    }
    let initial_slashes = if bytes.starts_with(b"//") && !bytes.starts_with(b"///") {
        2
    } else {
        usize::from(bytes.starts_with(b"/"))
    };
    let mut parts: Vec<&[u8]> = Vec::new();
    for part in bytes.split(|&byte| byte == b'/') {
        if part.is_empty() || part == b"." {
            continue;
        }
        if part != b".."
            || (initial_slashes == 0 && parts.is_empty())
            || parts.last() == Some(&&b".."[..])
        {
            parts.push(part);
        } else if !parts.is_empty() {
            parts.pop();
        }
    }
    let mut normal = b"/".repeat(initial_slashes);
    normal.extend_from_slice(&parts.join(&b'/'));
    if normal.is_empty() {
        return PyStr::from(".");
    }
    PyStr::from_surrogatepass_bytes(&normal).expect("ASCII-separated parts of a str join to a str")
}

/// `posixpath.dirname`.
fn posix_dirname(path: &PyStr) -> PyStr {
    let bytes = path.as_surrogatepass_bytes();
    let head = &bytes[..bytes
        .iter()
        .rposition(|&byte| byte == b'/')
        .map_or(0, |index| index + 1)];
    let head = if !head.is_empty() && head.iter().any(|&byte| byte != b'/') {
        &head[..head
            .iter()
            .rposition(|&byte| byte != b'/')
            .map_or(0, |index| index + 1)]
    } else {
        head
    };
    PyStr::from_surrogatepass_bytes(head).expect("an ASCII-separated head of a str is a str")
}

/// `posixpath.join` of two parts.
fn posix_join(base: &PyStr, part: &PyStr) -> PyStr {
    if part.starts_with("/") {
        part.clone()
    } else if base.is_empty() || base.ends_with("/") {
        pycat!(base, part)
    } else {
        pycat!(base, "/", part)
    }
}

/// py: `_project/module_graph.py:2052`; native: `ast` for the authored target and
/// `compilation`, through which the importer spells each module, its own included; a module it
/// cannot spell is no candidate (PC3).
pub fn _unresolved_target_candidates(
    ast: &Ast,
    request: &std::sync::Arc<crate::_project::module_bindings::ProjectModuleImportRequest>,
    module_paths: &[PyStr],
    compilation: Option<&ProjectPackageCompilation>,
) -> Vec<PyStr> {
    let owner = &request.identity.owning_module_path;
    let spell = |path: &PyStr| spelled(compilation, Some(owner), path);
    let written = PyStr::from(
        authored_target(ast, request)
            .replace('\\', "/")
            .trim_matches('/'),
    );
    if written.is_empty() {
        return Vec::new();
    }
    let Some(own) = spell(owner) else {
        return Vec::new();
    };
    let importer = posix_dirname(&own);
    let folded: Vec<PyStr> = [written.clone(), posix_join(&importer, &written)]
        .iter()
        .flat_map(|base| [base.clone(), pycat!(base, ".pietto")])
        .map(|form| pyvalue::unicode::casefold(&posix_normpath(&form)))
        .collect();
    let tail = pycat!("/", posix_normpath(&written));
    let mut found: Vec<PyStr> = module_paths
        .iter()
        .filter_map(spell)
        .filter(|path| {
            (folded.contains(&pyvalue::unicode::casefold(path))
                || path
                    .as_surrogatepass_bytes()
                    .ends_with(tail.as_surrogatepass_bytes()))
                && _spellable(path)
        })
        .collect();
    found.sort();
    found.truncate(_TARGET_CANDIDATE_LIMIT as usize);
    found
}

/// py: `_project/module_graph.py:2081`
/// Whether a Pietto string can spell a selected path: one that is not valid UTF-8, such as a
/// file name byte read as \\udcff (`os.fsdecode`), has no
/// text in a UTF-8 source.
pub fn _spellable(path: &pyvalue::PyStr) -> bool {
    path.as_str().is_some()
}

/// py: `_project/module_graph.py:2093`
pub fn _diagnostic(
    code: &str,
    message: impl Into<PyStr>,
    location: &std::sync::Arc<pietto_diag::errors::SourceLocation>,
) -> std::sync::Arc<pietto_diag::errors::Diagnostic> {
    Arc::new(Diagnostic::new(
        code,
        Severity::Error,
        message,
        location.clone(),
        None,
    ))
}

// py: `_project/module_graph.py:2102` `_require_tuple_items`: a `TypeError` Rust's types
// rule out; not ported.

/// py: `_project/module_graph.py:2115`
pub static _IMPORT_HINT_KINDS: std::sync::LazyLock<
    indexmap::IndexMap<(String, String), Vec<pietto_ast::ast_nodes::ModuleDeclarationKind>>,
> = std::sync::LazyLock::new(|| {
    use ModuleDeclarationKind as K;
    [
        (
            "PIE-S2604",
            "Unknown relationship parameter shape: ",
            vec![K::Shape],
        ),
        ("PIE-S2303", "Unknown source shape: ", vec![K::Shape]),
        (
            "PIE-S2002",
            "Unknown type: ",
            vec![K::Type, K::Enum, K::Shape],
        ),
        (
            "PIE-S2301",
            "Unknown relation: ",
            vec![K::Source, K::Table, K::Query],
        ),
        ("PIE-S2103", "Unknown function: ", vec![]),
    ]
    .into_iter()
    .map(|(code, prefix, kinds)| ((code.to_owned(), prefix.to_owned()), kinds))
    .collect()
});

/// py: `_project/module_graph.py:2137`
pub const _IMPORT_HINT_LIMIT: i64 = 3;

/// py: `_project/module_graph.py:2140`; native: `compilation`, through which a hint spells each
/// module it names, as the diagnostic's module writes it, and omits a module it cannot (PC3).
pub fn import_hints(
    ast: &Ast,
    diagnostics: &[std::sync::Arc<pietto_diag::errors::Diagnostic>],
    modules: &[std::sync::Arc<crate::_project::model::ProjectParsedInput>],
    exports: &dyn Fn() -> std::sync::Arc<
        crate::_project::module_exports::ProjectModuleExportSurfaceSet,
    >,
    compilation: Option<&ProjectPackageCompilation>,
) -> Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>> {
    let limit = _IMPORT_HINT_LIMIT as usize;
    let mut surfaces: Option<Arc<ProjectModuleExportSurfaceSet>> = None;
    let mut hinted = diagnostics.to_vec();
    let mut by_path: Vec<Arc<ProjectParsedInput>> = modules.to_vec();
    by_path.sort_by(|left, right| left.path.cmp(&right.path));
    for (position, diagnostic) in diagnostics.iter().enumerate() {
        let Some(kinds) = _IMPORT_HINT_KINDS
            .iter()
            .find(|((code, prefix), _)| {
                diagnostic.code == *code && diagnostic.message.starts_with(prefix.as_str())
            })
            .map(|(_, kinds)| kinds)
        else {
            continue;
        };
        // An import hint takes the place of a near-name guess and of the way of a Python word.
        let message = pietto_semantic::semantic::expressions::without_hint(diagnostic)
            .unwrap_or_else(|| diagnostic.message.clone());
        if message.contains(&PyStr::from(";")) {
            continue;
        }
        let name = message
            .split_once(": ")
            .map_or_else(PyStr::new, |(_, rest)| rest);
        // The called name is source text (the message holds no hint yet).
        let Some(name) = name.as_str() else {
            continue;
        };
        let path = diagnostic.location.path.as_ref();
        if path.is_some_and(|path| *path == REQUEST_MODULE) {
            continue;
        }
        let spell = |module: &PyStr| spelled(compilation, path, module);
        let others: Vec<Arc<ProjectParsedInput>> = by_path
            .iter()
            .filter(|module| Some(&module.path) != path && spell(&module.path).is_some())
            .cloned()
            .collect();
        let with_hint = |hint: PyStr| {
            let mut new = (**diagnostic).clone();
            new.message = pycat!(message, "; ", hint);
            new.suggestion = Some(hint);
            Arc::new(new)
        };
        if kinds.is_empty() {
            if let Some(hint) =
                _callable_import_hint(ast, name, path, modules, &others, compilation)
            {
                hinted[position] = with_hint(hint);
            }
            continue;
        }
        if _binds(ast, modules, path, name) || _at_collect_read(ast, &diagnostic.location, modules)
        {
            continue;
        }
        let surfaces = surfaces.get_or_insert_with(exports);
        let cyclic = _importers(ast, modules, path, compilation);
        let candidates: Vec<Arc<ProjectModuleExportSurface>> = others
            .iter()
            .filter(|module| _spellable(&module.path) && !cyclic.contains(&module.path))
            .flat_map(|module| surfaces.find_module_path(&module.path))
            .collect();
        let wanted: Vec<&str> = kinds.iter().map(|kind| kind.value()).collect();
        let as_module_kind = |kind: ProjectSymbolKind| {
            ModuleDeclarationKind::from_value(kind.value())
                .expect("ValueError: a module declaration kind")
        };
        let mut found: Vec<(PyStr, ModuleDeclarationKind)> = Vec::new();
        for surface in &candidates {
            for entry in &surface.entries {
                if entry.exposed_name == name
                    && !entry.request.hidden
                    && wanted.contains(&entry.declaration_kind.value())
                    && !surface.issues.iter().any(|issue| {
                        issue.request.local_name == name
                            && issue.request.declaration_kind == entry.declaration_kind
                    })
                {
                    let declared = as_module_kind(entry.declaration_kind);
                    // A relation that only the export of its model brings is imported by the model.
                    let kind = match &surface.module.parsed_input {
                        Some(module) if !module.exports(ast, declared, name) => {
                            ModuleDeclarationKind::Model
                        }
                        _ => declared,
                    };
                    let item = (
                        spell(&surface.module.path).expect("a spellable candidate"),
                        kind,
                    );
                    if !found.contains(&item) {
                        found.push(item);
                    }
                }
            }
        }
        let (mut verb, mut advice) = ("exported by", String::new());
        if found.is_empty() {
            found = candidates
                .iter()
                .filter(|surface| {
                    !surface
                        .requests
                        .iter()
                        .any(|request| request.local_name == name && !request.hidden)
                })
                .flat_map(|surface| {
                    _declared_kinds(ast, &surface.module, name)
                        .into_iter()
                        .filter(|kind| wanted.contains(&kind.value()))
                        .map(|kind| {
                            (
                                spell(&surface.module.path).expect("a spellable candidate"),
                                as_module_kind(kind),
                            )
                        })
                })
                .collect();
            verb = "declared but not exported by";
            let mut additions: Vec<String> = Vec::new();
            for (_, kind) in found.iter().take(limit) {
                let addition = format!("export ({} {name})", kind.value());
                if !additions.contains(&addition) {
                    additions.push(addition);
                }
            }
            advice = format!("export it there with {}, then ", additions.join(" or "));
        }
        if found.is_empty() {
            if diagnostic.code == "PIE-S2002" {
                hinted[position] = pietto_semantic::semantic::expressions::with_type_hint(
                    diagnostic.clone(),
                    name,
                );
            }
            continue;
        }
        let symbol = |kind: ModuleDeclarationKind| [_eligible_export_kind(kind).1];
        let first_kind = found[0].1;
        let head = if found.iter().all(|(_, kind)| *kind == first_kind) {
            let paths: Vec<PyStr> = found.iter().map(|(path, _)| path.clone()).collect();
            pycat!(
                format!("{name} is {} {verb} ", _kinds_text(&symbol(first_kind))),
                _listed(&paths)
            )
        } else {
            let labelled: Vec<PyStr> = found
                .iter()
                .map(|(path, kind)| pycat!(path, format!(" ({})", _kinds_text(&symbol(*kind)))))
                .collect();
            pycat!(format!("{name} is {verb} "), _listed(&labelled))
        };
        let imports: Vec<PyStr> = found
            .iter()
            .take(limit)
            .map(|(path, kind)| {
                pycat!(
                    "from ",
                    _copyable_path(path),
                    format!(" import ({} {name})", kind.value())
                )
            })
            .collect();
        hinted[position] = with_hint(pycat!(
            head,
            format!(": {advice}import it with "),
            PyStr::join(" or ", &imports)
        ));
    }
    hinted
}

/// py: `_project/module_graph.py:2301`; native: `compilation`, as `import_hints`'s (`others` are
/// the modules `path` can spell).
pub fn _callable_import_hint(
    ast: &Ast,
    name: &str,
    path: Option<&pyvalue::PyStr>,
    modules: &[std::sync::Arc<crate::_project::model::ProjectParsedInput>],
    others: &[std::sync::Arc<crate::_project::model::ProjectParsedInput>],
    compilation: Option<&ProjectPackageCompilation>,
) -> Option<PyStr> {
    let called = name.rsplit_once('.').map_or(name, |(_, tail)| tail);
    let mut kind = "relationship";
    let mut declaring: Vec<&Arc<ProjectParsedInput>> = others
        .iter()
        .filter(|module| {
            ast.get(module.script)
                .relationship_templates
                .iter()
                .any(|item| ast.get(*item).name == called)
        })
        .collect();
    if declaring.is_empty() {
        kind = "def";
        declaring = others
            .iter()
            .filter(|module| {
                module
                    .scalar_callables
                    .iter()
                    .any(|item| ast.get(*item).name == called)
            })
            .collect();
    }
    if declaring.is_empty() {
        return None;
    }
    let then = if called != name {
        format!(", then call {called}(...)")
    } else {
        String::new()
    };
    let cyclic = _importers(ast, modules, path, compilation);
    let candidates: Vec<&Arc<ProjectParsedInput>> = declaring
        .iter()
        .copied()
        .filter(|module| !cyclic.contains(&module.path) && _spellable(&module.path))
        .collect();
    let spell = |module: &Arc<ProjectParsedInput>| {
        spelled(compilation, path, &module.path).expect("a spellable module")
    };
    let paths = |items: &[&Arc<ProjectParsedInput>]| -> Vec<PyStr> {
        items.iter().map(|module| spell(module)).collect()
    };
    if candidates.is_empty() {
        // Each declaring module imports the module of the call, so an import back would close a
        // cycle (PIE-S2703), or has a path that no Pietto string spells.
        let (cycles, unspelled): (Vec<_>, Vec<_>) = declaring
            .iter()
            .copied()
            .partition(|module| _spellable(&module.path));
        let mut whose: Vec<PyStr> = Vec::new();
        if !cycles.is_empty() {
            let verb = if cycles.len() == 1 {
                "imports"
            } else {
                "import"
            };
            whose.push(pycat!(
                _listed(&paths(&cycles)),
                format!(", which {verb} this module")
            ));
        }
        if !unspelled.is_empty() {
            let noun = if unspelled.len() == 1 {
                "path"
            } else {
                "paths"
            };
            whose.push(pycat!(
                _listed(&paths(&unspelled)),
                format!(", whose {noun} no Pietto string spells")
            ));
        }
        return Some(pycat!(
            format!("{called} is a {kind} of "),
            PyStr::join(", and of ", &whose),
            format!(": move it to a module that both import{then}")
        ));
    }
    let (mut verb, mut advice) = ("exported by", String::new());
    let mut targets: Vec<&Arc<ProjectParsedInput>> = candidates
        .iter()
        .copied()
        .filter(|module| {
            let exported = if kind == "relationship" {
                &module.exported_relationships
            } else {
                &module.exported_defs
            };
            exported.iter().any(|item| item == called)
        })
        .collect();
    if targets.is_empty() {
        verb = "declared but not exported by";
        advice = format!("export it there with export {kind} {called}, then ");
        targets = candidates;
    }
    let files = paths(&targets);
    let head = pycat!(format!("{called} is a {kind} {verb} "), _listed(&files));
    let imports = |alias: &str| -> Vec<PyStr> {
        files
            .iter()
            .take(_IMPORT_HINT_LIMIT as usize)
            .map(|item| {
                pycat!(
                    "from ",
                    _copyable_path(item),
                    format!(" import {kind} {called}{alias}")
                )
            })
            .collect()
    };
    if _binds(ast, modules, path, called) {
        // An import of the name under a kind that the target does not export is refused
        // (PIE-S2705): fixing its kind binds the declaration.
        if let Some(imported) =
            _imported_kind(ast, modules, path, called, kind, &targets, compilation)
        {
            return Some(pycat!(
                head,
                format!(
                    ", but this module imports it as {}: {advice}write {kind} {called}{then}",
                    _kinds_text(&[imported])
                )
            ));
        }
        // A declaration or another import holds the name, so only a renamed import binds it
        // (PIE-S2706).
        return Some(pycat!(
            head,
            format!(", a name this module already declares or imports: {advice}import it with "),
            PyStr::join(" or ", &imports(" as <name>")),
            ", then call <name>(...)"
        ));
    }
    Some(pycat!(
        head,
        format!(": {advice}import it with "),
        PyStr::join(" or ", &imports("")),
        then
    ))
}

/// The kind of the import of `called` from one of `targets` with which the module at `path`
/// binds the name under another kind than `kind`, the def or relationship they declare, when
/// that target does not export the import's kind under the name, so PIE-S2705 refuses it.
fn _imported_kind(
    ast: &Ast,
    modules: &[Arc<ProjectParsedInput>],
    path: Option<&PyStr>,
    called: &str,
    kind: &str,
    targets: &[&Arc<ProjectParsedInput>],
    compilation: Option<&ProjectPackageCompilation>,
) -> Option<ProjectSymbolKind> {
    let module = modules.iter().find(|module| Some(&module.path) == path)?;
    ast.get(module.script)
        .module_statements
        .iter()
        .find_map(|statement| {
            let ModuleStatement::ImportStatement(id) = statement else {
                return None;
            };
            let import = ast.get(*id);
            let target = _import_target_path(compilation, &module.path, &import.target);
            let target = targets
                .iter()
                .find(|item| item.path.as_str() == Some(target.as_str()))?;
            // An import that the target exports binds that declaration, so only a renamed import
            // binds the def or relationship then.
            let exports = |imported: &str| {
                ast.get(target.script)
                    .module_statements
                    .iter()
                    .any(|statement| {
                        let ModuleStatement::ExportStatement(id) = statement else {
                            return false;
                        };
                        ast.get(*id).items.iter().any(|item| {
                            let item = ast.get(*item);
                            item.declaration_kind.value() == imported && item.local_name == called
                        })
                    })
            };
            import
                .items
                .iter()
                .map(|item| ast.get(*item))
                .find(|item| {
                    item.exported_name == called
                        && item
                            .local_name
                            .as_deref()
                            .filter(|local| !local.is_empty())
                            .unwrap_or(&item.exported_name)
                            == called
                        && item.declaration_kind.value() != kind
                        && !exports(item.declaration_kind.value())
                })
                .map(|item| _eligible_export_kind(item.declaration_kind).1)
        })
}

/// py: `_project/module_graph.py:2375`
pub fn _binds(
    ast: &Ast,
    modules: &[std::sync::Arc<crate::_project::model::ProjectParsedInput>],
    path: Option<&pyvalue::PyStr>,
    name: &str,
) -> bool {
    modules
        .iter()
        .filter(|module| Some(&module.path) == path)
        .any(|module| {
            script_definitions(ast, module)
                .iter()
                .any(|definition| occ_def_name(ast, definition) == Some(name))
                || ast.get(module.script).module_statements.iter().any(
                    |statement| match statement {
                        ModuleStatement::ImportStatement(id) => {
                            ast.get(*id).items.iter().any(|item| {
                                let item = ast.get(*item);
                                item.local_name
                                    .as_deref()
                                    .filter(|local| !local.is_empty())
                                    .unwrap_or(&item.exported_name)
                                    == name
                            })
                        }
                        ModuleStatement::ExportStatement(_) => false,
                    },
                )
        })
}

/// py: `_project/module_graph.py:2396`
pub fn _at_collect_read(
    ast: &Ast,
    location: &std::sync::Arc<pietto_diag::errors::SourceLocation>,
    modules: &[std::sync::Arc<crate::_project::model::ProjectParsedInput>],
) -> bool {
    modules
        .iter()
        .filter(|module| Some(&module.path) == location.path.as_ref())
        .any(|module| {
            // `any` over the whole tuple: reading each definition alone finds the same reads.
            script_definitions(ast, module).iter().any(|definition| {
                relation_read_expressions(ast, occ_def_raw(definition))
                    .into_iter()
                    .any(|read| {
                        matches!(read, RelationReadExpression::CollectRelationExpr(_))
                            && *_location(
                                ast.node(read.raw()).span().expect("a read has a span"),
                                &module.path,
                            ) == **location
                    })
            })
        })
}

/// py: `_project/module_graph.py:2410`; native: `compilation`, in which each import's target
/// resolves to the module it requests (PC3).
pub fn _importers(
    ast: &Ast,
    modules: &[std::sync::Arc<crate::_project::model::ProjectParsedInput>],
    path: Option<&pyvalue::PyStr>,
    compilation: Option<&ProjectPackageCompilation>,
) -> std::collections::BTreeSet<PyStr> {
    let mut imported_by: HashMap<String, BTreeSet<&PyStr>> = HashMap::new();
    for module in modules {
        for statement in &ast.get(module.script).module_statements {
            if let ModuleStatement::ImportStatement(id) = statement {
                imported_by
                    .entry(_import_target_path(
                        compilation,
                        &module.path,
                        &ast.get(*id).target,
                    ))
                    .or_default()
                    .insert(&module.path);
            }
        }
    }
    let mut found = BTreeSet::new();
    let mut pending: Vec<&PyStr> = path.into_iter().collect();
    while let Some(next) = pending.pop() {
        // An import target is source text: a path that is not UTF-8 has no importer.
        let importers = next.as_str().and_then(|next| imported_by.get(next));
        for importer in importers.into_iter().flatten() {
            if found.insert((*importer).clone()) {
                pending.push(importer);
            }
        }
    }
    found
}

/// What the module at `path` writes after `from` to import from the module at `of`; `None` where
/// that would close a cycle (PIE-S2703), no import spells it or no file holds the module.
#[must_use]
pub fn import_path(
    ast: &Ast,
    modules: &[Arc<ProjectParsedInput>],
    path: &PyStr,
    of: &PyStr,
    compilation: Option<&ProjectPackageCompilation>,
) -> Option<String> {
    if *path == REQUEST_MODULE
        || _importers(ast, modules, Some(path), compilation).contains(of)
        || !_spellable(of)
    {
        return None;
    }
    let target = spelled(compilation, Some(path), of)?;
    _copyable_path(&target).as_str().map(str::to_owned)
}

/// py: `_project/module_graph.py:2430`
pub fn _listed(items: &[PyStr]) -> PyStr {
    let limit = _IMPORT_HINT_LIMIT as usize;
    if items.len() > limit {
        let shown = &items[..limit];
        return pycat!(
            PyStr::join(", ", shown),
            format!(" and {} more", items.len() - shown.len())
        );
    }
    match items {
        [item] => item.clone(),
        [head @ .., last] => pycat!(PyStr::join(", ", head), " and ", last),
        [] => panic!("IndexError: tuple index out of range"),
    }
}
