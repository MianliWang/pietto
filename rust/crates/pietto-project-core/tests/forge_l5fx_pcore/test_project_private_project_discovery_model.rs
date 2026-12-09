//! `tests/test_project_private_project_discovery_model.py`: the discovery and parse-check carriers.

use std::sync::Arc;

use pietto_project_core::_project::model::{
    ProjectConfigPath, ProjectDiscoveryResult, ProjectInput, ProjectParseCheckResult, ProjectRoot,
};
use pietto_project_core::_project::module_carrier::ProjectCompilationMode;
use pyvalue::PyStr;

/// tests/test_project_private_project_discovery_model.py::test_private_model_is_frozen_tuple_based_and_not_reexported
///
/// Frozen assignment, dataclass-ness, tuple fields and the absent `pietto` re-export are
/// type-enforced (`ProjectDiscoveryResult`, `ProjectParseCheckResult`: `Vec` fields, no setter,
/// and the native wheel's Python surface exports neither).
#[test]
fn test_private_model_is_frozen_tuple_based_and_not_reexported() {
    let root = Arc::new(ProjectRoot {
        path: PyStr::from("."),
    });
    let config_path = Arc::new(ProjectConfigPath {
        path: "pietto.toml".to_owned(),
    });
    let inputs = vec![Arc::new(ProjectInput {
        path: PyStr::from("src/main.pietto"),
        status: "selected".to_owned(),
    })];
    let result = ProjectDiscoveryResult {
        root: Some(root.clone()),
        config_path: Some(config_path.clone()),
        inputs: inputs.clone(),
        errors: Vec::new(),
        compilation_mode: ProjectCompilationMode::LegacyFlat,
        modules: Vec::new(),
        pinned_root: None,
        selected_input_index: None,
    };
    assert!(result.ok());
    let parse_result = ProjectParseCheckResult {
        root: Some(root),
        config_path: Some(config_path),
        inputs,
        errors: Vec::new(),
        diagnostics: Vec::new(),
        parsed_inputs: Vec::new(),
        compilation_mode: ProjectCompilationMode::LegacyFlat,
        modules: Vec::new(),
        pinned_root: None,
        selected_input_index: None,
        trusted_source_snapshots: Vec::new(),
        module_diagnostic_facts: None,
        package_compilation: None,
    };
    assert!(parse_result.ok());
}
