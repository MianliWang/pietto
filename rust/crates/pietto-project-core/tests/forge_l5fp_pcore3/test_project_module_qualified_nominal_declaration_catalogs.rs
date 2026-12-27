//! `tests/test_project_module_qualified_nominal_declaration_catalogs.py`: nominal declaration
//! identities, occurrences and module catalogs built by hand from parsed scripts.

use std::collections::BTreeSet;
use std::sync::Arc;

use pietto_ast::ast_nodes::{Ast, Id, Script};
use pietto_diag::errors::StrOrPath;
use pietto_project_core::_project::model::{
    ProjectInput, ProjectNominalDeclarationIdentity, ProjectParsedInput, ProjectSymbolKind,
    ProjectSymbolNamespace,
};
use pietto_project_core::_project::module_carrier::{
    ProjectCompilationMode, ProjectLogicalModule, ProjectModuleIdentity,
};
use pietto_project_core::_project::module_catalog::{
    _build_project_module_catalog_set, ProjectDeclarationOccurrence, ProjectModuleCatalog,
    ProjectModuleCatalogSet,
};
use pietto_project_core::py::DefinitionOrValuesRelationDefEtcab6652 as OccDef;
use pietto_syntax::parser_api::parse_source;
use pyvalue::PyStr;

const SOURCE: &str = "type Shared = Int\n";

/// `_parsed(source, path=path)` into `ast` (asserted free of diagnostics).
fn parsed(ast: &mut Ast, source: &str, path: &str) -> Id<Script> {
    let path = PyStr::from(path);
    let result = parse_source(source, Some(StrOrPath::Str(&path)));
    assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
    let script = result.ast.expect("a script");
    let offset = ast.append(result.nodes);
    script.rebased(offset)
}

/// `_module(source, path=..., position=..., mode=..., parsed=...)`.
fn module(
    ast: &mut Ast,
    source: &str,
    path: &str,
    position: i64,
    mode: ProjectCompilationMode,
    is_parsed: bool,
) -> Arc<ProjectLogicalModule> {
    let parsed_input = is_parsed.then(|| {
        let script = parsed(ast, source, path);
        Arc::new(ProjectParsedInput {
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
        })
    });
    Arc::new(ProjectLogicalModule {
        compilation_mode: mode,
        path: PyStr::from(path),
        position,
        project_input: Arc::new(ProjectInput {
            path: PyStr::from(path),
            status: "selected".to_owned(),
        }),
        parsed_input,
    })
}

fn explicit(ast: &mut Ast, path: &str, position: i64) -> Arc<ProjectLogicalModule> {
    module(
        ast,
        SOURCE,
        path,
        position,
        ProjectCompilationMode::ExplicitModules,
        true,
    )
}

/// `_identity(module_path=..., declared_name=...)` (namespace TYPE, kind TYPE_ALIAS).
fn identity(
    module_path: &str,
    declared_name: &str,
) -> Result<ProjectNominalDeclarationIdentity, pyvalue::PyError> {
    ProjectNominalDeclarationIdentity::new(
        &PyStr::from(module_path),
        ProjectSymbolNamespace::Type,
        ProjectSymbolKind::TypeAlias,
        declared_name,
    )
}

fn shared() -> Arc<ProjectNominalDeclarationIdentity> {
    Arc::new(identity("main.pietto", "Shared").expect("an identity"))
}

/// `ProjectDeclarationOccurrence(identity=..., module_position=..., declaration_position=...,
/// definition=...)`.
fn occurrence(
    identity: Arc<ProjectNominalDeclarationIdentity>,
    module_position: i64,
    declaration_position: i64,
    definition: OccDef,
) -> ProjectDeclarationOccurrence {
    ProjectDeclarationOccurrence {
        identity,
        module_position,
        declaration_position,
        definition,
        let_position: None,
        authored_block: None,
        table_function: None,
        unnest: None,
        unnest_position: None,
    }
}

fn first_definition(ast: &Ast, script: Id<Script>) -> OccDef {
    OccDef::Definition(ast.get(script).definitions[0])
}

/// `ProjectModuleCatalog(module=module, occurrences=occurrences)` (other fields empty).
fn catalog(
    module: &Arc<ProjectLogicalModule>,
    occurrences: Vec<Arc<ProjectDeclarationOccurrence>>,
) -> ProjectModuleCatalog {
    ProjectModuleCatalog {
        module: Arc::clone(module),
        occurrences,
        lets: Vec::new(),
        table_functions: Vec::new(),
        unnests: Vec::new(),
        _relation_owners: Vec::new(),
    }
}

/// tests/test_project_module_qualified_nominal_declaration_catalogs.py::test_empty_catalog_set_and_lookup_results_are_exact_immutable_empty_tuples
///
/// type-enforced: frozen assignment, and `find_identity("Shared")`'s `TypeError`
/// (`&ProjectNominalDeclarationIdentity`).
#[test]
fn test_empty_catalog_set_and_lookup_results_are_exact_immutable_empty_tuples() {
    let catalogs = ProjectModuleCatalogSet::new(Vec::new());
    catalogs.__post_init__().expect("an empty set");
    assert!(
        catalogs
            .find_module_path(&PyStr::from("missing.pietto"))
            .is_empty()
    );
    assert!(catalogs.find_identity(&shared()).is_empty());
}

/// tests/test_project_module_qualified_nominal_declaration_catalogs.py::test_module_catalog_is_frozen_slotted_tuple_backed_and_retains_exact_owner
///
/// type-enforced: field list, slots, the tuple-backed `occurrences` (`Vec`) and frozen assignment.
#[test]
fn test_module_catalog_is_frozen_slotted_tuple_backed_and_retains_exact_owner() {
    let mut ast = Ast::new();
    let module = explicit(&mut ast, "main.pietto", 0);
    let set =
        _build_project_module_catalog_set(&mut ast, std::slice::from_ref(&module)).expect("a set");
    let catalog = &set.catalogs[0];
    assert!(Arc::ptr_eq(&catalog.module, &module));
    assert_eq!(catalog.module_path(), PyStr::from("main.pietto"));
    assert_eq!(catalog.occurrences.len(), 1);
}

/// tests/test_project_module_qualified_nominal_declaration_catalogs.py::test_module_catalog_rejects_wrong_mode_unparsed_owner_and_incomplete_or_misordered_occurrences
#[test]
fn test_module_catalog_rejects_wrong_mode_unparsed_owner_and_incomplete_or_misordered_occurrences()
{
    let mut ast = Ast::new();
    let legacy = module(
        &mut ast,
        SOURCE,
        "main.pietto",
        0,
        ProjectCompilationMode::LegacyFlat,
        true,
    );
    assert_py_err!(catalog(&legacy, Vec::new()).__post_init__(&ast), ValueError);
    let unparsed = module(
        &mut ast,
        SOURCE,
        "main.pietto",
        0,
        ProjectCompilationMode::ExplicitModules,
        false,
    );
    assert_py_err!(
        catalog(&unparsed, Vec::new()).__post_init__(&ast),
        ValueError
    );
    let module = explicit(&mut ast, "main.pietto", 0);
    let set =
        _build_project_module_catalog_set(&mut ast, std::slice::from_ref(&module)).expect("a set");
    let valid = &set.catalogs[0];
    assert_py_err!(catalog(&module, Vec::new()).__post_init__(&ast), ValueError);
    let misplaced = Arc::new(ProjectDeclarationOccurrence {
        declaration_position: 1,
        ..(*valid.occurrences[0]).clone()
    });
    assert_py_err!(
        catalog(&module, vec![misplaced]).__post_init__(&ast),
        ValueError
    );
}

/// tests/test_project_module_qualified_nominal_declaration_catalogs.py::test_nominal_declaration_identity_is_exact_frozen_slotted_four_component_value
///
/// type-enforced: field list, slots and frozen assignment; equality and hash are Rust's derived
/// `Eq`/`Hash`.
#[test]
fn test_nominal_declaration_identity_is_exact_frozen_slotted_four_component_value() {
    use std::hash::{BuildHasher, RandomState};
    let (first, second) = (shared(), shared());
    assert_eq!(first, second);
    let hasher = RandomState::new();
    assert_eq!(hasher.hash_one(&*first), hasher.hash_one(&*second));
}

/// tests/test_project_module_qualified_nominal_declaration_catalogs.py::test_nominal_declaration_identity_preserves_exact_module_path_case_suffix_and_unicode
#[test]
fn test_nominal_declaration_identity_preserves_exact_module_path_case_suffix_and_unicode() {
    let values = [
        "models/Customer.pietto",
        "models/custo\u{301}mer.pietto",
        "models/cust\u{f3}mer.pietto",
    ];
    let identities: Vec<_> = (values.iter())
        .map(|value| identity(value, "Shared").expect("an identity"))
        .collect();
    let paths: Vec<_> = identities
        .iter()
        .map(|identity| identity.module_path.clone())
        .collect();
    assert_eq!(paths, values.map(PyStr::from));
    assert_eq!(
        identities
            .iter()
            .collect::<std::collections::HashSet<_>>()
            .len(),
        3
    );
    for invalid in ["", "/main.pietto", "../main.pietto", "main.sql"] {
        assert_py_err!(identity(invalid, "Shared"), ValueError);
    }
}

/// tests/test_project_module_qualified_nominal_declaration_catalogs.py::test_nominal_identity_and_occurrence_constructors_reject_wrong_exact_types_and_mismatches
///
/// type-enforced: a `str` namespace or kind (`ProjectSymbolNamespace`, `ProjectSymbolKind`), a
/// `str` identity (`Arc<ProjectNominalDeclarationIdentity>`) and `module_position=True` (`i64`).
#[test]
fn test_nominal_identity_and_occurrence_constructors_reject_wrong_exact_types_and_mismatches() {
    let mut ast = Ast::new();
    let script = parsed(&mut ast, SOURCE, "main.pietto");
    let definition = first_definition(&ast, script);
    assert_py_err!(identity("main.pietto", ""), ValueError);
    let other = Arc::new(identity("main.pietto", "Other").expect("an identity"));
    assert_py_err!(
        occurrence(other, 0, 0, definition.clone()).__post_init__(&ast),
        ValueError
    );
    occurrence(shared(), 0, 0, definition)
        .__post_init__(&ast)
        .expect("the matching identity");
}

/// tests/test_project_module_qualified_nominal_declaration_catalogs.py::test_occurrence_span_ast_object_positions_and_trust_payload_do_not_change_nominal_identity
#[test]
fn test_occurrence_span_ast_object_positions_and_trust_payload_do_not_change_nominal_identity() {
    use std::hash::{BuildHasher, RandomState};
    let mut ast = Ast::new();
    let first_script = parsed(&mut ast, SOURCE, "first.pietto");
    let second_script = parsed(&mut ast, SOURCE, "second.pietto");
    let (first, second) = (
        first_definition(&ast, first_script),
        first_definition(&ast, second_script),
    );
    let first_occurrence = occurrence(shared(), 0, 0, first.clone());
    let second_occurrence = occurrence(shared(), 9, 7, second.clone());
    first_occurrence.__post_init__(&ast).expect("first");
    second_occurrence.__post_init__(&ast).expect("second");
    assert_ne!(first, second);
    let span = |definition: &OccDef| {
        let OccDef::Definition(definition) = definition else {
            panic!("a definition")
        };
        ast.node(definition.raw()).span().cloned()
    };
    assert_ne!(span(&first), span(&second));
    assert_ne!(first_occurrence, second_occurrence);
    assert_eq!(first_occurrence.identity, second_occurrence.identity);
    let hasher = RandomState::new();
    assert_eq!(
        hasher.hash_one(&*first_occurrence.identity),
        hasher.hash_one(&*second_occurrence.identity)
    );
}

/// tests/test_project_module_qualified_nominal_declaration_catalogs.py::test_project_catalog_set_rejects_duplicate_module_paths_and_noncontiguous_or_missing_modules
#[test]
fn test_project_catalog_set_rejects_duplicate_module_paths_and_noncontiguous_or_missing_modules() {
    let mut ast = Ast::new();
    let misplaced = explicit(&mut ast, "main.pietto", 1);
    assert_py_err!(
        _build_project_module_catalog_set(&mut ast, &[misplaced]),
        ValueError
    );
    let same = [
        explicit(&mut ast, "same.pietto", 0),
        explicit(&mut ast, "same.pietto", 1),
    ];
    assert_py_err!(
        _build_project_module_catalog_set(&mut ast, &same),
        ValueError
    );
    let unparsed = module(
        &mut ast,
        SOURCE,
        "main.pietto",
        0,
        ProjectCompilationMode::ExplicitModules,
        false,
    );
    assert_py_err!(
        _build_project_module_catalog_set(&mut ast, &[unparsed]),
        ValueError
    );
    let first_module = explicit(&mut ast, "same.pietto", 0);
    let first = Arc::clone(
        &_build_project_module_catalog_set(&mut ast, std::slice::from_ref(&first_module))
            .expect("a set")
            .catalogs[0],
    );
    let second_module = explicit(&mut ast, "same.pietto", 1);
    let script = second_module.parsed_input.as_ref().expect("parsed").script;
    let second_occurrence = Arc::new(ProjectDeclarationOccurrence {
        module_position: 1,
        definition: first_definition(&ast, script),
        ..(*first.occurrences[0]).clone()
    });
    second_occurrence
        .__post_init__(&ast)
        .expect("an occurrence");
    let second = catalog(&second_module, vec![second_occurrence]);
    second.__post_init__(&ast).expect("a catalog");
    let set = ProjectModuleCatalogSet::new(vec![first, Arc::new(second)]);
    assert_py_err!(set.__post_init__(), ValueError);
}

/// native: `find_module_path` and `find_identity` return what a scan of the set returns, the same
/// catalogs and occurrences in its order: repeated paths, a path that is no module identity,
/// repeated identities and an identity under another catalog's path included.
#[test]
fn test_catalog_set_lookups_return_what_a_scan_of_the_set_returns() {
    const PATHS: [&str; 4] = ["a.pietto", "b.pietto", "d/c.pietto", "plain"];
    let mut ast = Ast::new();
    let mut state = 7_u64;
    let mut next = |below: usize| {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((state >> 33) % below as u64) as usize
    };
    let (mut repeated_paths, mut repeated_identities) = (0, 0);
    for _ in 0..300 {
        let mut catalogs = Vec::new();
        for position in 0..next(6) as i64 {
            let module = explicit(&mut ast, PATHS[next(4)], position);
            let script = module.parsed_input.as_ref().expect("parsed").script;
            let mut occurrences = Vec::new();
            for declaration in 0..next(4) as i64 {
                let named = identity(PATHS[next(3)], ["A", "B"][next(2)]).expect("an identity");
                let definition = first_definition(&ast, script);
                let found = occurrence(Arc::new(named), position, declaration, definition);
                occurrences.push(Arc::new(found));
            }
            catalogs.push(Arc::new(catalog(&module, occurrences)));
        }
        let mut set = ProjectModuleCatalogSet::new(catalogs);
        // The lookups read their maps: a scan of the emptied list finds nothing.
        let catalogs = std::mem::take(&mut set.catalogs);
        for path in PATHS.iter().chain(&["missing.pietto"]) {
            let path = PyStr::from(*path);
            let is_module = ProjectModuleIdentity::new(&path).is_ok();
            let scanned: Vec<_> = (catalogs.iter())
                .filter(|catalog| is_module && catalog.module.path == path)
                .collect();
            let found = set.find_module_path(&path);
            assert_eq!(found.len(), scanned.len());
            assert!(found.iter().zip(scanned).all(|(a, b)| Arc::ptr_eq(a, b)));
            repeated_paths += usize::from(found.len() > 1);
        }
        for path in &PATHS[..3] {
            for name in ["A", "B", "C"] {
                let wanted = identity(path, name).expect("an identity");
                let scanned: Vec<_> = (catalogs.iter())
                    .flat_map(|catalog| &catalog.occurrences)
                    .filter(|occurrence| *occurrence.identity == wanted)
                    .collect();
                let found = set.find_identity(&wanted);
                assert_eq!(found.len(), scanned.len());
                assert!(found.iter().zip(scanned).all(|(a, b)| Arc::ptr_eq(a, b)));
                repeated_identities += usize::from(found.len() > 1);
            }
        }
    }
    assert!(
        repeated_paths > 100 && repeated_identities > 100,
        "{repeated_paths} repeated paths, {repeated_identities} repeated identities"
    );
}
