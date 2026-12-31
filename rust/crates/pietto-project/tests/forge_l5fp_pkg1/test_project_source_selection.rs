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

/// Another program changes a directory while it is listed, or takes a file away after that. A command
/// refuses the path. An editor lists the directory again as long as it is the same one, and keeps
/// the other sources if that does not help.
#[cfg(unix)]
#[test]
fn an_editor_lists_a_directory_again_that_changes_meanwhile() {
    use pietto_project::_project::source_selection::select_usable_sources;
    use pietto_project_base::_project::path_trust::{
        PathTrustError, ProjectFilesystemState as State, seam,
    };

    /// What the `nth` look at the state of the path finds.
    type Look = fn(nth: usize, State) -> Result<State, PathTrustError>;
    const CHANGED: &str = "Project source directory changed during selection.";
    const GONE: &str = "Project source path is not accessible during selection.";
    fn error(code: i32) -> PathTrustError {
        PathTrustError::Os(std::io::Error::from_raw_os_error(code))
    }
    fn later(nth: usize, mut state: State) -> State {
        state.mtime_ns += i64::try_from(nth).unwrap();
        state
    }
    let once: Look = |nth, state| Ok(later(usize::from(nth == 3), state));
    let always: Look = |nth, state| Ok(later(nth, state));
    let another: Look = |nth, mut state| {
        state.physical_identity.inode += u128::from(nth > 3);
        Ok(later(usize::from(nth == 3), state))
    };
    let gone: Look = |nth, state| if nth == 1 { Err(error(2)) } else { Ok(state) };
    let closed: Look = |_, _| Err(error(13));
    let project = crate::forge::Project::new(
        "listing",
        &[
            (
                "pietto.toml",
                "schema_version = 2\n\n[sources]\ninclude = [\"**/*.pietto\"]\n",
            ),
            ("main.pietto", "shape Main:\n    id: Int\n"),
            ("sub/low.pietto", "shape Low:\n    id: Int\n"),
            ("sub/low.tmp", ""),
        ],
    );
    let config = load_project_config(&StrOrPath::Path(project.path().to_owned()), 990);
    let (sub, tmp) = (("sub", CHANGED), ("sub/low.tmp", GONE));
    for (path, look, helps) in [
        (sub, once, true),
        (sub, always, false),
        (sub, another, false),
        (tmp, gone, true),
        (tmp, closed, false),
    ] {
        for partial in [false, true] {
            let name = path.0.rsplit('/').next().unwrap();
            let mut nth = 0;
            seam::LSTAT.set(Some(Box::new(move |path: &std::path::Path, state| {
                if path.file_name().is_none_or(|leaf| leaf != name) {
                    return Ok(state);
                }
                nth += 1;
                look(nth, state)
            })));
            let select = if partial {
                select_usable_sources
            } else {
                select_project_sources
            };
            let result = select(&config, &Default::default());
            seam::reset();
            let errors: Vec<_> = (result.errors.iter())
                .map(|error| {
                    (
                        error.path.as_ref().unwrap().as_str().unwrap(),
                        error.message.as_str(),
                    )
                })
                .collect();
            assert_eq!(errors, if partial && helps { vec![] } else { vec![path] });
            // The sources of `sub` are there unless its listing was refused.
            assert_eq!(result.inputs.len(), if errors == [sub] { 1 } else { 2 });
            assert_eq!(result.selected_input_index.is_some(), partial);
        }
    }
}

/// Another program changes the project while it is checked. A module that the next pass no longer finds
/// is no module of the report, and none is where the project's directory was replaced: the editor then
/// checks each open one alone. The errors that the check had found stay.
#[cfg(unix)]
#[test]
fn a_report_names_no_module_that_the_project_lost_meanwhile() {
    use crate::forge_l5fp_pkg1::race::{Race, before_relative_open};
    use pietto_project::_project::check::check_project_editor_diagnostics;

    let race = Race::new("lost");
    let (root, away) = (race.0.join("project"), race.0.join("away"));
    std::fs::create_dir(&root).unwrap();
    for (path, text) in [
        ("pietto.toml", crate::forge::SCHEMA_V2),
        ("a.pietto", "table t: from\n"),
        ("b.pietto", "shape B:\n    id: Int\n"),
        ("open.pietto", ""),
    ] {
        std::fs::write(root.join(path), text).unwrap();
    }
    let open = "shape Open:\n    id: Nope\n".to_owned();
    let open = indexmap::IndexMap::from([(pyvalue::PyStr::from("open.pietto"), open)]);
    let report = || {
        let root = pietto_project::py::StrOrPath::Path(root.clone());
        let checked = check_project_editor_diagnostics(&root, &open);
        let report = &checked.report;
        let paths: Vec<_> = (report.paths.iter())
            .map(|path| path.as_str().unwrap().to_owned())
            .collect();
        let codes: Vec<_> = report
            .diagnostics
            .iter()
            .map(|item| item.code.clone())
            .collect();
        (paths, codes, report.errors.clone())
    };
    let (paths, codes, errors) = report();
    assert_eq!(paths, ["a.pietto", "b.pietto", "open.pietto"]);
    assert_eq!(codes, ["PIE-P1000", "PIE-S2002"]);
    assert!(errors.is_empty());

    let gone = root.join("open.pietto");
    before_relative_open("a.pietto", move || std::fs::remove_file(&gone).unwrap());
    let (paths, codes, errors) = report();
    assert_eq!(paths, ["a.pietto", "b.pietto"]);
    assert_eq!(codes, ["PIE-P1000"]);
    assert!(errors.is_empty());

    let from = root.clone();
    before_relative_open("b.pietto", move || {
        std::fs::rename(&from, &away).unwrap();
        std::fs::create_dir(&from).unwrap();
    });
    let (paths, codes, errors) = report();
    assert!(paths.is_empty(), "{paths:?}");
    assert_eq!(codes, ["PIE-P1000"]);
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].kind, ProjectDiscoveryErrorKind::ProjectRoot);
    assert_eq!(errors[0].path, None);
}
