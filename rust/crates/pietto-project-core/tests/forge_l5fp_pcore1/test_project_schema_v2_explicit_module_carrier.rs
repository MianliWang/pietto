//! `tests/test_project_schema_v2_explicit_module_carrier.py`: the logical-module carrier
//! (`module_carrier`) and the explicit/legacy routing of `build_empty_project_semantic_result`.
//! The file's `check_project_parse_only` and JSON rows are in pietto-project's
//! `tests/forge_l5fp_pcore1.rs`.

use std::sync::Arc;

use pietto_project_core::_project::model::ProjectInput;
use pietto_project_core::_project::module_carrier::{
    _build_project_logical_modules, ProjectCompilationMode as Mode, ProjectLogicalModule,
};
use pyvalue::PyStr;

use super::common::fn_body;
use crate::forge::Project;

/// `_configured_project(root, schema_version=...)` with its default include `**/*.pietto`.
fn config(schema_version: u32) -> String {
    format!(
        "schema_version = {schema_version}\n\n[sources]\ninclude = [\"**/*.pietto\"]\nexclude = []\n"
    )
}

fn input(path: &str, status: &str) -> Arc<ProjectInput> {
    Arc::new(ProjectInput {
        path: PyStr::from(path),
        status: status.to_owned(),
    })
}

/// tests/test_project_schema_v2_explicit_module_carrier.py::test_package_mode_cannot_construct_logical_modules
#[test]
fn test_package_mode_cannot_construct_logical_modules() {
    let project_input = input("row.pietto", "selected");
    let module = ProjectLogicalModule {
        compilation_mode: Mode::PackageRoot,
        path: PyStr::from("row.pietto"),
        position: 0,
        project_input: project_input.clone(),
        parsed_input: None,
    };
    assert_py_err!(module.__post_init__(), TypeError | ValueError);
    assert_py_err!(
        _build_project_logical_modules(Mode::PackageRoot, &[project_input], &[]),
        TypeError | ValueError
    );
}

/// tests/test_project_schema_v2_explicit_module_carrier.py::test_logical_module_carrier_is_frozen_slots_hashable_and_enforces_invariants
///
/// Type-enforced: dataclass/`__slots__`/no `__dict__`, the field list, frozen assignment
/// (`ProjectLogicalModule`'s fixed fields behind `Arc`), `compilation_mode="explicit_modules"`
/// (`ProjectCompilationMode`) and `position=True` (`i64`); `hash()` is the derived `Hash`.
/// The parsed input is the parse of the same text at the same path, through a project.
#[test]
fn test_logical_module_carrier_is_frozen_slots_hashable_and_enforces_invariants() {
    let stages = Project::new(
        "carrier_invariants",
        &[
            ("pietto.toml", &config(2)),
            ("models/row.pietto", "shape Row:\n    id: Int\n"),
        ],
    )
    .parse();
    assert!(stages.parsed.ok());
    let parsed_input = stages.parsed.parsed_inputs[0].clone();
    assert_eq!(parsed_input.path, PyStr::from("models/row.pietto"));
    let other_parsed = {
        let mut other = (*parsed_input).clone();
        other.path = PyStr::from("other.pietto");
        Arc::new(other)
    };
    let project_input = input("models/row.pietto", "parsed");
    let base = ProjectLogicalModule {
        compilation_mode: Mode::ExplicitModules,
        path: PyStr::from("models/row.pietto"),
        position: 0,
        project_input: project_input.clone(),
        parsed_input: Some(parsed_input.clone()),
    };
    assert!(base.__post_init__().is_ok());
    let mut hasher = std::hash::DefaultHasher::new();
    std::hash::Hash::hash(&base, &mut hasher);

    let invalid: Vec<ProjectLogicalModule> = vec![
        ProjectLogicalModule {
            path: PyStr::from("../row.pietto"),
            ..base.clone()
        },
        ProjectLogicalModule {
            position: -1,
            ..base.clone()
        },
        ProjectLogicalModule {
            project_input: input("other.pietto", "parsed"),
            ..base.clone()
        },
        ProjectLogicalModule {
            parsed_input: Some(other_parsed.clone()),
            ..base.clone()
        },
    ];
    for module in invalid {
        assert_py_err!(module.__post_init__(), TypeError | ValueError);
    }

    assert_py_err!(
        _build_project_logical_modules(
            Mode::ExplicitModules,
            &[project_input.clone(), project_input.clone()],
            &[],
        ),
        ValueError,
        "input paths must be unique"
    );
    assert_py_err!(
        _build_project_logical_modules(
            Mode::ExplicitModules,
            std::slice::from_ref(&project_input),
            &[parsed_input.clone(), parsed_input.clone()],
        ),
        ValueError,
        "parsed paths must be unique"
    );
    assert_py_err!(
        _build_project_logical_modules(Mode::ExplicitModules, &[project_input], &[other_parsed]),
        ValueError,
        "unmatched parsed inputs"
    );
}

/// tests/test_project_schema_v2_explicit_module_carrier.py::test_explicit_mode_returns_before_legacy_flat_catalog_collection
///
/// Forbid row (INDEX §4, Q2 (a)): the public result of an explicit-modules project, plus the
/// builder's source (`_project_semantic_result`) returning on the explicit-modules path before `_build_project_semantic_catalog`.
#[test]
fn test_explicit_mode_returns_before_legacy_flat_catalog_collection() {
    let project = Project::new(
        "carrier_explicit",
        &[
            ("pietto.toml", &config(2)),
            ("row.pietto", "shape Row:\n    id: Int\n"),
        ],
    );
    let (stages, semantic) = project.semantic();
    assert!(stages.parsed.ok());
    assert!(!semantic.ok());
    assert!(semantic.model.is_none());
    assert!(semantic.diagnostics.is_empty());
    assert_eq!(semantic.compilation_mode, Mode::ExplicitModules);
    assert!(
        semantic.modules.len() == stages.parsed.modules.len()
            && (semantic.modules.iter().zip(&stages.parsed.modules))
                .all(|(left, right)| Arc::ptr_eq(left, right))
    );

    let source = include_str!("../../src/_project/model.rs");
    let body = fn_body(source, "_project_semantic_result");
    let catalog = body
        .find("_build_project_semantic_catalog(")
        .expect("the flat catalog");
    let explicit = body.find("Mode::ExplicitModules").expect("the mode gate");
    assert!(explicit < catalog && body[explicit..catalog].contains("return "));
    assert_eq!(body.matches("_build_project_semantic_catalog(").count(), 1);
}

/// tests/test_project_schema_v2_explicit_module_carrier.py::test_legacy_mode_still_enters_flat_catalog_and_reports_duplicate_pie_s2001
///
/// Counting row (Q2 (a)): the public legacy result (a model and PIE-S2001), plus the builder's
/// one `_build_project_semantic_catalog` call on that path (the explicit path returns first).
#[test]
fn test_legacy_mode_still_enters_flat_catalog_and_reports_duplicate_pie_s2001() {
    let project = Project::new(
        "carrier_legacy",
        &[
            ("pietto.toml", &config(1)),
            ("a.pietto", "shape Shared:\n    id: Int\n"),
            ("b.pietto", "shape Shared:\n    value: Text\n"),
        ],
    );
    let mut stages = project.parse();
    let semantic = stages.semantic().expect("semantic");
    assert!(semantic.model.is_some());
    assert_eq!(
        semantic
            .diagnostics
            .iter()
            .map(|item| item.code.as_str())
            .collect::<Vec<_>>(),
        ["PIE-S2001"]
    );
    assert_eq!(semantic.compilation_mode, Mode::LegacyFlat);
    assert!(
        semantic.modules.len() == stages.parsed.modules.len()
            && (semantic.modules.iter().zip(&stages.parsed.modules))
                .all(|(left, right)| Arc::ptr_eq(left, right))
    );
    let source = include_str!("../../src/_project/model.rs");
    let body = fn_body(source, "_project_semantic_result");
    assert_eq!(body.matches("_build_project_semantic_catalog(").count(), 1);
}
