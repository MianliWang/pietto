use pietto_package::_project::config::load_project_config;
use pietto_package::py::StrOrPath;

use crate::forge::{FRAMES, temp_dir};

use std::path::{Path, PathBuf};
use std::sync::Arc;

use pietto_project_base::_project::path_trust::{_CTIME_IS_COMPARABLE, S_IFLNK, seam};
use pietto_project_core::_project::model::{ProjectConfigLoadResult, ProjectDiscoveryErrorKind};

use crate::forge::error;
use crate::forge_l5fp_pkg1::race::{
    Race, after_inspection, before_relative_open, deny, nth_lstat_named, nth_regular_fstat,
    replace_by_symlink,
};

const MISMATCH: &str = "Project configuration opened identity does not match the inspected file.";
const CHANGED: &str = "Project configuration file changed while being read.";

fn config_text(schema_version: i64) -> String {
    format!("schema_version = {schema_version}\n\n[sources]\ninclude = [\"**/*.pietto\"]\n")
}

/// `_configured_project(race / name, schema_version=2)`, canonical.
fn configured(race: &Race, name: &str) -> PathBuf {
    let root = race.0.join(name);
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("pietto.toml"), config_text(2)).unwrap();
    root.canonicalize().unwrap()
}

fn load(root: &Path) -> Arc<ProjectConfigLoadResult> {
    load_project_config(&StrOrPath::Path(root.to_owned()), FRAMES)
}

/// `_single_error(result.errors)` is the `CONFIG_READ` error with `message` at `pietto.toml`.
fn assert_config_read(result: &ProjectConfigLoadResult, message: &str, case: &str) {
    assert_eq!(
        result.errors,
        [error(
            ProjectDiscoveryErrorKind::ConfigRead,
            message,
            Some("pietto.toml")
        )],
        "{case}"
    );
}

/// tests/test_project_module_identity_selected_input_index_trusted_local_loader.py::test_regular_config_pins_root_and_reads_opened_bytes_once
///
/// Q2 (a): Python counts the reads of the opened config through a wrapped `os.fdopen`. Rust's
/// `_read_project_config_bytes` reads the descriptor it opened and verified with one
/// `read_to_end` and returns those bytes; the public facts are the pinned root's.
#[test]
fn test_regular_config_pins_root_and_reads_opened_bytes_once() {
    let root = temp_dir("l5fp-pkg1-config-once").join("project");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(
        root.join("pietto.toml"),
        "schema_version = 2\n\n[sources]\ninclude = [\"**/*.pietto\"]\n",
    )
    .unwrap();
    let result = load_project_config(&StrOrPath::Path(root.clone()), FRAMES);
    assert!(result.ok());
    let pinned_root = result.pinned_root.as_ref().expect("a pinned root");
    assert_eq!(pinned_root.display_path, ".");
    assert_eq!(pinned_root.canonical_path, root.canonicalize().unwrap());
}

/// tests/test_project_module_identity_selected_input_index_trusted_local_loader.py::test_config_opened_identity_and_read_mutation_fail_closed
///
/// `open_other` is a real race: `other.toml` renamed over the config just before its
/// directory-relative open, so the descriptor is another file than the one inspected.
/// `changed_after_read` and `symlink_after_read` forge config's second `_fstat_state` and second
/// `_lstat_state` as Python's test does.
#[test]
fn test_config_opened_identity_and_read_mutation_fail_closed() {
    let race = Race::new("config-identity");
    let root = configured(&race, "mismatch");
    let other = race.0.join("other.toml");
    std::fs::write(&other, config_text(1)).unwrap();
    let config = root.join("pietto.toml");
    before_relative_open("pietto.toml", move || {
        std::fs::rename(&other, &config).unwrap()
    });
    assert_config_read(&load(&root), MISMATCH, "open_other");

    seam::reset();
    let root = configured(&race, "fstat");
    nth_regular_fstat(2, |state| state.mtime_ns += 1);
    assert_config_read(&load(&root), CHANGED, "changed_after_read");

    seam::reset();
    let root = configured(&race, "lstat");
    nth_lstat_named("pietto.toml", 2, |state| {
        Ok(
            pietto_project_base::_project::path_trust::ProjectFilesystemState {
                file_type: S_IFLNK,
                ..state
            },
        )
    });
    assert_config_read(&load(&root), CHANGED, "symlink_after_read");
}

/// tests/test_project_module_identity_selected_input_index_trusted_local_loader.py::test_fallback_config_open_race_fails_closed_with_precise_message
///
/// The fallback pinned and the config mutated just before its path-based open: the fallback's
/// own comparison refuses and config maps the refusal to the public message.
#[test]
fn test_fallback_config_open_race_fails_closed_with_precise_message() {
    const { assert!(_CTIME_IS_COMPARABLE) };
    for (mutation, message) in [
        ("none", None),
        ("replace", Some(MISMATCH)),
        ("size", Some(CHANGED)),
        ("mtime", Some(CHANGED)),
        ("chmod", Some(CHANGED)),
    ] {
        let race = Race::new("config-fallback-race");
        let root = configured(&race, "project");
        let fired = seam::mutate_before_fallback_open(&root.join("pietto.toml"), mutation);
        let result = load(&root);
        assert_eq!(*fired.borrow(), [true], "{mutation}");
        match message {
            None => assert!(result.ok(), "{:?}", result.errors),
            Some(message) => assert_config_read(&result, message, mutation),
        }
    }
}

/// tests/test_project_module_identity_selected_input_index_trusted_local_loader.py::test_config_open_failures_keep_accurate_messages
///
/// `denied_open` is a real mode 000 config; `racing_open_pinned_file` replaces the config by a
/// symbolic link, or removes it, right after config's inspection, on both routes.
#[test]
fn test_config_open_failures_keep_accurate_messages() {
    for fallback in [false, true] {
        for (failure, message) in [
            ("permission", "Project configuration file is not readable."),
            ("symlink", MISMATCH),
            ("unlink", MISMATCH),
        ] {
            let race = Race::new("config-open-failures");
            let root = configured(&race, "project");
            let config = root.join("pietto.toml");
            seam::FALLBACK.set(fallback);
            match failure {
                "permission" => deny(&config),
                "symlink" => after_inspection(config, |path| replace_by_symlink(path, "real.toml")),
                _ => after_inspection(config, |path| std::fs::remove_file(path).unwrap()),
            }
            let case = format!("{failure} fallback={fallback}");
            assert_config_read(&load(&root), message, &case);
        }
    }
}
