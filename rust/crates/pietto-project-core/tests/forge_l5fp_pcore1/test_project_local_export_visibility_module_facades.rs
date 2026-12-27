//! `tests/test_project_local_export_visibility_module_facades.py`: the export carriers and
//! facades of `module_exports`, built by hand from parsed scripts. Rows of this lane only.

use std::collections::BTreeSet;
use std::hash::{BuildHasher, RandomState};
use std::sync::Arc;

use pietto_ast::ast_nodes::{Ast, Id, ModuleStatement, Script, Span};
use pietto_diag::errors::StrOrPath;
use pietto_project_core::_project::model::{
    ProjectInput, ProjectNominalDeclarationIdentity, ProjectParsedInput, ProjectSymbolKind as K,
    ProjectSymbolNamespace as N,
};
use pietto_project_core::_project::module_carrier::{
    ProjectCompilationMode, ProjectLogicalModule, ProjectModuleIdentity,
};
use pietto_project_core::_project::module_catalog::_build_project_module_catalog_set;
use pietto_project_core::_project::module_exports::{
    _build_project_module_export_surface_set, ProjectImportedBindingCandidateProof,
    ProjectImportedExportCandidate, ProjectModuleExportEntry, ProjectModuleExportEntryOrigin,
    ProjectModuleExportIssue, ProjectModuleExportIssueStatus as Status, ProjectModuleExportSurface,
    ProjectModuleExportSurfaceSet,
};
use pietto_project_core::py::ProjectDeclarationOccurrenceOrProjectImportedExportCandidate as ResolvedFrom;
use pyvalue::PyStr;

/// `_parsed(source, path=path)` into `ast` (asserted free of diagnostics).
fn parsed(ast: &mut Ast, source: &str, path: &str) -> Id<Script> {
    let path = PyStr::from(path);
    let result = pietto_syntax::parser_api::parse_source(source, Some(StrOrPath::Str(&path)));
    assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
    let script = result.ast.expect("a script");
    let offset = ast.append(result.nodes);
    script.rebased(offset)
}

/// `_module(source, path=path, position=position)` (explicit modules, parsed).
fn module(ast: &mut Ast, source: &str, path: &str, position: i64) -> Arc<ProjectLogicalModule> {
    let script = parsed(ast, source, path);
    Arc::new(ProjectLogicalModule {
        compilation_mode: ProjectCompilationMode::ExplicitModules,
        path: PyStr::from(path),
        position,
        project_input: Arc::new(ProjectInput {
            path: PyStr::from(path),
            status: "selected".to_owned(),
        }),
        parsed_input: Some(Arc::new(ProjectParsedInput {
            path: PyStr::from(path),
            script,
            written: script,
            scalar_callables: Vec::new(),
            exported_defs: Vec::new(),
            exported_relationships: Vec::new(),
            constants: Vec::new(),
            models: Vec::new(),
            imported_relationships: Vec::new(),
            imported_models: Vec::new(),
            model_reads: Default::default(),
            imported_nodes: BTreeSet::new(),
            def_calls: BTreeSet::new(),
            def_bodies: Vec::new(),
            rule_texts: BTreeSet::new(),
            existence_generators: Vec::new(),
            existence_values: Vec::new(),
            authored_script: None,
            callable_view: false,
        })),
    })
}

/// `_surfaces(*modules, candidates=candidates)`.
fn surfaces(
    ast: &mut Ast,
    modules: &[Arc<ProjectLogicalModule>],
    candidates: &[Arc<ProjectImportedExportCandidate>],
) -> Arc<ProjectModuleExportSurfaceSet> {
    let catalogs = _build_project_module_catalog_set(ast, modules).expect("catalogs");
    _build_project_module_export_surface_set(ast, &catalogs, candidates).expect("surfaces")
}

/// `_one_surface(source, candidates=candidates)`.
fn one_surface(
    ast: &mut Ast,
    source: &str,
    candidates: &[Arc<ProjectImportedExportCandidate>],
) -> Arc<ProjectModuleExportSurface> {
    let module = module(ast, source, "main.pietto", 0);
    let result = surfaces(ast, &[module], candidates);
    assert_eq!(result.surfaces.len(), 1);
    result.surfaces[0].clone()
}

/// `_identity(module_path=..., namespace=..., declaration_kind=..., declared_name=...)`.
fn identity(
    module_path: &str,
    namespace: N,
    declaration_kind: K,
    declared_name: &str,
) -> Arc<ProjectNominalDeclarationIdentity> {
    Arc::new(ProjectNominalDeclarationIdentity {
        module_path: PyStr::from(module_path),
        namespace,
        declaration_kind,
        declared_name: declared_name.to_owned(),
    })
}

/// `_candidate(namespace=..., declaration_kind=..., local_name=..., target=...)` (unvalidated:
/// the caller runs `__post_init__`).
fn candidate(
    namespace: N,
    declaration_kind: K,
    local_name: &str,
    target: Option<Arc<ProjectNominalDeclarationIdentity>>,
) -> ProjectImportedExportCandidate {
    ProjectImportedExportCandidate {
        owning_module_path: PyStr::from("main.pietto"),
        namespace,
        declaration_kind,
        local_binding_name: local_name.to_owned(),
        target_identity: target
            .unwrap_or_else(|| identity("library.pietto", namespace, declaration_kind, "Original")),
        proof: ProjectImportedBindingCandidateProof::ExplicitNamedImport,
        module_statement_position: 0,
        item_position: 0,
        source_span: Span {
            path: Some(Arc::new(PyStr::from("main.pietto"))),
            line: 1,
            column: 1,
            end_line: 2,
            end_column: 19,
            occurrence: 0,
        },
    }
}

/// `_candidate()` (validated).
fn default_candidate() -> Arc<ProjectImportedExportCandidate> {
    let made = candidate(N::Type, K::Shape, "Imported", None);
    made.__post_init__().expect("a candidate");
    Arc::new(made)
}

fn issue(
    status: Status,
    request: &Arc<pietto_project_core::_project::module_exports::ProjectModuleExportRequest>,
    local_occurrences: Vec<
        Arc<pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence>,
    >,
    imported_candidates: Vec<Arc<ProjectImportedExportCandidate>>,
) -> Result<(), pyvalue::PyError> {
    ProjectModuleExportIssue {
        status,
        request: request.clone(),
        local_occurrences,
        imported_candidates,
        prior_requests: Vec::new(),
    }
    .__post_init__()
}

/// tests/test_project_local_export_visibility_module_facades.py::test_export_carrier_constructors_reject_wrong_types_and_inconsistent_values
///
/// Type-enforced: `replace(request, namespace="type")` (`ProjectSymbolNamespace`).
#[test]
fn test_export_carrier_constructors_reject_wrong_types_and_inconsistent_values() {
    let mut ast = Ast::new();
    let surface = one_surface(
        &mut ast,
        "type Shared = Int\nexport (\n    type Shared)\n",
        &[],
    );
    let request = surface.requests[0].clone();
    let entry = &*surface.entries[0];
    let ResolvedFrom::ProjectDeclarationOccurrence(occurrence) = &entry.resolved_from else {
        panic!("a local occurrence")
    };
    assert_py_err!(
        replace!(&*request => &ast; owning_module_path = PyStr::from("../main.pietto")),
        ValueError
    );
    assert_py_err!(
        replace!(&*request => &ast; local_name = "Other".to_owned()),
        ValueError
    );
    assert_py_err!(
        candidate(N::Type, K::Constraint, "Imported", None).__post_init__(),
        ValueError
    );
    assert_py_err!(
        replace!(entry; exposed_name = "Other".to_owned()),
        ValueError
    );
    let wrong_identity = identity("main.pietto", N::Type, K::Enum, "Shared");
    let mut wrong_occurrence = (**occurrence).clone();
    wrong_occurrence.identity = wrong_identity.clone();
    assert_py_err!(
        replace!(entry;
            target_identity = wrong_identity,
            resolved_from = ResolvedFrom::ProjectDeclarationOccurrence(Arc::new(wrong_occurrence)),
        ),
        ValueError
    );
    assert_py_err!(
        ProjectModuleExportEntry {
            owning_module_path: PyStr::from("main.pietto"),
            namespace: N::Type,
            declaration_kind: K::TypeAlias,
            exposed_name: "Shared".to_owned(),
            origin: ProjectModuleExportEntryOrigin::ExplicitReexport,
            target_identity: occurrence.identity.clone(),
            request: request.clone(),
            resolved_from: ResolvedFrom::ProjectDeclarationOccurrence(occurrence.clone()),
        }
        .__post_init__(),
        TypeError
    );
    let reexport = one_surface(
        &mut ast,
        "export (\n    shape Imported)\n",
        &[default_candidate()],
    )
    .entries[0]
        .clone();
    let ResolvedFrom::ProjectImportedExportCandidate(imported) = &reexport.resolved_from else {
        panic!("an imported candidate")
    };
    let mut renamed = (**imported).clone();
    renamed.local_binding_name = "Other".to_owned();
    assert!(renamed.__post_init__().is_ok());
    assert_py_err!(
        replace!(&*reexport; resolved_from = ResolvedFrom::ProjectImportedExportCandidate(Arc::new(renamed))),
        ValueError
    );
    assert_py_err!(
        issue(
            Status::AmbiguousCandidateSet,
            &request,
            Vec::new(),
            Vec::new()
        ),
        ValueError
    );
    assert_py_err!(
        issue(
            Status::UnresolvedExportBinding,
            &request,
            vec![occurrence.clone()],
            Vec::new()
        ),
        ValueError
    );
    let ambiguous_local = one_surface(
        &mut ast,
        "shape Shared:\n    id: Int\nshape Shared:\n    id: Int\nexport (\n    shape Shared)\n",
        &[],
    );
    let foreign = candidate(
        N::Type,
        K::Shape,
        "Shared",
        Some(identity(
            "library.pietto",
            N::Relation,
            K::Source,
            "Original",
        )),
    );
    assert_py_err!(
        foreign.__post_init__().and_then(|()| issue(
            Status::IneligibleOrInconsistentCandidate,
            &ambiguous_local.requests[0],
            ambiguous_local.issues[0].local_occurrences.clone(),
            vec![Arc::new(foreign.clone())],
        )),
        ValueError
    );
}

/// tests/test_project_local_export_visibility_module_facades.py::test_requests_entries_issues_and_lookup_results_are_immutable_tuples
///
/// Type-enforced: `type(...) is tuple` and `FrozenInstanceError` (`Vec` fields behind `Arc`; the
/// lookups return `Vec`).
#[test]
fn test_requests_entries_issues_and_lookup_results_are_immutable_tuples() {
    let mut ast = Ast::new();
    let surface = one_surface(
        &mut ast,
        "type Shared = Int\nexport (\n    type Shared,\n    type Missing)\n",
        &[],
    );
    let found: Vec<Arc<ProjectModuleExportEntry>> =
        surface.find_namespace_kind_name(N::Type, K::TypeAlias, "Shared");
    assert_eq!(found, surface.entries);
    let by_identity: Vec<Arc<ProjectModuleExportEntry>> =
        surface.find_target_identity(&surface.entries[0].target_identity);
    assert_eq!(by_identity, surface.entries);
    let ordered = one_surface(
        &mut ast,
        "type First = Int\ntype Second = Int\nexport (\n    type First,\n    type Second)\n",
        &[],
    );
    let reversed: Vec<_> = ordered.entries.iter().rev().cloned().collect();
    assert_py_err!(replace!(&*ordered => &ast; entries = reversed), ValueError);
    let doubled = vec![ordered.entries[0].clone(), ordered.entries[0].clone()];
    assert_py_err!(replace!(&*ordered => &ast; entries = doubled), ValueError);
    let duplicate_missing = one_surface(
        &mut ast,
        "export (\n    shape Missing)\nexport (\n    shape Missing)\n",
        &[],
    );
    let statuses: Vec<Status> = duplicate_missing.issues.iter().map(|i| i.status).collect();
    assert_eq!(
        statuses,
        [
            Status::UnresolvedExportBinding,
            Status::DuplicateSourceRequest,
            Status::UnresolvedExportBinding,
        ]
    );
    let issues = &duplicate_missing.issues;
    let reordered = vec![issues[0].clone(), issues[2].clone(), issues[1].clone()];
    assert_py_err!(
        replace!(&*duplicate_missing => &ast; issues = reordered),
        ValueError
    );
}

/// tests/test_project_local_export_visibility_module_facades.py::test_facade_and_facade_set_are_frozen_slotted_value_equal_hashable_and_ordered
///
/// Type-enforced: `is_dataclass`, no `__dict__` and `FrozenInstanceError` (a Rust struct behind
/// `Arc`). Value equality and hashing are the derived `Eq`/`Hash`: Python compares the scripts
/// by value, so each set is built in its own arena (equal sources give equal node ids).
#[test]
fn test_facade_and_facade_set_are_frozen_slotted_value_equal_hashable_and_ordered() {
    let build = || {
        let mut ast = Ast::new();
        let a = module(
            &mut ast,
            "type A = Int\nexport (\n    type A)\n",
            "a.pietto",
            0,
        );
        let b = module(&mut ast, "type B = Text\n", "b.pietto", 1);
        surfaces(&mut ast, &[a, b], &[])
    };
    let (first, second) = (build(), build());
    assert_eq!(first, second);
    let hasher = RandomState::new();
    assert_eq!(hasher.hash_one(&*first), hasher.hash_one(&*second));
    let paths: Vec<&PyStr> = first.surfaces.iter().map(|s| &s.module.path).collect();
    assert_eq!(paths, [&PyStr::from("a.pietto"), &PyStr::from("b.pietto")]);
}

/// tests/test_project_local_export_visibility_module_facades.py::test_candidate_seam_never_traverses_facades_import_targets_or_transitive_exports
///
/// The Python test makes `Path.open` raise; the builder takes no path or reader
/// (`_build_project_module_export_surface_set(ast, catalogs, candidates)`) and its module never
/// names `std::fs`. Type-enforced: `not hasattr(surface, "graph" | "cycles")` (struct fields).
#[test]
fn test_candidate_seam_never_traverses_facades_import_targets_or_transitive_exports() {
    let mut ast = Ast::new();
    let module = module(
        &mut ast,
        "from \"does/not/exist.pietto\" import (\n    shape Remote as Imported)\nexport (\n    shape Imported)\n",
        "main.pietto",
        0,
    );
    let script = module.parsed_input.as_ref().expect("parsed").script;
    let ModuleStatement::ImportStatement(statement) = ast.get(script).module_statements[0] else {
        panic!("an import")
    };
    let item = ast.get(statement).items[0];
    let mut seam = candidate(N::Type, K::Shape, "Imported", None);
    seam.module_statement_position = 0;
    seam.source_span = ast.get(item).span.clone();
    seam.__post_init__().expect("a candidate");
    let seam = Arc::new(seam);
    let surface = surfaces(&mut ast, &[module], std::slice::from_ref(&seam)).surfaces[0].clone();
    assert_eq!(surface.entries[0].target_identity, seam.target_identity);
    let source = include_str!("../../src/_project/module_exports.rs");
    assert!(!source.contains("std::fs") && !source.contains("File::"));
}

/// native: `find_module_path` returns what a scan of the set returns, the same facades in its
/// order: repeated paths and a path that is no module identity included.
#[test]
fn test_facade_set_lookup_returns_what_a_scan_of_the_set_returns() {
    const PATHS: [&str; 4] = ["a.pietto", "b.pietto", "d/c.pietto", "plain"];
    let mut ast = Ast::new();
    let mut state = 7_u64;
    let mut next = |below: usize| {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((state >> 33) % below as u64) as usize
    };
    let mut repeated_paths = 0;
    for _ in 0..300 {
        let mut facades = Vec::new();
        for position in 0..next(6) as i64 {
            facades.push(Arc::new(ProjectModuleExportSurface {
                module: module(&mut ast, "type A = Int\n", PATHS[next(4)], position),
                requests: Vec::new(),
                entries: Vec::new(),
                issues: Vec::new(),
            }));
        }
        let mut set = ProjectModuleExportSurfaceSet::new(facades);
        // The lookup reads its map: a scan of the emptied list finds nothing.
        let facades = std::mem::take(&mut set.surfaces);
        for path in PATHS.iter().chain(&["missing.pietto"]) {
            let path = PyStr::from(*path);
            let is_module = ProjectModuleIdentity::new(&path).is_ok();
            let scanned: Vec<_> = (facades.iter())
                .filter(|facade| is_module && facade.module.path == path)
                .collect();
            let found = set.find_module_path(&path);
            assert_eq!(found.len(), scanned.len());
            assert!(found.iter().zip(scanned).all(|(a, b)| Arc::ptr_eq(a, b)));
            repeated_paths += usize::from(found.len() > 1);
        }
    }
    assert!(repeated_paths > 100, "{repeated_paths} repeated paths");
}
