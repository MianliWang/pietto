//! Mirror of `pietto._project.project_job_extraction` (`src/pietto/_project/project_job_extraction.py`, 1088 lines; Pietto 191f0eed).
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

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use arrow_array::RecordBatch;
use indexmap::IndexMap;
use pietto_exec::_project::project_execution::{
    compiled_output, compiled_source_description, verify_compiled_owner,
};
use pietto_exec::_project::project_execution_template::ExecutionBinding;
use pietto_exec::_project::project_public_r2_proposal::{
    LiveR2Preparation, R2SourceInput, prepare_refinement_for_binding,
};
use pietto_exec::_project::project_refinement::{LiveR2Witness, RefinedQuery};
use pietto_exec::_project::project_refinement_verification::reads_now;
use pietto_plan::_project::project_sql_emission_parameters::{PyValue, parameter_value};
use pietto_project_base::_project::project_compiled_schema as schema;
use pietto_results::_project::project_arrow_result::Carrier;
use pietto_results::_project::project_result_output::GeneralOutput;
use pyvalue::json::{Key, Value as Json};
use pyvalue::unicode::str_is_printable;
use pyvalue::{PyErrorKind, PyInt, PyStr};
use rusqlite::{Connection, OptionalExtension, params};
use rustix::process::{Pid, getpid};

use crate::_project::project_job_capture::{
    _begin, _snapshot, CaptureOwner, CaptureSession, CheckedChunk, CheckpointSnapshot, MAX_STAGED,
    Member, SnapshotReader, StagedChunk, arrow_output, checkpoint_snapshot, contract_digest,
    coordinate_scheme, known_extent, stored_binding,
};
use crate::_project::project_job_chunks as chunks;
use crate::_project::project_job_delivery::_pylist;
use crate::_project::project_job_store::{
    _FENCE, _FENCE_CONTROL, _advance, _fence, _identity_request, _json, _operate, _stored,
    _unpublished, AttemptHandle, MAX_DESCRIPTION_BYTES, OperationResult, Publisher, new_operation,
    object, restated, utf8,
};
use crate::_project::project_job_workspace::{
    JobError, JobResult, Workspace, read, supports, valid_identity,
};

/// py: `_project/project_job_extraction.py:67`
pub const SPECIFICATION: &str = "pietto.extraction-spec.v1";

/// py: `_project/project_job_extraction.py:68`
pub const MAX_CANDIDATES: i64 = 64;

/// py: `_project/project_job_extraction.py:69`
pub const MAX_ACCEPTANCE_SECONDS: i64 = 86400;

/// py: `_project/project_job_extraction.py:70`
pub const MAX_PURPOSE_BYTES: i64 = 256;

/// py: `_project/project_job_extraction.py:72-73`: the trusted host clocks (`time.time`,
/// `time.monotonic`), the replay module's; Rust has no injection point. Python's `_ACCEPTED`
/// registry (line 74) is `RecoveryAcceptance`'s private fields: only `accept_recovery` makes one.
pub use crate::_project::project_job_replay::{_monotonic, _wall};

/// py: `_project/project_job_extraction.py:77`
pub fn _extracting(workspace: &Workspace) -> JobResult<()> {
    if !supports(workspace, "extraction-resume") {
        return Err(JobError::store("WORKSPACE_EXTRACTION_FORMAT"));
    }
    Ok(())
}

/// py: `_project/project_job_extraction.py:82`
/// The immutable extraction specification of a refined compiled output; `clock` is the statement
/// time of a generation that reads `now()` (`Json::Null` is None; a recorded one is any JSON).
pub fn specification(
    refinement: &RefinedQuery,
    output: &GeneralOutput,
    route: &str,
    isolation: &str,
    clock: &Json,
) -> JobResult<String> {
    let refuse = || JobError::store("EXTRACTION_SPECIFICATION");
    let timed = !matches!(clock, Json::Null);
    if timed != reads_now(refinement)? {
        return Err(refuse());
    }
    if timed {
        let text = match clock {
            Json::Str(text) => PyValue::Str(text.clone()),
            _ => PyValue::Other, // `type(text) is not str`: ValueError
        };
        match parameter_value("Timestamp", &text) {
            Ok(_) => {}
            Err(raised) if raised.class == "ValueError" => return Err(refuse()),
            Err(raised) => return Err(raised.into()),
        }
    }
    let text = |t: &str| Json::Str(PyStr::from(t));
    let mut items = Vec::new();
    if timed {
        items.push(("statement_time", clock.clone()));
    }
    items.push(("chunk", text(chunks::FORMAT)));
    items.push(("contract", text(&contract_digest(output)?)));
    items.push(("coordinates", text(chunks::COORDINATES)));
    items.push(("isolation", text(isolation)));
    items.push(("kind", text("REFINED")));
    items.push(("route", text(route)));
    items.push(("scheme", text(&coordinate_scheme(Some(refinement))?)));
    let sources = (refinement.sources.iter())
        .map(|r| {
            Json::Array(vec![
                text(&r.source.namespace),
                text(&r.source.name),
                text(&r.provider),
                text(&r.version),
                text(&r.revision),
                text(&r.registry_namespace),
                text(&r.registry_name),
                text(&r.definition),
                Json::Array(r.token_columns.iter().map(|c| text(c)).collect()),
                text(&r.role),
                text(&r.provider_guarantee),
            ])
        })
        .collect();
    items.push(("sources", Json::Array(sources)));
    items.push(("version", text(SPECIFICATION)));
    utf8(&_json(&object(items))?)
}

/// `_stored(text)` under `except (TypeError, ValueError)`: EXTRACTION_SPECIFICATION.
pub(crate) fn _specification_document(text: &str) -> JobResult<Json> {
    match _stored(text) {
        Ok(document) => Ok(document),
        Err(error)
            if matches!(
                error.kind,
                PyErrorKind::TypeError
                    | PyErrorKind::ValueError
                    | PyErrorKind::UnicodeEncodeError
                    | PyErrorKind::UnicodeDecodeError
                    | PyErrorKind::JSONDecodeError
            ) =>
        {
            Err(JobError::store("EXTRACTION_SPECIFICATION"))
        }
        Err(error) => Err(JobError::Py(error)),
    }
}

/// py: `_project/project_job_extraction.py:129`
/// The statement time a stored specification records, or None (`Json::Null`); readers
/// recompute the whole specification with it, so it is checked there.
pub fn recorded_time(text: &str) -> JobResult<Json> {
    let Json::Object(items) = _specification_document(text)? else {
        return Err(JobError::store("EXTRACTION_SPECIFICATION"));
    };
    Ok(items
        .into_iter()
        .find_map(|(k, v)| {
            matches!(&k, Key::Str(k) if k.as_str() == Some("statement_time")).then_some(v)
        })
        .unwrap_or(Json::Null))
}

#[cfg(test)]
thread_local! {
    /// Test-only SYNTHETIC_OPEN_OWNER (L5 ruling Q2(b): Python's recovery tests replace
    /// `_fresh` and `describe` for a never-connected owner, which has no enumeration or source
    /// admissions): when set, they return what these give.
    #[allow(clippy::type_complexity)]
    pub(crate) static SYNTHETIC_OPEN: Cell<Option<(fn(&dyn CaptureOwner) -> Option<String>, fn(&dyn CaptureOwner) -> String)>> = const { Cell::new(None) };
    /// Test-only record of every `_compare` call, (member, start, stop) (Python's
    /// `probe.COMPARED`).
    pub(crate) static COMPARED: RefCell<Vec<(usize, i64, i64)>> = const { RefCell::new(Vec::new()) };
}

/// py: `_project/project_job_extraction.py:141`
/// Canonical bounded text of an open owner's stable source description.
pub fn describe(owner: &dyn CaptureOwner) -> JobResult<String> {
    #[cfg(feature = "forge-seam")]
    if crate::_project::forge_seam::synthetic() {
        return Ok(crate::_project::forge_seam::SYNTHETIC_DESCRIPTION.to_owned());
    }
    #[cfg(test)]
    if let Some((_, describe)) = SYNTHETIC_OPEN.get() {
        return Ok(describe(owner));
    }
    let value = compiled_source_description(owner)?;
    let text = match _json(&value) {
        Ok(text) => text,
        Err(error) if matches!(error.kind, PyErrorKind::TypeError | PyErrorKind::ValueError) => {
            return Err(JobError::store("EXTRACTION_DESCRIPTION"));
        }
        Err(error) => return Err(error.into()),
    };
    // `len(text.encode("utf-8"))`: a lone surrogate raises UnicodeEncodeError.
    let text = utf8(&text)?;
    if text.len() as i64 > MAX_DESCRIPTION_BYTES {
        return Err(JobError::store("EXTRACTION_DESCRIPTION"));
    }
    Ok(text)
}

/// py: `_project/project_job_extraction.py:155`
/// A newly opened refined owner: enumeration at position 0, nothing delivered; its statement
/// time, the one its pages bind.
pub fn _fresh(owner: &dyn CaptureOwner) -> JobResult<Option<String>> {
    #[cfg(feature = "forge-seam")]
    if crate::_project::forge_seam::synthetic() {
        return Ok(SYNTHETIC_CLOCK.get().map(str::to_owned));
    }
    #[cfg(test)]
    if let Some((fresh, _)) = SYNTHETIC_OPEN.get() {
        return Ok(fresh(owner));
    }
    let enumeration = owner.enumeration();
    match enumeration {
        Some(enumeration)
            if owner.refined_request().is_some()
                && enumeration.progress() == (0, 0, false, false)
                && owner.payloads().is_none()
                && !owner.closed() =>
        {
            Ok(enumeration.clock.clone())
        }
        _ => Err(JobError::store("EXTRACTION_OWNER_STATE")),
    }
}

/// py: `_project/project_job_extraction.py:170`
/// Register this generation R2-capable WITH its first capture, before progress.
///
/// The opened real owner has already qualified the complete source vector; its stable
/// description is persisted under the publisher fence. Chunks then flow through the unchanged
/// S12 capture session of this original attempt.
pub fn begin_extraction(
    publisher: &Arc<Publisher>,
    attempt: &Arc<AttemptHandle>,
    owner: &Rc<RefCell<dyn CaptureOwner>>,
    operation: &str,
) -> JobResult<CaptureSession> {
    let workspace = publisher.r#use()?;
    _extracting(workspace)?;
    let (text, description) = {
        let held = owner.borrow();
        let clock = _fresh(&*held)?;
        let request = held.request();
        let refined = held.refined_request().expect("_fresh: a refined owner");
        let output = (request.output.as_ref()).expect("a refined request's compiled output");
        let clock = clock
            .as_deref()
            .map_or(Json::Null, |c| Json::Str(PyStr::from(c)));
        let text = specification(
            &refined.refinement,
            output,
            &request.route,
            &request.isolation,
            &clock,
        )?;
        (text, describe(&*held)?)
    };
    _begin(
        publisher,
        attempt,
        owner,
        operation,
        Some((&text, &description)),
    )
}

/// py: `_project/project_job_extraction.py:194`
/// A process-local caller acceptance to recover one R2 extraction; never stored.
///
/// It is not source authority: the new attempt's own owner qualification, managed premise and
/// guards are. No stored row, receipt or copy mints one: only `accept_recovery` makes one (its
/// private fields are Python's `_ACCEPTED` registry) and it has no `Clone` (Python's
/// `__reduce_ex__` refuses a copy).
pub struct RecoveryAcceptance {
    pub workspace: String,
    pub job: String,
    pub generation: String,
    pub checkpoint: Option<String>,
    pub purpose: String,
    pub route: String,
    pub isolation: String,
    pub frontier: i64,
    pub reach: i64,
    pub rows: i64,
    pub known: Option<i64>,
    pub seconds: i64,
    pub accepted_at: f64,
    /// The recorded statement time every recovered page binds, or None.
    pub clock: Option<String>,
    pub binding: Arc<ExecutionBinding>,
    pub(crate) _snapshot: CheckpointSnapshot,
    pub(crate) _output: Arc<GeneralOutput>,
    pub(crate) _refinement: Arc<RefinedQuery>,
    pub(crate) _live_r2: Option<Arc<LiveR2Witness>>,
    pub(crate) _specification: String,
    pub(crate) _description: String,
    _deadline: f64,
    _pid: Pid,
}
impl std::fmt::Debug for RecoveryAcceptance {
    /// The dataclass repr: `binding` and the private fields are `repr=False`.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RecoveryAcceptance")
            .field("workspace", &self.workspace)
            .field("job", &self.job)
            .field("generation", &self.generation)
            .field("checkpoint", &self.checkpoint)
            .field("purpose", &self.purpose)
            .field("route", &self.route)
            .field("isolation", &self.isolation)
            .field("frontier", &self.frontier)
            .field("reach", &self.reach)
            .field("rows", &self.rows)
            .field("known", &self.known)
            .field("seconds", &self.seconds)
            .field("accepted_at", &self.accepted_at)
            .field("clock", &self.clock)
            .finish_non_exhaustive()
    }
}
impl PartialEq for RecoveryAcceptance {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for RecoveryAcceptance {}
impl std::hash::Hash for RecoveryAcceptance {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl RecoveryAcceptance {
    /// py: line 226
    pub fn __reduce_ex__(&self, _protocol: i64) -> JobResult<()> {
        Err(JobError::store("ACCEPTANCE_COPY"))
    }
}

/// py: `_project/project_job_extraction.py:230`
/// Issued here, by this process, and within both validity bounds now. (Issued by
/// `accept_recovery` is the type's private constructor.)
pub fn _accepted(acceptance: &RecoveryAcceptance) -> JobResult<&RecoveryAcceptance> {
    if acceptance._pid != getpid() {
        return Err(JobError::store("ACCEPTANCE_FOREIGN_PROCESS"));
    }
    if !(_monotonic() < acceptance._deadline
        && _wall() < acceptance.accepted_at + acceptance.seconds as f64)
    {
        return Err(JobError::store("ACCEPTANCE_EXPIRED"));
    }
    Ok(acceptance)
}

/// py: `_project/project_job_extraction.py:244`
/// Bounded bytes, descriptor/attempt and full IPC value checks of every member.
pub fn _verify_saved(
    workspace: &Workspace,
    snapshot: &CheckpointSnapshot,
    output: &Arc<GeneralOutput>,
    refinement: &RefinedQuery,
    route: &str,
) -> JobResult<()> {
    #[cfg(feature = "forge-seam")]
    if crate::_project::forge_seam::synthetic() {
        return crate::_project::forge_seam::arrow_free_members(workspace, snapshot);
    }
    let stored = arrow_output(
        &snapshot.job,
        &snapshot.generation,
        output,
        Some(refinement),
        route,
    )?;
    let reader = SnapshotReader::new(workspace, snapshot, &stored)?;
    let verified = reader.verify();
    reader.close();
    verified.map(drop)
}

/// The inputs `_recovery_inputs` rebuilds: binding, route, output, refinement and live R2 witness.
pub type RecoveryInputs = (
    Arc<ExecutionBinding>,
    String,
    Arc<GeneralOutput>,
    Arc<RefinedQuery>,
    Option<Arc<LiveR2Witness>>,
);

/// py: `_project/project_job_extraction.py:251`
/// Rebuild caller-held recovery inputs without accepting a continuation. `supported` is
/// `supported_compatibility()` (as for `stored_binding`).
pub fn _recovery_inputs(
    workspace: &Workspace,
    job: &str,
    generation: &str,
    checkpoint: Option<&str>,
    values: &[PyValue],
    expected_pin: &str,
    accepted_producer: &str,
    accepted_compatibility: &[schema::Value],
    source_requirements: Option<&[R2SourceInput]>,
    live_r2: Option<Arc<LiveR2Preparation>>,
    parameters: Option<&IndexMap<String, PyValue>>,
    supported: &[schema::Value],
) -> JobResult<RecoveryInputs> {
    _extracting(workspace)?;
    if checkpoint.is_some_and(|c| !valid_identity(c, "ckp")) {
        return Err(JobError::store("CHECKPOINT_UNKNOWN"));
    }
    let (template, binding, route) = stored_binding(
        workspace,
        job,
        generation,
        expected_pin,
        accepted_producer,
        accepted_compatibility,
        supported,
    )?;
    restated(&template, &binding, values, parameters)?;
    let (output, refinement, _program) = compiled_output(&binding, supported)?;
    let (output, refinement, live_r2) = match source_requirements {
        Some(requirements) => {
            let prepared =
                prepare_refinement_for_binding(&binding, requirements, live_r2.as_ref(), true)?;
            let refinement = prepared.refinement.clone();
            (
                refinement.output.clone(),
                Some(refinement),
                prepared.witness.clone(),
            )
        }
        // shortcut: Python passes `live_r2` on unchanged here; every caller sends a preparation
        // only with source requirements, so none is carried (upgrade if one ever does).
        None => (output, refinement, None),
    };
    let Some(refinement) = refinement else {
        return Err(JobError::store("EXTRACTION_UNKNOWN"));
    };
    Ok((binding, route, output, refinement, live_r2))
}

/// py: `_project/project_job_extraction.py:298`
/// `(specification, qualification, isolation)`.
pub fn _recovery_metadata(
    c: &Connection,
    job: &str,
    generation: &str,
) -> JobResult<(String, String, String)> {
    c.query_row(
        "SELECT x.specification, x.qualification, g.isolation FROM extraction x JOIN generation g ON g.identity = x.generation AND g.job = x.job WHERE x.generation = ? AND x.job = ?",
        [generation, job],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )
    .optional()?
    .ok_or_else(|| JobError::store("EXTRACTION_UNKNOWN"))
}

/// py: `_project/project_job_extraction.py:310`
pub fn _recovery_request(
    job: &str,
    generation: &str,
    checkpoint: Option<&str>,
    snapshot: Option<&CheckpointSnapshot>,
    qualification: &str,
) -> Json {
    let text = |s: &str| Json::Str(PyStr::from(s));
    let int = |i: i64| Json::Int(PyInt::from(i));
    let members = snapshot.map_or(&[][..], |s| &s.members[..]);
    object(vec![
        ("job", text(job)),
        ("generation", text(generation)),
        ("predecessor", checkpoint.map_or(Json::Null, text)),
        ("frontier", int(snapshot.map_or(0, |s| s.frontier))),
        (
            "reach",
            int(members.iter().map(|m| m.stop).max().unwrap_or(0)),
        ),
        ("members", int(members.len() as i64)),
        ("rows", int(members.iter().map(|m| m.stop - m.start).sum())),
        ("qualification", text(qualification)),
    ])
}

/// py: `_project/project_job_extraction.py:334`
/// Project a frozen first step without accepting an obsolete predecessor.
pub fn continuation_replay_request(
    workspace: &Workspace,
    job: &str,
    generation: &str,
    checkpoint: Option<&str>,
    values: &[PyValue],
    expected_pin: &str,
    accepted_producer: &str,
    accepted_compatibility: &[schema::Value],
    source_requirements: Option<&[R2SourceInput]>,
    live_r2: Option<Arc<LiveR2Preparation>>,
    parameters: Option<&IndexMap<String, PyValue>>,
    supported: &[schema::Value],
) -> JobResult<Json> {
    let (_binding, route, output, refinement, _live_r2) = _recovery_inputs(
        workspace,
        job,
        generation,
        checkpoint,
        values,
        expected_pin,
        accepted_producer,
        accepted_compatibility,
        source_requirements,
        live_r2,
        parameters,
        supported,
    )?;
    let (text, qualification, isolation) =
        read(workspace, |c| _recovery_metadata(c, job, generation))?;
    if specification(
        &refinement,
        &output,
        &route,
        &isolation,
        &recorded_time(&text)?,
    )? != text
    {
        return Err(JobError::store("EXTRACTION_SPECIFICATION"));
    }
    let Some(checkpoint) = checkpoint else {
        return Ok(_recovery_request(
            job,
            generation,
            None,
            None,
            &qualification,
        ));
    };
    let snapshot = checkpoint_snapshot(workspace, job, generation, Some(checkpoint))?;
    _verify_saved(workspace, &snapshot, &output, &refinement, &route)?;
    Ok(_recovery_request(
        job,
        generation,
        Some(checkpoint),
        Some(&snapshot),
        &qualification,
    ))
}

#[cfg(feature = "forge-seam")]
thread_local! {
    /// Test seam (feature `forge-seam`, L5 ruling Q2(b): `tests/test_execution_recovery.py`
    /// replaces `accept_recovery` with a refusal): set, `accept_recovery` returns its error
    /// first. No release build enables the feature.
    pub static ACCEPT_RECOVERY: Cell<Option<fn() -> JobResult<()>>> = const { Cell::new(None) };
    /// Test seam (feature `forge-seam`, `probe.CLOCKS`): the statement time `_fresh` gives the
    /// probe's synthetic open owner in this thread.
    pub static SYNTHETIC_CLOCK: Cell<Option<&'static str>> = const { Cell::new(None) };
}

/// py: `_project/project_job_extraction.py:374`
/// Fresh trust, exact values/specification, current checkpoint, verified bytes.
///
/// `checkpoint` must name the generation's current latest checkpoint (None only when none
/// exists). Every saved member is checked before any source opens.
pub fn accept_recovery(
    workspace: &Workspace,
    job: &str,
    generation: &str,
    checkpoint: Option<&str>,
    purpose: &PyStr,
    values: &[PyValue],
    expected_pin: &str,
    accepted_producer: &str,
    accepted_compatibility: &[schema::Value],
    seconds: i64,
    source_requirements: Option<&[R2SourceInput]>,
    live_r2: Option<Arc<LiveR2Preparation>>,
    parameters: Option<&IndexMap<String, PyValue>>,
    supported: &[schema::Value],
) -> JobResult<Arc<RecoveryAcceptance>> {
    #[cfg(feature = "forge-seam")]
    if let Some(refuse) = ACCEPT_RECOVERY.get() {
        refuse()?;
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
    let (accepted_at, deadline) = (_wall(), _monotonic() + seconds as f64);
    let (binding, route, output, refinement, live_r2) = _recovery_inputs(
        workspace,
        job,
        generation,
        checkpoint,
        values,
        expected_pin,
        accepted_producer,
        accepted_compatibility,
        source_requirements,
        live_r2,
        parameters,
        supported,
    )?;
    let ((text, description, isolation), snapshot, known) = read(workspace, |c| {
        let row = _recovery_metadata(c, job, generation)?;
        let snapshot = _snapshot(c, workspace, job, generation, None, None)?;
        if snapshot.checkpoint.as_deref() != checkpoint {
            return Err(JobError::store("CONTINUATION_PREDECESSOR"));
        }
        Ok((row, snapshot, known_extent(c, workspace, generation)?))
    })?;
    let clock = recorded_time(&text)?;
    if specification(&refinement, &output, &route, &isolation, &clock)? != text {
        return Err(JobError::store("EXTRACTION_SPECIFICATION"));
    }
    _verify_saved(workspace, &snapshot, &output, &refinement, &route)?;
    let mut known = known;
    if snapshot.members.iter().any(|m| m.start == m.stop) {
        // A schema-only member is a recorded empty complete result.
        if !matches!(known, None | Some(0)) {
            return Err(JobError::store("CAPTURE_EXTENT"));
        }
        known = Some(0);
    }
    // The specification check above admits only a str clock (or None).
    let clock = match clock {
        Json::Str(clock) => Some(utf8(&clock)?),
        _ => None,
    };
    let acceptance = Arc::new(RecoveryAcceptance {
        workspace: workspace.identity.clone(),
        job: job.to_owned(),
        generation: generation.to_owned(),
        checkpoint: checkpoint.map(str::to_owned),
        purpose: purpose.to_owned(),
        route,
        isolation,
        frontier: snapshot.frontier,
        reach: snapshot.members.iter().map(|m| m.stop).max().unwrap_or(0),
        rows: snapshot.members.iter().map(|m| m.stop - m.start).sum(),
        known,
        seconds,
        accepted_at,
        clock,
        binding,
        _snapshot: snapshot,
        _output: output,
        _refinement: refinement,
        _live_r2: live_r2,
        _specification: text,
        _description: description,
        _deadline: deadline,
        _pid: getpid(),
    });
    _accepted(&acceptance)?;
    Ok(acceptance)
}

/// py: `_project/project_job_extraction.py:465`
/// Canonical caller-owned request for one accepted continuation step.
pub fn continuation_request(acceptance: &RecoveryAcceptance) -> JobResult<Json> {
    let acceptance = _accepted(acceptance)?;
    Ok(_recovery_request(
        &acceptance.job,
        &acceptance.generation,
        acceptance.checkpoint.as_deref(),
        Some(&acceptance._snapshot),
        &acceptance._description,
    ))
}

/// py: `_project/project_job_extraction.py:477`
/// Split [start, stop) by frozen sorted disjoint member extents, in order: ("old", a, b, member
/// index) inside a member, ("new", a, b, None) elsewhere.
pub fn segments(
    members: &[Member],
    start: i64,
    stop: i64,
) -> Vec<(&'static str, i64, i64, Option<i64>)> {
    let mut result = Vec::new();
    let mut position = start;
    for (index, member) in members.iter().enumerate() {
        if position >= stop || member.start >= stop {
            break;
        }
        if member.stop <= position || member.start == member.stop {
            continue;
        }
        if member.start > position {
            result.push(("new", position, member.start, None));
            position = member.start;
        }
        let end = member.stop.min(stop);
        result.push(("old", position, end, Some(index as i64)));
        position = end;
    }
    if position < stop {
        result.push(("new", position, stop, None));
    }
    result
}

/// py: `_project/project_job_extraction.py:498`
/// Freeze the accepted checkpoint for this new attempt after fresh qualification.
///
/// The new owner's own stable description must equal the one persisted with the first
/// capture; the stored text never authorizes anything by itself.
pub fn begin_continuation(
    publisher: &Arc<Publisher>,
    acceptance: &Arc<RecoveryAcceptance>,
    attempt: &Arc<AttemptHandle>,
    owner: &Rc<RefCell<dyn CaptureOwner>>,
    operation: Option<&str>,
) -> JobResult<ContinuationSession> {
    let workspace = publisher.r#use()?;
    _extracting(workspace)?;
    _accepted(acceptance)?;
    if (&acceptance.workspace, &acceptance.job) != (&workspace.identity, &publisher.job) {
        return Err(JobError::store("ACCEPTANCE_SUBJECT"));
    }
    if !Arc::ptr_eq(&attempt.publisher, publisher) {
        return Err(JobError::store("ATTEMPT_PUBLISHER"));
    }
    let description = {
        let held = owner.borrow();
        verify_compiled_owner(&*held)?;
        let request = held.request();
        if attempt.generation != acceptance.generation
            || !Arc::ptr_eq(&attempt.binding, &acceptance.binding)
            || !(request.binding.as_ref()).is_some_and(|b| Arc::ptr_eq(b, &attempt.binding))
            || (&request.route, &request.isolation) != (&acceptance.route, &acceptance.isolation)
            || (&attempt.route, &attempt.isolation) != (&acceptance.route, &acceptance.isolation)
        {
            return Err(JobError::store("ATTEMPT_OWNER"));
        }
        // The owner's pages bind this time, so equality proves they bind the recorded one
        // before any page is published.
        let clock = _fresh(&*held)?.map_or(Json::Null, |c| Json::Str(PyStr::from(c.as_str())));
        let refined = held.refined_request().expect("_fresh: a refined owner");
        let output = (request.output.as_ref()).expect("verify_compiled_owner: a compiled output");
        if specification(
            &refined.refinement,
            output,
            &request.route,
            &request.isolation,
            &clock,
        )? != acceptance._specification
        {
            return Err(JobError::store("EXTRACTION_SPECIFICATION"));
        }
        let description = describe(&*held)?;
        if description != acceptance._description {
            return Err(JobError::store("EXTRACTION_QUALIFICATION_CHANGED"));
        }
        description
    };
    let snapshot = &acceptance._snapshot;
    let mut fields = vec![("attempt".to_owned(), text(&attempt.identity))];
    if let Json::Object(pairs) = continuation_request(acceptance)? {
        for (key, value) in pairs {
            if let Key::Str(key) = key {
                fields.push((key.as_str().unwrap_or_default().to_owned(), value));
            }
        }
    }
    let document = _identity_request(
        publisher,
        fields
            .iter()
            .map(|(k, v)| (k.as_str(), v.clone()))
            .collect(),
    );
    let effect = |c: &Connection| {
        let revision = _fence(c, publisher, _FENCE)?;
        _accepted(acceptance)?;
        let found = c
            .query_row(
                "SELECT generation, publisher_epoch, publisher_instance, (SELECT count(*) FROM attempt_terminal WHERE attempt = identity) FROM attempt WHERE identity = ? AND job = ?",
                params![attempt.identity, publisher.job],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, i64>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, i64>(3)?,
                    ))
                },
            )
            .optional()?;
        let Some((generation, epoch, instance, terminal)) = found else {
            return Err(JobError::store("ATTEMPT_UNKNOWN"));
        };
        if terminal != 0 {
            return Err(JobError::store("ATTEMPT_TERMINAL"));
        }
        if (generation, epoch, instance)
            != (
                attempt.generation.clone(),
                publisher.epoch,
                publisher.instance.clone(),
            )
        {
            return Err(JobError::store("ATTEMPT_PUBLISHER"));
        }
        let row = c
            .query_row(
                "SELECT attempt, qualification FROM extraction WHERE generation = ? AND job = ?",
                params![attempt.generation, publisher.job],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
            )
            .optional()?;
        let Some((first, qualification)) = row else {
            return Err(JobError::store("EXTRACTION_UNKNOWN"));
        };
        if first == attempt.identity {
            return Err(JobError::store("CONTINUATION_ATTEMPT"));
        }
        if qualification != description {
            return Err(JobError::store("EXTRACTION_QUALIFICATION_CHANGED"));
        }
        if _head(c, &attempt.generation)? != acceptance.checkpoint {
            return Err(JobError::store("CONTINUATION_PREDECESSOR"));
        }
        if c.query_row(
            "SELECT 1 FROM continuation WHERE attempt = ?",
            [&attempt.identity],
            |_| Ok(()),
        )
        .optional()?
        .is_some()
        {
            return Err(JobError::store("CONTINUATION_EXISTS"));
        }
        c.execute(
            "INSERT INTO continuation(attempt, job, generation, predecessor, frontier, reach, members, rows, publisher_epoch, publisher_instance) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                attempt.identity,
                publisher.job,
                attempt.generation,
                acceptance.checkpoint,
                acceptance.frontier,
                acceptance.reach,
                snapshot.members.len() as i64,
                acceptance.rows,
                publisher.epoch,
                publisher.instance
            ],
        )?;
        Ok((
            publisher.job.clone(),
            object(vec![
                ("continuation", text(&attempt.identity)),
                ("revision", int(revision)),
            ]),
        ))
    };
    let operation = operation.map_or_else(new_operation, str::to_owned);
    // `payload=len(description)`: Python's str length, in code points.
    let payload = description.chars().count() as i64;
    let result = _advance(
        publisher,
        _operate(
            workspace,
            &operation,
            "begin_continuation",
            &document,
            effect,
            payload,
            false,
        )?,
    )?;
    if result.observation != "COMMITTED_THIS_CALL" {
        return Err(JobError::store("CONTINUATION_REPLAYED"));
    }
    Ok(ContinuationSession::new(
        Arc::clone(publisher),
        Arc::clone(attempt),
        Rc::clone(owner),
        Arc::clone(acceptance),
    ))
}

/// The generation's latest checkpoint identity, if any.
fn _head(c: &Connection, generation: &str) -> JobResult<Option<String>> {
    Ok(c.query_row(
        "SELECT identity FROM checkpoint WHERE generation = ? ORDER BY ordinal DESC LIMIT 1",
        [generation],
        |r| r.get(0),
    )
    .optional()?)
}

fn text(value: &str) -> Json {
    Json::Str(PyStr::from(value))
}

fn int(value: i64) -> Json {
    Json::Int(PyInt::from(value))
}

/// py: `_project/project_job_extraction.py:626`
/// One process-local extraction attempt reconciling one frozen checkpoint (a `CaptureSession`
/// subclass: the base is reached through `Deref`).
pub struct ContinuationSession {
    base: CaptureSession,
    pub acceptance: Arc<RecoveryAcceptance>,
    /// Every new extent this attempt materialized (candidate or not), in order.
    pub materialized: RefCell<Vec<(i64, i64)>>,
    _reader: RefCell<Option<SnapshotReader>>,
    _held: RefCell<Option<(usize, Rc<CheckedChunk>)>>,
    _matched: Cell<i64>,
    /// A saved schema-only member is matched only by a fresh empty result.
    _schema: Cell<bool>,
    _reconciled: Cell<bool>,
}
impl std::ops::Deref for ContinuationSession {
    type Target = CaptureSession;
    fn deref(&self) -> &CaptureSession {
        &self.base
    }
}
impl std::fmt::Debug for ContinuationSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.__repr__())
    }
}
impl PartialEq for ContinuationSession {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ContinuationSession {}
impl ContinuationSession {
    /// py: line 640
    pub fn new(
        publisher: Arc<Publisher>,
        attempt: Arc<AttemptHandle>,
        owner: Rc<RefCell<dyn CaptureOwner>>,
        acceptance: Arc<RecoveryAcceptance>,
    ) -> Self {
        let snapshot = &acceptance._snapshot;
        let base = CaptureSession::new(
            publisher,
            attempt,
            owner,
            &snapshot.binding,
            "REFINED",
            &snapshot.contract,
        );
        let schema = snapshot.members.iter().any(|m| m.start == m.stop);
        Self {
            base,
            acceptance,
            materialized: RefCell::new(Vec::new()),
            _reader: RefCell::new(None),
            _held: RefCell::new(None),
            _matched: Cell::new(0),
            _schema: Cell::new(schema),
            _reconciled: Cell::new(false),
        }
    }
    /// `self.snapshot`: the acceptance's frozen checkpoint.
    pub fn snapshot(&self) -> &CheckpointSnapshot {
        &self.acceptance._snapshot
    }
    /// py: line 655
    pub fn __repr__(&self) -> String {
        format!("ContinuationSession(attempt='{}')", self.attempt.identity)
    }
    /// py: line 659
    /// Saved occurrences compared equal so far (re-enumerated, not new).
    pub fn matched(&self) -> i64 {
        self._matched.get()
    }
    /// py: line 664
    /// The barrier: every saved occurrence matched and the stream reached H.
    pub fn ready(&self) -> bool {
        let a = &self.acceptance;
        !self._failed.get()
            && !self._schema.get()
            && self._observed.get() >= a.reach
            && self._matched.get() == a.rows
    }
    /// py: line 675
    pub fn reconciled(&self) -> bool {
        self._reconciled.get()
    }
    /// py: line 678
    pub fn _control(&self) -> JobResult<()> {
        _accepted(&self.acceptance)?;
        // `owner._cancel.is_set()` (the outcome's `cancel_requested` is that event).
        if self.owner.borrow().outcome().cancel_requested {
            return Err(JobError::store("CONTINUATION_CANCELED"));
        }
        Ok(())
    }
    /// py: line 683
    /// One held saved member at a time, read with every S12 reader check.
    pub fn _chunk(&self, index: usize) -> JobResult<Rc<CheckedChunk>> {
        if let Some((held, chunk)) = &*self._held.borrow()
            && *held == index
        {
            return Ok(Rc::clone(chunk));
        }
        *self._held.borrow_mut() = None;
        if self._reader.borrow().is_none() {
            let a = &self.acceptance;
            let output = arrow_output(
                &a.job,
                &a.generation,
                &a._output,
                Some(&a._refinement),
                &a.route,
            )?;
            let reader = SnapshotReader::new(self.publisher.r#use()?, &a._snapshot, &output)?;
            *self._reader.borrow_mut() = Some(reader);
        }
        let chunk = Rc::new((self._reader.borrow().as_ref().expect("opened above")).read(index)?);
        *self._held.borrow_mut() = Some((index, Rc::clone(&chunk)));
        Ok(chunk)
    }
    /// py: line 698
    /// Consume one checked page: compare saved occurrences, stage new ones.
    ///
    /// Returns the new (candidate) files of this page, possibly none, or None at the owner's
    /// terminal. Before the barrier nothing staged is progress.
    pub fn stage(&self) -> JobResult<Option<Vec<Arc<StagedChunk>>>> {
        let workspace = self._use()?;
        if self._ended.get() {
            return Err(JobError::store("CAPTURE_ENDED"));
        }
        if self._terminal.borrow().is_some() {
            return Ok(None);
        }
        if self._failed.get() {
            return Err(JobError::store("CAPTURE_FAILED"));
        }
        self._control()?;
        let reconciled = self._reconciled.get();
        if self.ready() && !reconciled {
            return Err(JobError::store("RECONCILIATION_PENDING"));
        }
        let limit = if reconciled {
            MAX_STAGED
        } else {
            MAX_CANDIDATES
        };
        if self._staged.borrow().len() as i64 >= limit {
            return Err(JobError::store(if reconciled {
                "CAPTURE_STAGED_LIMIT"
            } else {
                "RECONCILIATION_CANDIDATE_LIMIT"
            }));
        }
        let current =
            (self.owner.borrow().payloads()).map_or((0, 0), |(rows, batches, _)| (rows, batches));
        if current != (self._observed.get(), self._batches.get()) {
            return Err(JobError::store("CAPTURE_LINEAGE"));
        }
        let next = self.owner.borrow_mut().next_batch();
        let mut batch = match next {
            Ok(Some(batch)) => batch,
            Ok(None) => {
                *self._terminal.borrow_mut() = Some(self._owner_terminal());
                return self._close_stream(workspace);
            }
            Err(error) => {
                *self._terminal.borrow_mut() = Some(self._owner_terminal());
                return Err(error);
            }
        };
        let staged = (self.base._received(&mut batch)).and_then(|(array, rows, wires)| {
            self._step(workspace, &array, rows, &wires.unwrap_or_default())
        });
        batch.close();
        staged.map(Some)
    }
    /// py: line 759
    pub fn _step(
        &self,
        workspace: &Workspace,
        array: &RecordBatch,
        rows: i64,
        wires: &[Json],
    ) -> JobResult<Vec<Arc<StagedChunk>>> {
        let start = self._observed.get();
        self._observed.set(start + rows);
        self._batches.set(self._batches.get() + 1);
        let stepped = (|| {
            if (self.acceptance.known).is_some_and(|known| self._observed.get() > known) {
                return Err(JobError::store("RECONCILIATION_EXTENT"));
            }
            let mut staged = Vec::new();
            for (kind, a, b, index) in segments(&self.snapshot().members, start, start + rows) {
                let (offset, length) = ((a - start) as usize, (b - a) as usize);
                // The slice keeps the received batch's buffers in its window, as PyArrow's does.
                let fresh = Carrier::from(array).slice(offset, length);
                let keys = &wires[offset..offset + length];
                match index {
                    Some(index) if kind == "old" => {
                        self._compare(index as usize, a, b, &fresh.batch, keys)?;
                        self._matched.set(self._matched.get() + b - a);
                    }
                    _ => staged.push(self._piece(
                        workspace,
                        Some(fresh),
                        a,
                        b - a,
                        keys.to_vec(),
                        None,
                    )?),
                }
            }
            Ok(staged)
        })();
        if stepped.is_err() {
            self._failed.set(true);
        }
        stepped
    }
    /// py: line 796
    /// Exact occurrence correspondence at every saved position of [a, b).
    pub fn _compare(
        &self,
        index: usize,
        a: i64,
        b: i64,
        fresh: &RecordBatch,
        wires: &[Json],
    ) -> JobResult<()> {
        #[cfg(feature = "forge-seam")]
        if crate::_project::forge_seam::synthetic() {
            return Ok(());
        }
        #[cfg(test)]
        COMPARED.with_borrow_mut(|c| c.push((index, a, b)));
        let mismatch = || Err(JobError::store("RECONCILIATION_MISMATCH"));
        let member = &self.snapshot().members[index];
        let checked = self._chunk(index)?;
        let (offset, rows) = ((a - member.start) as usize, (b - a) as usize);
        let table = arrow_select::concat::concat_batches(&checked.schema, &checked.table)
            .expect("a checked chunk's batches share its schema");
        // `Table.slice` clamps past the end.
        let saved = table.slice(
            offset.min(table.num_rows()),
            rows.min(table.num_rows().saturating_sub(offset)),
        );
        if *saved.schema() != *fresh.schema() {
            return mismatch();
        }
        let Some(coordinates) = &checked.coordinates else {
            return mismatch();
        };
        let keys = (coordinates.iter().skip(offset).take(rows))
            .map(|key| Json::Array(key.iter().map(chunks::coordinate_wire).collect()));
        if !(keys.len() == wires.len() && keys.zip(wires).all(|(k, w)| chunks::py_eq(&k, w))) {
            return mismatch();
        }
        // `[atom(v) for v in column.to_pylist()]`, saved then fresh: a value `atom` refuses
        // raises before any comparison of its column.
        let atoms = |batch: &RecordBatch, i: usize| -> JobResult<Vec<Json>> {
            let field = batch.schema_ref().field(i).clone();
            (_pylist(&field, batch.column(i).as_ref()).into_iter())
                .map(|value| match value {
                    Some(value) => Ok(chunks::coordinate_wire(&value)),
                    None => Err(JobError::Py(pyvalue::PyError {
                        kind: PyErrorKind::ValueError,
                        message: "REFINEMENT_CARRIER".to_owned(),
                    })),
                })
                .collect()
        };
        for i in 0..fresh.num_columns() {
            let (left, right) = (atoms(&saved, i)?, atoms(fresh, i)?);
            if !(left.len() == right.len()
                && left.iter().zip(&right).all(|(l, r)| chunks::py_eq(l, r)))
            {
                return mismatch();
            }
        }
        Ok(())
    }
    /// py: line 820
    pub fn _piece(
        &self,
        workspace: &Workspace,
        array: Option<Carrier>,
        start: i64,
        rows: i64,
        coordinates: Vec<Json>,
        terminal: Option<&str>,
    ) -> JobResult<Arc<StagedChunk>> {
        let batches = i64::from(array.is_some());
        let frame = self._encode(array, rows)?;
        let staged = self._materialize(
            workspace,
            &frame,
            start,
            rows,
            batches,
            Some(coordinates),
            terminal,
        )?;
        self.materialized.borrow_mut().push((start, start + rows));
        Ok(staged)
    }
    /// py: line 833
    /// The owner's terminal: a normal end must cover H and any known extent.
    pub fn _close_stream(&self, workspace: &Workspace) -> JobResult<Option<Vec<Arc<StagedChunk>>>> {
        if self._terminal.borrow().as_deref() != Some("EOF") {
            return Ok(None);
        }
        let (a, position) = (&self.acceptance, self._observed.get());
        let closed = (|| {
            if position < a.reach {
                return Err(JobError::store("RECONCILIATION_PREMATURE_END"));
            }
            if a.known.is_some_and(|known| position != known) {
                return Err(JobError::store("RECONCILIATION_EXTENT"));
            }
            if position != 0 {
                return Ok(Some(Vec::new()));
            }
            let payloads = self.owner.borrow().payloads();
            let Some((_, _, binding)) = payloads else {
                return Err(JobError::store("CAPTURE_SCHEMA_UNAVAILABLE"));
            };
            *self._binding.borrow_mut() = Some(Arc::clone(&binding));
            if !self._schema.get() {
                // An empty result keeps its exact schema in one [0, 0) member.
                let piece = self._piece(workspace, None, 0, 0, Vec::new(), Some("EOF"))?;
                return Ok(Some(vec![piece]));
            }
            if *self._chunk(0)?.schema != *binding.schema {
                return Err(JobError::store("RECONCILIATION_MISMATCH"));
            }
            self._schema.set(false);
            Ok(Some(Vec::new()))
        })();
        if closed.is_err() {
            self._failed.set(true);
        }
        closed
    }
    /// py: line 862
    /// Record the barrier; only after it may this attempt publish anything.
    pub fn reconcile(&self, operation: &str) -> JobResult<OperationResult> {
        let workspace = self._use()?;
        self._control()?;
        if self._reconciled.get() {
            return Err(JobError::store("RECONCILIATION_RECORDED"));
        }
        if !self.ready() || self.owner.borrow().outcome().primary.is_some() {
            return Err(JobError::store("RECONCILIATION_INCOMPLETE"));
        }
        let (publisher, attempt, acceptance) = (&self.publisher, &self.attempt, &self.acceptance);
        let (observed, matched) = (self._observed.get(), self._matched.get());
        let request = _identity_request(
            publisher,
            vec![
                ("generation", text(&attempt.generation)),
                ("attempt", text(&attempt.identity)),
                (
                    "predecessor",
                    acceptance.checkpoint.as_deref().map_or(Json::Null, text),
                ),
                ("position", int(observed)),
                ("matched", int(matched)),
            ],
        );
        let effect = |c: &Connection| {
            let revision = _fence(c, publisher, _FENCE)?;
            _accepted(acceptance)?;
            let row = c
                .query_row(
                    "SELECT predecessor, publisher_epoch, publisher_instance, (SELECT count(*) FROM attempt_terminal t WHERE t.attempt = ?1), (SELECT count(*) FROM reconciliation r WHERE r.attempt = ?1) FROM continuation WHERE attempt = ?1 AND generation = ?2 AND job = ?3",
                    params![attempt.identity, attempt.generation, publisher.job],
                    |r| {
                        Ok((
                            r.get::<_, Option<String>>(0)?,
                            r.get::<_, i64>(1)?,
                            r.get::<_, String>(2)?,
                            r.get::<_, i64>(3)?,
                            r.get::<_, i64>(4)?,
                        ))
                    },
                )
                .optional()?;
            let Some((predecessor, _, _, terminal, recorded)) = row.filter(|row| {
                (row.1, row.2.as_str()) == (publisher.epoch, publisher.instance.as_str())
            }) else {
                return Err(JobError::store("CAPTURE_PUBLISHER"));
            };
            if terminal != 0 {
                return Err(JobError::store("ATTEMPT_TERMINAL"));
            }
            if recorded != 0 {
                return Err(JobError::store("RECONCILIATION_RECORDED"));
            }
            if _head(c, &attempt.generation)? != predecessor {
                return Err(JobError::store("CONTINUATION_PREDECESSOR"));
            }
            c.execute(
                "INSERT INTO reconciliation(attempt, position, matched, publisher_epoch) VALUES (?, ?, ?, ?)",
                params![attempt.identity, observed, matched, publisher.epoch],
            )?;
            Ok((
                publisher.job.clone(),
                object(vec![
                    ("position", int(observed)),
                    ("reconciliation", text(&attempt.identity)),
                    ("revision", int(revision)),
                ]),
            ))
        };
        let result = _advance(
            publisher,
            _operate(
                workspace,
                operation,
                "reconcile_extraction",
                &request,
                effect,
                0,
                false,
            )?,
        )?;
        self._reconciled.set(true);
        Ok(result)
    }
    /// py: line 921
    /// The S12 fenced publication, after the barrier and a live acceptance.
    pub fn publish(
        &self,
        staged: &Arc<StagedChunk>,
        operation: &str,
    ) -> JobResult<OperationResult> {
        self._control()?;
        if !self._reconciled.get() {
            return Err(JobError::store("RECONCILIATION_REQUIRED"));
        }
        self.base.publish(staged, operation)
    }
    /// py: line 928
    /// Record this attempt's own end; a normal end needs gap-free coverage.
    pub fn end(&self, operation: &str) -> JobResult<OperationResult> {
        let workspace = self._use()?;
        if self._ended.get() {
            return Err(JobError::store("CAPTURE_ENDED"));
        }
        if !self.owner.borrow().closed() {
            return Err(JobError::store("CAPTURE_OWNER_OPEN"));
        }
        let terminal = self._terminal.borrow().clone();
        let source = terminal.unwrap_or_else(|| self._owner_terminal());
        let (publisher, attempt) = (&self.publisher, &self.attempt);
        let (observed, staged) = (self._observed.get(), self._staged.borrow().len() as i64);
        let request = _identity_request(
            publisher,
            vec![
                ("generation", text(&attempt.generation)),
                ("attempt", text(&attempt.identity)),
                ("observed", int(observed)),
                ("source", text(&source)),
                ("staged", int(staged)),
            ],
        );
        let effect = |c: &Connection| {
            let revision = _fence(c, publisher, _FENCE_CONTROL)?;
            _unpublished(c, workspace, &attempt.generation)?;
            let row = c
                .query_row(
                    "SELECT publisher_epoch, publisher_instance, (SELECT count(*) FROM reconciliation r WHERE r.attempt = ?1), (SELECT count(*) FROM continuation_end e WHERE e.attempt = ?1) FROM continuation WHERE attempt = ?1 AND generation = ?2 AND job = ?3",
                    params![attempt.identity, attempt.generation, publisher.job],
                    |r| {
                        Ok((
                            r.get::<_, i64>(0)?,
                            r.get::<_, String>(1)?,
                            r.get::<_, i64>(2)?,
                            r.get::<_, i64>(3)?,
                        ))
                    },
                )
                .optional()?;
            let Some((_, _, reconciled, ended)) = row.filter(|row| {
                (row.0, row.1.as_str()) == (publisher.epoch, publisher.instance.as_str())
            }) else {
                return Err(JobError::store("CAPTURE_PUBLISHER"));
            };
            if ended != 0 {
                return Err(JobError::store("CAPTURE_ENDED"));
            }
            let mut checkpoint = None;
            if source == "EOF" {
                if reconciled == 0 {
                    return Err(JobError::store("RECONCILIATION_INCOMPLETE"));
                }
                let head = c
                    .query_row(
                        "SELECT identity, frontier, rows FROM checkpoint WHERE generation = ? ORDER BY ordinal DESC LIMIT 1",
                        [&attempt.generation],
                        |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?)),
                    )
                    .optional()?;
                // frontier == rows == observed: one gap-free member set [0, N).
                let Some((head, _, _)) =
                    head.filter(|&(_, frontier, rows)| (frontier, rows) == (observed, observed))
                else {
                    return Err(JobError::store("CONTINUATION_COVERAGE"));
                };
                if known_extent(c, workspace, &attempt.generation)?.is_some_and(|k| k != observed) {
                    return Err(JobError::store("CAPTURE_EXTENT"));
                }
                checkpoint = Some(head);
            }
            c.execute(
                "INSERT INTO continuation_end(attempt, generation, observed, source, staged, checkpoint, publisher_epoch) VALUES (?, ?, ?, ?, ?, ?, ?)",
                params![
                    attempt.identity,
                    attempt.generation,
                    observed,
                    source,
                    staged,
                    checkpoint,
                    publisher.epoch
                ],
            )?;
            Ok((
                publisher.job.clone(),
                object(vec![
                    ("checkpoint", checkpoint.as_deref().map_or(Json::Null, text)),
                    ("observed", int(observed)),
                    ("revision", int(revision)),
                ]),
            ))
        };
        let result = _advance(
            publisher,
            _operate(
                workspace,
                operation,
                "end_continuation",
                &request,
                effect,
                0,
                true,
            )?,
        )?;
        self._ended.set(true);
        Ok(result)
    }
    /// py: line 1006
    /// Release the held saved member and reader; never progress or an end.
    pub fn close(&self) {
        if self._pid == getpid() {
            *self._held.borrow_mut() = None;
            if let Some(reader) = self._reader.borrow_mut().take() {
                reader.close();
            }
        }
    }
}

/// py: `_project/project_job_extraction.py:1016`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExtractionState {
    pub job: String,
    pub generation: String,
    pub attempt: String,
    pub checkpoint: Option<String>,
    pub frontier: i64,
    pub committed: Vec<(i64, i64)>,
    pub holes: Vec<(i64, i64)>,
    pub known: Option<i64>,
    pub complete_coverage: bool,
    pub continuations: Vec<ContinuationRow>,
}

/// One continuation row of `extraction_state`: attempt, predecessor, frontier, reach, members,
/// rows, reconciliation position and matched, end observed, source and checkpoint, terminal kind.
pub type ContinuationRow = (
    String,
    Option<String>,
    i64,
    i64,
    i64,
    i64,
    Option<i64>,
    Option<i64>,
    Option<i64>,
    Option<String>,
    Option<String>,
    Option<String>,
);

/// py: `_project/project_job_extraction.py:1035`
/// Original attempt, every continuation (frozen bounds, barrier, end) and the latest
/// checkpoint's recomputed coverage, in one read transaction.
pub fn extraction_state(
    workspace: &Workspace,
    job: &str,
    generation: &str,
) -> JobResult<ExtractionState> {
    _extracting(workspace)?;
    if !valid_identity(job, "job") || !valid_identity(generation, "gen") {
        return Err(JobError::store("EXTRACTION_UNKNOWN"));
    }
    let (attempt, continuations, snapshot, known) = read(workspace, |c| {
        let Some(attempt) = c
            .query_row(
                "SELECT attempt FROM extraction WHERE generation = ? AND job = ?",
                [generation, job],
                |r| r.get::<_, String>(0),
            )
            .optional()?
        else {
            return Err(JobError::store("EXTRACTION_UNKNOWN"));
        };
        let continuations: Vec<ContinuationRow> = c
            .prepare(
                "SELECT n.attempt, n.predecessor, n.frontier, n.reach, n.members, n.rows, r.position, r.matched, e.observed, e.source, e.checkpoint, t.kind FROM continuation n JOIN attempt a ON a.identity = n.attempt LEFT JOIN reconciliation r ON r.attempt = n.attempt LEFT JOIN continuation_end e ON e.attempt = n.attempt LEFT JOIN attempt_terminal t ON t.attempt = n.attempt WHERE n.generation = ? AND n.job = ? ORDER BY a.ordinal",
            )?
            .query_map([generation, job], |r| {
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
                    r.get(10)?,
                    r.get(11)?,
                ))
            })?
            .collect::<rusqlite::Result<_>>()?;
        let snapshot = _snapshot(c, workspace, job, generation, None, None)?;
        Ok((
            attempt,
            continuations,
            snapshot,
            known_extent(c, workspace, generation)?,
        ))
    })?;
    let complete = known.is_some_and(|known| {
        snapshot.frontier == known
            && snapshot.holes.is_empty()
            && !snapshot.members.is_empty()
            && snapshot.committed.iter().map(|(a, b)| b - a).sum::<i64>() == known
    });
    Ok(ExtractionState {
        job: job.to_owned(),
        generation: generation.to_owned(),
        attempt,
        checkpoint: snapshot.checkpoint,
        frontier: snapshot.frontier,
        committed: snapshot.committed,
        holes: snapshot.holes,
        known,
        complete_coverage: complete,
        continuations,
    })
}

/// Test-only (L5 ruling Q2(b): Python sets `_pid` and `_reconciled`): these handles as another
/// process, or an unrecorded barrier, would leave them.
#[cfg(all(test, target_os = "linux"))]
impl RecoveryAcceptance {
    pub(crate) fn forge_pid(&mut self, pid: Pid) {
        self._pid = pid;
    }
}
#[cfg(all(test, target_os = "linux"))]
impl ContinuationSession {
    pub(crate) fn forge_pid(&mut self, pid: Pid) {
        self.base._pid = pid;
    }
    pub(crate) fn forge_reconciled(&self, reconciled: bool) {
        self._reconciled.set(reconciled);
    }
}
