#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use pietto_package::_project::config::load_project_config;
use pietto_package::py::StrOrPath;
use pietto_project::_project::source_selection::select_project_sources;
use pietto_project_core::_project::model::ProjectDiscoveryErrorKind;

/// A fresh project directory holding `pietto.toml` and two traps for candidate discovery
/// (Q2 a, the `forbid` of `_discover_candidate_paths`): a `.pietto` file it would select and a
/// directory it could not read (POSIX: Windows has no mode 000). Neither shows in the result, so
/// discovery never ran.
fn project(tag: &str, config: &str) -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!(
        "l5fp-pkg1-{tag}-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("locked")).unwrap();
    std::fs::write(root.join("pietto.toml"), config).unwrap();
    std::fs::write(root.join("main.pietto"), "shape Row:\n    id: Int\n").unwrap();
    #[cfg(unix)]
    std::fs::set_permissions(root.join("locked"), std::fs::Permissions::from_mode(0o000)).unwrap();
    root
}

fn assert_returns_before_discovery(root: PathBuf, message: &str) {
    let config = load_project_config(&StrOrPath::Path(root.clone()), 990);
    let result = select_project_sources(&config, &Default::default());
    #[cfg(unix)]
    std::fs::set_permissions(root.join("locked"), std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(result.inputs.is_empty() && result.modules.is_empty());
    assert!(result.selected_input_index.is_none());
    let errors: Vec<_> = result
        .errors
        .iter()
        .map(|error| (error.kind, error.message.as_str()))
        .collect();
    assert_eq!(errors, [(ProjectDiscoveryErrorKind::ConfigSchema, message)]);
}

/// tests/test_project_source_selection.py::test_schema_v3_package_config_returns_before_candidate_discovery
#[test]
fn test_schema_v3_package_config_returns_before_candidate_discovery() {
    let root = project(
        "v3",
        "\n        schema_version = 3\n\n        [package]\n        path = \".\"\n        namespace = \"example\"\n        name = \"demo\"\n        version = \"release\"\n        sha256 = \"pin\"\n        ",
    );
    assert_returns_before_discovery(
        root,
        // PC4: the native selection names the readers of a schema-4 root.
        "check --project reads schema_version 1, 2 or 4 projects and emit-sql --project \
         schema_version 2 or 4 ones; this schema_version 3 package-root project is read by check \
         --project, emit-sql --project and explain --project once converted to schema_version 4.",
    );
}

/// tests/test_project_source_selection.py::test_schema_v4_capability_environment_returns_before_candidate_discovery
#[test]
fn test_schema_v4_capability_environment_returns_before_candidate_discovery() {
    let root = project(
        "v4",
        "\n        schema_version = 4\n\n        [package]\n        path = \".\"\n        namespace = \"example\"\n        name = \"demo\"\n        version = \"release\"\n        sha256 = \"pin\"\n\n        [capability_environment]\n        ",
    );
    assert_returns_before_discovery(
        root,
        // PC4: the native selection names the readers of a schema-4 root.
        "check --project reads schema_version 1, 2 or 4 projects and emit-sql --project \
         schema_version 2 or 4 ones; this schema_version 4 package-root project is read by check \
         --project, emit-sql --project and explain --project.",
    );
}
