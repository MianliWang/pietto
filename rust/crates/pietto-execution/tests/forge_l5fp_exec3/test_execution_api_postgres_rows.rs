//! `tests/test_execution_api_postgres_rows.py` (base `c32efdd`): the handle lifecycle over a
//! duck-typed owner. Python's `_stubbed` patches `composition.prepare_attempt` to return a
//! `StubOwner` and calls `execute`, which wraps it with `_handle(owner, route)`; here the same
//! stand-in implements [`Owner`] and `_handle` wraps it (the stub INDEX §4 route: build the
//! replacement and call the consumer directly). A `StubBatch` is a DuckDB-held batch of its rows;
//! its failing `__arrow_c_array__` is the shell's export raising, which [`ResultBatch::_refused`]
//! turns into the refusal. A `with` block is [`within`]: `__enter__`, the body, `__exit__` with
//! the body's exception class.

use std::sync::{Arc, Mutex, MutexGuard};

use arrow_array::{Int64Array, RecordBatch};
use arrow_schema::SchemaRef;
use pietto_exec::_project::project_duckdb_result::DuckDBBatch;
use pietto_exec::_project::project_execution::{
    ExecutionFailure, ExecutionFailureBase, ExecutionOutcome,
};
use pietto_exec::_project::project_premise_verification::{FailedPremise, PremiseSubject};
use pietto_execution::execution::_errors::{ExecutionError, Failure, Raised};
use pietto_execution::execution::_handle::{
    _dropped, _handle, AttemptFacts, Managed, Outcome, Owner, OwnerMethods, ResultBatch,
    ResultHandle,
};

const RESULT_ERROR: (&str, &str) = ("pietto._project.project_result_contract", "ResultError");
const EXECUTION_ERROR: (&str, &str) = ("pietto._project.project_execution", "ExecutionError");

/// One scripted step of a `StubOwner`.
#[derive(Debug)]
enum Step {
    /// `StubBatch(rows)`.
    Batch(usize),
    /// `"eof"`.
    Eof,
    /// An exception the step raises.
    Raise(Raised),
}

fn builtin(name: &str, word: &str) -> Raised {
    Raised::new(("builtins", name), word)
}

fn failure_record(phase: &str, kind: &str, sqlstate: Option<&str>) -> ExecutionFailure {
    ExecutionFailure::ExecutionFailureBase(Arc::new(ExecutionFailureBase {
        phase: phase.to_owned(),
        kind: kind.to_owned(),
        sqlstate: sqlstate.map(str::to_owned),
        detail: None,
    }))
}

#[derive(Debug)]
struct State {
    steps: Vec<Step>,
    calls: Vec<&'static str>,
    closed: bool,
    terminal: Option<&'static str>,
    deadline_expired: bool,
    session: bool,
    source: String,
    transaction: String,
    delivery: String,
    cleanup: String,
    primary: Option<ExecutionFailure>,
    premise: Option<FailedPremise>,
    numeric_word: Option<&'static str>,
    finalization: Option<ExecutionFailure>,
    failing_steps: Vec<&'static str>,
    cleanup_failures: Vec<ExecutionFailure>,
    rows: i64,
    batches: i64,
    cancel_requested: bool,
}

/// `StubOwner(steps, finalization=, cleanup=)`: records states as the PostgreSQL rows owner does.
#[derive(Debug)]
struct StubOwner(Mutex<State>);

impl StubOwner {
    fn new(
        steps: Vec<Step>,
        finalization: Option<ExecutionFailure>,
        cleanup: &[&'static str],
    ) -> Arc<Self> {
        let not = || "NOT_STARTED".to_owned();
        Arc::new(Self(Mutex::new(State {
            steps,
            calls: Vec::new(),
            closed: false,
            terminal: None,
            deadline_expired: false,
            session: false,
            source: not(),
            transaction: not(),
            delivery: not(),
            cleanup: not(),
            primary: None,
            premise: None,
            numeric_word: None,
            finalization,
            failing_steps: cleanup.to_vec(),
            cleanup_failures: Vec::new(),
            rows: 0,
            batches: 0,
            cancel_requested: false,
        })))
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().expect("state")
    }
}

impl State {
    fn open(&mut self) -> Result<(), Box<Raised>> {
        if self.closed || self.transaction != "NOT_STARTED" {
            return Err(Box::new(Raised::new(EXECUTION_ERROR, "EXECUTION_REUSE")));
        }
        self.calls.push("open");
        self.session = true;
        "OPEN".clone_into(&mut self.transaction);
        "OPEN".clone_into(&mut self.delivery);
        Ok(())
    }

    fn finish(&mut self, commit: bool) {
        if self.closed {
            return;
        }
        if self.transaction == "OPEN" {
            if let Some(finalization) = self.finalization.clone() {
                "UNKNOWN".clone_into(&mut self.transaction);
                if self.primary.is_none() {
                    self.primary = Some(finalization);
                } else {
                    self.cleanup_failures.push(finalization);
                }
            } else {
                self.transaction = if commit { "COMMIT_ACK" } else { "ROLLBACK_ACK" }.to_owned();
            }
        }
        let failing: Vec<_> = (self.failing_steps.iter())
            .map(|step| failure_record(step, "OSError", None))
            .collect();
        self.cleanup_failures.extend(failing);
        self.closed = true;
        self.cleanup = if self.cleanup_failures.is_empty() {
            "CLOSED"
        } else {
            "FAILED"
        }
        .to_owned();
        self.calls.push("finish");
    }

    fn close(&mut self) {
        if self.closed {
            return;
        }
        self.terminal.get_or_insert("STOPPED_EARLY");
        if self.source != "EOF" {
            "EARLY_CLOSE".clone_into(&mut self.source);
            if self.delivery != "FAILED" {
                "INCOMPLETE".clone_into(&mut self.delivery);
            }
        }
        self.finish(false);
    }
}

impl Owner for StubOwner {}
impl OwnerMethods for StubOwner {
    fn failed_premise(&self, _error: &Raised) -> Option<FailedPremise> {
        self.state().premise.clone()
    }
    fn numeric_word(&self, _error: &Raised) -> Option<&'static str> {
        self.state().numeric_word
    }
    fn attempt(&self) -> String {
        "stub-attempt".to_owned()
    }
    /// `composition.attempt_facts(owner)`: `_closed`, `deadline_expired`, `session_id is not
    /// None`, `outcome`, `_terminal`.
    fn attempt_facts(&self) -> AttemptFacts {
        let s = self.state();
        AttemptFacts {
            closed: s.closed,
            deadline: s.deadline_expired,
            connected: s.session,
            outcome: ExecutionOutcome {
                attempt: "stub-attempt".to_owned(),
                source: s.source.clone(),
                transaction: s.transaction.clone(),
                delivery: s.delivery.clone(),
                cleanup: s.cleanup.clone(),
                rows: s.rows,
                batches: s.batches,
                bytes: 0,
                primary: s.primary.clone(),
                cleanup_failures: s.cleanup_failures.clone(),
                cancel_requested: s.cancel_requested,
                cancel_sent: false,
                cancel_observed: false,
                notes: Vec::new(),
            },
            terminal: s.terminal,
        }
    }
    fn open(&self) -> Result<(), Box<Raised>> {
        self.state().open()
    }
    fn __next__(&self) -> Result<Option<Managed>, Box<Raised>> {
        let mut s = self.state();
        if s.closed {
            return Ok(None);
        }
        if s.transaction == "NOT_STARTED" {
            s.open()?;
        }
        match s.steps.remove(0) {
            Step::Eof => {
                s.terminal = Some("COMPLETE");
                "EOF".clone_into(&mut s.source);
                "COMPLETE".clone_into(&mut s.delivery);
                s.finish(true);
                if s.primary.is_some() || !s.cleanup_failures.is_empty() {
                    // As the owner does: one wrapper says that finalization failed.
                    if s.primary.is_none() {
                        s.primary = Some(failure_record("finalization", "ExecutionError", None));
                    }
                    "FAILED".clone_into(&mut s.delivery);
                    return Err(Box::new(Raised::new(
                        EXECUTION_ERROR,
                        "EXECUTION_FINALIZATION",
                    )));
                }
                Ok(None)
            }
            Step::Raise(mut step) => {
                let word = step.text.clone();
                if word == "deadline" {
                    s.deadline_expired = true;
                    s.cancel_requested = true;
                    s.terminal = Some("DEADLINE");
                    step = Raised::new(EXECUTION_ERROR, "EXECUTION_CANCELED");
                } else if step.name == "TimeoutError" && word == "EXECUTION_DEADLINE" {
                    s.terminal = Some("DEADLINE");
                } else {
                    s.terminal.get_or_insert("FAILED");
                }
                if s.primary.is_none() {
                    s.primary = Some(failure_record("read", &step.name, None));
                }
                "FAILED".clone_into(&mut s.source);
                "FAILED".clone_into(&mut s.delivery);
                s.finish(false);
                Err(Box::new(step))
            }
            Step::Batch(rows) => {
                "READING".clone_into(&mut s.source);
                s.rows += i64::try_from(rows).expect("rows");
                s.batches += 1;
                let ids: Int64Array = (0..i64::try_from(rows).expect("rows")).collect();
                let batch =
                    RecordBatch::try_from_iter([("id", Arc::new(ids) as _)]).expect("a batch");
                Ok(Some(Managed::DuckDB(Arc::new(DuckDBBatch::new(batch)))))
            }
        }
    }
    fn close(&self) {
        self.state().close();
    }
    fn cancel(&self) {
        let mut s = self.state();
        if !s.closed && s.terminal.is_none() {
            s.cancel_requested = true;
            s.deadline_expired = false;
            s.terminal = Some("CANCELLED");
            "FAILED".clone_into(&mut s.source);
            "FAILED".clone_into(&mut s.delivery);
            s.finish(false);
        }
    }
    fn __exit__(&self, error: Option<&str>) {
        let mut s = self.state();
        if let Some(name) = error
            && s.primary.is_none()
        {
            s.terminal.get_or_insert("FAILED");
            s.primary = Some(failure_record("consumer", name, None));
            "FAILED".clone_into(&mut s.delivery);
        }
        s.close();
    }
    fn schema(&self) -> Result<SchemaRef, Box<Raised>> {
        panic!("schema read")
    }
}

/// `_stubbed(query, monkeypatch, steps, **options)`.
fn stubbed(steps: Vec<Step>) -> (Arc<ResultHandle>, Arc<StubOwner>) {
    stubbed_with(steps, None, &[])
}

fn stubbed_with(
    steps: Vec<Step>,
    finalization: Option<ExecutionFailure>,
    cleanup: &[&'static str],
) -> (Arc<ResultHandle>, Arc<StubOwner>) {
    let owner = StubOwner::new(steps, finalization, cleanup);
    (_handle(owner.clone(), "postgres_rows"), owner)
}

fn class(error: &ExecutionError) -> &'static str {
    match error {
        ExecutionError::RequestRejected(_) => "RequestRejected",
        ExecutionError::AttemptFailed(_) => "AttemptFailed",
        ExecutionError::HandleMisuse(_) => "HandleMisuse",
        ExecutionError::ExecutionErrorBase(_) => "ExecutionError",
    }
}

/// `with handle: body()`; the body's exception passes through (`__exit__` returns False).
fn within<T>(
    handle: &ResultHandle,
    body: impl FnOnce() -> Result<T, ExecutionError>,
) -> Result<T, ExecutionError> {
    handle.__enter__()?;
    let result = body();
    let error = result.as_ref().err().map(|e| (class(e), true));
    assert!(!handle.__exit__(error));
    result
}

/// `list(handle)`.
fn drain(handle: &ResultHandle) -> Result<Vec<Arc<ResultBatch>>, ExecutionError> {
    let mut batches = Vec::new();
    while let Some(batch) = handle.__next__()? {
        batches.push(batch);
    }
    Ok(batches)
}

fn attempt_failed(
    result: Result<impl std::fmt::Debug, ExecutionError>,
) -> Arc<pietto_execution::execution::_errors::AttemptFailed> {
    match result {
        Err(ExecutionError::AttemptFailed(failed)) => failed,
        other => panic!("not AttemptFailed: {other:?}"),
    }
}

fn outcome(handle: &ResultHandle) -> Arc<Outcome> {
    handle.outcome()
}

fn public_failure(
    code: &str,
    category: &str,
    phase: Option<&str>,
    sqlstate: Option<&str>,
    cause: Option<&str>,
) -> Failure {
    Failure {
        premise: None,
        column: None,
        rule: None,
        explanation: None,
        code: code.to_owned(),
        category: category.to_owned(),
        detail: None,
        phase: phase.map(str::to_owned),
        sqlstate: sqlstate.map(str::to_owned),
        cause: cause.map(str::to_owned),
    }
}

/// tests/test_execution_api_postgres_rows.py::test_manual_cancel_is_the_only_cross_thread_handle_control
#[test]
fn test_manual_cancel_is_the_only_cross_thread_handle_control() {
    let (handle, _) = stubbed(vec![Step::Batch(2), Step::Eof]);
    handle.cancel();
    let first = outcome(&handle);
    assert_eq!(
        (
            first.end.as_str(),
            first.cancel_requested,
            first.cancel_sent
        ),
        ("CANCELLED", true, false)
    );
    handle.cancel();
    assert_eq!(outcome(&handle), first);
}

/// tests/test_execution_api_postgres_rows.py::test_reading_to_the_end_commits_and_completes
///
/// Python's "no warning at collection": the handle is disarmed once the attempt ended (the
/// shell's finalizer warns only while `_finalizer` is armed).
#[test]
fn test_reading_to_the_end_commits_and_completes() {
    let (handle, owner) = stubbed(vec![Step::Batch(2), Step::Batch(3), Step::Eof]);
    let batches = within(&handle, || drain(&handle)).expect("batches");
    assert_eq!(
        batches.iter().map(|b| b.num_rows()).collect::<Vec<_>>(),
        [2, 3]
    );
    assert_eq!(batches[0].__repr__(), "ResultBatch(num_rows=2)");
    let facts = owner.attempt_facts();
    assert_eq!(
        (
            facts.outcome.source.as_str(),
            facts.outcome.transaction.as_str()
        ),
        ("EOF", "COMMIT_ACK")
    );
    assert!(!*handle._finalizer.lock().expect("finalizer"));
}

/// tests/test_execution_api_postgres_rows.py::test_outcomes_name_complete_stopped_failed_and_deadline
#[test]
fn test_outcomes_name_complete_stopped_failed_and_deadline() {
    let (complete, _) = stubbed(vec![Step::Batch(2), Step::Eof]);
    assert_eq!(outcome(&complete).end, "NOT_STARTED");
    within(&complete, || {
        assert_eq!(outcome(&complete).end, "OPEN");
        drain(&complete)
    })
    .expect("complete");
    let o = outcome(&complete);
    assert_eq!(
        (
            o.end.as_str(),
            o.transaction.as_str(),
            o.remote_source_use_end.as_str()
        ),
        ("COMPLETE", "COMMIT_ACK", "TRANSACTION_ACK")
    );
    assert_eq!((o.rows, o.batches, o.primary.is_none()), (2, 1, true));
    assert_eq!(
        (
            o.premise_compliance.as_str(),
            o.native_definition_lifetime_exclusion.as_str()
        ),
        ("NOT_INDEPENDENTLY_VERIFIED", "NOT_DEMONSTRATED")
    );

    let (stopped, _) = stubbed(vec![Step::Batch(2), Step::Batch(2), Step::Eof]);
    within(&stopped, || stopped.__next__()).expect("one batch");
    let o = outcome(&stopped);
    assert_eq!(
        (o.end.as_str(), o.transaction.as_str()),
        ("STOPPED_EARLY", "ROLLBACK_ACK")
    );

    let (failing, _) = stubbed(vec![
        Step::Batch(2),
        Step::Raise(Raised {
            column: Some("total".to_owned()),
            ..Raised::new(RESULT_ERROR, "VALUE_DOMAIN")
        }),
    ]);
    let failed = attempt_failed(within(&failing, || drain(&failing)));
    assert_eq!(failed.failure.column.as_deref(), Some("total"));
    assert_eq!(
        (
            failed.failure.code.as_str(),
            failed.failure.detail.as_deref()
        ),
        ("PIE-R3005", Some("result_value_out_of_range"))
    );
    let o = outcome(&failing);
    assert_eq!(failed.outcome.as_deref(), Some(&*o));
    assert_eq!(
        (o.end.as_str(), o.primary.as_ref()),
        ("FAILED", Some(&*failed.failure))
    );
    // `__context__`/`__cause__` None: AttemptFailed holds no chained exception (type-enforced).
    assert!(matches!(failing.__next__(), Ok(None)));

    let (late, _) = stubbed(vec![
        Step::Batch(2),
        Step::Raise(builtin("RuntimeError", "deadline")),
    ]);
    let expired = attempt_failed(drain(&late));
    assert_eq!(
        (expired.failure.code.as_str(), outcome(&late).end.as_str()),
        ("PIE-R3001", "DEADLINE")
    );
}

/// tests/test_execution_api_postgres_rows.py::test_caller_exceptions_pass_through_and_are_recorded
///
/// The `KeyboardInterrupt` raised inside a step (PIE-R3008 from `_run`'s `BaseException` branch)
/// is the shell's (`_handle.rs` `_run`: a Rust owner raises only `Exception`s); the with-block
/// half records PIE-R3008 for a `BaseException` the same way (`__exit__((name, false))`).
#[test]
fn test_caller_exceptions_pass_through_and_are_recorded() {
    let (handle, _) = stubbed(vec![Step::Batch(2), Step::Eof]);
    handle.__enter__().expect("entered");
    // `raise mine` in the block: `__exit__` returns False, so `mine` passes through.
    assert!(!handle.__exit__(Some(("ValueError", true))));
    let primary = outcome(&handle).primary.clone().expect("a primary");
    assert_eq!(
        (
            primary.code.as_str(),
            primary.phase.as_deref(),
            primary.cause.as_deref()
        ),
        ("PIE-R3007", Some("consumer"), Some("ValueError"))
    );
    assert_eq!(outcome(&handle).end, "FAILED");

    let (interrupted, _) = stubbed(vec![Step::Batch(2), Step::Eof]);
    interrupted.__enter__().expect("entered");
    assert!(!interrupted.__exit__(Some(("KeyboardInterrupt", false))));
    let primary = outcome(&interrupted).primary.clone().expect("a primary");
    assert_eq!(primary.code, "PIE-R3008");
}

/// tests/test_execution_api_postgres_rows.py::test_a_terminal_outcome_does_not_change_after_the_attempt_ended
#[test]
fn test_a_terminal_outcome_does_not_change_after_the_attempt_ended() {
    let (complete, owner) = stubbed(vec![Step::Batch(2), Step::Eof]);
    complete.__enter__().expect("entered");
    drain(&complete).expect("read to the end");
    let seen = outcome(&complete);
    assert!(!complete.__exit__(Some(("ValueError", true))));
    assert_eq!(outcome(&complete), seen);
    assert_eq!(
        (
            seen.end.as_str(),
            seen.transaction.as_str(),
            seen.delivery.as_str(),
            seen.primary.is_none()
        ),
        ("COMPLETE", "COMMIT_ACK", "COMPLETE", true)
    );
    assert!(owner.state().primary.is_none());

    let (stopped, owner) = stubbed(vec![Step::Batch(2), Step::Batch(2), Step::Eof]);
    stopped.__enter__().expect("entered");
    stopped.__next__().expect("a batch");
    stopped.close();
    let seen = outcome(&stopped);
    assert!(!stopped.__exit__(Some(("ValueError", true))));
    assert_eq!(outcome(&stopped), seen);
    assert_eq!(
        (
            seen.end.as_str(),
            seen.transaction.as_str(),
            seen.primary.is_none()
        ),
        ("STOPPED_EARLY", "ROLLBACK_ACK", true)
    );
    assert!(owner.state().primary.is_none());
}

/// tests/test_execution_api_postgres_rows.py::test_a_finalization_failure_keeps_the_identity_the_owner_recorded
#[test]
fn test_a_finalization_failure_keeps_the_identity_the_owner_recorded() {
    let record = || {
        Some(failure_record(
            "transaction",
            "SerializationFailure",
            Some("40001"),
        ))
    };
    let expected = public_failure(
        "PIE-R3006",
        "FINALIZATION",
        Some("transaction"),
        Some("40001"),
        Some("SerializationFailure"),
    );
    let (at_end, _) = stubbed_with(vec![Step::Batch(2), Step::Eof], record(), &[]);
    let failed = attempt_failed(within(&at_end, || drain(&at_end)));
    assert_eq!(*failed.failure, expected);
    let o = outcome(&at_end);
    assert_eq!(failed.outcome.as_deref(), Some(&*o));
    assert_eq!(o.primary.as_ref(), Some(&expected));
    assert_eq!(
        (
            o.end.as_str(),
            o.source.as_str(),
            o.transaction.as_str(),
            o.cleanup.as_str()
        ),
        ("FAILED", "EOF", "UNKNOWN", "CLOSED")
    );
    assert_eq!(o.remote_source_use_end, "REMOTE_QUIESCENCE_UNCONFIRMED");

    let (in_close, _) = stubbed_with(vec![Step::Batch(2), Step::Eof], record(), &[]);
    within(&in_close, || in_close.__next__()).expect("one batch");
    let o = outcome(&in_close);
    assert_eq!(o.primary.as_ref(), Some(&expected));
    assert_eq!(
        (o.end.as_str(), o.source.as_str(), o.transaction.as_str()),
        ("FAILED", "EARLY_CLOSE", "UNKNOWN")
    );
}

/// A cleanup read past `max_bytes` in `close()` before the end raises nothing: the outcome reports
/// the budget's refusal, not a failed ROLLBACK (PIE-R3006).
#[test]
fn a_cleanup_read_past_max_bytes_is_the_budget_refusal() {
    let record = ExecutionFailure::ExecutionFailureBase(Arc::new(ExecutionFailureBase {
        phase: "transaction".to_owned(),
        kind: "ExecutionError".to_owned(),
        sqlstate: None,
        detail: Some("EXECUTION_RESOURCE_LIMIT"),
    }));
    let (handle, _) = stubbed_with(vec![Step::Batch(2), Step::Eof], Some(record), &[]);
    within(&handle, || handle.__next__()).expect("one batch");
    let o = outcome(&handle);
    let expected = Failure {
        detail: Some("resource_limit_exceeded".to_owned()),
        ..public_failure(
            "PIE-R3004",
            "RESOURCE_LIMIT",
            Some("transaction"),
            None,
            Some("ExecutionError"),
        )
    };
    assert_eq!(o.primary.as_ref(), Some(&expected));
    assert_eq!(
        (o.end.as_str(), o.source.as_str(), o.transaction.as_str()),
        ("FAILED", "EARLY_CLOSE", "UNKNOWN")
    );
}

#[test]
fn only_a_source_failure_carries_its_premise_through_cleanup() {
    let subject = PremiseSubject::Key(vec!["zone".into(), "item_id".into()]);
    let key = FailedPremise {
        count: Some(2),
        ..FailedPremise::new("tenant.a", "Order.Items", subject)
    };
    for (label, detail, verified, expected) in [
        (
            "POSTGRES_SOURCE_UNIQUE",
            "source_key_duplicate",
            true,
            Some(&key),
        ),
        (
            "POSTGRES_SOURCE_UNIQUE",
            "source_key_duplicate",
            false,
            None,
        ),
        ("POSTGRES_SOURCE_OTHER", "internal_source_other", true, None),
    ] {
        let (handle, owner) = stubbed_with(
            vec![Step::Raise(Raised::new(EXECUTION_ERROR, label))],
            None,
            &["connection_close"],
        );
        owner.state().premise = verified.then(|| key.clone());
        let failed = attempt_failed(within(&handle, || drain(&handle)));
        let failure = failed.failure.as_ref();
        assert_eq!(failure.code, "PIE-R2007");
        assert_eq!(failure.detail.as_deref(), Some(detail));
        assert_eq!(failure.premise.as_deref(), expected);
        let shown = failure.__str__().expect("text").contains("Order.Items");
        assert_eq!(shown, expected.is_some());
        let end = outcome(&handle);
        assert_eq!(failed.outcome.as_deref(), Some(end.as_ref()));
        assert_eq!(end.primary.as_ref(), Some(failure));
        assert_eq!(end.cleanup_failures.len(), 1);
        assert!(end.cleanup_failures[0].premise.is_none());
    }
}

/// The owner's word for a numeric error is the detail of a statement failure alone.
#[test]
fn only_a_failed_statement_takes_the_owners_numeric_word() {
    let zero = Some("float_division_by_zero");
    for (sqlstate, word, code, expected) in [
        ("22012", zero, "PIE-R3003", zero),
        ("22012", None, "PIE-R3003", None),
        ("57014", zero, "PIE-R3002", None),
    ] {
        let mut raised = Raised::new(("psycopg.errors", "DataError"), "translated");
        raised.sqlstate = Some(sqlstate.to_owned());
        let (handle, owner) = stubbed(vec![Step::Raise(raised)]);
        owner.state().numeric_word = word;
        let failed = attempt_failed(within(&handle, || drain(&handle)));
        let failure = failed.failure.as_ref();
        assert_eq!(
            (failure.code.as_str(), failure.detail.as_deref()),
            (code, expected)
        );
        assert_eq!(outcome(&handle).primary.as_ref(), Some(failure));
    }
}

/// tests/test_execution_api_postgres_rows.py::test_cleanup_failures_follow_the_primary_in_their_order
#[test]
fn test_cleanup_failures_follow_the_primary_in_their_order() {
    let steps = ["statement_close", "connection_close"];
    let (failing, _) = stubbed_with(
        vec![
            Step::Batch(2),
            Step::Raise(Raised::new(RESULT_ERROR, "VALUE_DOMAIN")),
        ],
        None,
        &steps,
    );
    let failed = attempt_failed(within(&failing, || drain(&failing)));
    let o = outcome(&failing);
    assert_eq!(
        (failed.failure.code.as_str(), o.primary.as_ref()),
        ("PIE-R3005", Some(&*failed.failure))
    );
    assert_eq!(
        (o.end.as_str(), o.transaction.as_str(), o.cleanup.as_str()),
        ("FAILED", "ROLLBACK_ACK", "FAILED")
    );
    let expected: Vec<Failure> = (steps.iter())
        .map(|step| {
            public_failure(
                "PIE-R5001",
                "CLEANUP_FAILED",
                Some(step),
                None,
                Some("OSError"),
            )
        })
        .collect();
    assert_eq!(o.cleanup_failures, expected);

    let (closing, _) = stubbed_with(vec![Step::Batch(2), Step::Eof], None, &["connection_close"]);
    let failed = attempt_failed(within(&closing, || drain(&closing)));
    let o = outcome(&closing);
    assert_eq!(
        *failed.failure,
        public_failure(
            "PIE-R3006",
            "FINALIZATION",
            Some("finalization"),
            None,
            Some("ExecutionError")
        )
    );
    assert_eq!(
        (
            o.end.as_str(),
            o.source.as_str(),
            o.transaction.as_str(),
            o.delivery.as_str(),
            o.cleanup.as_str()
        ),
        ("FAILED", "EOF", "COMMIT_ACK", "FAILED", "FAILED")
    );
    assert_eq!(o.primary.as_ref(), Some(&*failed.failure));
    let phases = |o: &Outcome| -> Vec<(String, Option<String>)> {
        (o.cleanup_failures.iter())
            .map(|f| (f.code.clone(), f.phase.clone()))
            .collect()
    };
    let connection_close = vec![("PIE-R5001".to_owned(), Some("connection_close".to_owned()))];
    assert_eq!(phases(&o), connection_close);

    // The same cleanup failure in close() before the end has no primary.
    let (stopped, _) = stubbed_with(vec![Step::Batch(2), Step::Eof], None, &["connection_close"]);
    within(&stopped, || stopped.__next__()).expect("one batch");
    let o = outcome(&stopped);
    assert_eq!(
        (
            o.end.as_str(),
            o.transaction.as_str(),
            o.cleanup.as_str(),
            o.primary.is_none()
        ),
        ("STOPPED_EARLY", "ROLLBACK_ACK", "FAILED", true)
    );
    assert_eq!(phases(&o), connection_close);
}

/// tests/test_execution_api_postgres_rows.py::test_a_deadline_found_before_its_timer_fired_ends_as_deadline
#[test]
fn test_a_deadline_found_before_its_timer_fired_ends_as_deadline() {
    let (handle, owner) = stubbed(vec![Step::Raise(builtin(
        "TimeoutError",
        "EXECUTION_DEADLINE",
    ))]);
    let expired = attempt_failed(drain(&handle));
    let o = outcome(&handle);
    assert!(!owner.state().deadline_expired);
    assert_eq!(
        (
            expired.failure.code.as_str(),
            o.end.as_str(),
            o.deadline_expired
        ),
        ("PIE-R3001", "DEADLINE", true)
    );
}

/// tests/test_execution_api_postgres_rows.py::test_a_handle_runs_its_attempt_once
#[test]
fn test_a_handle_runs_its_attempt_once() {
    let (handle, owner) = stubbed(vec![Step::Batch(2), Step::Eof]);
    within(&handle, || drain(&handle)).expect("read");
    let before = outcome(&handle);
    match handle.__enter__() {
        Err(ExecutionError::HandleMisuse(misuse)) => assert_eq!(misuse.failure.code, "PIE-R4001"),
        Err(other) => panic!("{other:?}"),
        Ok(_) => {}
    }
    match handle.__next__() {
        Err(ExecutionError::HandleMisuse(misuse)) => assert_eq!(misuse.failure.code, "PIE-R4001"),
        Err(other) => panic!("{other:?}"),
        Ok(_) => {}
    }
    assert_eq!(outcome(&handle), before);
    assert_eq!(owner.state().calls, ["open", "finish"]);
}

/// tests/test_execution_api_postgres_rows.py::test_a_dropped_open_handle_warns_and_does_no_io
///
/// The shell's finalizer warns with `_dropped(owner, route)` while the handle is armed; the
/// warning and the owner's calls are observed here (no close, cancel or contact).
#[test]
fn test_a_dropped_open_handle_warns_and_does_no_io() {
    let (handle, owner) = stubbed(vec![Step::Batch(2), Step::Eof]);
    handle.__enter__().expect("entered");
    let attempt = handle.attempt();
    assert!(*handle._finalizer.lock().expect("finalizer"));
    let warning = _dropped(&*handle._owner, &handle._route);
    drop(handle);
    assert_eq!(
        (warning.code.as_str(), warning.outcome.end.as_str()),
        ("PIE-R5002", "DROPPED")
    );
    assert_eq!(warning.outcome.attempt, attempt);
    assert!(warning.text.contains(&attempt));
    assert_eq!(owner.state().calls, ["open"]);
}

/// tests/test_execution_api_postgres_rows.py::test_unopened_and_closed_handles_drop_silently
#[test]
fn test_unopened_and_closed_handles_drop_silently() {
    let (unopened, _) = stubbed(vec![Step::Batch(2), Step::Eof]);
    let (closed, _) = stubbed(vec![Step::Batch(2), Step::Eof]);
    closed.__enter__().expect("entered");
    closed.close();
    for handle in [unopened, closed] {
        assert!(!*handle._finalizer.lock().expect("finalizer"));
    }
}

/// tests/test_execution_api_postgres_rows.py::test_a_batch_is_exported_until_it_is_closed
#[test]
fn test_a_batch_is_exported_until_it_is_closed() {
    let (handle, _) = stubbed(vec![Step::Batch(2), Step::Batch(2), Step::Eof]);
    within(&handle, || {
        let first = handle.__next__()?.expect("first");
        let second = handle.__next__()?.expect("second");
        let schema = first.__arrow_c_schema__().expect("schema");
        let array = first.__arrow_c_array__().expect("array");
        assert_eq!(array.schema(), schema);
        // `StubBatch(fail="INTEROP_REQUEST")`: the export raised; the handle's refusal of it.
        assert!(second.__arrow_c_array__().is_ok());
        let transfer = ResultBatch::_refused(&Raised::new(RESULT_ERROR, "INTEROP_REQUEST"));
        assert_eq!(
            (
                transfer.failure.code.as_str(),
                transfer.failure.detail.as_deref()
            ),
            ("PIE-R4003", Some("internal_interop_request"))
        );
        assert!(std::ptr::eq(first.__enter__(), &*first));
        assert!(!first.__exit__());
        assert!(first.closed());
        assert_eq!(first.__repr__(), "ResultBatch(num_rows=2, closed=True)");
        let Err(closed) = first.__arrow_c_schema__() else {
            panic!("exported")
        };
        assert_eq!(closed.failure.code, "PIE-R4002");
        let Err(closed) = first.__arrow_c_array__() else {
            panic!("exported")
        };
        assert_eq!(closed.failure.code, "PIE-R4002");
        Ok(())
    })
    .expect("the block");
    assert!(ResultBatch::__init__().is_err());
}

/// `SINCE`, appended to the documented example's `main.pietto` (`since` fixture).
const SINCE: &str = "
query since(low: Int, note: Text | None):
    from items
    where id > low and (note is None or label != note)
    select:
        id
        tag = note
        next = low + 1
";

/// `api.write_example(...)` with `extra` appended to its `main.pietto`, in a directory unique
/// per call.
fn example_with(extra: &str) -> std::path::PathBuf {
    let example = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/postgres-project"
    );
    let root = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!(
        "forge_l5fp_exec3-since-{}-{}",
        std::process::id(),
        super::NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&root).expect("project dir");
    for name in ["pietto.toml", "main.pietto", "contract.json"] {
        let mut text = std::fs::read_to_string(format!("{example}/{name}")).expect("example");
        if name == "main.pietto" {
            // `id` is the key of the rows, which the order of a window needs.
            text = text.replace(
                "    label: Text\n",
                "    label: Text\n    id_key = unique(id)\n",
            );
            text.push_str(extra);
        }
        std::fs::write(root.join(name), text).expect("since");
    }
    root
}

/// `compiled(project, kind="query", name=name, literal_policy=policy)`.
fn compiled_named(
    root: &std::path::Path,
    name: &str,
    policy: &str,
) -> Arc<pietto_execution::execution::_query::CompiledQuery> {
    use super::s;
    pietto_execution::execution::_query::compile_query(
        &s(root.to_str().expect("UTF-8")),
        &s("main.pietto"),
        &s("query"),
        &s(name),
        &s("postgres"),
        &s("contract.json"),
        &s(policy),
        &super::supported(),
    )
    .unwrap_or_else(|_| panic!("compile_query"))
}

/// `access()` and `PREMISE` of the Python module.
fn public_access() -> pietto_execution::py::Value {
    use super::{int, s};
    use pietto_execution::execution::_access::PostgresAccess;
    use pietto_execution::py::{Instance, Value};
    Value::Object(Instance::PostgresAccess(Arc::new(PostgresAccess {
        host: s("127.0.0.1"),
        port: int(5432),
        database: s("app"),
        user: s("reader"),
        password: s("pw-5f1c9e-never-shown"),
        sslmode: s("disable"),
        ca_file: Value::None,
    })))
}

fn premise() -> pietto_execution::py::Value {
    use super::s;
    use pietto_execution::execution::_access::PostgresDeploymentPremise;
    use pietto_execution::py::{Instance, Value};
    Value::Object(Instance::PostgresDeploymentPremise(Arc::new(
        PostgresDeploymentPremise {
            schemas: Value::Tuple(vec![s("fixture"), s("pg_catalog")]),
            verify: pietto_execution::py::Value::Str("trust".into()),
        },
    )))
}

/// `execution.execute(query, route="postgres_rows", access=access(), premise=PREMISE,
/// parameters=parameters)` with the shell's defaults.
fn execute_query(
    query: &Arc<pietto_execution::execution::_query::CompiledQuery>,
    parameters: pietto_execution::py::Value,
) -> Result<Arc<ResultHandle>, pietto_execution::execution::_errors::RequestRejected> {
    use super::s;
    use pietto_execution::execution::_access::ExecutionLimits;
    use pietto_execution::py::{Instance, Value};
    pietto_execution::execution::_handle::execute(
        &Value::Object(Instance::CompiledQuery(query.clone())),
        &s("postgres_rows"),
        &public_access(),
        &premise(),
        &Value::Object(Instance::ExecutionLimits(Arc::new(
            ExecutionLimits::default(),
        ))),
        &s("stable"),
        &Value::None,
        &parameters,
        &Value::None,
        &super::supported(),
    )
}

/// `json.loads(query.emission)["sql"].encode()`.
fn emission_sql(query: &pietto_execution::execution::_query::CompiledQuery) -> Vec<u8> {
    let emission = query._emission.clone().expect("an emission");
    let document = pyvalue::json_read::loads(
        &pyvalue::PyStr::from(std::str::from_utf8(&emission).expect("UTF-8")),
        &mut Default::default(),
    )
    .expect("JSON");
    let pyvalue::json::Value::Object(pairs) = document else {
        panic!("an object")
    };
    (pairs.into_iter())
        .find_map(|(k, v)| match (k, v) {
            (pyvalue::json::Key::Str(k), pyvalue::json::Value::Str(v))
                if k.as_str() == Some("sql") =>
            {
                Some(v.as_str().expect("UTF-8").as_bytes().to_vec())
            }
            _ => None,
        })
        .expect("sql")
}

/// tests/test_execution_api_postgres_rows.py::test_execute_binds_parameters_by_name_without_any_io
///
/// Python's forbid (`_connect`, `drivers`, `socket.connect` raise): `execute` returns an
/// unopened attempt (its outcome `NOT_STARTED`, closed without a session); the request it
/// prepares is `composition.prepare_attempt`'s (`handle._owner.request`), read from that call.
#[test]
fn test_execute_binds_parameters_by_name_without_any_io() {
    use super::{int, s};
    use pietto_exec::_project::project_public_execution::prepare_attempt;
    use pietto_execution::execution::_query::{Template, export_bundle, load_bundle};
    use pietto_execution::py::{Instance, Value};
    use pietto_plan::_project::project_sql_emission_parameters::PyValue;

    let query = compiled_named(&example_with(SINCE), "since", "bind-safe");
    let template_sql = emission_sql(&query);
    let bundle = export_bundle(&Value::Object(Instance::CompiledQuery(query.clone())))
        .unwrap_or_else(|_| panic!("export_bundle"));
    let loaded = load_bundle(
        &Value::Bytes(bundle.payload.clone()),
        &s(&bundle.pin),
        &s(&bundle.producer),
        &s(&bundle.compatibility),
        &super::supported(),
    )
    .unwrap_or_else(|_| panic!("load_bundle"));
    let pint = |v: i64| PyValue::Int(v.into());
    let ptext = |v: &str| PyValue::Str(pyvalue::PyStr::from(v));
    // A loaded bundle binds every set of values afresh, like the live query.
    for target in [&query, &loaded] {
        let Template::Live(template) = &target._template else {
            panic!("a template")
        };
        for (parameters, arguments) in [
            (
                vec![
                    ("note", Value::Str("x".into()), ptext("x")),
                    ("low", int(5), pint(5)),
                ],
                vec![pint(5), ptext("x"), pint(1)],
            ),
            (
                vec![
                    ("low", int(-5), pint(-5)),
                    ("note", Value::None, PyValue::None),
                ],
                vec![pint(-5), PyValue::None, pint(1)],
            ),
        ] {
            let public = Value::Dict(
                (parameters.iter())
                    .map(|(name, value, _)| (s(name), value.clone()))
                    .collect(),
            );
            let handle = execute_query(target, public).unwrap_or_else(|e| panic!("{e:?}"));
            assert_eq!(handle.outcome().end, "NOT_STARTED");
            let private: indexmap::IndexMap<String, PyValue> = (parameters.into_iter())
                .map(|(name, _, value)| (name.to_owned(), value))
                .collect();
            let Value::Object(Instance::PostgresAccess(access)) = public_access() else {
                unreachable!()
            };
            let owner = prepare_attempt(
                template,
                Arc::new(access.private()),
                "postgres_rows",
                vec!["fixture".to_owned(), "pg_catalog".to_owned()],
                pietto_exec::_project::project_execution::Verify::Trust,
                Arc::new(pietto_exec::_project::project_execution::ExecutionLimits::default()),
                "stable",
                None,
                Some(&private),
                &super::supported(),
            )
            .unwrap_or_else(|e| panic!("{e:?}"));
            // One `$n` per parameter and slot; the statement is the template's.
            let binding = owner.request.binding.as_ref().expect("a binding");
            assert_eq!(format!("{:?}", binding.arguments), format!("{arguments:?}"));
            let rendered = match owner.request.artifact.fields() {
                pietto_exec::py::ArtifactFields::Project(base) => base.rendered.sql.clone(),
                pietto_exec::py::ArtifactFields::Compiled(base) => base.rendered.sql.clone(),
            };
            assert_eq!(rendered, template_sql);
            handle.close();
        }
    }
}

/// tests/test_execution_api_postgres_rows.py::test_execute_refuses_each_parameter_input_before_any_io
///
/// Python's forbid (`_connect`, `socket.connect` raise): each refusal is the public binding's,
/// raised by `execute` before any owner exists; `RequestRejected` holds no chained exception.
#[test]
fn test_execute_refuses_each_parameter_input_before_any_io() {
    use super::{int, s};
    use pietto_execution::py::Value;
    let query = compiled_named(&example_with(SINCE), "since", "preserve");
    let dict = |items: Vec<(Value, Value)>| Value::Dict(items);
    let (low, note) = (s("low"), s("note"));
    let cases = [
        (
            "missing",
            Value::None,
            "PIE-R1006",
            "parameter_names_mismatch",
        ),
        (
            "absent_name",
            dict(vec![(low.clone(), int(5))]),
            "PIE-R1006",
            "parameter_names_mismatch",
        ),
        (
            "extra_name",
            dict(vec![
                (low.clone(), int(5)),
                (note.clone(), s("x")),
                (s("high"), int(1)),
            ]),
            "PIE-R1006",
            "parameter_names_mismatch",
        ),
        (
            "bool_for_int",
            dict(vec![
                (low.clone(), Value::Bool(true)),
                (note.clone(), s("x")),
            ]),
            "PIE-R1006",
            "parameter_value_mismatch:0:Int",
        ),
        (
            "null_for_not_null",
            dict(vec![(low.clone(), Value::None), (note.clone(), s("x"))]),
            "PIE-R1006",
            "parameter_value_mismatch:0:Int",
        ),
        (
            "int_for_text",
            dict(vec![(low.clone(), int(5)), (note.clone(), int(5))]),
            "PIE-R1006",
            "parameter_value_mismatch:1:Text",
        ),
        (
            "pairs",
            Value::Tuple(vec![
                Value::Tuple(vec![low.clone(), int(5)]),
                Value::Tuple(vec![note.clone(), s("x")]),
            ]),
            "PIE-R1002",
            "parameters_type_mismatch",
        ),
        (
            "key_type",
            dict(vec![(int(0), int(5)), (note.clone(), s("x"))]),
            "PIE-R1002",
            "parameters_type_mismatch",
        ),
        (
            "overflow",
            dict(vec![
                (low.clone(), int(i64::MAX)),
                (note.clone(), Value::None),
            ]),
            "PIE-R1004",
            "slot_value_out_of_range",
        ),
    ];
    for (case, parameters, code, detail) in cases {
        let (got, got_detail, _) = super::refusal(execute_query(&query, parameters));
        assert_eq!(
            (got.as_str(), got_detail.as_deref()),
            (code, Some(detail)),
            "{case}"
        );
    }
}

const WINDOWED: &str = "
query windowed(k: Int, b: Int, p: Int, v: Int | None, f: Int):
    from items
    select:
        id
        a = lag(id, k, f) window(
            order by id)
        n = ntile(b) window(
            order by id)
        t = nth_value(id, p) window(
            order by id
            rows between unbounded preceding and unbounded following)
        l = lag(v) window(
            order by id)
";

/// tests/test_execution_api_postgres_rows.py::test_window_parameters_compile_and_bind_their_count_interval
///
/// Python's forbid (`_connect`, `socket.connect` raise): every check runs in `execute`, whose
/// accepted attempt is unopened; its request is `composition.prepare_attempt`'s.
#[test]
fn test_window_parameters_compile_and_bind_their_count_interval() {
    use super::{int, s};
    use pietto_exec::_project::project_public_execution::prepare_attempt;
    use pietto_execution::execution::_query::Template;
    use pietto_execution::py::{Instance, Value};
    use pietto_plan::_project::project_sql_emission_parameters::PyValue;

    let query = compiled_named(&example_with(WINDOWED), "windowed", "preserve");
    let names: Vec<&str> = (query._parameters.iter()).map(|p| p.0.as_str()).collect();
    assert_eq!(names, ["k", "b", "p", "v", "f"]);
    let max4 = i64::from(i32::MAX);
    // (case, values of k b p v f, refusal)
    type Case<'a> = (&'a str, [Option<i64>; 5], Option<(&'a str, &'a str)>);
    let cases: [Case; 7] = [
        (
            "lowest",
            [Some(0), Some(1), Some(1), None, Some(i64::MIN)],
            None,
        ),
        (
            "highest",
            [Some(max4), Some(max4), Some(max4), Some(1), Some(0)],
            None,
        ),
        (
            "offset_above_int4",
            [Some(max4 + 1), Some(1), Some(1), Some(1), Some(0)],
            Some(("PIE-R1004", "slot_value_out_of_range")),
        ),
        (
            "negative_offset",
            [Some(-1), Some(1), Some(1), Some(1), Some(0)],
            Some(("PIE-R1004", "slot_value_out_of_range")),
        ),
        (
            "zero_bucket",
            [Some(0), Some(0), Some(1), Some(1), Some(0)],
            Some(("PIE-R1004", "slot_value_out_of_range")),
        ),
        (
            "zero_position",
            [Some(0), Some(1), Some(0), Some(1), Some(0)],
            Some(("PIE-R1004", "slot_value_out_of_range")),
        ),
        (
            "null_count",
            [None, Some(1), Some(1), Some(1), Some(0)],
            Some(("PIE-R1006", "parameter_value_mismatch:0:Int")),
        ),
    ];
    let Template::Live(template) = &query._template else {
        panic!("a live template")
    };
    for (case, values, refusal) in cases {
        let named: Vec<(&str, Option<i64>)> =
            ["k", "b", "p", "v", "f"].into_iter().zip(values).collect();
        let public = Value::Dict(
            (named.iter())
                .map(|(n, v)| (s(n), v.map_or(Value::None, int)))
                .collect(),
        );
        let result = execute_query(&query, public);
        if let Some((code, detail)) = refusal {
            let (got, got_detail, _) = super::refusal(result);
            assert_eq!(
                (got.as_str(), got_detail.as_deref()),
                (code, Some(detail)),
                "{case}"
            );
            continue;
        }
        let handle = result.unwrap_or_else(|e| panic!("{case}: {e:?}"));
        assert_eq!(handle.outcome().end, "NOT_STARTED");
        let private: indexmap::IndexMap<String, PyValue> = (named.iter())
            .map(|(n, v)| {
                (
                    (*n).to_owned(),
                    v.map_or(PyValue::None, |v| PyValue::Int(v.into())),
                )
            })
            .collect();
        let Value::Object(Instance::PostgresAccess(access)) = public_access() else {
            unreachable!()
        };
        let owner = prepare_attempt(
            template,
            Arc::new(access.private()),
            "postgres_rows",
            vec!["fixture".to_owned(), "pg_catalog".to_owned()],
            pietto_exec::_project::project_execution::Verify::Trust,
            Arc::new(pietto_exec::_project::project_execution::ExecutionLimits::default()),
            "stable",
            None,
            Some(&private),
            &super::supported(),
        )
        .unwrap_or_else(|e| panic!("{case}: {e:?}"));
        // One `$n` per parameter in rendering order: k, f, b, p, v.
        let order: Vec<PyValue> = [0, 4, 1, 2, 3]
            .into_iter()
            .map(|i| values[i].map_or(PyValue::None, |v| PyValue::Int(v.into())))
            .collect();
        let binding = owner.request.binding.as_ref().expect("a binding");
        assert_eq!(
            format!("{:?}", binding.arguments),
            format!("{order:?}"),
            "{case}"
        );
        let rendered = match owner.request.artifact.fields() {
            pietto_exec::py::ArtifactFields::Project(base) => base.rendered.sql.clone(),
            pietto_exec::py::ArtifactFields::Compiled(base) => base.rendered.sql.clone(),
        };
        assert_eq!(rendered, emission_sql(&query), "{case}");
        handle.close();
    }
}

const COUNTED: &str = "
query counted(start: Int, length: Int, before: Int, most: Int):
    from items
    select:
        id
        part = substr(label, start, length)
        low = min(id) window(order by id rows before preceding)
    order by id
    limit most
";

/// Each count that a parameter gives outside a window argument is checked before a connection.
#[test]
fn a_substr_index_a_frame_offset_and_a_limit_are_checked_when_they_are_bound() {
    use super::{int, s};
    use pietto_execution::py::Value;

    let query = compiled_named(&example_with(COUNTED), "counted", "preserve");
    let (top, max4) = (i64::MAX, i64::from(i32::MAX));
    let run = |values: [i64; 4]| {
        let names = ["start", "length", "before", "most"];
        let named = names.into_iter().zip(values);
        execute_query(
            &query,
            Value::Dict(named.map(|(name, value)| (s(name), int(value))).collect()),
        )
    };
    for held in [[1, 0, 0, 0], [max4, max4, top, top]] {
        let handle = run(held).unwrap_or_else(|e| panic!("{held:?}: {e:?}"));
        assert_eq!(handle.outcome().end, "NOT_STARTED");
        handle.close();
    }
    for refused in [
        [0, 0, 0, 0],
        [max4 + 1, 0, 0, 0],
        [1, -1, 0, 0],
        [1, max4 + 1, 0, 0],
        [1, 0, -1, 0],
        [1, 0, 0, -1],
    ] {
        let (code, detail, _) = super::refusal(run(refused));
        assert_eq!(
            (code.as_str(), detail.as_deref()),
            ("PIE-R1004", Some("slot_value_out_of_range")),
            "{refused:?}"
        );
    }
}

/// A real PostgreSQL rows owner the handle's `_outcome` reads (`_private_outcome(owner)`):
/// `composition.attempt_facts(owner)` of the owner `prepare_attempt` builds for the documented
/// example (unopened: no connection exists).
struct Real(Mutex<pietto_exec::_project::project_execution_postgres::PostgresExecution>);

impl std::fmt::Debug for Real {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Real")
    }
}

impl Owner for Real {}
impl OwnerMethods for Real {
    fn attempt(&self) -> String {
        self.0.lock().expect("owner").attempt.clone()
    }
    fn attempt_facts(&self) -> AttemptFacts {
        let owner = self.0.lock().expect("owner");
        let (closed, deadline, connected, outcome, terminal) =
            pietto_exec::_project::project_public_execution::attempt_facts(&*owner);
        AttemptFacts {
            closed,
            deadline,
            connected,
            outcome,
            terminal,
        }
    }
    fn open(&self) -> Result<(), Box<Raised>> {
        panic!("opened")
    }
    fn __next__(&self) -> Result<Option<Managed>, Box<Raised>> {
        panic!("consumed")
    }
    fn close(&self) {
        panic!("closed through the handle")
    }
    fn cancel(&self) {
        panic!("cancelled through the handle")
    }
    fn __exit__(&self, _: Option<&str>) {
        panic!("exited")
    }
    fn schema(&self) -> Result<SchemaRef, Box<Raised>> {
        panic!("schema read")
    }
}

/// `_terminal_owner()` (no cursor, connection, guard or timer): the real owner, unopened.
fn terminal_owner() -> Real {
    use pietto_exec::_project::project_public_execution::prepare_attempt;
    use pietto_execution::execution::_query::Template;
    use pietto_execution::py::{Instance, Value};
    let root = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/postgres-project"
    );
    let query = super::compile(
        std::path::Path::new(root),
        "table",
        "active_items",
        "postgres",
    );
    let Template::Live(template) = &query._template else {
        panic!("a live template")
    };
    let Value::Object(Instance::PostgresAccess(access)) = public_access() else {
        unreachable!()
    };
    let owner = prepare_attempt(
        template,
        Arc::new(access.private()),
        "postgres_rows",
        vec!["fixture".to_owned(), "pg_catalog".to_owned()],
        pietto_exec::_project::project_execution::Verify::Trust,
        Arc::new(pietto_exec::_project::project_execution::ExecutionLimits::default()),
        "stable",
        None,
        None,
        &super::supported(),
    )
    .unwrap_or_else(|e| panic!("{e:?}"));
    Real(Mutex::new(owner))
}

fn private_outcome(owner: &Real) -> Outcome {
    pietto_execution::execution::_handle::_outcome(owner, "postgres_rows", None, false)
}

/// tests/test_execution_api_postgres_rows.py::test_manual_and_deadline_controls_keep_separate_immutable_winners
#[test]
fn test_manual_and_deadline_controls_keep_separate_immutable_winners() {
    let manual = terminal_owner();
    {
        let mut owner = manual.0.lock().expect("owner");
        owner.cancel(false);
        owner._deadline();
        owner._finish(false);
    }
    let o = private_outcome(&manual);
    assert_eq!(
        (o.end.as_str(), o.deadline_expired, o.cancel_requested),
        ("CANCELLED", false, true)
    );

    let deadline = terminal_owner();
    {
        let mut owner = deadline.0.lock().expect("owner");
        owner._deadline();
        owner.cancel(false);
        owner._finish(false);
    }
    let o = private_outcome(&deadline);
    assert_eq!(
        (o.end.as_str(), o.deadline_expired, o.cancel_requested),
        ("DEADLINE", true, true)
    );
}

/// tests/test_execution_api_postgres_rows.py::test_control_winner_blocks_late_send_before_open_and_after_close_or_eof
///
/// The unopened half as written. The closed and EOF halves forge a cursor and a blocking
/// cancel connection into an open owner; here the same owner closed (before any session) and
/// then cancelled: the late reply and the frozen outcome, with no connection to signal.
#[test]
fn test_control_winner_blocks_late_send_before_open_and_after_close_or_eof() {
    use pietto_exec::_project::project_execution_postgres::CancelSignal;
    let unopened = terminal_owner();
    {
        let mut owner = unopened.0.lock().expect("owner");
        assert_eq!(
            owner.cancel(false),
            CancelSignal {
                requested: true,
                sent: false,
                observed: false,
                late: false
            }
        );
        owner._finish(false);
    }
    // `_connection is None`: no session was ever established.
    assert!(!unopened.attempt_facts().connected);
    assert_eq!(private_outcome(&unopened).end, "CANCELLED");

    let closed = terminal_owner();
    closed.0.lock().expect("owner").close();
    let before = private_outcome(&closed);
    assert_eq!(
        closed.0.lock().expect("owner").cancel(false),
        CancelSignal {
            requested: false,
            sent: false,
            observed: false,
            late: true
        }
    );
    assert_eq!(private_outcome(&closed), before);
}

/// `access(**changes)` of the Python module: the public access with some fields replaced.
fn access_with(changes: &[(&str, pietto_execution::py::Value)]) -> pietto_execution::py::Value {
    use pietto_execution::execution::_access::PostgresAccess;
    use pietto_execution::py::{Instance, Value};
    let Value::Object(Instance::PostgresAccess(base)) = public_access() else {
        unreachable!()
    };
    let mut a = PostgresAccess {
        host: base.host.clone(),
        port: base.port.clone(),
        database: base.database.clone(),
        user: base.user.clone(),
        password: base.password.clone(),
        sslmode: base.sslmode.clone(),
        ca_file: base.ca_file.clone(),
    };
    for (field, value) in changes {
        let slot = match *field {
            "host" => &mut a.host,
            "port" => &mut a.port,
            "database" => &mut a.database,
            "password" => &mut a.password,
            "sslmode" => &mut a.sslmode,
            "ca_file" => &mut a.ca_file,
            _ => panic!("{field}"),
        };
        *slot = value.clone();
    }
    Value::Object(Instance::PostgresAccess(Arc::new(a)))
}

/// tests/test_execution_api_postgres_rows.py::test_execute_refuses_each_invalid_input_before_any_io
///
/// Every `REQUEST_CASES` case through `execute` with the module's other arguments. Python's forbid
/// (`_connect`, `drivers` and `socket.connect` raise): the refusal is `RequestRejected`, raised
/// before any owner exists (no attempt, no outcome); a refused request never opens one. The
/// private `ex.PostgresAccess` is no public `Value` (`Instance` has no variant for it): any
/// other object stands in for it, as Python's `type(access) is PostgresAccess` reads only the type.
#[test]
fn test_execute_refuses_each_invalid_input_before_any_io() {
    use super::{int, s};
    use pietto_execution::execution::_access::{ExecutionLimits, PostgresDeploymentPremise};
    use pietto_execution::py::{Instance, Value};
    let query = super::compile(
        std::path::Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/postgres-project"
        )),
        "table",
        "active_items",
        "postgres",
    );
    let schemas = |names: Value| {
        Value::Object(Instance::PostgresDeploymentPremise(Arc::new(
            PostgresDeploymentPremise {
                schemas: names,
                verify: pietto_execution::py::Value::Str("trust".into()),
            },
        )))
    };
    let tuple = |names: &[&str]| Value::Tuple(names.iter().map(|n| s(n)).collect());
    let limits = |batch_rows: i64| {
        Value::Object(Instance::ExecutionLimits(Arc::new(ExecutionLimits {
            batch_rows: int(batch_rows),
            ..ExecutionLimits::default()
        })))
    };
    let private = Value::Other {
        type_name: "PostgresAccess".to_owned(),
        repr: "PostgresAccess(host='127.0.0.1', port=5432, ...)".to_owned(),
    };
    let r = |sslmode: &str| ("sslmode", s(sslmode));
    let cases: Vec<(&str, &str, Value, &str, &str)> = vec![
        (
            "query_none",
            "query",
            Value::None,
            "PIE-R1001",
            "query_missing",
        ),
        (
            "sql_text",
            "query",
            s("SELECT * FROM fixture.items"),
            "PIE-R1002",
            "query_type_mismatch",
        ),
        (
            "route_none",
            "route",
            Value::None,
            "PIE-R1001",
            "route_missing",
        ),
        (
            "route_type",
            "route",
            int(5),
            "PIE-R1002",
            "route_type_mismatch",
        ),
        (
            "route_unknown",
            "route",
            s("postgres_other"),
            "PIE-R1003",
            "route_not_admitted",
        ),
        (
            "route_mysql",
            "route",
            s("mysql_rows"),
            "PIE-R1003",
            "route_dialect_mismatch",
        ),
        (
            "query_mysql",
            "query",
            super::test_execution_api_mysql_rows::as_mysql(&query),
            "PIE-R1003",
            "route_dialect_mismatch",
        ),
        (
            "access_none",
            "access",
            Value::None,
            "PIE-R1001",
            "access_missing",
        ),
        (
            "access_private",
            "access",
            private,
            "PIE-R1002",
            "access_type_mismatch",
        ),
        (
            "premise_none",
            "premise",
            Value::None,
            "PIE-R1001",
            "premise_missing",
        ),
        (
            "premise_tuple",
            "premise",
            tuple(&["fixture", "pg_catalog"]),
            "PIE-R1002",
            "premise_type_mismatch",
        ),
        (
            "limits_none",
            "limits",
            Value::None,
            "PIE-R1001",
            "limits_missing",
        ),
        (
            "limits_dict",
            "limits",
            Value::Dict(vec![(s("seconds"), int(1))]),
            "PIE-R1002",
            "limits_type_mismatch",
        ),
        (
            "isolation_none",
            "isolation",
            Value::None,
            "PIE-R1001",
            "isolation_missing",
        ),
        (
            "isolation_value",
            "isolation",
            s("read committed"),
            "PIE-R1002",
            "isolation_not_admitted",
        ),
        (
            "socket_directory",
            "access",
            access_with(&[("host", s("/var/run/postgresql")), r("require")]),
            "PIE-R1002",
            "access_profile_not_admitted",
        ),
        (
            "abstract_socket",
            "access",
            access_with(&[("host", s("@pietto")), r("require")]),
            "PIE-R1002",
            "access_profile_not_admitted",
        ),
        (
            "host_list",
            "access",
            access_with(&[("host", s("127.0.0.1,127.0.0.2")), r("require")]),
            "PIE-R1002",
            "access_profile_not_admitted",
        ),
        (
            "disable_off_loopback",
            "access",
            access_with(&[("host", s("localhost"))]),
            "PIE-R1002",
            "access_profile_not_admitted",
        ),
        (
            "verify_full",
            "access",
            access_with(&[r("verify-full")]),
            "PIE-R1002",
            "access_profile_not_admitted",
        ),
        (
            "ca_file_disable",
            "access",
            access_with(&[("ca_file", s("ca.pem"))]),
            "PIE-R1002",
            "access_profile_not_admitted",
        ),
        (
            "ca_file_system",
            "access",
            access_with(&[r("require"), ("ca_file", s("system"))]),
            "PIE-R1002",
            "access_profile_not_admitted",
        ),
        (
            "ca_file_empty",
            "access",
            access_with(&[r("require"), ("ca_file", s(""))]),
            "PIE-R1002",
            "access_profile_not_admitted",
        ),
        (
            "ca_file_nul",
            "access",
            access_with(&[r("require"), ("ca_file", s("ca\0.pem"))]),
            "PIE-R1002",
            "access_profile_not_admitted",
        ),
        (
            "ca_file_bytes",
            "access",
            access_with(&[r("require"), ("ca_file", Value::Bytes(b"ca.pem".to_vec()))]),
            "PIE-R1002",
            "access_profile_not_admitted",
        ),
        (
            "port_text",
            "access",
            access_with(&[("port", s("5432"))]),
            "PIE-R1002",
            "access_not_admitted",
        ),
        (
            "empty_password",
            "access",
            access_with(&[("password", s(""))]),
            "PIE-R1002",
            "access_not_admitted",
        ),
        (
            "password_none",
            "access",
            access_with(&[("password", Value::None)]),
            "PIE-R1002",
            "access_not_admitted",
        ),
        (
            "schemas_none",
            "premise",
            schemas(Value::None),
            "PIE-R1002",
            "premise_scope_mismatch",
        ),
        (
            "schemas_uncovered",
            "premise",
            schemas(tuple(&["public"])),
            "PIE-R1002",
            "premise_scope_mismatch",
        ),
        (
            "schemas_missing_catalog",
            "premise",
            schemas(tuple(&["fixture"])),
            "PIE-R1002",
            "premise_scope_mismatch",
        ),
        (
            "schemas_list",
            "premise",
            schemas(Value::Other {
                type_name: "list".to_owned(),
                repr: "['fixture']".to_owned(),
            }),
            "PIE-R1002",
            "premise_scope_mismatch",
        ),
        (
            "schemas_catalog",
            "premise",
            schemas(tuple(&["fixture", "information_schema"])),
            "PIE-R1002",
            "premise_scope_mismatch",
        ),
        (
            "batch_rows",
            "limits",
            limits(5000),
            "PIE-R1002",
            "limits_not_admitted",
        ),
    ];
    assert_eq!(cases.len(), 34);
    for (case, field, value, code, detail) in cases {
        let mut arguments = [
            (
                "query",
                Value::Object(Instance::CompiledQuery(query.clone())),
            ),
            ("route", s("postgres_rows")),
            ("access", public_access()),
            ("premise", premise()),
            (
                "limits",
                Value::Object(Instance::ExecutionLimits(Arc::new(
                    ExecutionLimits::default(),
                ))),
            ),
            ("isolation", s("stable")),
        ];
        arguments
            .iter_mut()
            .find(|(k, _)| *k == field)
            .expect(field)
            .1 = value;
        let [query, route, access, premise, limits, isolation] = arguments.map(|(_, v)| v);
        let refused = pietto_execution::execution::_handle::execute(
            &query,
            &route,
            &access,
            &premise,
            &limits,
            &isolation,
            &Value::None,
            &Value::None,
            &Value::None,
            &super::supported(),
        );
        let (got, got_detail, rejected) = super::refusal(refused);
        assert_eq!(
            (got.as_str(), got_detail.as_deref()),
            (code, Some(detail)),
            "{case}"
        );
        assert!(
            rejected.attempt.is_none() && rejected.outcome.is_none(),
            "{case}"
        );
    }
}

// The connection layer. Python ran the real `_connect` and pinned psycopg against
// `_pietto_execution_api.PostgresStub`, a wire stub; here pietto-drivers' client meets the same
// stub (`stub`), each test in a child process (a clean environment; the PyArrow pin met there).

const PASSWORD: &str = "pw-5f1c9e-never-shown";

/// The stub's answer: an authentication request (`R` with this method code) after the startup
/// message, this byte to an SSLRequest, or `S` and TLS with the named certificate of
/// `tests/fixtures/forge_l5fp_exec3_tls` (`api.server_tls`), then a password request.
#[derive(Clone, Copy)]
enum StubAnswer {
    Auth(i32),
    Ssl(u8),
    Tls(&'static str),
}

/// A connection, plain or TLS.
trait Wire: std::io::Read + std::io::Write {}
impl<T: std::io::Read + std::io::Write> Wire for T {}

const TLS: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/forge_l5fp_exec3_tls/"
);

/// `api.server_tls(tls, name)`: a server presenting the certificate `name`.
fn server_tls(name: &str) -> Arc<rustls::ServerConfig> {
    use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
    let read = |file: String| std::fs::read(TLS.to_owned() + &file).expect("a TLS fixture");
    let cert = CertificateDer::from(read(format!("{name}.der")));
    let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(read(format!("{name}.key.der"))));
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    Arc::new(
        rustls::ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .expect("protocol versions")
            .with_no_client_auth()
            .with_single_cert(vec![cert], key)
            .expect("the test certificate"),
    )
}

/// `api.PostgresStub`: what each connection sent, in order (`ssl_request`, `gssenc_request`,
/// `tls_hello`, `startup`, then `message <tag>` for each message after the authentication
/// request), and the startup parameters.
struct Stub {
    port: u16,
    events: Arc<Mutex<Vec<String>>>,
    startup: Arc<Mutex<Vec<(String, String)>>>,
}

impl Stub {
    fn new(answer: StubAnswer) -> Self {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("address").port();
        let (events, startup) = (Arc::default(), Arc::default());
        let (e, s) = (Arc::clone(&events), Arc::clone(&startup));
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(5)));
                let _ = stub_session(&mut stream, answer, &e, &s);
            }
        });
        Self {
            port,
            events,
            startup,
        }
    }

    fn events(&self) -> Vec<String> {
        lock(&self.events).clone()
    }

    fn param(&self, name: &str) -> Option<String> {
        (lock(&self.startup).iter())
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.clone())
    }

    /// `stub.replied`: the client answered the authentication request.
    fn replied(&self) -> bool {
        self.events().iter().any(|e| e == "message p")
    }
}

fn read_body(stream: &mut dyn std::io::Read) -> std::io::Result<Vec<u8>> {
    let mut len = [0u8; 4];
    stream.read_exact(&mut len)?;
    let mut body = vec![0u8; (u32::from_be_bytes(len) as usize).saturating_sub(4)];
    stream.read_exact(&mut body)?;
    Ok(body)
}

fn stub_session(
    stream: &mut dyn Wire,
    answer: StubAnswer,
    events: &Mutex<Vec<String>>,
    startup: &Mutex<Vec<(String, String)>>,
) -> std::io::Result<()> {
    let push = |event: &str| lock(events).push(event.to_owned());
    loop {
        let body = read_body(stream)?;
        let code = u32::from_be_bytes(body[..4].try_into().expect("a code"));
        match (code, answer) {
            (80_877_103, StubAnswer::Ssl(byte)) => {
                push("ssl_request");
                stream.write_all(&[byte])?;
                if byte == b'S' {
                    let mut first = [0u8; 1];
                    stream.read_exact(&mut first)?;
                    // A TLS record of type handshake (the ClientHello).
                    push(if first[0] == 0x16 {
                        "tls_hello"
                    } else {
                        "tls_other"
                    });
                    return Ok(());
                }
            }
            (80_877_103, StubAnswer::Tls(name)) => {
                push("ssl_request");
                stream.write_all(b"S")?;
                let connection = rustls::ServerConnection::new(server_tls(name))
                    .map_err(std::io::Error::other)?;
                let mut tls = rustls::StreamOwned::new(connection, stream);
                return stub_session(&mut tls, StubAnswer::Auth(3), events, startup);
            }
            (80_877_103, _) => {
                push("ssl_request");
                stream.write_all(b"N")?;
            }
            (80_877_104, _) => {
                push("gssenc_request");
                stream.write_all(b"N")?;
            }
            _ => {
                let mut fields =
                    (body[4..].split(|b| *b == 0)).map(|f| String::from_utf8_lossy(f).into_owned());
                let mut params = Vec::new();
                while let (Some(k), Some(v)) = (fields.next(), fields.next()) {
                    if k.is_empty() {
                        break;
                    }
                    params.push((k, v));
                }
                *lock(startup) = params;
                push("startup");
                let StubAnswer::Auth(method) = answer else {
                    return Ok(());
                };
                // MD5 carries a 4-byte salt.
                let salt: &[u8] = if method == 5 { b"salt" } else { b"" };
                let mut reply = vec![b'R'];
                reply.extend((8 + salt.len() as u32).to_be_bytes());
                reply.extend(method.to_be_bytes());
                reply.extend(salt);
                stream.write_all(&reply)?;
                loop {
                    let mut tag = [0u8; 1];
                    if stream.read(&mut tag)? == 0 {
                        return Ok(());
                    }
                    push(&format!("message {}", tag[0] as char));
                    read_body(stream)?;
                }
            }
        }
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Runs the calling test (`path` in this binary) again in a child; `true` in the parent.
fn rerun(path: &str) -> bool {
    if std::env::var_os(super::CHILD).is_some() {
        let _ = pietto_exec::_project::project_execution::PIN_CHECK.set(|_, _, _| Ok(()));
        return false;
    }
    let output = super::child(path, "connection", &[]);
    ran(&output);
    true
}

/// The child ran its one test and it passed.
fn ran(output: &std::process::Output) {
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && stdout.contains("test result: ok. 1 passed"),
        "{stdout}"
    );
}

/// `_attempt(query, access)`: `with execute(...): pass` fails.
fn connection_attempt(
    access: pietto_execution::py::Value,
) -> Arc<pietto_execution::execution::_errors::AttemptFailed> {
    use super::s;
    use pietto_execution::execution::_access::ExecutionLimits;
    use pietto_execution::py::{Instance, Value};
    let query = super::compile(
        std::path::Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/postgres-project"
        )),
        "table",
        "active_items",
        "postgres",
    );
    let handle = pietto_execution::execution::_handle::execute(
        &Value::Object(Instance::CompiledQuery(query)),
        &s("postgres_rows"),
        &access,
        &premise(),
        &Value::Object(Instance::ExecutionLimits(Arc::new(
            ExecutionLimits::default(),
        ))),
        &s("stable"),
        &Value::None,
        &Value::None,
        &Value::None,
        &super::supported(),
    )
    .unwrap_or_else(|e| panic!("{e:?}"));
    attempt_failed(within(&handle, || Ok(())))
}

/// `str(error)`.
fn text(failed: &pietto_execution::execution::_errors::AttemptFailed) -> String {
    failed.failure.__str__().expect("a known code")
}

fn on_stub(
    port: u16,
    changes: &[(&str, pietto_execution::py::Value)],
) -> pietto_execution::py::Value {
    let mut all = vec![("port", super::int(i64::from(port)))];
    all.extend(changes.iter().cloned());
    access_with(&all)
}

/// tests/test_execution_api_postgres_rows.py::test_only_scram_reaches_authentication_and_no_password_is_sent
///
/// Asked for trust, a password, MD5, GSS or SSPI, the client gives up before answering: no
/// password, hash or token leaves it, it never asks for GSS encryption, and the refusal explains
/// the SCRAM role without the password or the port. (The deadline timer's join is the owner's
/// `_finish`, ported in pietto-exec's in-crate `forge_l5fp_exec3`.)
#[test]
fn test_only_scram_reaches_authentication_and_no_password_is_sent() {
    const PATH: &str = "test_execution_api_postgres_rows::test_only_scram_reaches_authentication_and_no_password_is_sent";
    if rerun(PATH) {
        return;
    }
    for (method, code) in [
        ("trust", 0),
        ("password", 3),
        ("md5", 5),
        ("gss", 7),
        ("sspi", 9),
    ] {
        let stub = Stub::new(StubAnswer::Auth(code));
        let error = connection_attempt(on_stub(stub.port, &[]));
        let events = stub.events();
        assert_eq!(
            events.first().map(String::as_str),
            Some("startup"),
            "{method}"
        );
        assert_eq!(
            (
                stub.param("user").as_deref(),
                stub.param("database").as_deref()
            ),
            (Some("reader"), Some("app"))
        );
        assert!(!stub.replied(), "{method}: {events:?}");
        assert!(!events.iter().any(|e| e == "gssenc_request"));
        assert_eq!(
            (error.failure.code.as_str(), error.failure.cause.as_deref()),
            ("PIE-R2004", Some("OperationalError")),
            "{method}"
        );
        let shown = text(&error);
        assert!(shown.contains("SCRAM-SHA-256") && shown.contains("pg_hba.conf"));
        assert!(!shown.contains(PASSWORD) && !shown.contains(&stub.port.to_string()));
        let ended = error.outcome.as_ref().expect("an outcome");
        assert_eq!(ended.transaction, "NOT_STARTED");
    }
}

/// tests/test_execution_api_postgres_rows.py::test_connection_text_in_a_field_stays_one_literal_value
#[test]
fn test_connection_text_in_a_field_stays_one_literal_value() {
    const PATH: &str =
        "test_execution_api_postgres_rows::test_connection_text_in_a_field_stays_one_literal_value";
    if rerun(PATH) {
        return;
    }
    for database in [
        "app options='-c search_path=evil' host=/tmp",
        "postgresql://elsewhere.invalid/other",
        "app' host='/tmp",
    ] {
        let stub = Stub::new(StubAnswer::Auth(3));
        let error = connection_attempt(on_stub(stub.port, &[("database", super::s(database))]));
        assert_eq!(stub.events().first().map(String::as_str), Some("startup"));
        assert_eq!(
            (
                stub.param("user").as_deref(),
                stub.param("database").as_deref()
            ),
            (Some("reader"), Some(database))
        );
        let options = stub.param("options").expect("options");
        assert!(options.starts_with("-c statement_timeout=") && !options.contains("evil"));
        assert!(!stub.replied());
        assert_eq!(error.failure.code, "PIE-R2004");
    }
}

/// tests/test_execution_api_postgres_rows.py::test_require_encrypts_without_reading_home_certificates
///
/// `require` asks for TLS first and sends the ClientHello. The home certificates are never read
/// by construction: the client's only file input is the caller's `ca_file`
/// (`pietto_drivers::postgres::conn::ConnectParams` has no CA, CRL, certificate, key or password
/// file field and no default path; the unpinned control is libpq's and has no Rust counterpart).
#[test]
fn test_require_encrypts_without_reading_home_certificates() {
    const PATH: &str =
        "test_execution_api_postgres_rows::test_require_encrypts_without_reading_home_certificates";
    if rerun(PATH) {
        return;
    }
    let stub = Stub::new(StubAnswer::Ssl(b'S'));
    let error = connection_attempt(on_stub(stub.port, &[("sslmode", super::s("require"))]));
    assert_eq!(stub.events()[..2], ["ssl_request", "tls_hello"]);
    assert_eq!(error.failure.code, "PIE-R2004");
}

/// tests/test_execution_api_postgres_rows.py::test_require_never_continues_without_tls
#[test]
fn test_require_never_continues_without_tls() {
    const PATH: &str = "test_execution_api_postgres_rows::test_require_never_continues_without_tls";
    if rerun(PATH) {
        return;
    }
    let stub = Stub::new(StubAnswer::Ssl(b'N'));
    let error = connection_attempt(on_stub(stub.port, &[("sslmode", super::s("require"))]));
    let events = stub.events();
    assert_eq!(events.first().map(String::as_str), Some("ssl_request"));
    assert!(!events.iter().any(|e| e == "startup"), "{events:?}");
    assert_eq!(error.failure.code, "PIE-R2004");
}

/// tests/test_execution_api_postgres_rows.py::test_a_gssapi_request_reads_no_kerberos_input
///
/// Asked for GSSAPI, the client refuses without answering. No Kerberos input can be read: the
/// client has no GSSAPI (pietto-drivers links no Kerberos library and reads no `KRB5_*`
/// variable); the child's environment holds `KRB5_CONFIG`/`KRB5CCNAME` naming missing files.
#[test]
fn test_a_gssapi_request_reads_no_kerberos_input() {
    const PATH: &str =
        "test_execution_api_postgres_rows::test_a_gssapi_request_reads_no_kerberos_input";
    if std::env::var_os(super::CHILD).is_none() {
        let output = super::child(
            PATH,
            "connection",
            &[
                ("KRB5_CONFIG", "/nonexistent/pietto/krb5.conf"),
                ("KRB5CCNAME", "FILE:/nonexistent/pietto/ccache"),
            ],
        );
        ran(&output);
        return;
    }
    let _ = pietto_exec::_project::project_execution::PIN_CHECK.set(|_, _, _| Ok(()));
    let stub = Stub::new(StubAnswer::Auth(7));
    let error = connection_attempt(on_stub(stub.port, &[]));
    assert_eq!(error.failure.code, "PIE-R2004");
    assert!(!stub.replied());
}

/// tests/test_execution_api_postgres_rows.py::test_the_connection_carries_the_explicit_profile_only
///
/// The profile on the wire: the caller's user and database, the session options with the
/// 10-second statement limit, and the application name. The rest of Python's keyword set is
/// type-enforced: `ConnectParams` holds the caller's `ca_file` as the only file (no CA, CRL,
/// certificate, key or password file names), `require_scram` (SCRAM-SHA-256 only), no GSS
/// encryption, and `_connect` sets `channel_binding_required` exactly for `require` and
/// `VerifyFull` exactly when a `ca_file` is given.
#[test]
fn test_the_connection_carries_the_explicit_profile_only() {
    const PATH: &str =
        "test_execution_api_postgres_rows::test_the_connection_carries_the_explicit_profile_only";
    if rerun(PATH) {
        return;
    }
    let stub = Stub::new(StubAnswer::Auth(3));
    let error = connection_attempt(on_stub(stub.port, &[]));
    assert_eq!(error.failure.code, "PIE-R2004");
    let profile: Vec<_> = ["user", "database", "options", "application_name"]
        .map(|k| stub.param(k))
        .into_iter()
        .collect();
    assert_eq!(
        profile,
        [
            Some("reader".to_owned()),
            Some("app".to_owned()),
            Some(
                "-c statement_timeout=10000 -c client_encoding=UTF8 -c search_path=pg_catalog -c extra_float_digits=1 -c timezone=UTC -c standard_conforming_strings=on"
                    .to_owned()
            ),
            Some("pietto_private_execution".to_owned()),
        ]
    );
}

/// tests/test_execution_api_postgres_rows.py::test_a_driver_error_alone_is_a_connection_failure
///
/// `driver_error` is true for the driver's own exceptions only; a refused connection is the
/// driver's (`PIE-R2004`, `OperationalError`, `NOT_STARTED`). Python's `connect` raising a plain
/// `OSError` has no Rust counterpart: `Connection::connect` returns only the driver's `PgError`.
#[test]
fn test_a_driver_error_alone_is_a_connection_failure() {
    use pietto_drivers::postgres::errors::PgError;
    use pietto_exec::_project::project_execution_postgres::{OwnerError, driver_error};
    use pietto_plan::_project::project_sql_plan::Raised as Refusal;
    const PATH: &str =
        "test_execution_api_postgres_rows::test_a_driver_error_alone_is_a_connection_failure";
    if rerun(PATH) {
        return;
    }
    let pg = |class, sqlstate: Option<&str>| {
        OwnerError::Driver(PgError {
            class,
            sqlstate: sqlstate.map(str::to_owned),
            message: "refused".to_owned(),
        })
    };
    assert!(driver_error(&pg("OperationalError", None)));
    assert!(driver_error(&pg("InvalidPassword", Some("28P01"))));
    assert!(!driver_error(&OwnerError::Raised(Refusal::new(
        "OSError", "refused"
    ))));
    assert!(!driver_error(&OwnerError::Raised(Refusal::new(
        "RuntimeError",
        "can't start new thread"
    ))));
    let closed = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = closed.local_addr().expect("address").port();
    drop(closed);
    let error = connection_attempt(on_stub(port, &[]));
    assert_eq!(
        (error.failure.code.as_str(), error.failure.cause.as_deref()),
        ("PIE-R2004", Some("OperationalError"))
    );
    assert!(!text(&error).contains("PIE-R3999"));
    assert_eq!(
        error.outcome.as_ref().expect("an outcome").transaction,
        "NOT_STARTED"
    );
}

/// tests/test_execution_api_postgres_rows.py::test_a_caller_ca_verifies_the_chain_and_the_host_name
///
/// `api.tls_material`'s two CAs and four server certificates, made once by the host `openssl`
/// with the same subjects and SANs (`stage2/prep/l5fp-exec3/make_tls.sh`, valid for a century
/// instead of two days). With `ca_file` the startup, and so anything after it, reaches only a
/// server whose certificate chains to that CA and names the host; without it `require` accepts
/// any certificate. `("common", "ca", True)` is RG-SW-23 (owner SW-23, no common-name fallback):
/// natively the certificate that names the host only in its common name is refused in the
/// handshake, so that case asserts the registered refusal (no startup).
#[test]
fn test_a_caller_ca_verifies_the_chain_and_the_host_name() {
    const PATH: &str =
        "test_execution_api_postgres_rows::test_a_caller_ca_verifies_the_chain_and_the_host_name";
    if rerun(PATH) {
        return;
    }
    for (certificate, ca, reached) in [
        ("server", Some("ca"), true),
        ("server", Some("other_ca"), false),
        ("elsewhere", Some("ca"), false),
        ("common", Some("ca"), false), // RG-SW-23: libpq reaches the startup
        ("other_ip", Some("ca"), false),
        ("server", Some("absent"), false),
        ("elsewhere", None, true),
    ] {
        caller_ca(certificate, ca, reached);
    }
}

/// One case of the caller-CA test: the stub presents `certificate`, the access names `ca`.
fn caller_ca(certificate: &'static str, ca: Option<&str>, reached: bool) {
    // `tls.get(ca, tls["ca"].with_name(ca))`
    let ca_file = ca.map(|name| match name {
        "absent" => TLS.to_owned() + name,
        _ => format!("{TLS}{name}.crt"),
    });
    let mut changes = vec![("sslmode", super::s("require"))];
    changes.extend(ca_file.map(|file| ("ca_file", super::s(&file))));
    let stub = Stub::new(StubAnswer::Tls(certificate));
    let error = connection_attempt(on_stub(stub.port, &changes));
    let events = stub.events();
    let case = format!("{certificate} {ca:?}: {events:?}");
    assert!(
        error.failure.code == "PIE-R2004" && !stub.replied(),
        "{case}"
    );
    assert_eq!(
        events.first().map(String::as_str),
        Some("ssl_request"),
        "{case}"
    );
    assert_eq!(events.iter().any(|e| e == "startup"), reached, "{case}");
}

/// tests/test_execution_api_postgres_rows.py::test_a_null_device_that_is_not_one_is_refused_before_connecting
///
/// Both parameters (`missing`). `monkeypatch.setattr(pg, "Path", Device)` is pietto-exec's
/// `forge-hooks` seam of the stat; Python's recording `connect` is a listening stub that no
/// connection reaches.
#[test]
fn test_a_null_device_that_is_not_one_is_refused_before_connecting() {
    use pietto_emit::_project::forge_hooks::patch;
    const PATH: &str = "test_execution_api_postgres_rows::\
                        test_a_null_device_that_is_not_one_is_refused_before_connecting";
    if rerun(PATH) {
        return;
    }
    fn regular(path: &str) -> std::io::Result<bool> {
        assert_eq!(path, "/dev/null");
        Ok(false) // st_mode = S_IFREG | 0o644
    }
    fn missing(path: &str) -> std::io::Result<bool> {
        assert_eq!(path, "/dev/null");
        Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "/dev/null",
        ))
    }
    for device in [regular as fn(&str) -> std::io::Result<bool>, missing] {
        let _device = patch("project_execution_postgres.Path.stat", device);
        let stub = Stub::new(StubAnswer::Auth(3));
        let error = connection_attempt(on_stub(stub.port, &[]));
        assert_eq!(
            (error.failure.code.as_str(), error.failure.detail.as_deref()),
            ("PIE-R3999", Some("null_device_missing"))
        );
        let ended = error.outcome.as_ref().expect("an outcome");
        assert_eq!(ended.transaction, "NOT_STARTED");
        assert!(stub.events().is_empty());
    }
}
