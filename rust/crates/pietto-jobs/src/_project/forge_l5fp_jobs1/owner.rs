//! The lane's capture owner: a real compiled `PostgresExecution` that never connects, whose
//! service read yields fixed checked rows (as `forge_seam::Controlled` does: the real
//! `ExecutionPayloads` check and build each Arrow batch), and whose terminal fields
//! `close_owner` sets (`probe.close_owner`, SYNTHETIC_CLOSED_OWNER: the fields a route sets at
//! its end).

use std::collections::VecDeque;
use std::sync::Arc;

use pietto_exec::_project::project_execution::{
    CompiledOwner, ExecutionFailure, ExecutionFailureBase, ExecutionOutcome, ExecutionRequest,
};
use pietto_exec::_project::project_execution_binding_verification::State;
use pietto_exec::_project::project_execution_postgres::{OwnerError, PostgresExecution};
use pietto_exec::_project::project_execution_reader::{ExecutionPayloads, bind_stored_output};
use pietto_exec::_project::project_execution_source::SourceAdmissions;
use pietto_exec::_project::project_guard_runtime::GuardedExecutionRequest;
use pietto_exec::_project::project_refinement_enumeration::{Enumeration, RefinedExecutionRequest};
use pietto_results::_project::project_arrow_interop::ManagedBatch;
use pietto_results::_project::project_arrow_result::{ArrowResultBinding, Value};

use crate::_project::project_job_capture::CaptureOwner;
use crate::_project::project_job_workspace::{JobError, JobResult};

/// `probe.close_owner`'s keywords (its defaults are `Close::default()`).
#[derive(Clone, Debug)]
pub(super) struct Close {
    pub source: &'static str,
    pub transaction: &'static str,
    pub delivery: &'static str,
    pub cleanup: &'static str,
    /// `primary=(phase, kind)`.
    pub primary: Option<(&'static str, &'static str)>,
    pub cleanup_errors: Vec<(&'static str, &'static str)>,
    pub qualified: bool,
    pub opened: bool,
    pub guards: Option<Vec<&'static str>>,
    pub cancel: (bool, bool, bool),
}

impl Default for Close {
    fn default() -> Self {
        Self {
            source: "EOF",
            transaction: "COMMIT_ACK",
            delivery: "COMPLETE",
            cleanup: "CLOSED",
            primary: None,
            cleanup_errors: Vec::new(),
            qualified: true,
            opened: true,
            guards: None,
            cancel: (false, false, false),
        }
    }
}

fn failure((phase, kind): (&str, &str)) -> ExecutionFailure {
    ExecutionFailure::ExecutionFailureBase(Arc::new(ExecutionFailureBase {
        phase: phase.to_owned(),
        kind: kind.to_owned(),
        sqlstate: None,
        detail: None,
    }))
}

pub(super) struct Synthetic {
    pub owner: PostgresExecution,
    rows: VecDeque<Vec<Value>>,
    payloads: Option<ExecutionPayloads>,
    started: bool,
    eof: bool,
    shut: bool,
    /// After `close_owner`: its fields over `rows` observed rows.
    closing: Option<(Close, i64)>,
    /// The source pulls so far (`stage` calls that reached the owner, EOF included).
    pub pulls: usize,
    /// `owner._cancel.set()`: the outcome's `cancel_requested`.
    pub cancel: bool,
}

impl Synthetic {
    pub(super) fn new(owner: PostgresExecution, rows: Vec<Vec<Value>>) -> Self {
        Self {
            owner,
            rows: rows.into(),
            payloads: None,
            started: false,
            eof: false,
            shut: false,
            closing: None,
            pulls: 0,
            cancel: false,
        }
    }

    /// One more fetch of checked `rows`, after those queued (the page a caller pulls next).
    pub(super) fn push(&mut self, rows: Vec<Value>) {
        self.rows.push_back(rows);
    }

    /// `probe.close_owner(owner, rows, **close)`.
    pub(super) fn close_owner(&mut self, rows: i64, close: Close) {
        self.closing = Some((close, rows));
    }

    fn states(&self) -> (&'static str, &'static str, &'static str, &'static str) {
        let (source, transaction, delivery, cleanup) = match (&self.closing, self.eof, self.started)
        {
            (Some((c, _)), _, _) => return (c.source, c.transaction, c.delivery, c.cleanup),
            (None, true, _) => ("EOF", "COMMIT_ACK", "COMPLETE", "CLOSED"),
            (None, false, true) => ("READING", "OPEN", "OPEN", "NOT_STARTED"),
            (None, false, false) => ("NOT_STARTED", "NOT_STARTED", "NOT_STARTED", "NOT_STARTED"),
        };
        (
            source,
            transaction,
            delivery,
            if self.shut { "CLOSED" } else { cleanup },
        )
    }
}

impl CompiledOwner for Synthetic {
    fn owner_route(&self) -> &'static str {
        "postgres_rows"
    }
    fn request(&self) -> Arc<ExecutionRequest> {
        self.owner.request.clone()
    }
    fn captured(&self) -> State {
        CompiledOwner::captured(&self.owner)
    }
    fn outcome(&self) -> ExecutionOutcome {
        let real = self.owner.outcome();
        let (source, transaction, delivery, cleanup) = self.states();
        let (rows, batches, bytes) = match (&self.closing, &self.payloads) {
            (Some((_, rows)), _) => (*rows, i64::from(*rows != 0), 0),
            (None, Some(p)) => (p.rows, p.batches, p.bytes),
            (None, None) => (0, 0, 0),
        };
        let mut outcome = ExecutionOutcome {
            source: source.to_owned(),
            transaction: transaction.to_owned(),
            delivery: delivery.to_owned(),
            cleanup: cleanup.to_owned(),
            rows,
            batches,
            bytes,
            ..real
        };
        outcome.cancel_requested |= self.cancel;
        if let Some((close, _)) = &self.closing {
            outcome.primary = close.primary.map(failure);
            outcome.cleanup_failures = close.cleanup_errors.iter().copied().map(failure).collect();
            (
                outcome.cancel_requested,
                outcome.cancel_sent,
                outcome.cancel_observed,
            ) = close.cancel;
        }
        outcome
    }
    fn qualified(&self) -> bool {
        self.closing
            .as_ref()
            .map_or(self.started, |(c, _)| c.qualified)
    }
    fn context_open(&self) -> bool {
        self.closing
            .as_ref()
            .map_or(self.started, |(c, _)| c.opened)
    }
    fn guard_states(&self) -> Option<Vec<String>> {
        let guards = self.closing.as_ref()?.0.guards.as_ref()?;
        Some(guards.iter().map(|g| (*g).to_owned()).collect())
    }
    fn closed(&self) -> bool {
        self.eof || self.shut || self.closing.is_some()
    }
    fn transaction(&self) -> String {
        self.states().1.to_owned()
    }
    fn guarded_request(&self) -> Option<Arc<GuardedExecutionRequest>> {
        self.owner.guarded_request.clone()
    }
    fn refined_request(&self) -> Option<Arc<RefinedExecutionRequest>> {
        self.owner.refined_request.clone()
    }
    fn source_admissions(&self) -> Option<Arc<SourceAdmissions>> {
        self.owner.source_admissions.clone()
    }
}

impl CaptureOwner for Synthetic {
    fn payloads(&self) -> Option<(i64, i64, Arc<ArrowResultBinding>)> {
        (self.payloads.as_ref()).map(|p| (p.rows, p.batches, Arc::clone(&p.binding)))
    }
    /// One fixed fetch, checked as the route checks a native one; after the last, the
    /// source's EOF and an acknowledged COMMIT.
    fn next_batch(&mut self) -> JobResult<Option<ManagedBatch>> {
        if self.closed() {
            return Ok(None);
        }
        if !self.started {
            self.open()?;
        }
        self.pulls += 1;
        let Some(rows) = self.rows.pop_front() else {
            self.eof = true;
            return Ok(None);
        };
        let payloads = self.payloads.as_mut().expect("opened");
        Ok(Some(payloads.accept(&rows).map_err(OwnerError::from)?))
    }
    fn enumeration(&self) -> Option<Arc<Enumeration>> {
        None
    }
    /// The stored output's producer, a reading source and an open transaction, with no
    /// connection.
    fn open(&mut self) -> JobResult<()> {
        if self.closed() || self.started {
            return Err(JobError::store("FORGE_SOURCE_REUSE"));
        }
        let request = &self.owner.request;
        let output = (request.output.as_ref()).ok_or_else(|| JobError::store("FORGE_OUTPUT"))?;
        let producer = bind_stored_output(output, &request.route).map_err(OwnerError::from)?;
        let payloads =
            ExecutionPayloads::new(request, None, Some(producer)).map_err(OwnerError::from)?;
        self.payloads = Some(payloads);
        self.started = true;
        Ok(())
    }
    /// `owner.close()`: idempotent; the source and transaction keep what they observed.
    fn close(&mut self) {
        self.shut = true;
    }
}
