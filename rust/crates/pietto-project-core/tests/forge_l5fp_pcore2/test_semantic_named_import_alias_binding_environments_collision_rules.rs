//! `tests/test_semantic_named_import_alias_binding_environments_collision_rules.py`: the binding
//! carriers' validators, the environments' collision evidence and their lookups.

use std::sync::Arc;

use pietto_project_core::_project::model::{
    ProjectSemanticResult, ProjectSymbolKind, ProjectSymbolNamespace,
};
use pietto_project_core::_project::module_bindings::{
    ProjectImportedBindingIdentity, ProjectModuleBindingEnvironment,
    ProjectModuleBindingEnvironmentSet, ProjectModuleBindingIssue, ProjectModuleBindingIssueStatus,
    ProjectModuleImportRequest, ProjectResolvedImportedBinding,
};
use pyvalue::PyStr;

use super::common::configured;
use crate::forge::{Project, Stages};

const SIX_KIND_SOURCE: &str = "type Email = Text\nenum Status:\n    active\n    inactive\nshape Customer:\n    id: UUID\nsource customers: Customer = postgres.table(\"public.customers\")\ntable CustomerTable:\n    from customers\n    select:\n        id\nquery CustomerQuery:\n    from CustomerTable\n    select:\n        id\n";
const SIX_KIND_EXPORTS: &str = "export (\n    type Email,\n    enum Status,\n    shape Customer,\n    source customers,\n    table CustomerTable,\n    query CustomerQuery)\n";
const SIX_KIND_IMPORTS: &str = "from \"library.pietto\" import (\n    type Email,\n    enum Status,\n    shape Customer,\n    source customers,\n    table CustomerTable,\n    query CustomerQuery)\n";

/// `_simple_semantic(tmp_path, main_source, library_source=...)` (schema 2).
fn simple_semantic(
    name: &str,
    main: &str,
    library: Option<&str>,
) -> (Stages, Arc<ProjectSemanticResult>) {
    let library = library.map_or_else(
        || format!("{SIX_KIND_SOURCE}{SIX_KIND_EXPORTS}"),
        str::to_owned,
    );
    let config = configured(2);
    Project::new(
        name,
        &[
            ("pietto.toml", config.as_str()),
            ("library.pietto", library.as_str()),
            ("main.pietto", main),
        ],
    )
    .semantic()
}

/// `_required_bindings(semantic)`.
fn required_bindings(semantic: &ProjectSemanticResult) -> Arc<ProjectModuleBindingEnvironmentSet> {
    semantic.module_bindings.clone().expect("module bindings")
}

/// `_environment(semantic, path)`.
fn environment_of(
    semantic: &ProjectSemanticResult,
    path: &str,
) -> Arc<ProjectModuleBindingEnvironment> {
    let matches = required_bindings(semantic).find_module_path(&PyStr::from(path));
    assert_eq!(matches.len(), 1);
    matches[0].clone()
}

/// The test's `resolved_binding(semantic_result, request)`: a resolved binding that picks the
/// request's exact target entry (a forged winner).
fn resolved_binding(
    semantic: &ProjectSemanticResult,
    request: &Arc<ProjectModuleImportRequest>,
) -> Arc<ProjectResolvedImportedBinding> {
    let exports = semantic.module_exports.as_ref().expect("module exports");
    let surface =
        exports.find_module_path(&PyStr::from(request.target_module_path.as_str()))[0].clone();
    let entry = (surface.entries.iter())
        .find(|entry| {
            entry.exposed_name == request.exported_name
                && entry.namespace == request.identity.namespace
                && entry.declaration_kind == request.identity.declaration_kind
        })
        .expect("a target entry")
        .clone();
    Arc::new(ProjectResolvedImportedBinding {
        identity: request.identity.clone(),
        target_module_path: PyStr::from(request.target_module_path.as_str()),
        target_identity: entry.target_identity.clone(),
        request: request.clone(),
        resolved_entry: entry,
    })
}

/// tests/test_semantic_named_import_alias_binding_environments_collision_rules.py::test_binding_carrier_constructors_reject_wrong_types_and_identity_rewrites
#[test]
fn test_binding_carrier_constructors_reject_wrong_types_and_identity_rewrites() {
    let (stages, semantic) = simple_semantic("carriers", SIX_KIND_IMPORTS, None);
    let environment = environment_of(&semantic, "main.pietto");
    let binding = environment.bindings[0].clone();
    let identity = ProjectImportedBindingIdentity {
        owning_module_path: PyStr::from("main.pietto"),
        namespace: ProjectSymbolNamespace::Callable,
        declaration_kind: ProjectSymbolKind::Constraint,
        local_binding_name: "bad".to_owned(),
    };
    assert_py_err!(identity.__post_init__(), ValueError);
    assert_py_err!(
        replace!(&*binding; target_module_path = PyStr::from("main.pietto")),
        ValueError,
        "exact identities"
    );
    assert_py_err!(
        replace!(&*environment => &stages.ast, None; bindings = Vec::new(), issues = Vec::new()),
        ValueError,
        "resolution outcome"
    );
    assert_py_err!(
        replace!(&*required_bindings(&semantic) => &stages.ast; imported_export_candidates = Vec::new()),
        ValueError,
        "exact Slice 6 candidates"
    );

    let (local_stages, local_semantic) = simple_semantic(
        "local-collision",
        "shape Local:\n    id: Int\nshape Other:\n    id: Int\nfrom \"library.pietto\" import (\n    shape Customer as Local)\n",
        None,
    );
    let local_collision = environment_of(&local_semantic, "main.pietto");
    let forged_local_winner = resolved_binding(&local_semantic, &local_collision.requests[0]);
    assert_py_err!(
        replace!(&*local_collision => &local_stages.ast, None; bindings = vec![forged_local_winner], issues = Vec::new()),
        ValueError,
        "collision"
    );
    let owner_catalog = (local_semantic.module_catalogs.as_ref().expect("catalogs"))
        .find_module_path(&PyStr::from("main.pietto"))[0]
        .clone();
    let other_occurrence = (owner_catalog.occurrences.iter())
        .find(|occurrence| occurrence.identity.declared_name == "Other")
        .expect("Other")
        .clone();
    let local_issue = local_collision.issues[0].clone();
    assert_py_err!(
        replace!(&*local_issue; local_occurrences = vec![other_occurrence]),
        ValueError,
        "importing binding"
    );
    let library_surface = (local_semantic.module_exports.as_ref().expect("exports"))
        .find_module_path(&PyStr::from("library.pietto"))[0]
        .clone();
    assert_py_err!(
        replace!(&*local_issue; target_surfaces = vec![library_surface]),
        ValueError,
        "prove its status"
    );

    let (import_stages, import_semantic) = simple_semantic(
        "import-collision",
        "from \"library.pietto\" import (\n    shape Customer as Shared,\n    type Email as Shared)\n",
        None,
    );
    let import_collision = environment_of(&import_semantic, "main.pietto");
    let forged_import_winner = resolved_binding(&import_semantic, &import_collision.requests[0]);
    let second_request_issues: Vec<_> = (import_collision.issues.iter())
        .filter(|issue| issue.request == import_collision.requests[1])
        .cloned()
        .collect();
    assert_py_err!(
        replace!(&*import_collision => &import_stages.ast, None; bindings = vec![forged_import_winner], issues = second_request_issues),
        ValueError,
        "collisions require exact evidence"
    );
}

/// tests/test_semantic_named_import_alias_binding_environments_collision_rules.py::test_environment_values_lookups_and_collections_are_immutable
///
/// The tuple / `MappingProxyType` / `FrozenInstanceError` assertions are type-enforced: the
/// carriers sit behind `Arc` (no `Cell`/`RefCell`/`Mutex`/atomic field), `_bindings_by_identity`
/// is filled once by `__post_init__`; the lookup's positive result is ported.
#[test]
fn test_environment_values_lookups_and_collections_are_immutable() {
    let (_stages, semantic) = simple_semantic(
        "immutable",
        "from \"library.pietto\" import (\n    shape Customer)\n",
        None,
    );
    let environment = environment_of(&semantic, "main.pietto");
    let binding = &environment.bindings[0];
    let found = environment.find_identity(&binding.identity);
    assert_eq!(found.len(), 1);
    assert!(Arc::ptr_eq(&found[0], binding));
}

/// tests/test_semantic_named_import_alias_binding_environments_collision_rules.py::test_namespace_or_kind_disagreement_retains_inconsistent_facade_issue
#[test]
fn test_namespace_or_kind_disagreement_retains_inconsistent_facade_issue() {
    let library = "shape Shared:\n    id: Int\nshape Row:\n    id: Int\nsource rows: Row = postgres.table(\"public.rows\")\nquery Shared:\n    from rows\n    select:\n        id\nexport (\n    query Shared)\n";
    let (_stages, semantic) = simple_semantic(
        "facade",
        "from \"library.pietto\" import (\n    shape Shared)\n",
        Some(library),
    );
    let environment = environment_of(&semantic, "main.pietto");
    let issue = environment.issues[0].clone();
    assert_eq!(
        issue.status,
        ProjectModuleBindingIssueStatus::InconsistentTargetFacade
    );
    let entries: Vec<_> = issue
        .target_entries
        .iter()
        .map(|entry| entry.declaration_kind)
        .collect();
    assert_eq!(entries, [ProjectSymbolKind::Query]);
    let occurrences: Vec<_> = (issue.target_occurrences.iter())
        .map(|occurrence| occurrence.identity.declaration_kind)
        .collect();
    assert_eq!(
        occurrences,
        [ProjectSymbolKind::Shape, ProjectSymbolKind::Query]
    );
    let forged = ProjectModuleBindingIssue {
        status: ProjectModuleBindingIssueStatus::PrivateOrUnexportedDeclaration,
        request: issue.request.clone(),
        target_surfaces: issue.target_surfaces.clone(),
        target_entries: Vec::new(),
        target_occurrences: vec![issue.target_occurrences[0].clone()],
        local_occurrences: Vec::new(),
        competing_requests: Vec::new(),
        prior_requests: Vec::new(),
    };
    assert_py_err!(forged.__post_init__(), ValueError, "prove its status");
}
