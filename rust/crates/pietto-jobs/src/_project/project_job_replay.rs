//! Mirror of `pietto._project.project_job_replay` (`src/pietto/_project/project_job_replay.py`, 875 lines; Pietto 191f0eed).
#![allow(
    clippy::too_many_arguments,
    clippy::type_complexity,
    clippy::new_without_default
)] // Python signatures kept (RS-6)
#![allow(
    clippy::should_implement_trait,
    clippy::wrong_self_convention,
    clippy::upper_case_acronyms,
    clippy::enum_variant_names
)] // Python names kept (RS-6)

use std::cell::{Cell, Ref, RefCell};
use std::sync::{Arc, Mutex};

use arrow_schema::SchemaRef;
use arrow_select::concat::concat_batches;
use indexmap::IndexMap;
use pietto_exec::_project::project_execution::results_raised;
use pietto_plan::_project::project_sql_emission_parameters::PyValue;
use pietto_project_base::_project::project_compiled_schema as schema;
use pietto_results::_project::project_arrow_interop::{ManagedBatch, manage_batch};
use pietto_results::_project::project_arrow_result::{BatchLimits, Carrier, bind_arrow};
use pyvalue::json::{Key, Value as Json};
use pyvalue::unicode::str_is_printable;
use pyvalue::{PyInt, PyStr};
use rusqlite::{Connection, OptionalExtension, params};
use rustix::process::{Pid, getpid};

use crate::_project::project_job_capture::{
    _retain, _scope, _snapshot, CheckedChunk, CheckpointSnapshot, Member, SnapshotReader,
    StoredOutput, checkpoint_snapshot, frontier, holes, stored_binding, verified_stored_output,
};
use crate::_project::project_job_chunks as chunks;
use crate::_project::project_job_store::{
    _FENCE, _advance, _fence, _identity_request, _operate, OperationResult, Publisher, object,
    restated,
};
use crate::_project::project_job_workspace::{
    JobError, JobResult, Workspace, new_identity, read, supports, valid_identity,
};
use crate::py::DeliveryOrSavedScopeEnd;

/// py: `_project/project_job_replay.py:55`
pub const MODES: &[&str] = &["complete_capture", "committed_prefix"];

/// py: `_project/project_job_replay.py:56`
pub const EXHAUSTED: &str = "SAVED_SCOPE_EXHAUSTED";

/// py: `_project/project_job_replay.py:57`
pub const MAX_ACCEPTANCE_SECONDS: i64 = 86400;

/// py: `_project/project_job_replay.py:58`
pub const MAX_PURPOSE_BYTES: i64 = 256;

/// py: `_project/project_job_replay.py:60`: the trusted host wall clock (`time.time`). Python
/// tests inject explicit boundaries; Rust has no injection point (as the sink's `_wall`).
pub fn _wall() -> f64 {
    #[cfg(any(test, feature = "forge-seam"))]
    if let Some(now) = WALL.get() {
        return now;
    }
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64())
}

/// py: `_project/project_job_replay.py:61`: `time.monotonic`.
pub fn _monotonic() -> f64 {
    #[cfg(any(test, feature = "forge-seam"))]
    if let Some(now) = MONOTONIC.get() {
        return now;
    }
    let now = rustix::time::clock_gettime(rustix::time::ClockId::Monotonic);
    let now = (now.tv_sec * 1_000_000_000 + now.tv_nsec) as f64 / 1e9;
    #[cfg(test)]
    let now = now + MONOTONIC_SHIFT.get();
    now
}

#[cfg(any(test, feature = "forge-seam"))]
thread_local! {
    /// Test-only clock seams (Q2(b): Python's tests patch replay's `_wall`): this thread's wall
    /// and monotonic clocks, when set (`workspace_oracle` holds both over one short acceptance).
    pub static WALL: std::cell::Cell<Option<f64>> = const { std::cell::Cell::new(None) };
    pub static MONOTONIC: std::cell::Cell<Option<f64>> = const { std::cell::Cell::new(None) };
}

#[cfg(test)]
thread_local! {
    /// Test-only clock seam (L5 ruling Q2(b): Python's tests patch `_monotonic` of replay,
    /// publication and extraction): seconds added to this thread's monotonic clock.
    pub(crate) static MONOTONIC_SHIFT: std::cell::Cell<f64> = const { std::cell::Cell::new(0.0) };
    /// Test-only step seam (Q2(b): Python's tests wrap or replace `_rebatch` and `_covered`):
    /// called with the step's name (`rebatch` after a decode, `covered` before the check); an
    /// error is the step's.
    #[allow(clippy::type_complexity)]
    pub(crate) static HOOK: RefCell<Option<Box<dyn FnMut(&str) -> JobResult<()>>>> = const { RefCell::new(None) };
}

/// The test-only step seam (`HOOK`); taken out while it runs, so it may call back in.
#[cfg(test)]
pub(crate) fn hook(step: &str) -> JobResult<()> {
    let Some(mut hook) = HOOK.with(|h| h.borrow_mut().take()) else {
        return Ok(());
    };
    let result = hook(step);
    HOOK.with(|h| {
        h.borrow_mut().get_or_insert(hook);
    });
    result
}

/// py: `_project/project_job_replay.py:65`
pub fn _replaying(workspace: &Workspace) -> JobResult<()> {
    if !supports(workspace, "saved-replay") {
        return Err(JobError::store("WORKSPACE_REPLAY_FORMAT"));
    }
    Ok(())
}

/// py: `_project/project_job_replay.py:70`
/// Allocate a consumer identity before binding its acceptance.
pub fn new_consumer() -> String {
    new_identity("csm")
}

/// py: `_project/project_job_replay.py:76`
/// A process-local caller acceptance to read one saved result; never stored.
///
/// It is a read capability inside the private cooperating-user boundary, not source authority
/// or proof of any organization's policy. No stored row, receipt, copy or recovered record mints
/// one; identities authenticate nobody. Only `accept_saved_read` makes one (the private fields
/// are Python's `_ACCEPTED` registry) and it has no `Clone` (Python's `__reduce_ex__` refuses a
/// copy).
pub struct SavedReadAcceptance {
    pub workspace: String,
    pub job: String,
    pub generation: String,
    pub checkpoint: String,
    pub consumer: String,
    pub scope: String,
    pub extent: i64,
    pub purpose: String,
    pub route: String,
    pub batch_rows: i64,
    pub seconds: i64,
    pub accepted_at: f64,
    pub(crate) _stored_output: Arc<StoredOutput>,
    _deadline: f64,
    _pid: Pid,
}
impl std::fmt::Debug for SavedReadAcceptance {
    /// The dataclass repr: `_stored_output`, `_deadline` and `_pid` are `repr=False`.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SavedReadAcceptance")
            .field("workspace", &self.workspace)
            .field("job", &self.job)
            .field("generation", &self.generation)
            .field("checkpoint", &self.checkpoint)
            .field("consumer", &self.consumer)
            .field("scope", &self.scope)
            .field("extent", &self.extent)
            .field("purpose", &self.purpose)
            .field("route", &self.route)
            .field("batch_rows", &self.batch_rows)
            .field("seconds", &self.seconds)
            .field("accepted_at", &self.accepted_at)
            .finish_non_exhaustive()
    }
}
impl PartialEq for SavedReadAcceptance {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for SavedReadAcceptance {}
impl std::hash::Hash for SavedReadAcceptance {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl SavedReadAcceptance {
    /// py: line 100
    pub fn __reduce_ex__(&self, _protocol: i64) -> JobResult<()> {
        Err(JobError::store("ACCEPTANCE_COPY"))
    }
}

/// py: `_project/project_job_replay.py:104`
/// Issued here, by this process, and within both validity bounds now. (Issued by
/// `accept_saved_read` is the type's private constructor.)
pub fn _accepted(acceptance: &SavedReadAcceptance) -> JobResult<&SavedReadAcceptance> {
    if acceptance._pid != getpid() {
        return Err(JobError::store("ACCEPTANCE_FOREIGN_PROCESS"));
    }
    // A wall-clock rollback cannot lengthen it: the monotonic deadline also binds.
    if !(_monotonic() < acceptance._deadline
        && _wall() < acceptance.accepted_at + acceptance.seconds as f64)
    {
        return Err(JobError::store("ACCEPTANCE_EXPIRED"));
    }
    Ok(acceptance)
}

/// Test seam (feature `forge-seam`): Python's tests patch the clock (`_monotonic`) and
/// `os.getpid` that `_accepted` compares these private fields with; here the fields move.
#[cfg(feature = "forge-seam")]
impl SavedReadAcceptance {
    pub fn forge(&mut self, deadline: Option<f64>, pid: Option<Pid>) {
        if let Some(deadline) = deadline {
            self._deadline = deadline;
        }
        if let Some(pid) = pid {
            self._pid = pid;
        }
    }
}

/// py: `_project/project_job_replay.py:119`
/// Fresh trust, exact binding/output correspondence and bounded validity. `values` and
/// `parameters` are `restated`'s; `supported` is `supported_compatibility()` (as for
/// `stored_binding`).
pub fn accept_saved_read(
    workspace: &Workspace,
    job: &str,
    generation: &str,
    checkpoint: &str,
    consumer: &str,
    scope: &str,
    extent: i64,
    purpose: &PyStr,
    route: &str,
    values: &[PyValue],
    expected_pin: &str,
    accepted_producer: &str,
    accepted_compatibility: &[schema::Value],
    seconds: i64,
    batch_rows: i64,
    parameters: Option<&IndexMap<String, PyValue>>,
    supported: &[schema::Value],
) -> JobResult<Arc<SavedReadAcceptance>> {
    _replaying(workspace)?;
    if !valid_identity(consumer, "csm") {
        return Err(JobError::store("CONSUMER_IDENTITY"));
    }
    if !valid_identity(checkpoint, "ckp") {
        return Err(JobError::store("CHECKPOINT_UNKNOWN"));
    }
    if !MODES.contains(&scope) || extent < 0 {
        return Err(JobError::store("CONSUMER_SCOPE"));
    }
    // A printable str has no lone surrogate, so it is UTF-8.
    let purpose = match purpose.as_str() {
        Some(text)
            if !text.is_empty()
                && str_is_printable(purpose)
                && text.len() as i64 <= MAX_PURPOSE_BYTES =>
        {
            text
        }
        _ => return Err(JobError::store("ACCEPTANCE_PURPOSE")),
    };
    if !(1..=MAX_ACCEPTANCE_SECONDS).contains(&seconds) {
        return Err(JobError::store("ACCEPTANCE_BOUND"));
    }
    if !(1..=chunks::MAX_ROWS).contains(&batch_rows) {
        return Err(JobError::store("ACCEPTANCE_BATCH_ROWS"));
    }
    let (template, binding, stored_route) = stored_binding(
        workspace,
        job,
        generation,
        expected_pin,
        accepted_producer,
        accepted_compatibility,
        supported,
    )?;
    if route != stored_route {
        return Err(JobError::store("ACCEPTANCE_ROUTE"));
    }
    restated(&template, &binding, values, parameters)?;
    let output = verified_stored_output(workspace, job, generation, &binding, route, supported)?;
    let snapshot = checkpoint_snapshot(workspace, job, generation, Some(checkpoint))?;
    if (&snapshot.contract, &snapshot.scheme) != (&output.contract, &output.scheme) {
        return Err(JobError::store("READER_SNAPSHOT"));
    }
    _covered(&snapshot, scope, extent)?;
    let accepted_at = _wall();
    Ok(Arc::new(SavedReadAcceptance {
        workspace: workspace.identity.clone(),
        job: job.to_owned(),
        generation: generation.to_owned(),
        checkpoint: checkpoint.to_owned(),
        consumer: consumer.to_owned(),
        scope: scope.to_owned(),
        extent,
        purpose: purpose.to_owned(),
        route: route.to_owned(),
        batch_rows,
        seconds,
        accepted_at,
        _stored_output: output,
        _deadline: _monotonic() + seconds as f64,
        _pid: getpid(),
    }))
}

/// py: `_project/project_job_replay.py:197`
pub fn _subject(
    acceptance: &SavedReadAcceptance,
    workspace: &Workspace,
    publisher: &Publisher,
) -> JobResult<()> {
    if (&acceptance.workspace, &acceptance.job) != (&workspace.identity, &publisher.job) {
        return Err(JobError::store("ACCEPTANCE_SUBJECT"));
    }
    Ok(())
}

/// py: `_project/project_job_replay.py:202`
/// The extent is recomputed by the checkpoint rules, never a cursor claim.
pub fn _covered(snapshot: &CheckpointSnapshot, scope: &str, extent: i64) -> JobResult<()> {
    #[cfg(test)]
    hook("covered")?;
    if snapshot.frontier != extent {
        return Err(JobError::store("ACCEPTANCE_EXTENT"));
    }
    // Complete capture is row coverage (recorded EOF, known end, no hole and a schema-bearing
    // member when empty); it is not remote transaction success.
    if scope == "complete_capture"
        && (snapshot.session_source.as_deref() != Some("EOF")
            || snapshot.observed_end != Some(extent)
            || !snapshot.holes.is_empty()
            || snapshot.members.is_empty())
    {
        return Err(JobError::store("CONSUMER_SCOPE"));
    }
    Ok(())
}

pub(crate) fn text(value: &str) -> Json {
    Json::Str(PyStr::from(value))
}

pub(crate) fn int(value: i64) -> Json {
    Json::Int(PyInt::from(value))
}

/// A result field the store itself wrote: its `str`, or its `int`.
pub(crate) fn result_str(result: &OperationResult, name: &str) -> JobResult<String> {
    match result.get(name)? {
        Json::Str(s) => Ok(s.as_str().expect("an identity").to_owned()),
        other => panic!("{name} is not a str: {other:?}"),
    }
}

pub(crate) fn result_int(result: &OperationResult, name: &str) -> JobResult<i64> {
    match result.get(name)? {
        Json::Int(i) => Ok(i.decimal_unlimited().parse().expect("a SQLite INTEGER")),
        other => panic!("{name} is not an int: {other:?}"),
    }
}

/// py: `_project/project_job_replay.py:217`
/// Atomically protect the exact checkpoint and register a fixed-scope consumer.
pub fn register_consumer(
    publisher: &Publisher,
    acceptance: &SavedReadAcceptance,
    operation: &str,
    not_after: Option<i64>,
) -> JobResult<OperationResult> {
    let workspace = publisher.r#use()?;
    _replaying(workspace)?;
    let acceptance = _accepted(acceptance)?;
    _subject(acceptance, workspace, publisher)?;
    if not_after.is_some_and(|n| n <= 0 || n as f64 <= _wall()) {
        return Err(JobError::store("CONSUMER_EXPIRED"));
    }
    let consumer = &acceptance.consumer;
    let scope = _scope(&Json::Object(vec![
        (Key::Str(PyStr::from("consumer")), text(consumer)),
        (Key::Str(PyStr::from("purpose")), text(&acceptance.purpose)),
    ]))?;
    let request = _identity_request(
        publisher,
        vec![
            ("consumer", text(consumer)),
            ("generation", text(&acceptance.generation)),
            ("checkpoint", text(&acceptance.checkpoint)),
            ("scope", text(&acceptance.scope)),
            ("extent", int(acceptance.extent)),
            ("purpose", text(&acceptance.purpose)),
            ("not_after", not_after.map_or(Json::Null, int)),
        ],
    );
    let effect = |c: &Connection| {
        let revision = _fence(c, publisher, _FENCE)?;
        if c.query_row(
            "SELECT 1 FROM consumer WHERE identity = ?",
            [consumer],
            |_| Ok(()),
        )
        .optional()?
        .is_some()
        {
            return Err(JobError::store("CONSUMER_EXISTS"));
        }
        let (retention, snapshot) = _retain(
            c,
            workspace,
            publisher,
            &acceptance.generation,
            Some(&acceptance.checkpoint),
            &scope,
        )?;
        _covered(&snapshot, &acceptance.scope, acceptance.extent)?;
        c.execute(
            "INSERT INTO consumer(identity, job, generation, checkpoint, binding, retention, scope, extent, purpose, not_after, publisher_epoch, publisher_instance) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                consumer,
                publisher.job,
                acceptance.generation,
                snapshot.checkpoint,
                snapshot.binding,
                retention,
                acceptance.scope,
                acceptance.extent,
                acceptance.purpose,
                not_after,
                publisher.epoch,
                publisher.instance
            ],
        )?;
        Ok((
            publisher.job.clone(),
            object(vec![
                (
                    "checkpoint",
                    snapshot.checkpoint.as_deref().map_or(Json::Null, text),
                ),
                ("consumer", text(consumer)),
                ("extent", int(acceptance.extent)),
                ("retention", text(&retention)),
                ("revision", int(revision)),
            ]),
        ))
    };
    // `payload=len(scope)`: Python's str length, in code points.
    let payload = scope.chars().count() as i64;
    _advance(
        publisher,
        _operate(
            workspace,
            operation,
            "register_consumer",
            &request,
            effect,
            payload,
            false,
        )?,
    )
}

/// py: `_project/project_job_replay.py:296`
/// The derived acknowledged frontier; any gap, overlap or excess refuses.
pub fn _progress(ranges: &[(i64, i64)], extent: Option<i64>) -> JobResult<i64> {
    let reached = frontier(ranges);
    if !holes(ranges, None).is_empty()
        || ranges.iter().map(|(a, b)| b - a).sum::<i64>() != reached
        || extent.is_some_and(|extent| reached > extent)
    {
        return Err(JobError::store("CONSUMER_PROGRESS"));
    }
    Ok(reached)
}

/// py: `_project/project_job_replay.py:308`
pub fn _reached(c: &Connection, consumer: &str) -> JobResult<i64> {
    // Test seam (Q2(b)): Python's tests replace `_reached` with a raise.
    #[cfg(test)]
    if let Some(error) = crate::_project::project_job_workspace::fault::at(
        "reached",
        c.path().unwrap_or(""),
        Some(c),
    ) {
        return Err(error);
    }
    // Acknowledgements form one chain from 0 (schema foreign key), so max(stop) is the frontier;
    // open_replay and the verifier recheck the whole chain.
    Ok(c.query_row(
        "SELECT coalesce(max(stop), 0) FROM acknowledgement WHERE consumer = ?",
        [consumer],
        |r| r.get(0),
    )?)
}

/// py: `_project/project_job_replay.py:317`
/// The registered facts equal this acceptance; retention and expiry now.
pub fn _consumer(
    c: &Connection,
    workspace: &Workspace,
    job: &str,
    acceptance: &SavedReadAcceptance,
) -> JobResult<CheckpointSnapshot> {
    type Row = (
        String,
        String,
        String,
        String,
        String,
        i64,
        String,
        Option<i64>,
        Option<String>,
        i64,
    );
    let row: Option<Row> = c
        .query_row(
            "SELECT k.generation, k.checkpoint, k.binding, k.retention, k.scope, k.extent, k.purpose, k.not_after, r.checkpoint, (SELECT count(*) FROM retention_release x WHERE x.retention = k.retention) FROM consumer k JOIN retention r ON r.identity = k.retention WHERE k.identity = ? AND k.job = ?",
            params![acceptance.consumer, job],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                    r.get(7)?,
                    r.get(8)?,
                    r.get(9)?,
                ))
            },
        )
        .optional()?;
    let Some((
        generation,
        checkpoint,
        binding,
        retention,
        scope,
        extent,
        purpose,
        not_after,
        kept,
        released,
    )) = row
    else {
        return Err(JobError::store("CONSUMER_UNKNOWN"));
    };
    if (&generation, &checkpoint, &scope, extent, &purpose)
        != (
            &acceptance.generation,
            &acceptance.checkpoint,
            &acceptance.scope,
            acceptance.extent,
            &acceptance.purpose,
        )
    {
        return Err(JobError::store("ACCEPTANCE_SUBJECT"));
    }
    if released != 0 {
        return Err(JobError::store("CONSUMER_RELEASED"));
    }
    if not_after.is_some_and(|n| _wall() >= n as f64) {
        return Err(JobError::store("CONSUMER_EXPIRED"));
    }
    let snapshot = _snapshot(
        c,
        workspace,
        job,
        &generation,
        Some(&checkpoint),
        Some(&retention),
    )?;
    if (&snapshot.binding, kept.as_ref()) != (&binding, Some(&checkpoint)) {
        return Err(JobError::store("CONSUMER_SCOPE"));
    }
    _covered(&snapshot, &scope, extent)?;
    Ok(snapshot)
}

/// py: `_project/project_job_replay.py:348`
/// A new durable session; every older session of the consumer is superseded.
pub fn open_replay(
    publisher: &Arc<Publisher>,
    acceptance: &Arc<SavedReadAcceptance>,
    operation: &str,
) -> JobResult<ReplaySession> {
    let workspace = publisher.r#use()?;
    _replaying(workspace)?;
    let accepted = _accepted(acceptance)?;
    _subject(accepted, workspace, publisher)?;
    let request = _identity_request(
        publisher,
        vec![
            ("consumer", text(&accepted.consumer)),
            ("accepted_at", int(accepted.accepted_at as i64)),
            ("seconds", int(accepted.seconds)),
            ("batch_rows", int(accepted.batch_rows)),
        ],
    );
    let mut taken = None;
    let effect = |c: &Connection| {
        let revision = _fence(c, publisher, _FENCE)?;
        let snapshot = _consumer(c, workspace, &publisher.job, accepted)?;
        let ranges: Vec<(i64, i64)> = c
            .prepare("SELECT start, stop FROM acknowledgement WHERE consumer = ?")?
            .query_map([&accepted.consumer], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let position = _progress(&ranges, Some(accepted.extent))?;
        let ordinal: i64 = c.query_row(
            "SELECT coalesce(max(ordinal), 0) + 1 FROM replay_session WHERE consumer = ?",
            [&accepted.consumer],
            |r| r.get(0),
        )?;
        let identity = new_identity("rps");
        c.execute(
            "INSERT INTO replay_session(identity, consumer, ordinal, position, accepted_at, seconds, batch_rows, publisher_epoch, publisher_instance) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                identity,
                accepted.consumer,
                ordinal,
                position,
                accepted.accepted_at as i64,
                accepted.seconds,
                accepted.batch_rows,
                publisher.epoch,
                publisher.instance
            ],
        )?;
        taken = Some(snapshot);
        Ok((
            publisher.job.clone(),
            object(vec![
                ("ordinal", int(ordinal)),
                ("position", int(position)),
                ("revision", int(revision)),
                ("session", text(&identity)),
            ]),
        ))
    };
    let result = _advance(
        publisher,
        _operate(
            workspace,
            operation,
            "open_replay",
            &request,
            effect,
            0,
            false,
        )?,
    )?;
    if result.observation != "COMMITTED_THIS_CALL" {
        return Err(JobError::store("REPLAY_REPLAYED"));
    }
    Ok(ReplaySession::new(
        publisher.clone(),
        acceptance.clone(),
        result_str(&result, "session")?,
        result_int(&result, "ordinal")?,
        result_int(&result, "position")?,
        taken.expect("committed this call"),
    ))
}

/// py: `_project/project_job_replay.py:419`
/// The latest session of its consumer, by this publisher, still eligible now.
pub fn _current(c: &Connection, replay: &ReplaySession) -> JobResult<()> {
    _accepted(&replay.acceptance)?;
    type Row = (i64, i64, Option<String>, Option<i64>, Option<i64>, i64);
    let row: Option<Row> = c
        .query_row(
            "SELECT s.ordinal, s.publisher_epoch, s.publisher_instance, (SELECT max(ordinal) FROM replay_session WHERE consumer = s.consumer), k.not_after, (SELECT count(*) FROM retention_release x WHERE x.retention = k.retention) FROM replay_session s JOIN consumer k ON k.identity = s.consumer WHERE s.identity = ? AND k.job = ?",
            params![replay.identity, replay.publisher.job],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
        )
        .optional()?;
    let Some((ordinal, epoch, instance, latest, not_after, released)) = row else {
        return Err(JobError::store("REPLAY_SESSION_UNKNOWN"));
    };
    if Some(ordinal) != latest
        || (epoch, instance.as_deref())
            != (
                replay.publisher.epoch,
                Some(replay.publisher.instance.as_str()),
            )
    {
        return Err(JobError::store("REPLAY_SESSION_STALE"));
    }
    if released != 0 {
        return Err(JobError::store("CONSUMER_RELEASED"));
    }
    if not_after.is_some_and(|n| _wall() >= n as f64) {
        return Err(JobError::store("CONSUMER_EXPIRED"));
    }
    Ok(())
}

/// py: `_project/project_job_replay.py:444`
/// (member index, offset, rows) slices covering [start, stop) without a hole.
pub fn plan(members: &[Member], start: i64, stop: i64) -> JobResult<Vec<(i64, i64, i64)>> {
    let (mut result, mut position) = (Vec::new(), start);
    for (index, member) in members.iter().enumerate() {
        if position == stop {
            break;
        }
        if member.stop <= position {
            continue;
        }
        if member.start > position {
            break;
        }
        let end = member.stop.min(stop);
        result.push((index as i64, position - member.start, end - position));
        position = end;
    }
    if position != stop {
        return Err(JobError::store("CHECKPOINT_MEMBERS"));
    }
    Ok(result)
}

/// Python's duck-typed S13 reader seam: `_rebatch` reads checked member slices of a session's
/// checkpoint snapshot through these (a `ReplaySession`, or delivery's `StreamSession`).
pub trait SnapshotSource {
    fn snapshot(&self) -> impl std::ops::Deref<Target = CheckpointSnapshot> + '_;
    fn _open_reader(&self) -> JobResult<Ref<'_, SnapshotReader>>;
    fn _chunk(&self, index: usize) -> JobResult<Ref<'_, CheckedChunk>>;
}

/// py: `_project/project_job_replay.py:462`
/// Checked member slices -> one owned output batch; only needed members held.
///
/// Each needed member is fully decoded and value-checked before any of its rows is used; an
/// empty extent checks the schema-bearing zero-row member instead. Returns (batch, coordinates,
/// held_bytes, schema).
pub fn _rebatch(
    replay: &impl SnapshotSource,
    start: i64,
    stop: i64,
) -> JobResult<(
    Option<ManagedBatch>,
    Option<Vec<Vec<chunks::Coordinate>>>,
    i64,
    SchemaRef,
)> {
    if start == stop {
        return Ok((None, None, 0, replay._chunk(0)?.schema.clone()));
    }
    let (mut parts, mut coordinates) = (Vec::new(), Vec::new());
    let snapshot = replay.snapshot();
    for (index, offset, rows) in plan(&snapshot.members, start, stop)? {
        let checked = replay._chunk(index as usize)?;
        let [batch] = checked.table.as_slice() else {
            return Err(JobError::store("CHUNK_DESCRIPTOR"));
        };
        // The slice keeps its member's buffers in its window, as PyArrow's does.
        parts.push(Carrier::from(batch).slice(offset as usize, rows as usize));
        if let Some(keys) = &checked.coordinates {
            coordinates.extend(
                keys.iter()
                    .skip(offset as usize)
                    .take(rows as usize)
                    .cloned(),
            );
        }
    }
    let joined = if parts.len() == 1 {
        parts.pop().expect("one part")
    } else {
        let batches: Vec<_> = parts.iter().map(|part| part.batch.clone()).collect();
        let joined = concat_batches(&batches[0].schema(), &batches).map_err(|e| {
            JobError::Py(pyvalue::PyError {
                kind: pyvalue::PyErrorKind::KitUnsupported,
                message: format!("ArrowInvalid: {e}"),
            })
        })?;
        Carrier::concatenated(joined, &parts)
    };
    // A slice may keep its whole parent buffers alive: account what is held.
    let held = joined.retained();
    let refined = snapshot.kind == "REFINED";
    let binding = bind_arrow(
        &replay._open_reader()?.output.binding,
        None,
        None,
        None,
        None,
        None,
    )
    .map_err(results_raised)?;
    let batch =
        manage_batch(&binding, &joined, None, &BatchLimits::default()).map_err(results_raised)?;
    #[cfg(test)]
    hook("rebatch")?;
    Ok((
        Some(batch),
        refined.then_some(coordinates),
        held,
        joined.batch.schema(),
    ))
}

/// py: `_project/project_job_replay.py:499`
/// One issued, checked extent. Delivery, session and operation identities may differ on
/// recovery; the (generation, position) occurrence labels never do. Only `ReplaySession.next`
/// makes one; Python's `replay` back-reference is `session` (one session object per identity).
#[non_exhaustive]
pub struct Delivery {
    pub identity: String,
    pub session: String,
    pub operation: String,
    pub consumer: String,
    pub generation: String,
    pub checkpoint: String,
    pub start: i64,
    pub stop: i64,
    pub batch: Mutex<ManagedBatch>,
    pub coordinates: Option<Vec<Vec<chunks::Coordinate>>>,
    pub held_bytes: i64,
}
impl std::fmt::Debug for Delivery {
    /// The dataclass repr: `replay`, `batch` and `coordinates` are `repr=False`.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Delivery")
            .field("identity", &self.identity)
            .field("session", &self.session)
            .field("operation", &self.operation)
            .field("consumer", &self.consumer)
            .field("generation", &self.generation)
            .field("checkpoint", &self.checkpoint)
            .field("start", &self.start)
            .field("stop", &self.stop)
            .field("held_bytes", &self.held_bytes)
            .finish_non_exhaustive()
    }
}
impl PartialEq for Delivery {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for Delivery {}
impl std::hash::Hash for Delivery {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl Delivery {
    /// py: line 517
    pub fn occurrences(&self) -> Vec<(String, i64)> {
        (self.start..self.stop)
            .map(|p| (self.generation.clone(), p))
            .collect()
    }
}

/// py: `_project/project_job_replay.py:522`
/// This fixed local scope has no more rows. It is not source EOF, whole-query success, a sink
/// effect or generation publication; layers stay as recorded.
#[derive(Debug, Clone)]
pub struct SavedScopeEnd {
    pub terminal: String,
    pub consumer: String,
    pub generation: String,
    pub checkpoint: String,
    pub scope: String,
    pub extent: i64,
    pub acknowledged: i64,
    pub verified: (i64, i64),
    pub schema: Option<SchemaRef>,
    pub observed_end: Option<i64>,
    pub holes: Vec<(i64, i64)>,
    pub layers: Vec<(String, Json)>,
}

/// py: `_project/project_job_replay.py:540`
/// One process-local replay of one consumer; never passed to another process (nor thread).
/// Python's `__enter__`/`__exit__` are `close` (the reader's descriptor closes on drop).
pub struct ReplaySession {
    pub publisher: Arc<Publisher>,
    pub acceptance: Arc<SavedReadAcceptance>,
    pub identity: String,
    pub ordinal: i64,
    pub start: i64,
    pub snapshot: CheckpointSnapshot,
    _position: Cell<i64>,
    pub(crate) _pending: RefCell<Option<Arc<Delivery>>>,
    _reader: RefCell<Option<SnapshotReader>>,
    _held: RefCell<Option<(usize, CheckedChunk)>>,
    pub(crate) _pid: Pid,
    _closed: Cell<bool>,
}
impl std::fmt::Debug for ReplaySession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.__repr__())
    }
}
impl PartialEq for ReplaySession {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ReplaySession {}
impl std::hash::Hash for ReplaySession {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ReplaySession {
    /// py: line 558
    pub fn new(
        publisher: Arc<Publisher>,
        acceptance: Arc<SavedReadAcceptance>,
        identity: String,
        ordinal: i64,
        position: i64,
        snapshot: CheckpointSnapshot,
    ) -> Self {
        Self {
            publisher,
            acceptance,
            identity,
            ordinal,
            start: position,
            snapshot,
            _position: Cell::new(position),
            _pending: RefCell::new(None),
            _reader: RefCell::new(None),
            _held: RefCell::new(None),
            _pid: getpid(),
            _closed: Cell::new(false),
        }
    }
    /// py: line 572
    pub fn __repr__(&self) -> String {
        format!("ReplaySession(identity='{}')", self.identity)
    }
    /// py: line 583
    /// The acknowledged frontier known to this session (never the issued one).
    pub fn position(&self) -> i64 {
        self._position.get()
    }
    /// py: line 587
    pub fn _use(&self) -> JobResult<&Arc<Workspace>> {
        if self._pid != getpid() {
            return Err(JobError::store("REPLAY_FOREIGN_PROCESS"));
        }
        if self._closed.get() {
            return Err(JobError::store("REPLAY_CLOSED"));
        }
        self.publisher.r#use()
    }
    /// py: line 608
    /// Read, check and issue the next extent, or report the saved-scope end.
    pub fn next(&self, rows: i64, operation: &str) -> JobResult<DeliveryOrSavedScopeEnd> {
        let workspace = self._use()?;
        if self._pending.borrow().is_some() {
            return Err(JobError::store("DELIVERY_PENDING"));
        }
        let acceptance = _accepted(&self.acceptance)?;
        let (start, extent) = (self._position.get(), acceptance.extent);
        if start == extent {
            return Ok(DeliveryOrSavedScopeEnd::SavedScopeEnd(Arc::new(
                self._end(workspace)?,
            )));
        }
        if !(1..=acceptance.batch_rows).contains(&rows) {
            return Err(JobError::store("REPLAY_ROWS"));
        }
        let stop = (start + rows).min(extent);
        let (batch, coordinates, held, _schema) = _rebatch(self, start, stop)?;
        let batch = batch.expect("a non-empty extent");
        let (publisher, consumer) = (&self.publisher, &acceptance.consumer);
        let request = _identity_request(
            publisher,
            vec![
                ("consumer", text(consumer)),
                ("session", text(&self.identity)),
                ("start", int(start)),
                ("stop", int(stop)),
            ],
        );
        let effect = |c: &Connection| {
            let revision = _fence(c, publisher, _FENCE)?;
            _current(c, self)?;
            if c.query_row(
                "SELECT 1 FROM issuance i WHERE i.session = ? AND NOT EXISTS (SELECT 1 FROM acknowledgement a WHERE a.issuance = i.identity)",
                [&self.identity],
                |_| Ok(()),
            )
            .optional()?
            .is_some()
            {
                return Err(JobError::store("DELIVERY_PENDING"));
            }
            if _reached(c, consumer)? != start {
                return Err(JobError::store("CONSUMER_PROGRESS"));
            }
            let ordinal: i64 = c.query_row(
                "SELECT count(*) + 1 FROM issuance WHERE session = ?",
                [&self.identity],
                |r| r.get(0),
            )?;
            let identity = new_identity("dlv");
            c.execute(
                "INSERT INTO issuance(identity, consumer, session, ordinal, start, stop, publisher_epoch) VALUES (?, ?, ?, ?, ?, ?, ?)",
                params![identity, consumer, self.identity, ordinal, start, stop, publisher.epoch],
            )?;
            Ok((
                publisher.job.clone(),
                object(vec![
                    ("delivery", text(&identity)),
                    ("ordinal", int(ordinal)),
                    ("revision", int(revision)),
                    ("start", int(start)),
                    ("stop", int(stop)),
                ]),
            ))
        };
        // Only a known committed issuance exposes data to the caller: on any failure the batch
        // is dropped (closed) here.
        let result = _advance(
            publisher,
            _operate(
                workspace,
                operation,
                "issue_delivery",
                &request,
                effect,
                0,
                false,
            )?,
        )?;
        if result.observation != "COMMITTED_THIS_CALL" {
            return Err(JobError::store("DELIVERY_REPLAYED"));
        }
        let delivery = Arc::new(Delivery {
            identity: result_str(&result, "delivery")?,
            session: self.identity.clone(),
            operation: operation.to_owned(),
            consumer: consumer.clone(),
            generation: acceptance.generation.clone(),
            checkpoint: acceptance.checkpoint.clone(),
            start,
            stop,
            batch: Mutex::new(batch),
            coordinates,
            held_bytes: held,
        });
        *self._pending.borrow_mut() = Some(delivery.clone());
        Ok(DeliveryOrSavedScopeEnd::Delivery(delivery))
    }
    /// py: line 690
    /// Commit local progress for exactly this issued extent; no IO inside.
    pub fn acknowledge(&self, delivery: &Delivery, operation: &str) -> JobResult<OperationResult> {
        let workspace = self._use()?;
        if delivery.session != self.identity {
            return Err(JobError::store("DELIVERY_FOREIGN"));
        }
        let publisher = &self.publisher;
        let (consumer, extent) = (&self.acceptance.consumer, self.acceptance.extent);
        let request = _identity_request(
            publisher,
            vec![
                ("consumer", text(consumer)),
                ("session", text(&self.identity)),
                ("delivery", text(&delivery.identity)),
                ("start", int(delivery.start)),
                ("stop", int(delivery.stop)),
            ],
        );
        let effect = |c: &Connection| {
            let revision = _fence(c, publisher, _FENCE)?;
            _current(c, self)?;
            let row: Option<(i64, i64, i64)> = c
                .query_row(
                    "SELECT start, stop, (SELECT count(*) FROM acknowledgement WHERE issuance = identity) FROM issuance WHERE identity = ? AND session = ? AND consumer = ?",
                    params![delivery.identity, self.identity, consumer],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .optional()?;
            let Some((start, stop, acknowledged)) = row else {
                return Err(JobError::store("DELIVERY_FOREIGN"));
            };
            if acknowledged != 0 {
                return Err(JobError::store("DELIVERY_ACKNOWLEDGED"));
            }
            if (start, stop) != (delivery.start, delivery.stop)
                || delivery.start != _reached(c, consumer)?
                || delivery.stop > extent
            {
                return Err(JobError::store("CONSUMER_PROGRESS"));
            }
            c.execute(
                "INSERT INTO acknowledgement(issuance, consumer, session, start, stop, previous, publisher_epoch) VALUES (?, ?, ?, ?, ?, ?, ?)",
                params![
                    delivery.identity,
                    consumer,
                    self.identity,
                    delivery.start,
                    delivery.stop,
                    (delivery.start != 0).then_some(delivery.start),
                    publisher.epoch
                ],
            )?;
            Ok((
                publisher.job.clone(),
                object(vec![
                    ("delivery", text(&delivery.identity)),
                    ("position", int(delivery.stop)),
                    ("revision", int(revision)),
                ]),
            ))
        };
        let result = _advance(
            publisher,
            _operate(
                workspace,
                operation,
                "acknowledge_delivery",
                &request,
                effect,
                0,
                false,
            )?,
        )?;
        let pending = self._pending.borrow().clone();
        if pending.is_some_and(|p| std::ptr::eq(Arc::as_ptr(&p), delivery)) {
            *self._pending.borrow_mut() = None;
            self._position.set(delivery.stop);
        }
        Ok(result)
    }
    /// py: line 753
    pub fn _end(&self, workspace: &Workspace) -> JobResult<SavedScopeEnd> {
        let acceptance = &self.acceptance;
        let publisher = &self.publisher;
        read(workspace, |c| {
            let row: Option<(String, i64, Option<String>)> = c
                .query_row(
                    "SELECT state, publisher_epoch, publisher_instance FROM job WHERE identity = ?",
                    [&publisher.job],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .optional()?;
            // shortcut: Python subscripts a missing row (TypeError); a claimed publisher's job
            // row always exists.
            let Some((state, epoch, instance)) = row else {
                return Err(JobError::Py(pyvalue::PyError {
                    kind: pyvalue::PyErrorKind::TypeError,
                    message: "'NoneType' object is not subscriptable".to_owned(),
                }));
            };
            if (epoch, instance.as_deref()) != (publisher.epoch, Some(publisher.instance.as_str()))
            {
                return Err(JobError::store("PUBLISHER_STALE"));
            }
            if state != "ACTIVE" {
                return Err(JobError::store("JOB_STATE"));
            }
            _current(c, self)
        })?;
        let schema = if acceptance.extent == 0 && acceptance.scope == "complete_capture" {
            Some(_rebatch(self, 0, 0)?.3)
        } else {
            None
        };
        let snapshot = &self.snapshot;
        Ok(SavedScopeEnd {
            terminal: EXHAUSTED.to_owned(),
            consumer: acceptance.consumer.clone(),
            generation: acceptance.generation.clone(),
            checkpoint: acceptance.checkpoint.clone(),
            scope: acceptance.scope.clone(),
            extent: acceptance.extent,
            acknowledged: self._position.get(),
            verified: (self.start, self._position.get()),
            schema,
            observed_end: snapshot.observed_end,
            holes: snapshot.holes.clone(),
            layers: snapshot.layers.clone(),
        })
    }
    /// py: line 789
    /// Release owned local resources; never an acknowledgement or completion.
    pub fn close(&self) {
        if self._closed.get() || self._pid != getpid() {
            return;
        }
        self._closed.set(true);
        *self._held.borrow_mut() = None;
        *self._pending.borrow_mut() = None;
        if let Some(reader) = &*self._reader.borrow() {
            reader.close();
        }
    }
}

impl SnapshotSource for ReplaySession {
    fn snapshot(&self) -> impl std::ops::Deref<Target = CheckpointSnapshot> + '_ {
        &self.snapshot
    }
    /// py: line 594
    fn _open_reader(&self) -> JobResult<Ref<'_, SnapshotReader>> {
        if self._reader.borrow().is_none() {
            let reader = SnapshotReader::new(
                self.publisher.r#use()?,
                &self.snapshot,
                &self.acceptance._stored_output,
            )?;
            *self._reader.borrow_mut() = Some(reader);
        }
        Ok(Ref::map(self._reader.borrow(), |r| {
            r.as_ref().expect("opened above")
        }))
    }
    /// py: line 602
    fn _chunk(&self, index: usize) -> JobResult<Ref<'_, CheckedChunk>> {
        if !matches!(&*self._held.borrow(), Some((held, _)) if *held == index) {
            *self._held.borrow_mut() = None;
            let checked = self._open_reader()?.read(index)?;
            *self._held.borrow_mut() = Some((index, checked));
        }
        Ok(Ref::map(self._held.borrow(), |h| {
            &h.as_ref().expect("held above").1
        }))
    }
}

/// py: `_project/project_job_replay.py:800`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ConsumerState {
    pub consumer: String,
    pub job: String,
    pub generation: String,
    pub checkpoint: String,
    pub binding: String,
    pub retention: String,
    pub released: bool,
    pub scope: String,
    pub extent: i64,
    pub purpose: String,
    pub not_after: Option<i64>,
    pub position: i64,
    pub acknowledged: Vec<(i64, i64)>,
    pub sessions: Vec<(String, i64, i64)>,
    pub issued: Vec<(String, String, i64, i64, bool)>,
}

/// py: `_project/project_job_replay.py:820`
/// Registered facts, derived position and complete session/issuance history.
pub fn consumer_state(workspace: &Workspace, consumer: &str) -> JobResult<ConsumerState> {
    _replaying(workspace)?;
    if !valid_identity(consumer, "csm") {
        return Err(JobError::store("CONSUMER_UNKNOWN"));
    }
    type Row = (
        String,
        String,
        String,
        String,
        String,
        i64,
        String,
        i64,
        String,
        Option<i64>,
    );
    let (row, acknowledged, sessions, issued) = read(workspace, |c| {
        let row: Option<Row> = c
            .query_row(
                "SELECT job, generation, checkpoint, binding, retention, (SELECT count(*) FROM retention_release x WHERE x.retention = consumer.retention), scope, extent, purpose, not_after FROM consumer WHERE identity = ?",
                [consumer],
                |r| {
                    Ok((
                        r.get(0)?,
                        r.get(1)?,
                        r.get(2)?,
                        r.get(3)?,
                        r.get(4)?,
                        r.get(5)?,
                        r.get(6)?,
                        r.get(7)?,
                        r.get(8)?,
                        r.get(9)?,
                    ))
                },
            )
            .optional()?;
        let Some(row) = row else {
            return Err(JobError::store("CONSUMER_UNKNOWN"));
        };
        let acknowledged: Vec<(i64, i64)> = c
            .prepare("SELECT start, stop FROM acknowledgement WHERE consumer = ? ORDER BY start")?
            .query_map([consumer], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let sessions: Vec<(String, i64, i64)> = c
            .prepare(
                "SELECT identity, ordinal, position FROM replay_session WHERE consumer = ? ORDER BY ordinal",
            )?
            .query_map([consumer], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let issued: Vec<(String, String, i64, i64, bool)> = c
            .prepare(
                "SELECT i.identity, i.session, i.start, i.stop, EXISTS (SELECT 1 FROM acknowledgement a WHERE a.issuance = i.identity) FROM issuance i JOIN replay_session s ON s.identity = i.session WHERE i.consumer = ? ORDER BY s.ordinal, i.ordinal",
            )?
            .query_map([consumer], |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get::<_, i64>(4)? != 0,
                ))
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok((row, acknowledged, sessions, issued))
    })?;
    let position = _progress(&acknowledged, None)?;
    let (
        job,
        generation,
        checkpoint,
        binding,
        retention,
        released,
        scope,
        extent,
        purpose,
        not_after,
    ) = row;
    Ok(ConsumerState {
        consumer: consumer.to_owned(),
        job,
        generation,
        checkpoint,
        binding,
        retention,
        released: released != 0,
        scope,
        extent,
        purpose,
        not_after,
        position,
        acknowledged,
        sessions,
        issued,
    })
}
