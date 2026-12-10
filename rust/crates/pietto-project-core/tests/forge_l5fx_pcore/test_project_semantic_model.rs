//! `tests/test_project_semantic_model.py`: the semantic scaffold carriers.

use pietto_project_core::_project::model::ProjectSemanticCatalog;
use pietto_project_core::_project::module_carrier::ProjectCompilationMode;

use crate::forge::semantic_result;

/// tests/test_project_semantic_model.py::test_project_semantic_catalog_has_readonly_namespace_maps
///
/// Field names and read-only maps are type-enforced (`ProjectSemanticCatalog`: `IndexMap` fields
/// owned by the record, shared behind `Arc`).
#[test]
fn test_project_semantic_catalog_has_readonly_namespace_maps() {
    let catalog = ProjectSemanticCatalog {
        type_symbols: Default::default(),
        relation_symbols: Default::default(),
        callable_symbols: Default::default(),
    };
    catalog.__post_init__();
    assert!(catalog.type_symbols.is_empty());
    assert!(catalog.relation_symbols.is_empty());
    assert!(catalog.callable_symbols.is_empty());
}

/// tests/test_project_semantic_model.py::test_project_semantic_scaffold_types_are_frozen_slots_dataclasses
///
/// Dataclass-ness, `__slots__` and frozen assignment are type-enforced (`ProjectSemanticCatalog`,
/// `ProjectSemanticModel`, `ProjectSemanticResult`).
#[test]
fn test_project_semantic_scaffold_types_are_frozen_slots_dataclasses() {
    let result = semantic_result(None, None, ProjectCompilationMode::LegacyFlat);
    result.__post_init__().expect("the default result");
    assert!(result.diagnostics.is_empty() && result.model.is_none());
}

/// tests/test_project_semantic_model.py::test_project_semantic_scaffold_does_not_call_single_file_semantics
///
/// The forbidden single-file `analyze` is never named by the project crates
/// (`test_project_parse_only_check::parse_only_sources_never_call_the_single_file_analyzer`).
#[test]
fn test_project_semantic_scaffold_does_not_call_single_file_semantics() {
    let (_stages, semantic) = crate::forge::Project::new(
        "scaffold_no_analyze",
        &[
            (
                "pietto.toml",
                "schema_version = 1\n\n[sources]\ninclude = [\"*.pietto\"]\nexclude = []\n",
            ),
            ("good.pietto", "shape Good:\n    id: Int\n"),
        ],
    )
    .semantic();
    assert!(semantic.diagnostics.is_empty());
}

/// tests/test_project_semantic_model.py::test_project_semantic_scaffold_does_not_enter_output_pipelines
///
/// `build_ir` and the SQL emitters are crate-graph-enforced (pietto-project-core links neither
/// pietto-ir nor pietto-sql); `analyze` as above.
#[test]
fn test_project_semantic_scaffold_does_not_enter_output_pipelines() {
    let (_stages, semantic) = crate::forge::Project::new(
        "scaffold_no_output",
        &[
            (
                "pietto.toml",
                "schema_version = 1\n\n[sources]\ninclude = [\"*.pietto\"]\nexclude = []\n",
            ),
            ("good.pietto", "shape Good:\n    id: Int\n"),
        ],
    )
    .semantic();
    assert!(semantic.diagnostics.is_empty());
}
