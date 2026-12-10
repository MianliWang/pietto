//! `tests/test_execution_api_save.py`: the public save's close handle.

use pietto_execution::execution::_saved::SaveCloseHandle;

use super::{arm, pending, pending_closes};

/// tests/test_execution_api_save.py::test_pending_save_cleanup_projects_a_close_failure_and_allows_retry
///
/// A pending whose close raises once (the seam's `PENDING_CLOSE`, armed with a builtin
/// `RuntimeError` that carries a secret): the handle refuses as `workspace_failure` does,
/// without the message, stays open and closes on the retry. A `RequestRejected` carries no
/// `__cause__` or `__context__` here.
#[test]
fn test_pending_save_cleanup_projects_a_close_failure_and_allows_retry() {
    let handle = SaveCloseHandle::new(pending());
    arm("save-close-secret");
    let refused = handle.close().expect_err("refused");
    // str(RequestRejected) is str(failure).
    let text = refused.failure.__str__().expect("a public code");
    assert!(
        !text.contains("save-close-secret") && !handle.closed(),
        "{text}"
    );
    assert_eq!(
        (
            refused.failure.code.as_str(),
            refused.failure.detail,
            refused.failure.cause.as_deref()
        ),
        ("PIE-R1009", None, Some("RuntimeError"))
    );
    handle.close().expect("the retry");
    handle.close().expect("closed");
    assert!(handle.closed());
    assert_eq!(pending_closes(), 2);
}
