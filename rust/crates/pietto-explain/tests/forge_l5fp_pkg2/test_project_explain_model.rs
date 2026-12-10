//! `tests/test_project_explain_model.py`: the common Project Explain model and envelope.

use std::sync::Arc;

use pietto_diag::errors::Severity;
use pietto_explain::_project_explain::model::{
    ProjectExplainDiagnostic, ProjectExplainEnvelope, ProjectExplainFormat, ProjectExplainLocation,
    ProjectExplainLogicalPath, ProjectExplainLogicalPathKind,
};
use pyvalue::PyError;

use crate::forge::{assert_py_err, hash_of};
use crate::forge_l5fp_pkg2::common;

const KINDS: [ProjectExplainLogicalPathKind; 2] = [
    ProjectExplainLogicalPathKind::ProjectRelative,
    ProjectExplainLogicalPathKind::PackageRelative,
];

fn path(
    kind: ProjectExplainLogicalPathKind,
    value: &str,
) -> Result<ProjectExplainLogicalPath, PyError> {
    let path = ProjectExplainLogicalPath {
        kind,
        value: value.to_owned(),
    };
    path.__post_init__().map(|()| path)
}

fn location(
    path: Option<Arc<ProjectExplainLogicalPath>>,
    line: Option<i64>,
    column: Option<i64>,
    end_line: Option<i64>,
    end_column: Option<i64>,
) -> Result<ProjectExplainLocation, PyError> {
    let location = ProjectExplainLocation {
        path,
        line,
        column,
        end_line,
        end_column,
    };
    location.__post_init__().map(|()| location)
}

fn diagnostic(
    code: &str,
    severity: Severity,
    message: &str,
    location: Option<Arc<ProjectExplainLocation>>,
    suggestion: Option<&str>,
) -> Result<ProjectExplainDiagnostic, PyError> {
    let diagnostic = ProjectExplainDiagnostic {
        code: code.to_owned(),
        severity,
        message: message.to_owned(),
        location,
        suggestion: suggestion.map(str::to_owned),
    };
    diagnostic.__post_init__().map(|()| diagnostic)
}

fn warning(message: &str) -> Arc<ProjectExplainDiagnostic> {
    Arc::new(diagnostic("PIE-W0001", Severity::Warning, message, None, None).unwrap())
}

fn error() -> Arc<ProjectExplainDiagnostic> {
    Arc::new(diagnostic("PIE-E0001", Severity::Error, "error", None, None).unwrap())
}

fn envelope(
    ok: bool,
    diagnostics: Vec<Arc<ProjectExplainDiagnostic>>,
    with_payload: bool,
) -> Result<ProjectExplainEnvelope, PyError> {
    let envelope = ProjectExplainEnvelope {
        format: ProjectExplainFormat::ProjectExplainV1,
        ok,
        diagnostics,
        payload: with_payload.then(common::payload),
    };
    envelope.__post_init__().map(|()| envelope)
}

/// tests/test_project_explain_model.py::test_exact_dataclass_shapes_are_frozen_slotted_keyword_only_values
///
/// Field names and their order: the exhaustive patterns below (a renamed, added or dropped field
/// does not compile). Frozen, slotted and keyword-only (INDEX Q1, type-enforced): Rust values have
/// no `__dict__`, are built by field name, and are shared as `Arc<T>` (no `&mut`).
#[test]
fn test_exact_dataclass_shapes_are_frozen_slotted_keyword_only_values() {
    let path_value = path(
        ProjectExplainLogicalPathKind::ProjectRelative,
        "models/user.pietto",
    )
    .unwrap();
    let ProjectExplainLogicalPath { kind: _, value: _ } = &path_value;
    let location_value = location(None, None, None, None, None).unwrap();
    let ProjectExplainLocation {
        path: _,
        line: _,
        column: _,
        end_line: _,
        end_column: _,
    } = &location_value;
    let ProjectExplainDiagnostic {
        code: _,
        severity: _,
        message: _,
        location: _,
        suggestion: _,
    } = &*error();
    let envelope_value = envelope(false, vec![error()], false).unwrap();
    let ProjectExplainEnvelope {
        format: _,
        ok: _,
        diagnostics: _,
        payload: _,
    } = &envelope_value;

    let equal_path = path(
        ProjectExplainLogicalPathKind::ProjectRelative,
        "models/user.pietto",
    )
    .unwrap();
    assert_eq!(path_value, equal_path);
    assert_eq!(hash_of(&path_value), hash_of(&equal_path));
}

/// tests/test_project_explain_model.py::test_relative_logical_paths_reject_malformed_or_host_values
#[test]
fn test_relative_logical_paths_reject_malformed_or_host_values() {
    for kind in KINDS {
        for value in [
            "",
            "/models/user.pietto",
            "//server/share",
            "C:/models/user.pietto",
            "c:models/user.pietto",
            "models\\user.pietto",
            "models/user.pietto/",
            "models//user.pietto",
            "models/./user.pietto",
            "models/../user.pietto",
            "./models.pietto",
            "..",
            "models/.",
            "models/..",
            "models/\x00user.pietto",
            "models/\nuser.pietto",
            "models/\x7fuser.pietto",
            "models/\u{85}user.pietto",
        ] {
            assert_py_err!(path(kind, value), ValueError);
        }
    }
}

/// tests/test_project_explain_model.py::test_upstream_locators_reject_control_and_local_host_identity
#[test]
fn test_upstream_locators_reject_control_and_local_host_identity() {
    for value in [
        "",
        // No home directory (/home/<name>, C:\Users\<name>): scripts/privacy_scan.py refuses one.
        "/srv/data/source.sql",
        "C:/data/source.sql",
        "c:\\data\\source.sql",
        "//server/share/source.sql",
        "\\\\server\\share\\source.sql",
        "\\rooted\\source.sql",
        "~/source.sql",
        "~user/source.sql",
        "file:///tmp/source.sql",
        "FILE:/C:/source.sql",
        "FiLe://localhost/tmp/source.sql",
        "source\x00locator",
        "source\nlocator",
        "source\x7flocator",
        "source\u{85}locator",
    ] {
        assert_py_err!(
            path(ProjectExplainLogicalPathKind::UpstreamSourceLocator, value),
            ValueError
        );
    }
}

/// tests/test_project_explain_model.py::test_logical_paths_reject_kind_and_value_type_mismatches
///
/// Type-enforced (INDEX Q1): `kind` is the enum `ProjectExplainLogicalPathKind` (a `str` does
/// not fit) and `value` is `String` (a `Path` does not fit); see `src/type_witnesses.rs`. The
/// test keeps the one runtime part: every kind takes an exact value of its own.
#[test]
fn test_logical_paths_reject_kind_and_value_type_mismatches() {
    assert!(
        path(
            ProjectExplainLogicalPathKind::ProjectRelative,
            "models/user.pietto"
        )
        .is_ok()
    );
}

/// tests/test_project_explain_model.py::test_locations_reject_unpaired_nonpositive_noninteger_and_reversed_coordinates
///
/// The three `TypeError` cases are type-enforced (INDEX Q1): `line` is `Option<i64>` (no `True`,
/// no `"1"`) and `path` is `Option<Arc<ProjectExplainLogicalPath>>` (no `str`).
#[test]
fn test_locations_reject_unpaired_nonpositive_noninteger_and_reversed_coordinates() {
    assert_py_err!(location(None, Some(1), None, None, None), ValueError);
    assert_py_err!(location(None, None, Some(1), None, None), ValueError);
    assert_py_err!(location(None, None, None, Some(1), Some(1)), ValueError);
    assert_py_err!(location(None, Some(0), Some(1), None, None), ValueError);
    assert_py_err!(
        location(None, Some(2), Some(3), Some(2), Some(2)),
        ValueError
    );
    assert_py_err!(
        location(None, Some(2), Some(3), Some(1), Some(99)),
        ValueError
    );
}

/// tests/test_project_explain_model.py::test_detached_diagnostics_validate_exact_fields_and_preserve_spelling
#[test]
fn test_detached_diagnostics_validate_exact_fields_and_preserve_spelling() {
    let location = Arc::new(
        location(
            Some(Arc::new(
                path(
                    ProjectExplainLogicalPathKind::PackageRelative,
                    "models/user.pietto",
                )
                .unwrap(),
            )),
            Some(3),
            Some(4),
            Some(3),
            Some(8),
        )
        .unwrap(),
    );
    let build = || {
        diagnostic(
            " PIE-W0001 ",
            Severity::Warning,
            " Keep Exact Case ",
            Some(Arc::clone(&location)),
            Some(" Keep exact spelling "),
        )
        .unwrap()
    };
    let diagnostic = build();
    assert_eq!(diagnostic.code, " PIE-W0001 ");
    assert_eq!(diagnostic.message, " Keep Exact Case ");
    assert!(Arc::ptr_eq(
        diagnostic.location.as_ref().unwrap(),
        &location
    ));
    assert_eq!(
        diagnostic.suggestion.as_deref(),
        Some(" Keep exact spelling ")
    );
    assert_eq!(hash_of(&diagnostic), hash_of(&build()));
}

/// tests/test_project_explain_model.py::test_detached_diagnostics_reject_empty_wrong_or_retained_private_values
///
/// The two `TypeError` cases are type-enforced (INDEX Q1): `severity` is the enum `Severity`
/// and `location` is `Option<Arc<ProjectExplainLocation>>` (a `SourceLocation` does not fit).
#[test]
fn test_detached_diagnostics_reject_empty_wrong_or_retained_private_values() {
    assert_py_err!(
        diagnostic("", Severity::Error, "error", None, None),
        ValueError
    );
    assert_py_err!(
        diagnostic("PIE-E0001", Severity::Error, "", None, None),
        ValueError
    );
    assert_py_err!(
        diagnostic("PIE-E0001", Severity::Error, "error", None, Some("")),
        ValueError
    );
}

/// tests/test_project_explain_model.py::test_success_envelope_accepts_payload_and_ordered_duplicate_warnings
///
/// The payload is a real one (the envelope's only instantiation is
/// `ProjectExplainEnvelope[ProjectExplainPayload]`). Python's `hash(envelope)` equality: the
/// Rust envelope implements `Eq` and no `Hash` (nothing hashes it), so equality is asserted.
#[test]
fn test_success_envelope_accepts_payload_and_ordered_duplicate_warnings() {
    let warning = warning("warning");
    let diagnostics = vec![Arc::clone(&warning), Arc::clone(&warning)];
    let payload = common::payload();
    let build = || {
        let envelope = ProjectExplainEnvelope {
            format: ProjectExplainFormat::ProjectExplainV1,
            ok: true,
            diagnostics: diagnostics.clone(),
            payload: Some(Arc::clone(&payload)),
        };
        envelope.__post_init__().map(|()| envelope).unwrap()
    };
    let envelope = build();
    assert!(Arc::ptr_eq(envelope.payload.as_ref().unwrap(), &payload));
    assert_eq!(envelope.diagnostics.len(), 2);
    assert!(
        envelope
            .diagnostics
            .iter()
            .all(|d| Arc::ptr_eq(d, &warning))
    );
    assert_eq!(envelope, build());
}

/// tests/test_project_explain_model.py::test_success_envelope_rejects_missing_payload_or_error_diagnostic
#[test]
fn test_success_envelope_rejects_missing_payload_or_error_diagnostic() {
    assert_py_err!(envelope(true, vec![], false), ValueError);
    assert_py_err!(envelope(true, vec![error()], true), ValueError);
}

/// tests/test_project_explain_model.py::test_failure_envelope_rejects_payload_or_missing_error
#[test]
fn test_failure_envelope_rejects_payload_or_missing_error() {
    assert_py_err!(envelope(false, vec![error()], true), ValueError);
    for diagnostics in [vec![], vec![warning("warning")]] {
        assert_py_err!(envelope(false, diagnostics, false), ValueError);
    }
}

/// tests/test_project_explain_model.py::test_envelope_rejects_wrong_marker_ok_collection_and_diagnostic_types
///
/// Type-enforced (INDEX Q1), every case a `TypeError`: `format` is `ProjectExplainFormat`, whose
/// only variant is the v1 marker (a foreign enum does not fit); `ok` is `bool` (no `1`);
/// `diagnostics` is `Vec<Arc<ProjectExplainDiagnostic>>` (no list/tuple split, no `object()`, and
/// Rust structs have no subclasses). See `src/type_witnesses.rs`.
#[test]
fn test_envelope_rejects_wrong_marker_ok_collection_and_diagnostic_types() {
    assert_eq!(
        ProjectExplainFormat::ALL,
        &[ProjectExplainFormat::ProjectExplainV1]
    );
}
