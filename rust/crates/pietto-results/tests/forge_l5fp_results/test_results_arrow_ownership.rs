//! `tests/test_results_arrow_ownership.py`: the borrow lease law, the claimed reader and the
//! managed stream's primary error.

use std::sync::Arc;

use pietto_plan::_project::project_sql_plan::Raised;
use pietto_results::_project::project_arrow_interop::{
    _check_lease, _lease_capture, BorrowLease, Identity, LeaseCapture, manage_stream,
};
use pietto_results::_project::project_arrow_result::ArrowResultBinding;
use pietto_results::_project::project_result_contract::{Raise, ResultError};

use crate::forge::{Policy, TARGETS, finite_fixture, finite_policy};
use crate::forge_l5fp_results::common::{arrow_binding, open_empty};

fn identity() -> Identity {
    Arc::new(0u8)
}

fn lease(source: &Identity, binding: &Arc<ArrowResultBinding>) -> BorrowLease {
    BorrowLease {
        source: source.clone(),
        binding: binding.clone(),
        owner: Some(identity()),
        non_mutation: true,
    }
}

/// tests/test_results_arrow_ownership.py::test_lease_requires_exact_source_binding_owner_and_explicit_commitment
///
/// `deleted` (`object.__delattr__(lease, "non_mutation")`) is type-enforced: `BorrowLease` always
/// holds its four fields.
#[test]
fn test_lease_requires_exact_source_binding_owner_and_explicit_commitment() {
    let (fixture, binding) = arrow_binding("lease_law", "postgres");
    let other = Policy::default().bind(&fixture.producer).expect("binding");
    let source = identity();
    let valid = Arc::new(lease(&source, &binding));
    let captured = _lease_capture(Some((&valid, &source)), &binding)
        .expect("lease")
        .expect("captured");
    assert!(Arc::ptr_eq(&captured.lease, &valid));
    for change in ["source", "binding", "owner", "commitment"] {
        let mut forged = lease(&source, &binding);
        match change {
            "source" => forged.source = identity(),
            "binding" => forged.binding = other.clone(),
            "owner" => forged.owner = None,
            _ => forged.non_mutation = false,
        }
        assert_py_err!(
            _lease_capture(Some((&Arc::new(forged), &source)), &binding),
            ResultError,
            "INTEROP_LEASE"
        );
    }
}

/// tests/test_results_arrow_ownership.py::test_lease_owner_substitution_is_rejected_against_original_capture
///
/// `object.__setattr__(lease, "owner", object())` on the captured lease: the capture's lease is
/// replaced by the same lease with another owner (a lease is immutable behind its `Arc`).
#[test]
fn test_lease_owner_substitution_is_rejected_against_original_capture() {
    let (_fixture, binding) = arrow_binding("lease_owner", "postgres");
    let source = identity();
    let original = Arc::new(lease(&source, &binding));
    let captured = _lease_capture(Some((&original, &source)), &binding)
        .expect("lease")
        .expect("captured");
    _check_lease(Some(&captured)).expect("unchanged");
    let mut substituted = lease(&source, &binding);
    substituted.owner = Some(identity());
    let forged = LeaseCapture {
        lease: Arc::new(substituted),
        ..captured
    };
    assert_py_err!(_check_lease(Some(&forged)), ResultError, "INTEROP_LEASE");
}

/// tests/test_results_arrow_ownership.py::test_claimed_reader_rejects_direct_competing_pull_before_source_access
///
/// `session._consumer = object()` on a real open session: the direct pull is refused before the
/// source is read.
#[test]
fn test_claimed_reader_rejects_direct_competing_pull_before_source_access() {
    let (_fixture, binding) = arrow_binding("reader_claimed", "postgres");
    let (mut reader, watch) = open_empty(&binding, 0);
    reader._consumer = Some(Arc::new(()));
    assert_py_err!(reader.read_next_batch(), ResultError, "READER_CLAIMED");
    assert_eq!((watch.pulls(), watch.drops()), (0, 0));
    assert_eq!(reader.state(), "OPEN");
}

/// tests/test_results_arrow_ownership.py::test_real_finite_binding_remains_arrow_free_until_protocol_use
///
/// `ARROW_DEPENDENCY_MISSING` has no Rust counterpart (arrow-rs is linked): the policy binds.
#[test]
fn test_real_finite_binding_remains_arrow_free_until_protocol_use() {
    for target in TARGETS {
        let f = finite_fixture("ownership_finite", target, false);
        let bound = finite_policy(&f.producer, false, false)
            .bind(&f.producer)
            .expect("binds");
        assert!(Arc::ptr_eq(&bound.producer, &f.producer));
    }
}

/// tests/test_results_arrow_ownership.py::test_context_preserves_original_control_instead_of_foreign_wrapper
///
/// The session's recorded primary (Python's `KeyboardInterrupt`; Rust raises no control
/// exception, so a `ResultError`) is what leaving the block raises, not the foreign wrapper.
#[test]
fn test_context_preserves_original_control_instead_of_foreign_wrapper() {
    let (_fixture, binding) = arrow_binding("stream_exit", "postgres");
    let (reader, watch) = open_empty(&binding, 0);
    let mut stream = manage_stream(reader, None).expect("stream");
    stream._primary_error = Some(Raise::Result(ResultError::new("READER_SOURCE")));
    let foreign = Raise::Other(Raised::new("ValueError", "foreign wrapper"));
    assert_py_err!(
        stream.__exit__(Some(foreign)),
        ResultError,
        "^READER_SOURCE$"
    );
    assert_eq!(stream.state(), "FAILED");
    assert_eq!(watch.drops(), 1);
}
