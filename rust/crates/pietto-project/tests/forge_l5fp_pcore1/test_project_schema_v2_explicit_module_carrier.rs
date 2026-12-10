//! `tests/test_project_schema_v2_explicit_module_carrier.py`: the logical modules
//! `check_project_parse_only` retains, and the project JSON document. The carrier and routing
//! rows of the file are in pietto-project-core's `tests/forge_l5fp_pcore1.rs`.

#[cfg(unix)]
use std::sync::Arc;

use pietto_project::_project::json_v2::{
    project_check_result_to_json_dict, render_project_json_document,
};
#[cfg(unix)]
use pietto_project_core::_project::module_carrier::ProjectCompilationMode as Mode;
use pyvalue::PyStr;
use pyvalue::json::{Key, Value};

use crate::forge::Project;

/// `_configured_project(root, schema_version=2, include=("*.pietto",))`.
#[cfg(unix)]
const CONFIG: &str = "schema_version = 2\n\n[sources]\ninclude = [\"*.pietto\"]\nexclude = []\n";

/// tests/test_project_schema_v2_explicit_module_carrier.py::test_parse_and_read_failures_retain_ordered_logical_modules
///
/// Fault row (INDEX §4): the injected `OSError` of `_load_trusted_source` is a real one here,
/// a file the user cannot read (mode 000). Skipped only where permissions do not bind (root).
#[cfg(unix)] // its fault is a POSIX mode 000
#[test]
fn test_parse_and_read_failures_retain_ordered_logical_modules() {
    use std::os::unix::fs::PermissionsExt;

    let project = Project::new(
        "carrier_read_failures",
        &[
            ("pietto.toml", CONFIG),
            ("bad.pietto", "shape Broken\n    id: Int\n"),
            ("good.pietto", "shape Good:\n    id: Int\n"),
            ("unreadable.pietto", "shape Hidden:\n    id: Int\n"),
        ],
    );
    let unreadable = project.path().join("unreadable.pietto");
    std::fs::set_permissions(&unreadable, std::fs::Permissions::from_mode(0o000)).expect("chmod");
    if std::fs::read(&unreadable).is_ok() {
        eprintln!("skipped: permissions do not bind for this user");
        return;
    }
    let stages = project.parse();
    std::fs::set_permissions(&unreadable, std::fs::Permissions::from_mode(0o644)).expect("chmod");
    let result = &stages.parsed;
    assert!(!result.ok());
    assert_eq!(result.compilation_mode, Mode::ExplicitModules);
    let modules = &result.modules;
    assert_eq!(
        modules
            .iter()
            .map(|module| module.path.clone())
            .collect::<Vec<_>>(),
        ["bad.pietto", "good.pietto", "unreadable.pietto"].map(PyStr::from)
    );
    assert!(
        modules
            .iter()
            .all(|module| module.compilation_mode == Mode::ExplicitModules)
    );
    assert_eq!(
        modules
            .iter()
            .map(|module| module.position)
            .collect::<Vec<_>>(),
        [0, 1, 2]
    );
    assert_eq!(
        modules
            .iter()
            .map(|module| module.project_input.status.as_str())
            .collect::<Vec<_>>(),
        ["error", "parsed", "error"]
    );
    assert!(modules[0].parsed_input.is_none());
    assert!(Arc::ptr_eq(
        modules[1].parsed_input.as_ref().expect("a parsed input"),
        &result.parsed_inputs[0]
    ));
    assert!(modules[2].parsed_input.is_none());
}

/// tests/test_project_schema_v2_explicit_module_carrier.py::test_project_json_and_public_exports_do_not_expose_module_carriers
///
/// Type-enforced: `module_carrier.__all__ == ()` and the absent `pietto.ProjectCompilationMode` /
/// `ProjectLogicalModule` (crate-private `_project` modules, not the Python API); the field lists
/// of `ProjectConfigLoadResult` and `ProjectSemanticModel` (Rust structs without
/// `compilation_mode`/`modules`); the Python defaults `compilation_mode=LEGACY_FLAT` and
/// `modules=()` (the Rust results have no defaults: every construction names both).
#[test]
fn test_project_json_and_public_exports_do_not_expose_module_carriers() {
    let project = Project::new(
        "carrier_json",
        &[
            (
                "pietto.toml",
                "schema_version = 2\n\n[sources]\ninclude = [\"**/*.pietto\"]\nexclude = []\n",
            ),
            ("row.pietto", "shape Row:\n    id: Int\n"),
        ],
    );
    let stages = project.parse();
    let document = project_check_result_to_json_dict(&stages.parsed, &[], &Default::default());
    let Value::Object(entries) = &document else {
        panic!("a JSON object")
    };
    let keys: Vec<&Key> = entries.iter().map(|(key, _)| key).collect();
    assert_eq!(
        keys,
        [
            "schema_version",
            "command",
            "mode",
            "ok",
            "project",
            "inputs",
            "diagnostics",
            "cli_errors",
            "result",
        ]
        .map(|name| Key::Str(PyStr::from(name)))
        .iter()
        .collect::<Vec<_>>()
    );
    let serialized = render_project_json_document(&document);
    for forbidden in [
        "compilation_mode",
        "legacy_flat",
        "explicit_modules",
        "modules",
        "position",
        "digest",
        "physical",
        "trust",
    ] {
        assert!(!serialized.contains(forbidden), "{forbidden}: {serialized}");
    }
}
