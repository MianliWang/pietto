//! The rows of this file that read `check_project_parse_only`'s result (pietto-project), whatever
//! function the census named as their stub target.

#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::sync::Arc;

use pietto_diag::errors::StrOrPath as Label;
use pietto_package::_project::config::load_project_config;
use pietto_package::py::StrOrPath;
use pietto_project::_project::source_selection::select_project_sources;
#[cfg(unix)]
use pietto_project_core::_project::model::ProjectDiscoveryErrorKind;
use pietto_project_core::_project::model::ProjectSemanticResult;
use pietto_project_core::_project::module_carrier::ProjectCompilationMode;
use pietto_project_core::_project::trusted_source::ProjectSource;
use pietto_syntax::parser_api::{ParseResult, parse_source};
use pyvalue::PyStr;

use crate::forge::Project;
// POSIX-only tests below (chmod, symbolic links, the directory-relative route's races, a
// backslash in a file name): Windows keeps the platform-free ones.
#[cfg(unix)]
use crate::forge_l5fp_pkg1::race::{Race, before_relative_open, nth_lstat_named};
#[cfg(unix)]
use pietto_project_base::_project::path_trust::seam;

fn config(schema_version: u32) -> String {
    format!("schema_version = {schema_version}\n\n[sources]\ninclude = [\"**/*.pietto\"]\n")
}

fn snapshots(sources: &[ProjectSource]) -> Vec<*const ()> {
    (sources.iter())
        .map(|source| match source {
            ProjectSource::ProjectTrustedSourceSnapshot(item) => Arc::as_ptr(item).cast(),
            ProjectSource::ProjectOverlaySource(item) => Arc::as_ptr(item).cast(),
        })
        .collect()
}

/// tests/test_project_module_identity_selected_input_index_trusted_local_loader.py::test_invalid_utf8_and_read_error_order_remain_exact
///
/// The injected `OSError` of `b.pietto`'s load is a real one (INDEX §4 fault): the file is
/// selected (selection only inspects it) but cannot be opened (mode 0o000).
#[cfg(unix)]
#[test]
fn test_invalid_utf8_and_read_error_order_remain_exact() {
    let project = Project::bytes(
        "utf8",
        &[
            ("pietto.toml", config(2).as_bytes()),
            ("a.pietto", b"\xff"),
            ("b.pietto", b"shape B:\n    id: Int\n"),
        ],
    );
    let locked = project.path().join("b.pietto");
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
    let result = project.parse().parsed;
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o644)).unwrap();
    let errors: Vec<_> = (result.errors.iter())
        .map(|error| {
            assert_eq!(error.kind, ProjectDiscoveryErrorKind::SourceRead);
            (error.path.clone(), error.message.as_str())
        })
        .collect();
    assert_eq!(
        errors,
        [
            (
                Some(PyStr::from("a.pietto")),
                "Project source file must be valid UTF-8."
            ),
            (
                Some(PyStr::from("b.pietto")),
                "Project source file is not readable."
            ),
        ]
    );
    assert!(result.trusted_source_snapshots.is_empty());
}

/// tests/test_project_module_identity_selected_input_index_trusted_local_loader.py::test_parser_consumes_snapshot_text_without_second_path_open
///
/// Q2 (a). Static witness: the parser takes the text (`parse_source(&str, label)`), never a path,
/// so the only bytes it can read are the snapshot's (`_read_selected_input` parses
/// `source_text(&trusted_source)`). Python stubs the loader to hand over a forged snapshot; here
/// the real snapshot is checked to be the parsed text, pinned to the selected entry.
#[test]
fn test_parser_consumes_snapshot_text_without_second_path_open() {
    let _: fn(&str, Option<Label<'_>>) -> ParseResult = parse_source;
    let text = "shape Original:\n    id: Int\n";
    let project = Project::new(
        "snapshot",
        &[("pietto.toml", &config(2)), ("row.pietto", text)],
    );
    let selection = select_project_sources(
        &load_project_config(&StrOrPath::Path(project.path().to_owned()), 990),
        &Default::default(),
    );
    let entry = &selection
        .selected_input_index
        .as_ref()
        .expect("an index")
        .entries[0];
    let stages = project.parse();
    assert!(stages.parsed.ok());
    let script = stages.ast.get(stages.parsed.parsed_inputs[0].script);
    let pietto_ast::ast_nodes::Definition::ShapeDef(shape) = &script.definitions[0] else {
        panic!("a shape")
    };
    assert_eq!(stages.ast.get(*shape).name, "Original");
    let [ProjectSource::ProjectTrustedSourceSnapshot(snapshot)] =
        stages.parsed.trusted_source_snapshots.as_slice()
    else {
        panic!("one trusted snapshot")
    };
    assert_eq!(snapshot.source_text, text);
    assert_eq!(snapshot.byte_count, i64::try_from(text.len()).unwrap());
    assert_eq!(snapshot.selected_input.identity, entry.identity);
    assert_eq!(snapshot.opened_target_state, entry.final_target_state);
}

/// tests/test_project_module_identity_selected_input_index_trusted_local_loader.py::test_schema_v1_and_schema_v2_retain_trust_facts_and_existing_semantics
///
/// Q2 (a): Python stubs `check`'s config load and selection to return its own objects, to show
/// the parse result carries them by identity. Rust's check loads its own; the identities it can
/// show are each stage's hand-off: config -> selection, and parse -> semantic.
#[test]
fn test_schema_v1_and_schema_v2_retain_trust_facts_and_existing_semantics() {
    let mut models = Vec::new();
    for schema_version in [1, 2] {
        let project = Project::new(
            "v1v2",
            &[
                ("pietto.toml", &config(schema_version)),
                ("row.pietto", "shape Row:\n    id: Int\n"),
            ],
        );
        let config_result = load_project_config(&StrOrPath::Path(project.path().to_owned()), 990);
        let selection = select_project_sources(&config_result, &Default::default());
        assert!(Arc::ptr_eq(
            config_result.pinned_root.as_ref().unwrap(),
            selection.pinned_root.as_ref().unwrap()
        ));
        let mut stages = project.parse();
        let parse_result = Arc::clone(&stages.parsed);
        let semantic_result: Arc<ProjectSemanticResult> = stages.semantic().expect("semantic");
        assert!(Arc::ptr_eq(
            parse_result.pinned_root.as_ref().unwrap(),
            semantic_result.pinned_root.as_ref().unwrap()
        ));
        assert!(Arc::ptr_eq(
            parse_result.selected_input_index.as_ref().unwrap(),
            semantic_result.selected_input_index.as_ref().unwrap()
        ));
        assert_eq!(
            snapshots(&semantic_result.trusted_source_snapshots),
            snapshots(&parse_result.trusted_source_snapshots)
        );
        assert_eq!(parse_result.trusted_source_snapshots.len(), 1);
        assert!(parse_result.ok());
        models.push((
            parse_result.compilation_mode,
            semantic_result.model.is_some(),
        ));
    }
    assert!(models[0].1);
    assert_eq!(models[1], (ProjectCompilationMode::ExplicitModules, false));
}

/// `_parse_selected_input` of `path` selected in `project` (after `change` ran on the project
/// directory), as `(errors' messages, whether a trusted source reached the parser)`: every
/// refusal before the parse returns no source (`_read_selected_input` parses only
/// `source_text(&trusted_source)`), so `false` is the Python test's "parser must not run".
fn parse_selected(
    project: &Project,
    path: &str,
    change: impl FnOnce(&std::path::Path),
) -> (Vec<String>, bool) {
    use pietto_project::_project::check::_parse_selected_input;
    let config_result = load_project_config(&StrOrPath::Path(project.path().to_owned()), 990);
    let selection = select_project_sources(&config_result, &Default::default());
    let entry = (selection.selected_input_index.as_ref().unwrap())
        .find_path(&PyStr::from(path))
        .unwrap();
    change(project.path());
    let mut ast = pietto_ast::ast_nodes::Ast::new();
    let outcome = _parse_selected_input(
        &mut ast,
        selection.pinned_root.as_ref().unwrap(),
        &entry,
        true,
        None,
        None,
        None,
        990,
    );
    let messages = outcome
        .3
        .iter()
        .map(|error| error.message.clone())
        .collect();
    (messages, outcome.2.is_some())
}

/// tests/test_project_module_identity_selected_input_index_trusted_local_loader.py::test_source_symlink_retarget_after_selection_fails_before_parser
#[cfg(unix)]
#[test]
fn test_source_symlink_retarget_after_selection_fails_before_parser() {
    let project = Project::new(
        "retarget",
        &[
            ("pietto.toml", &config(2)),
            ("one.source", "shape One:\n    id: Int\n"),
            ("two.source", "shape Two:\n    id: Int\n"),
        ],
    );
    std::os::unix::fs::symlink("one.source", project.path().join("alias.pietto")).unwrap();
    let parsed = parse_selected(&project, "alias.pietto", |root| {
        std::fs::remove_file(root.join("alias.pietto")).unwrap();
        std::os::unix::fs::symlink("two.source", root.join("alias.pietto")).unwrap();
    });
    assert_eq!(
        parsed,
        (
            vec!["Project source symbolic link changed after selection.".to_owned()],
            false
        )
    );
}

/// tests/test_project_module_identity_selected_input_index_trusted_local_loader.py::test_regular_source_replacement_after_selection_fails_before_parser
#[test]
fn test_regular_source_replacement_after_selection_fails_before_parser() {
    let project = Project::new(
        "replacement",
        &[
            ("pietto.toml", &config(2)),
            ("row.pietto", "shape Old:\n    id: Int\n"),
        ],
    );
    let parsed = parse_selected(&project, "row.pietto", |root| {
        std::fs::rename(root.join("row.pietto"), root.join("old.pietto")).unwrap();
        std::fs::write(root.join("row.pietto"), "shape New:\n    id: Int\n").unwrap();
    });
    assert_eq!(
        parsed,
        (
            vec!["Project source file changed after selection.".to_owned()],
            false
        )
    );
}

#[cfg(unix)]
const MISMATCH: &str = "Project source opened identity does not match the selected file.";
#[cfg(unix)]
const CHANGED: &str = "Project source file changed after selection.";

#[cfg(unix)]
fn row_project(tag: &str, files: &[(&str, &str)]) -> Project {
    let mut all = vec![("pietto.toml", config(2))];
    all.extend(files.iter().map(|(path, text)| (*path, (*text).to_owned())));
    let all: Vec<(&str, &str)> = all
        .iter()
        .map(|(path, text)| (*path, text.as_str()))
        .collect();
    Project::new(tag, &all)
}

/// tests/test_project_module_identity_selected_input_index_trusted_local_loader.py::test_opened_descriptor_identity_mismatch_fails_before_parser
///
/// Python's `_open_pinned_file` stand-in opens `other.txt`; here `other.txt` is renamed over the
/// selected source just before its directory-relative open, so the descriptor is that file.
#[cfg(unix)]
#[test]
fn test_opened_descriptor_identity_mismatch_fails_before_parser() {
    let race = Race::new("identity-mismatch");
    let project = row_project(
        "identity-mismatch",
        &[
            ("row.pietto", "shape Row:\n    id: Int\n"),
            ("other.txt", "not selected\n"),
        ],
    );
    let parsed = parse_selected(&project, "row.pietto", |root| {
        let (other, source) = (root.join("other.txt"), root.join("row.pietto"));
        before_relative_open("row.pietto", move || {
            std::fs::rename(&other, &source).unwrap()
        });
    });
    assert_eq!(parsed, (vec![MISMATCH.to_owned()], false));
    drop(race);
}

/// tests/test_project_module_identity_selected_input_index_trusted_local_loader.py::test_fallback_source_open_race_fails_closed_with_precise_message
///
/// The fallback pinned and the selected source mutated just before its path-based open; the
/// trusted load refuses before the parser (`false`: no source reached it).
#[cfg(unix)]
#[test]
fn test_fallback_source_open_race_fails_closed_with_precise_message() {
    for (mutation, message) in [
        ("none", None),
        ("replace", Some(MISMATCH)),
        ("size", Some(CHANGED)),
        ("mtime", Some(CHANGED)),
        ("chmod", Some(CHANGED)),
    ] {
        let race = Race::new("fallback-source-race");
        let project = row_project(
            "fallback-source-race",
            &[("row.pietto", "shape Row:\n    id: Int\n")],
        );
        let mut fired = None;
        let parsed = parse_selected(&project, "row.pietto", |root| {
            fired = Some(seam::mutate_before_fallback_open(
                &root.join("row.pietto"),
                mutation,
            ));
        });
        assert_eq!(*fired.unwrap().borrow(), [true], "{mutation}");
        let expected = match message {
            None => (Vec::new(), true),
            Some(message) => (vec![message.to_owned()], false),
        };
        assert_eq!(parsed, expected, "{mutation}");
        drop(race);
    }
}

/// tests/test_project_module_identity_selected_input_index_trusted_local_loader.py::test_fallback_parent_swap_around_open_fails_closed
///
/// The fallback re-captures the parent directory after the open: a parent moved beside the
/// root and replaced by a symbolic link is an `OSError` ("not readable"), whether or not ctime
/// is comparable; a parent replaced by a new directory holding a hard link to the same file is
/// an identity mismatch.
#[cfg(unix)]
#[test]
fn test_fallback_parent_swap_around_open_fails_closed() {
    for (mutation, ctime_is_comparable, message) in [
        ("parent-link", true, "Project source file is not readable."),
        ("parent-link", false, "Project source file is not readable."),
        ("parent-dir", false, MISMATCH),
    ] {
        let race = Race::new("parent-swap");
        let project = row_project(
            "parent-swap",
            &[("sub/row.pietto", "shape Row:\n    id: Int\n")],
        );
        let moved = project.path().parent().unwrap().join("sub-moved");
        let _ = std::fs::remove_dir_all(&moved);
        seam::CTIME_COMPARABLE.set(Some(ctime_is_comparable));
        let mut fired = None;
        let parsed = parse_selected(&project, "sub/row.pietto", |root| {
            fired = Some(seam::mutate_before_fallback_open(
                &root.join("sub/row.pietto"),
                mutation,
            ));
        });
        let _ = std::fs::remove_dir_all(&moved);
        let case = format!("{mutation} comparable={ctime_is_comparable}");
        assert_eq!(*fired.unwrap().borrow(), [true], "{case}");
        assert_eq!(parsed, (vec![message.to_owned()], false), "{case}");
        drop(race);
    }
}

/// tests/test_project_module_identity_selected_input_index_trusted_local_loader.py::test_descriptor_ctime_split_is_tolerated_only_where_ctime_is_not_comparable
///
/// Simulated Windows CPython (`later_descriptor_ctime`, after selection): the config and the
/// source are refused where ctime is comparable and load where it is not, on both routes.
#[cfg(unix)]
#[test]
fn test_descriptor_ctime_split_is_tolerated_only_where_ctime_is_not_comparable() {
    for fallback in [false, true] {
        for ctime_is_comparable in [false, true] {
            let race = Race::new("ctime-split");
            let project = row_project(
                "ctime-split",
                &[("row.pietto", "shape Row:\n    id: Int\n")],
            );
            seam::FALLBACK.set(fallback);
            seam::CTIME_COMPARABLE.set(Some(ctime_is_comparable));
            let mut config_result = None;
            let parsed = parse_selected(&project, "row.pietto", |root| {
                seam::later_descriptor_ctime();
                config_result = Some(load_project_config(&StrOrPath::Path(root.to_owned()), 990));
            });
            let config_result = config_result.unwrap();
            let case = format!("fallback={fallback} comparable={ctime_is_comparable}");
            if ctime_is_comparable {
                assert_eq!(
                    (config_result
                        .errors
                        .iter()
                        .map(|error| error.message.as_str()))
                    .collect::<Vec<_>>(),
                    ["Project configuration file changed while being read."],
                    "{case}"
                );
                assert_eq!(parsed, (vec![CHANGED.to_owned()], false), "{case}");
            } else {
                assert!(config_result.ok(), "{case}: {:?}", config_result.errors);
                assert_eq!(parsed, (Vec::new(), true), "{case}");
            }
            drop(race);
        }
    }
}

/// tests/test_project_module_identity_selected_input_index_trusted_local_loader.py::test_non_regular_selected_source_is_rejected_exactly
///
/// `identity_unavailable`: the second `_lstat_state` of `row.pietto` raises
/// `ProjectIdentityUnavailableError` during selection.
#[cfg(unix)]
#[test]
fn test_non_regular_selected_source_is_rejected_exactly() {
    use pietto_project_base::_project::path_trust::PathTrustError;
    use pietto_project_core::_project::model::ProjectDiscoveryResult;
    let single = |result: &ProjectDiscoveryResult| {
        assert_eq!(result.errors.len(), 1, "{:?}", result.errors);
        let error = &result.errors[0];
        (error.kind, error.message.clone(), error.path.clone())
    };
    let select = |project: &Project| {
        let config = load_project_config(&StrOrPath::Path(project.path().to_owned()), 990);
        select_project_sources(&config, &Default::default())
    };
    let race = Race::new("non-regular");
    let project = row_project("non-regular", &[]);
    std::fs::create_dir(project.path().join("directory.pietto")).unwrap();
    let selection = select(&project);
    assert_eq!(
        single(&selection),
        (
            ProjectDiscoveryErrorKind::SourceRead,
            "Project source path must resolve to a regular file.".to_owned(),
            Some(PyStr::from("directory.pietto"))
        )
    );
    assert!(selection.selected_input_index.is_none());

    let identity = row_project("identity", &[("row.pietto", "shape Row:\n    id: Int\n")]);
    let config = load_project_config(&StrOrPath::Path(identity.path().to_owned()), 990);
    nth_lstat_named("row.pietto", 2, |_| {
        Err(PathTrustError::IdentityUnavailable)
    });
    let unavailable = select_project_sources(&config, &Default::default());
    seam::reset();
    assert_eq!(
        single(&unavailable),
        (
            ProjectDiscoveryErrorKind::ProjectResource,
            "Project filesystem identity is unavailable.".to_owned(),
            None
        )
    );

    let normalized = row_project(
        "normalized",
        &[("bad\\name.pietto", "shape Row:\n    id: Int\n")],
    );
    assert_eq!(
        single(&select(&normalized)),
        (
            ProjectDiscoveryErrorKind::ProjectPath,
            "Project source path must be a normalized relative path.".to_owned(),
            Some(PyStr::from("bad\\name.pietto"))
        )
    );
    drop(race);
}
