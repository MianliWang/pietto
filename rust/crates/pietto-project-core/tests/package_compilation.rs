//! The package compilation's invariant on a parse-only result (native only, PC0).

use std::path::PathBuf;
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_project_base::_project::path_trust::{ProjectFilesystemState, ProjectPhysicalIdentity};
use pietto_project_core::_project::model::ProjectParseCheckResult;
use pietto_project_core::_project::module_carrier::{
    ProjectCompilationMode, ProjectModuleIdentity,
};
use pietto_project_core::_project::module_package_compilation::{
    ProjectCompiledPackage, ProjectPackageCompilation,
};
use pyvalue::PyErrorKind;

fn compilation() -> Arc<ProjectPackageCompilation> {
    let module =
        Arc::new(ProjectModuleIdentity::new(&"main.pietto".into()).expect("a module path"));
    Arc::new(ProjectPackageCompilation {
        packages: vec![ProjectCompiledPackage {
            namespace: "example".to_owned(),
            name: "root".to_owned(),
            version: "1.0.0".to_owned(),
            mount: ".".to_owned(),
            manifest_path: "pietto-package.toml".to_owned(),
            manifest_canonical_path: PathBuf::from("/project/pietto-package.toml"),
            manifest_state: Arc::new(ProjectFilesystemState {
                physical_identity: ProjectPhysicalIdentity::new(1, 2).expect("an identity"),
                file_type: 0o100_000,
                size: 1,
                mtime_ns: 0,
                ctime_ns: 0,
            }),
            root: true,
            assets: IndexMap::from([("main.pietto".to_owned(), Arc::clone(&module))]),
            dependencies: Vec::new(),
        }],
        module_package: IndexMap::from([(module, 0)]),
    })
}

fn result(
    compilation_mode: ProjectCompilationMode,
    package_compilation: Option<Arc<ProjectPackageCompilation>>,
) -> ProjectParseCheckResult {
    ProjectParseCheckResult {
        root: None,
        config_path: None,
        inputs: Vec::new(),
        errors: Vec::new(),
        diagnostics: Vec::new(),
        parsed_inputs: Vec::new(),
        compilation_mode,
        modules: Vec::new(),
        pinned_root: None,
        selected_input_index: None,
        trusted_source_snapshots: Vec::new(),
        module_diagnostic_facts: None,
        package_compilation,
    }
}

#[test]
fn a_package_compilation_rides_only_on_explicit_modules() {
    for mode in ProjectCompilationMode::ALL.iter().copied() {
        assert_eq!(result(mode, None).__post_init__(), Ok(()));
        let checked = result(mode, Some(compilation())).__post_init__();
        if mode == ProjectCompilationMode::ExplicitModules {
            assert_eq!(checked, Ok(()));
        } else {
            let error = checked.expect_err("refused");
            assert_eq!(error.kind, PyErrorKind::ValueError);
            assert_eq!(
                error.message,
                "Project package compilation requires explicit-module compilation."
            );
        }
    }
}
