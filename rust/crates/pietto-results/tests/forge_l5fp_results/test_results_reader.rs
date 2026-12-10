//! `tests/test_results_reader.py`: closed reader limits, completion identity and the real
//! finite source's roots.

use std::sync::Arc;

use pietto_emit::_project::project_sql_emission_inspection::InspectionArtifact;
use pietto_emit::py::ProjectSQLPlanVerificationOrCompiledSQLPlanVerification as Verification;
use pietto_results::_project::project_arrow_result::BatchLimits;
use pietto_results::_project::project_result_contract::{Raise, ResultError};
use pietto_results::_project::project_result_reader::{
    _limits_values, FiniteReaderLimits, open_finite_reader, verify_finite_completion,
};

use crate::forge::{TARGETS, finite_fixture, finite_label, finite_policy, scalar};
use crate::forge_l5fp_results::common::{arrow_binding, open_empty, watched};

/// tests/test_results_reader.py::test_reader_limits_are_closed_and_can_only_tighten
///
/// `max_batches=True`, `max_total_bytes=1.0` and `batch=None` are type-enforced: the limits are
/// `i64` fields and `batch` is a `BatchLimits`.
#[test]
fn test_reader_limits_are_closed_and_can_only_tighten() {
    let (_fixture, binding) = arrow_binding("reader_limits", "postgres");
    let base = FiniteReaderLimits::default();
    for limits in [
        FiniteReaderLimits {
            max_batches: -1,
            ..base
        },
        FiniteReaderLimits {
            max_batches: 1025,
            ..base
        },
        FiniteReaderLimits {
            max_total_rows: 1_048_577,
            ..base
        },
        FiniteReaderLimits {
            max_total_bytes: 67_108_865,
            ..base
        },
    ] {
        let (source, watch) = watched(binding.schema.clone(), Vec::new());
        assert_py_err!(
            open_finite_reader(&binding, source, Some(0), &limits),
            ResultError,
            "LIMIT"
        );
        assert_eq!((watch.pulls(), watch.drops()), (0, 1));
    }
}

/// tests/test_results_reader.py::test_zero_limits_are_zero_and_deleted_limits_fail_closed
///
/// `object.__delattr__(limits, "max_total_bytes")` is type-enforced: `FiniteReaderLimits` always
/// holds its four fields.
#[test]
fn test_zero_limits_are_zero_and_deleted_limits_fail_closed() {
    let zero = FiniteReaderLimits {
        max_batches: 0,
        max_total_rows: 0,
        max_total_bytes: 0,
        ..FiniteReaderLimits::default()
    };
    assert_eq!(
        _limits_values(&zero).expect("zero limits"),
        [0, 0, 0, 64, 4096, 8_388_608]
    );
    let base = BatchLimits::default();
    for batch in [
        BatchLimits { fields: 65, ..base },
        BatchLimits { rows: 4097, ..base },
        BatchLimits {
            bytes: 8_388_609,
            ..base
        },
    ] {
        let limits = FiniteReaderLimits {
            batch,
            ..FiniteReaderLimits::default()
        };
        assert_py_err!(_limits_values(&limits), ResultError, "LIMIT");
    }
}

/// tests/test_results_reader.py::test_current_finite_source_retains_exact_identity_before_reader
///
/// `ARROW_DEPENDENCY_MISSING` has no Rust counterpart (arrow-rs is linked): the policy binds.
#[test]
fn test_current_finite_source_retains_exact_identity_before_reader() {
    for target in TARGETS {
        let f = finite_fixture("reader_identity", target, false);
        let meaning = f.meaning.as_ref().expect("meaning");
        let InspectionArtifact::Project(artifact) = &f.artifact else {
            panic!("project artifact")
        };
        let request = &artifact.base().expect("base").request;
        assert!(Arc::ptr_eq(
            f.contract.scalar_meaning.as_ref().expect("neutral meaning"),
            meaning
        ));
        assert!(Arc::ptr_eq(
            request.scalar_meaning.as_ref().expect("request meaning"),
            meaning
        ));
        assert_eq!(f.producer.fields.len(), 13);
        let labels: Vec<String> = (f.producer.fields.iter())
            .map(|b| b.field().label.clone())
            .collect();
        assert_eq!(labels, (0..13).map(finite_label).collect::<Vec<_>>());
        let mut sources: Vec<*const _> = (f.producer.fields.iter())
            .map(|b| Arc::as_ptr(scalar(b).column.source_field().expect("source field")))
            .collect();
        sources.sort();
        sources.dedup();
        assert_eq!(sources.len(), 13);
        let Verification::ProjectSQLPlanVerification(authority) = &f.contract.authority else {
            panic!("plan authority")
        };
        assert!(Arc::ptr_eq(authority, &f.checked));
        assert!(
            finite_policy(&f.producer, false, false)
                .bind(&f.producer)
                .is_ok()
        );
    }
}

/// tests/test_results_reader.py::test_unconstructed_receipts_and_missing_session_storage_cannot_complete
///
/// `object.__new__(CheckedFiniteReader)` is type-enforced (a reader exists only through
/// `CheckedFiniteReader::new`); a missing completion and a foreign session's expectation are the
/// receipts that cannot complete.
#[test]
fn test_unconstructed_receipts_and_missing_session_storage_cannot_complete() {
    let (_fixture, binding) = arrow_binding("reader_receipts", "postgres");
    let (mut reader, _watch) = open_empty(&binding, 0);
    assert_py_err!(
        verify_finite_completion(&reader, reader.expectation(), None),
        ResultError,
        "READER_IDENTITY"
    );
    assert!(reader.read_next_batch().expect("end").is_none());
    let completion = reader.completion().expect("complete").expect("completion");
    verify_finite_completion(&reader, reader.expectation(), Some(&completion)).expect("own");
    let (other, _watch) = open_empty(&binding, 0);
    assert_py_err!(
        verify_finite_completion(&reader, other.expectation(), Some(&completion)),
        ResultError,
        "READER_IDENTITY"
    );
    assert_py_err!(
        verify_finite_completion(&reader, reader.expectation(), None),
        ResultError,
        "READER_IDENTITY"
    );
}

/// tests/test_results_reader.py::test_identical_primary_cleanup_control_exception_is_not_duplicated
///
/// Type-enforced: `CheckedFiniteReader::_close_once` returns `()` (an arrow-rs source is
/// released by drop, which cannot fail) and Rust raises no control exception, so a cleanup error
/// can never repeat the primary. The primary is raised once and the source released once.
#[test]
fn test_identical_primary_cleanup_control_exception_is_not_duplicated() {
    let (_fixture, binding) = arrow_binding("reader_primary", "postgres");
    let (mut reader, watch) = open_empty(&binding, 0);
    let raised = reader._fail(
        Raise::Result(ResultError::new("READER_VALIDATION")),
        "READER_VALIDATION",
    );
    assert!(matches!(&raised, Raise::Result(e) if e.category == "READER_VALIDATION"));
    assert_eq!(reader.state(), "FAILED");
    assert!(
        matches!(reader.primary_error(), Some(Raise::Result(e)) if e.category == "READER_VALIDATION")
    );
    assert!(reader.cleanup_error().is_none());
    assert!(reader._close_attempted && reader._close_succeeded && reader._source.is_none());
    assert_eq!((watch.pulls(), watch.drops()), (0, 1));
}
