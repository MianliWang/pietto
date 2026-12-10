use pietto_observe::_project::package_pure_boundary::{PackagePureOutcome, PackagePureStatus};

use crate::forge_l5fp_front1::common;

/// The oracle's `_corpus_digest()` of this corpus (0.2.3 venv, base tree `c32efdd`'s vectors).
const EXPECTED_CORPUS_DIGEST: &str = "9b61d1bf54389ba17e859b794aef414a96db49b9c3fc19fc5853ccb243cdabcb";

/// tests/test_project_package_pure_boundary_differential_and_e2e.py::test_frozen_corpus_matches_all_literal_expectations
#[test]
fn test_frozen_corpus_matches_all_literal_expectations() {
    let rows = common::package_rows();
    common::check_vector_shape(&rows);
    assert_eq!(rows.len(), 55);
    assert!(rows.iter().all(|row| row.matched));
    let accepted = rows.iter().filter(|row| row.status() == "ok").count();
    assert_eq!((accepted, rows.len() - accepted), (14, 41));
    for row in &rows {
        let evaluation = row.status() == "ok";
        assert_eq!(
            row.vector.classification,
            if evaluation { "portable_evaluation" } else { "portable_rejection" },
            "{}",
            row.vector.id
        );
    }
}

/// tests/test_project_package_pure_boundary_differential_and_e2e.py::test_corpus_covers_the_required_package_matrix
#[test]
fn test_corpus_covers_the_required_package_matrix() {
    let purposes: std::collections::HashSet<String> =
        common::vectors("package").into_iter().flat_map(|vector| vector.purposes).collect();
    assert!(purposes.contains("invalid_sha256"));
}

/// tests/test_project_package_pure_boundary_differential_and_e2e.py::test_corpus_digest_is_process_hash_seed_and_interpreter_stable
///
/// Rust has no hash seed or interpreter choice; each test process seeds its own `RandomState`, and
/// the digest equals the one the 0.2.3 oracle computes for the same corpus.
#[test]
fn test_corpus_digest_is_process_hash_seed_and_interpreter_stable() {
    let first = common::package_digest(&common::package_rows());
    assert_eq!(first, common::package_digest(&common::package_rows()));
    assert_eq!(first, EXPECTED_CORPUS_DIGEST);
}

/// tests/test_project_package_pure_boundary_differential_and_e2e.py::test_rejections_are_normalized_and_do_not_echo_supplied_text
#[test]
fn test_rejections_are_normalized_and_do_not_echo_supplied_text() {
    for row in common::package_rows() {
        if row.status() == "ok" {
            continue;
        }
        assert!(row.bytes().is_none(), "{}", row.vector.id);
        let (record, field) = row.coordinates();
        let rendered = format!("{}|{record}|{field}", row.status());
        for echo in ["pietto.package", "winner", "/"] {
            assert!(!rendered.contains(echo), "{rendered}");
        }
    }
}

/// tests/test_project_package_pure_boundary_differential_and_e2e.py::test_pure_evaluator_has_no_ambient_dependency
#[test]
fn test_pure_evaluator_has_no_ambient_dependency() {
    common::assert_no_ambient_api(include_str!("../../src/_project/package_pure_boundary.rs"));
    assert!(common::package_rows().iter().all(|row| row.matched));
}

/// tests/test_project_package_pure_boundary_differential_and_e2e.py::test_portable_carriers_and_outcomes_are_exact_and_atomic
///
/// `__slots__`, the value field order (tag, text, integer) and `PackagePureDocument(records=("x",))`
/// (TypeError) are type-enforced: `PackagePureDocument.records` is `Vec<PackagePureRecord>`.
#[test]
fn test_portable_carriers_and_outcomes_are_exact_and_atomic() {
    let ok = PackagePureOutcome {
        status: PackagePureStatus::Ok,
        canonical_bytes: None,
        record_position: None,
        field_position: None,
    };
    let error = ok.__post_init__().unwrap_err();
    assert_eq!(
        (error.kind.name(), error.message.as_str()),
        ("ValueError", "Accepted package outcomes require canonical bytes.")
    );
    let forged = PackagePureOutcome {
        status: PackagePureStatus::UnknownRecordKind,
        canonical_bytes: Some(b"forged\n".to_vec()),
        ..ok
    };
    let error = forged.__post_init__().unwrap_err();
    assert_eq!(
        (error.kind.name(), error.message.as_str()),
        ("ValueError", "Rejected package outcomes carry no canonical bytes.")
    );
}
