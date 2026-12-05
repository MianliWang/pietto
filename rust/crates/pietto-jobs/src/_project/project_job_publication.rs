//! Mirror of `pietto._project.project_job_publication` (`src/pietto/_project/project_job_publication.py`, 773 lines; Pietto 191f0eed).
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

use std::cell::Cell;
use std::collections::BTreeSet;
use std::os::fd::{AsFd, BorrowedFd};
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_plan::_project::project_sql_emission_parameters::PyValue;
use pietto_project_base::_project::project_compiled_schema as schema;
use pyvalue::json::{Key, Value as Json};
use pyvalue::unicode::str_is_printable;
use pyvalue::{PyError, PyErrorKind, PyInt, PyStr};
use rusqlite::{Connection, OptionalExtension};
use rustix::process::{Pid, getpid};

use crate::_project::project_job_capture::{
    _snapshot, CheckpointSnapshot, Member, SnapshotReader, StoredOutput, known_extent,
    release_retention, retain_checkpoint, stored_binding, verified_stored_output,
};
use crate::_project::project_job_chunks as chunks;
use crate::_project::project_job_store::{
    _FENCE, _advance, _fence, _identity_request, _json, _operate, _stored, OperationResult,
    Publisher, new_operation, object, restated, utf8,
};
use crate::_project::project_job_workspace::{
    CHUNKS, JobError, JobResult, Workspace, read, stat_at, supports, valid_identity,
};

/// py: `_project/project_job_publication.py:57`
pub const FORMAT: &str = "pietto.publication.v1";

/// py: `_project/project_job_publication.py:58`
pub const MAX_ACCEPTANCE_SECONDS: i64 = 86400;

/// py: `_project/project_job_publication.py:59`
pub const MAX_PURPOSE_BYTES: i64 = 256;

/// py: `_project/project_job_publication.py:62`
pub const CLEAN: &[(&str, &str)] = &[
    ("postgres_rows", "CLOSED"),
    ("postgres_adbc", "LOCAL_CLOSED_REMOTE_UNOBSERVED"),
    ("mysql_rows", "LOCAL_CLOSED_REMOTE_UNOBSERVED"),
];

/// py: `_project/project_job_publication.py:67`
pub const GUARDS: &[&str] = &["STATIC", "FULFILLED"];

/// py: `_project/project_job_publication.py:69`: the trusted host wall clock (`time.time`; no
/// injection point in Rust).
pub fn _wall() -> f64 {
    crate::_project::project_job_replay::_wall()
}

/// py: `_project/project_job_publication.py:70`: `time.monotonic`.
pub fn _monotonic() -> f64 {
    crate::_project::project_job_replay::_monotonic()
}

/// py: `_project/project_job_publication.py:75`
pub fn _publishing(workspace: &Workspace) -> JobResult<()> {
    if !supports(workspace, "complete-publication") {
        return Err(JobError::store("WORKSPACE_PUBLICATION_FORMAT"));
    }
    Ok(())
}

/// py: `_project/project_job_publication.py:80`
/// Exactly [0, extent): contiguous non-empty members, or the one [0, 0) member. (`extent` not
/// an `int` is the caller's `None`.)
pub fn covers(ranges: &[(i64, i64)], extent: Option<i64>) -> bool {
    let Some(extent) = extent.filter(|e| *e >= 0) else {
        return false;
    };
    if extent == 0 {
        return ranges == [(0, 0)];
    }
    let mut sorted = ranges.to_vec();
    sorted.sort();
    let mut position = 0;
    for (start, stop) in sorted {
        if start != position || stop <= start {
            return false;
        }
        position = stop;
    }
    position == extent
}

/// The recorded closing observation of `_facts`.
#[derive(Debug, Clone, PartialEq)]
pub struct Observation {
    pub closed: bool,
    pub rows: i64,
    /// `None` (Python) is `Json::Null`, a NULL column or a stored `null` alike.
    pub failure: Json,
    pub cleanup: Json,
}

/// The raw closing, end, membership and history facts of one transaction (Python's dict).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Facts {
    pub route: String,
    pub binding: String,
    pub kind: String,
    pub checkpoint: String,
    pub closing: String,
    pub binding_reference: String,
    pub terminal: Option<String>,
    pub outcome: Option<Json>,
    pub observation: Option<Observation>,
    pub basis: Option<String>,
    pub end: Option<(i64, String)>,
    pub reconciled: bool,
    pub end_checkpoint: Option<String>,
    pub predecessor: BTreeSet<String>,
    /// `(chunk, start, stop, attempt)` per member.
    pub members: Vec<(String, i64, i64, String)>,
    pub ranges: Vec<(i64, i64)>,
    pub latest: Option<String>,
    pub known: Option<i64>,
    pub extent: Option<i64>,
    pub open: i64,
    pub published: bool,
    pub snapshot: CheckpointSnapshot,
}

/// py: `_project/project_job_publication.py:94`
pub fn _basis(facts: &Facts) -> bool {
    if !matches!(&facts.end, Some((_, source)) if source == "EOF") {
        return false;
    }
    let (closing, members) = (&facts.closing, &facts.members);
    match facts.basis.as_deref() {
        Some("CAPTURE") => members.iter().all(|m| m.3 == *closing),
        Some("CONTINUATION") => {
            let previous = &facts.predecessor;
            let names: BTreeSet<&str> = members.iter().map(|m| m.0.as_str()).collect();
            // Old members kept, every new member this attempt's own, at its own end.
            facts.reconciled
                && facts.end_checkpoint.as_deref() == Some(facts.checkpoint.as_str())
                && previous.iter().all(|p| names.contains(p.as_str()))
                && members
                    .iter()
                    .filter(|m| !previous.contains(&m.0))
                    .all(|m| m.3 == *closing)
        }
        _ => false,
    }
}

/// Python truthiness of a JSON value.
fn truthy(value: &Json) -> bool {
    match value {
        Json::Null => false,
        Json::Bool(b) => *b,
        Json::Int(i) => *i != PyInt::from(0),
        Json::Float(x) => *x != 0.0,
        Json::Str(s) => !s.is_empty(),
        Json::Array(items) => !items.is_empty(),
        Json::Object(items) => !items.is_empty(),
    }
}

fn is_str(value: &Json, text: &str) -> bool {
    matches!(value, Json::Str(s) if s.as_str() == Some(text))
}

static NONE: Json = Json::Null;

/// py: `_project/project_job_publication.py:113`
/// Every refusal of the complete-result truth table over raw facts (see `_facts`); an empty
/// tuple is eligible. Cancel flags alone never refuse.
pub fn eligibility(facts: &Facts) -> JobResult<Vec<&'static str>> {
    // `facts["outcome"] or {}`, then `.get(name)` (missing and null are both None).
    let items: &[(Key, Json)] = match &facts.outcome {
        None => &[],
        Some(outcome) if !truthy(outcome) => &[],
        Some(Json::Object(items)) => items,
        Some(other) => {
            return Err(JobError::Py(PyError {
                kind: PyErrorKind::KitUnsupported,
                message: format!(
                    "AttributeError: '{}' object has no attribute 'get'",
                    match other {
                        Json::Bool(_) => "bool",
                        Json::Int(_) => "int",
                        Json::Float(_) => "float",
                        Json::Str(_) => "str",
                        _ => "list",
                    }
                ),
            }));
        }
    };
    let get = |name: &str| {
        items
            .iter()
            .rev()
            .find_map(|(k, v)| matches!(k, Key::Str(k) if k.as_str() == Some(name)).then_some(v))
            .unwrap_or(&NONE)
    };
    let observation = facts.observation.as_ref();
    let extent = facts.extent;
    let states = get("guard_states");
    let clean = CLEAN
        .iter()
        .find_map(|(route, clean)| (*route == facts.route).then_some(*clean));
    let checks = [
        (
            "PUBLICATION_CLOSING_UNOBSERVED",
            facts.terminal.as_deref() == Some("OUTCOME") && observation.is_some(),
        ),
        ("PUBLICATION_SOURCE", is_str(get("source"), "EOF")),
        (
            "PUBLICATION_TRANSACTION",
            is_str(get("transaction"), "COMMIT_ACK")
                && is_str(get("remote_source_use_end"), "TRANSACTION_ACK"),
        ),
        ("PUBLICATION_DELIVERY", is_str(get("delivery"), "COMPLETE")),
        (
            "PUBLICATION_CLEANUP",
            match clean {
                Some(clean) => is_str(get("cleanup"), clean),
                None => *get("cleanup") == Json::Null,
            } && observation
                .is_some_and(|o| matches!(&o.cleanup, Json::Array(items) if items.is_empty())),
        ),
        (
            "PUBLICATION_PRIMARY",
            observation.is_some_and(|o| o.failure == Json::Null),
        ),
        (
            "PUBLICATION_QUALIFICATION",
            is_str(get("source_qualification"), "QUALIFIED")
                && *get("transaction_opened") == Json::Bool(true),
        ),
        (
            "PUBLICATION_GUARDS",
            matches!(states, Json::Array(states)
                if states.iter().all(|s| GUARDS.iter().any(|g| is_str(s, g)))),
        ),
        (
            "PUBLICATION_OUTCOME",
            is_str(get("structure"), "ACCEPTED")
                && is_str(
                    get("deployment_acceptance"),
                    "EXPLICIT_MANAGED_DEPLOYMENT_PREMISE",
                )
                && is_str(get("route"), &facts.route)
                && is_str(get("binding_reference"), &facts.binding_reference),
        ),
        ("PUBLICATION_BASIS", _basis(facts)),
        (
            "PUBLICATION_EXTENT",
            extent.is_some()
                && facts.known == extent
                && observation.is_some_and(|o| Some(o.rows) == extent),
        ),
        (
            "PUBLICATION_COVERAGE",
            facts.latest.as_deref() == Some(facts.checkpoint.as_str())
                && covers(&facts.ranges, extent),
        ),
        ("PUBLICATION_ATTEMPT_OPEN", facts.open == 0),
        ("GENERATION_PUBLISHED", !facts.published),
    ];
    Ok(checks
        .into_iter()
        .filter(|(_, ok)| !ok)
        .map(|(code, _)| code)
        .collect())
}

/// `_stored(text)` of a stored column.
fn loads(text: &str) -> JobResult<Json> {
    Ok(_stored(text)?)
}

/// py: `_project/project_job_publication.py:177`
/// The raw closing, end, membership and history facts of one transaction.
pub fn _facts(
    c: &Connection,
    workspace: &Workspace,
    job: &str,
    generation: &str,
    checkpoint: &str,
    closing: &str,
) -> JobResult<Facts> {
    let head = c
        .query_row(
            "SELECT g.route, g.binding, p.attempt, p.kind FROM generation g JOIN capture p ON p.generation = g.identity AND p.job = g.job WHERE g.identity = ? AND g.job = ?",
            [generation, job],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                ))
            },
        )
        .optional()?;
    let Some((route, binding, captured, kind)) = head else {
        return Err(JobError::store("CAPTURE_UNKNOWN"));
    };
    let attempt = c
        .query_row(
            "SELECT binding_reference FROM attempt WHERE identity = ? AND generation = ? AND job = ?",
            [closing, generation, job],
            |r| r.get::<_, String>(0),
        )
        .optional()?;
    let Some(binding_reference) = attempt else {
        return Err(JobError::store("PUBLICATION_BASIS"));
    };
    let terminal = c
        .query_row(
            "SELECT kind, outcome FROM attempt_terminal WHERE attempt = ?",
            [closing],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
        )
        .optional()?;
    let observed = c
        .query_row(
            "SELECT closed, rows, failure, cleanup FROM closing_observation WHERE attempt = ? AND generation = ?",
            [closing, generation],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, Option<String>>(2)?,
                    r.get::<_, String>(3)?,
                ))
            },
        )
        .optional()?;
    let (mut basis, mut end, mut reconciled, mut end_checkpoint) = (None, None, false, None);
    let mut predecessor = BTreeSet::new();
    if closing == captured {
        basis = Some("CAPTURE".to_owned());
        end = c
            .query_row(
                "SELECT observed, source FROM capture_end WHERE generation = ?",
                [generation],
                |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)),
            )
            .optional()?;
    } else {
        let found = c
            .query_row(
                "SELECT n.predecessor, (SELECT count(*) FROM reconciliation r WHERE r.attempt = n.attempt), e.observed, e.source, e.checkpoint FROM continuation n LEFT JOIN continuation_end e ON e.attempt = n.attempt WHERE n.attempt = ? AND n.generation = ? AND n.job = ?",
                [closing, generation, job],
                |r| {
                    Ok((
                        r.get::<_, Option<String>>(0)?,
                        r.get::<_, i64>(1)?,
                        r.get::<_, Option<i64>>(2)?,
                        r.get::<_, Option<String>>(3)?,
                        r.get::<_, Option<String>>(4)?,
                    ))
                },
            )
            .optional()?;
        if let Some((previous, count, observed, source, ended)) = found {
            (basis, reconciled, end_checkpoint) =
                (Some("CONTINUATION".to_owned()), count != 0, ended);
            end = source.map(|source| {
                (
                    observed.expect("continuation_end.observed is NOT NULL"),
                    source,
                )
            });
            if let Some(previous) = previous {
                predecessor = c
                    .prepare("SELECT chunk FROM checkpoint_member WHERE checkpoint = ?")?
                    .query_map([previous], |r| r.get::<_, String>(0))?
                    .collect::<rusqlite::Result<_>>()?;
            }
        }
    }
    let snapshot = _snapshot(c, workspace, job, generation, Some(checkpoint), None)?;
    let latest = c
        .query_row(
            "SELECT identity FROM checkpoint WHERE generation = ? ORDER BY ordinal DESC LIMIT 1",
            [generation],
            |r| r.get::<_, String>(0),
        )
        .optional()?;
    let outcome = terminal.as_ref().map(|t| loads(&t.1)).transpose()?;
    let observation = match observed {
        None => None,
        Some((closed, rows, failure, cleanup)) => Some(Observation {
            closed: closed != 0,
            rows,
            failure: failure.as_deref().map_or(Ok(Json::Null), loads)?,
            cleanup: loads(&cleanup)?,
        }),
    };
    let known = known_extent(c, workspace, generation)?;
    let open = c.query_row(
        "SELECT count(*) FROM attempt a WHERE a.generation = ? AND NOT EXISTS (SELECT 1 FROM attempt_terminal t WHERE t.attempt = a.identity)",
        [generation],
        |r| r.get::<_, i64>(0),
    )?;
    let published = c
        .query_row(
            "SELECT 1 FROM publication WHERE generation = ?",
            [generation],
            |_| Ok(()),
        )
        .optional()?
        .is_some();
    Ok(Facts {
        route,
        binding,
        kind,
        checkpoint: checkpoint.to_owned(),
        closing: closing.to_owned(),
        binding_reference,
        terminal: terminal.map(|t| t.0),
        outcome,
        observation,
        basis,
        extent: end.as_ref().filter(|e| e.1 == "EOF").map(|e| e.0),
        end,
        reconciled,
        end_checkpoint,
        predecessor,
        members: snapshot
            .members
            .iter()
            .map(|m| (m.chunk.clone(), m.start, m.stop, m.attempt.clone()))
            .collect(),
        ranges: snapshot.members.iter().map(|m| (m.start, m.stop)).collect(),
        latest,
        known,
        open,
        published,
        snapshot,
    })
}

/// py: `_project/project_job_publication.py:280`
/// A process-local caller acceptance to publish one generation; never stored.
///
/// It names the exact checkpoint and closing attempt. No stored row, receipt, publication or
/// copy mints one; identities authenticate nobody. Only `accept_publication` makes one (the
/// private fields are Python's `_ACCEPTED` registry); it has no `Clone`.
pub struct PublicationAcceptance {
    pub workspace: String,
    pub job: String,
    pub generation: String,
    pub checkpoint: String,
    pub closing: String,
    pub purpose: String,
    pub route: String,
    pub isolation: String,
    pub binding: String,
    pub contract: String,
    pub scheme: String,
    pub seconds: i64,
    pub accepted_at: f64,
    pub(crate) _stored_output: Arc<StoredOutput>,
    _deadline: f64,
    _pid: Pid,
}
impl std::fmt::Debug for PublicationAcceptance {
    /// The dataclass repr: `scheme`, `_stored_output`, `_deadline` and `_pid` are `repr=False`.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PublicationAcceptance")
            .field("workspace", &self.workspace)
            .field("job", &self.job)
            .field("generation", &self.generation)
            .field("checkpoint", &self.checkpoint)
            .field("closing", &self.closing)
            .field("purpose", &self.purpose)
            .field("route", &self.route)
            .field("isolation", &self.isolation)
            .field("binding", &self.binding)
            .field("contract", &self.contract)
            .field("seconds", &self.seconds)
            .field("accepted_at", &self.accepted_at)
            .finish_non_exhaustive()
    }
}
impl PartialEq for PublicationAcceptance {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for PublicationAcceptance {}
impl std::hash::Hash for PublicationAcceptance {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl PublicationAcceptance {
    /// py: line 304
    pub fn __reduce_ex__(&self, _protocol: i64) -> JobResult<()> {
        Err(JobError::store("ACCEPTANCE_COPY"))
    }
}

/// py: `_project/project_job_publication.py:308`
/// Issued here, by this process, and within both validity bounds now.
pub fn _accepted(acceptance: &PublicationAcceptance) -> JobResult<&PublicationAcceptance> {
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

/// py: `_project/project_job_publication.py:322`
/// Fresh trust, exact typed values, route/isolation, output/scheme and (R2) the extraction
/// specification; no source, guard or database credential. `supported` is
/// `supported_compatibility()` (as for `stored_binding`).
pub fn accept_publication(
    workspace: &Workspace,
    job: &str,
    generation: &str,
    checkpoint: &str,
    closing: &str,
    purpose: &PyStr,
    route: &str,
    isolation: &str,
    values: &[PyValue],
    expected_pin: &str,
    accepted_producer: &str,
    accepted_compatibility: &[schema::Value],
    seconds: i64,
    parameters: Option<&IndexMap<String, PyValue>>,
    supported: &[schema::Value],
) -> JobResult<Arc<PublicationAcceptance>> {
    _publishing(workspace)?;
    if !valid_identity(checkpoint, "ckp") {
        return Err(JobError::store("CHECKPOINT_UNKNOWN"));
    }
    if !valid_identity(closing, "att") {
        return Err(JobError::store("PUBLICATION_BASIS"));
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
    let (record, stored_isolation, contract, scheme) = read(workspace, |c| {
        let row: Option<(String, String, String, String, Option<String>)> = c
            .query_row(
                "SELECT g.binding, g.isolation, p.contract, p.scheme, (SELECT specification FROM extraction x WHERE x.generation = p.generation) FROM generation g JOIN capture p ON p.generation = g.identity AND p.job = g.job WHERE g.identity = ? AND g.job = ?",
                [generation, job],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .optional()?;
        let Some((record, isolation, contract, scheme, _text)) = row else {
            return Err(JobError::store("CAPTURE_UNKNOWN"));
        };
        _snapshot(c, workspace, job, generation, Some(checkpoint), None)?;
        Ok((record, isolation, contract, scheme))
    })?;
    if isolation != stored_isolation {
        return Err(JobError::store("ACCEPTANCE_ISOLATION"));
    }
    if (&contract, &scheme) != (&output.contract, &output.scheme) {
        return Err(JobError::store("READER_SNAPSHOT"));
    }
    let acceptance = PublicationAcceptance {
        workspace: workspace.identity.clone(),
        job: job.to_owned(),
        generation: generation.to_owned(),
        checkpoint: checkpoint.to_owned(),
        closing: closing.to_owned(),
        purpose: purpose.to_owned(),
        route: route.to_owned(),
        isolation: isolation.to_owned(),
        binding: record,
        contract,
        scheme,
        seconds,
        accepted_at,
        _stored_output: output,
        _deadline: deadline,
        _pid: getpid(),
    };
    _accepted(&acceptance)?;
    Ok(Arc::new(acceptance))
}

/// py: `_project/project_job_publication.py:409`
/// One member's file object (no content), for `chunks.file_identity`.
pub fn _object(directory: BorrowedFd<'_>, member: &Member) -> JobResult<chunks::FileFacts> {
    let state = match stat_at(directory, &member.file) {
        Err(rustix::io::Errno::NOENT) => return Err(JobError::store("CHUNK_MISSING")),
        other => other.map_err(std::io::Error::from)?,
    };
    let (device, inode) = crate::_project::project_job_workspace::identity_of(&state);
    Ok(chunks::FileFacts {
        name: member.file.clone(),
        size: state.st_size,
        digest: member.digest.clone(),
        device,
        inode,
        changed: chunks::ctime_ns(&state),
    })
}

/// py: `_project/project_job_publication.py:425`
/// Every member, one bounded chunk at a time, with every S12 reader check against freshly
/// reconstructed requirements; the object read is the one observed before and after. No decoded
/// table is kept.
pub fn _verify(
    workspace: &Workspace,
    acceptance: &PublicationAcceptance,
    snapshot: &CheckpointSnapshot,
) -> JobResult<Vec<chunks::FileFacts>> {
    let directory = workspace.directory(CHUNKS)?;
    let reader = SnapshotReader::new(workspace, snapshot, &acceptance._stored_output)?;
    let checked = (|| {
        let mut files = Vec::new();
        for (index, member) in snapshot.members.iter().enumerate() {
            let before = _object(directory.as_fd(), member)?;
            reader.read(index)?;
            if _object(directory.as_fd(), member)? != before {
                return Err(JobError::store("CHUNK_OBJECT"));
            }
            files.push(before);
        }
        Ok(files)
    })();
    reader.close();
    checked
}

/// py: `_project/project_job_publication.py:444`
/// A process-local, single-subject prepared publication; never a permit.
///
/// It holds the preparation retention, the verified membership and its file objects. It cannot
/// be copied, serialized or rebuilt from a digest (no `Clone`; only `prepare_publication` makes
/// one: Python's `_PREPARED` registry).
pub struct PreparedPublication {
    pub acceptance: Arc<PublicationAcceptance>,
    pub publisher: Arc<Publisher>,
    pub generation: String,
    pub checkpoint: String,
    pub closing: String,
    pub extent: Option<i64>,
    /// `(chunk, start, stop, attempt)` per member.
    pub members: Vec<(String, i64, i64, String)>,
    pub files: Vec<chunks::FileFacts>,
    pub retention: String,
    pub descriptor: String,
    pub binding: String,
    pub contract: String,
    pub scheme: String,
    /// PREPARED, then PUBLISHED, REFUSED or UNKNOWN after the first publish call.
    pub state: Cell<&'static str>,
    _pid: Pid,
}
impl std::fmt::Debug for PreparedPublication {
    /// A plain `__slots__` class: Python's default repr names no field.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PreparedPublication")
            .finish_non_exhaustive()
    }
}
impl PartialEq for PreparedPublication {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for PreparedPublication {}
impl std::hash::Hash for PreparedPublication {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl PreparedPublication {
    /// py: line 470
    fn new(
        acceptance: &Arc<PublicationAcceptance>,
        publisher: &Arc<Publisher>,
        facts: Facts,
        files: Vec<chunks::FileFacts>,
        retention: String,
        descriptor: String,
    ) -> Self {
        Self {
            acceptance: acceptance.clone(),
            publisher: publisher.clone(),
            generation: acceptance.generation.clone(),
            checkpoint: acceptance.checkpoint.clone(),
            closing: acceptance.closing.clone(),
            extent: facts.extent,
            members: facts.members,
            files,
            retention,
            descriptor,
            binding: facts.binding,
            contract: acceptance.contract.clone(),
            scheme: acceptance.scheme.clone(),
            state: Cell::new("PREPARED"),
            _pid: getpid(),
        }
    }
    /// py: line 485
    pub fn __reduce_ex__(&self, _protocol: i64) -> JobResult<()> {
        Err(JobError::store("PREPARED_COPY"))
    }
}

/// py: `_project/project_job_publication.py:489`
/// Known nonpublication: release only this preparation's protection; keep it (conservatively)
/// when even that is uncertain. `Err` is an exception that replaces the caller's primary one.
pub fn _release(publisher: &Publisher, retention: &str) -> JobResult<()> {
    match release_retention(publisher, retention, &new_operation()) {
        // shortcut: Python adds the note "preparation protection kept: <category>" to the
        // primary exception; no Rust caller prints exception notes.
        Ok(_) | Err(JobError::Store(_)) => Ok(()),
        Err(other) => Err(other),
    }
}

/// py: `_project/project_job_publication.py:498`
pub fn _refuse(facts: &Facts) -> JobResult<()> {
    match eligibility(facts)?.first() {
        Some(code) => Err(JobError::store(code)),
        None => Ok(()),
    }
}

/// py: `_project/project_job_publication.py:504`
/// Protect the named checkpoint, then check every structured fact and every member file outside
/// any write transaction; no source access.
pub fn prepare_publication(
    publisher: &Arc<Publisher>,
    acceptance: &Arc<PublicationAcceptance>,
    operation: &str,
) -> JobResult<PreparedPublication> {
    let workspace = publisher.r#use()?;
    _publishing(workspace)?;
    let accepted = _accepted(acceptance)?;
    if (&accepted.workspace, &accepted.job) != (&workspace.identity, &publisher.job) {
        return Err(JobError::store("ACCEPTANCE_SUBJECT"));
    }
    let text = |value: &str| Json::Str(PyStr::from(value));
    let snapshot = retain_checkpoint(
        publisher,
        &accepted.generation,
        &object(vec![
            ("closing", text(&accepted.closing)),
            ("purpose", text("publication-preparation")),
            ("subject", text(&accepted.purpose)),
        ]),
        operation,
        Some(&accepted.checkpoint),
    )?;
    let retention = snapshot.retention.expect("a retained checkpoint");
    let checked = (|| {
        let facts = read(workspace, |c| {
            _facts(
                c,
                workspace,
                &publisher.job,
                &accepted.generation,
                &accepted.checkpoint,
                &accepted.closing,
            )
        })?;
        _refuse(&facts)?;
        let files = _verify(workspace, accepted, &facts.snapshot)?;
        // Expensive work is over: the acceptance and the job must still allow it.
        _accepted(accepted)?;
        let state: String = read(workspace, |c| {
            Ok(c.query_row(
                "SELECT state FROM job WHERE identity = ?",
                [&publisher.job],
                |r| r.get(0),
            )?)
        })?;
        if state != "ACTIVE" {
            return Err(JobError::store("JOB_STATE"));
        }
        Ok((facts, files))
    })();
    let (facts, files) = match checked {
        Ok(checked) => checked,
        Err(primary) => {
            _release(publisher, &retention)?;
            return Err(primary);
        }
    };
    let descriptor = utf8(&_json(&object(vec![
        ("basis", facts.basis.as_deref().map_or(Json::Null, text)),
        ("chunk", text(chunks::FORMAT)),
        (
            "coordinates",
            if facts.kind == "REFINED" {
                text(chunks::COORDINATES)
            } else {
                Json::Null
            },
        ),
        ("format", text(FORMAT)),
        ("kind", text(&facts.kind)),
        ("workspace", text(&workspace.format)),
    ]))?)?;
    Ok(PreparedPublication::new(
        acceptance, publisher, facts, files, retention, descriptor,
    ))
}

/// py: `_project/project_job_publication.py:572`
/// The one visibility point: recheck everything under the ACTIVE fence and insert the immutable
/// publication with its own protection in one transaction.
///
/// COMMITTED_THIS_CALL only after an observed COMMIT; an uncertain COMMIT is
/// STORE_COMMIT_UNKNOWN with everything kept (query the original operation).
pub fn publish_generation(
    publisher: &Arc<Publisher>,
    prepared: &PreparedPublication,
    operation: &str,
) -> JobResult<OperationResult> {
    let workspace = publisher.r#use()?;
    _publishing(workspace)?;
    if prepared._pid != getpid() || !Arc::ptr_eq(&prepared.publisher, publisher) {
        return Err(JobError::store("PREPARED_UNKNOWN"));
    }
    if prepared.state.get() == "REFUSED" {
        return Err(JobError::store("PREPARED_USED"));
    }
    let text = |value: &str| Json::Str(PyStr::from(value));
    let int = |value: i64| Json::Int(PyInt::from(value));
    let extent = prepared.extent.map_or(Json::Null, int);
    let request = _identity_request(
        publisher,
        vec![
            ("generation", text(&prepared.generation)),
            ("checkpoint", text(&prepared.checkpoint)),
            ("closing", text(&prepared.closing)),
            ("extent", extent.clone()),
            ("members", int(prepared.members.len() as i64)),
            ("retention", text(&prepared.retention)),
            ("descriptor", text(&prepared.descriptor)),
        ],
    );
    let effect = |c: &Connection| {
        let revision = _fence(c, publisher, _FENCE)?;
        // Validity is judged at the visibility point itself (an expired acceptance after slow
        // preparation refuses here, and is released).
        _accepted(&prepared.acceptance)?;
        if supports(workspace, "concurrent-gc")
            && c.query_row(
                "SELECT 1 FROM generation_retirement WHERE generation = ?",
                [&prepared.generation],
                |_| Ok(()),
            )
            .optional()?
            .is_some()
        {
            return Err(JobError::store("GENERATION_RETIRED"));
        }
        let facts = _facts(
            c,
            workspace,
            &publisher.job,
            &prepared.generation,
            &prepared.checkpoint,
            &prepared.closing,
        )?;
        _refuse(&facts)?;
        if (&facts.members, facts.extent) != (&prepared.members, prepared.extent) {
            return Err(JobError::store("PUBLICATION_MEMBERSHIP"));
        }
        let held: Option<(String, Option<String>, i64)> = c
            .query_row(
                "SELECT generation, checkpoint, (SELECT count(*) FROM retention_release r WHERE r.retention = identity) FROM retention WHERE identity = ? AND job = ?",
                [&prepared.retention, &publisher.job],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        let Some((generation, checkpoint, released)) = held else {
            return Err(JobError::store("RETENTION_UNKNOWN"));
        };
        if (generation.as_str(), checkpoint.as_deref())
            != (
                prepared.generation.as_str(),
                Some(prepared.checkpoint.as_str()),
            )
        {
            return Err(JobError::store("RETENTION_UNKNOWN"));
        }
        if released != 0 {
            return Err(JobError::store("RETENTION_RELEASED"));
        }
        // The commit boundary rechecks each file object; nothing is read.
        let directory = workspace.directory(CHUNKS)?;
        for item in &prepared.files {
            chunks::file_identity(directory.as_fd(), item)?;
        }
        drop(directory);
        c.execute(
            "INSERT INTO publication(generation, job, binding, checkpoint, extent, members, contract, scheme, closing, retention, descriptor, operation, publisher_epoch, publisher_instance) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            rusqlite::params![
                prepared.generation,
                publisher.job,
                prepared.binding,
                prepared.checkpoint,
                prepared.extent,
                prepared.members.len() as i64,
                prepared.contract,
                prepared.scheme,
                prepared.closing,
                prepared.retention,
                prepared.descriptor,
                operation,
                publisher.epoch,
                publisher.instance
            ],
        )?;
        Ok((
            publisher.job.clone(),
            object(vec![
                ("checkpoint", text(&prepared.checkpoint)),
                ("closing", text(&prepared.closing)),
                ("extent", extent.clone()),
                ("generation", text(&prepared.generation)),
                ("retention", text(&prepared.retention)),
                ("revision", int(revision)),
            ]),
        ))
    };
    // v7: the member file objects are rechecked under the shared lease.
    let lease = if supports(workspace, "concurrent-gc") {
        Some(chunks::Lease::new(
            workspace,
            &prepared.generation,
            false,
            chunks::MAX_LEASE_WAIT,
        )?)
    } else {
        None
    };
    let first = prepared.state.get() == "PREPARED";
    // `payload=len(prepared.descriptor)`: Python's str length, in code points.
    let payload = prepared.descriptor.chars().count() as i64;
    let result = (|| {
        _advance(
            publisher,
            _operate(
                workspace,
                operation,
                "publish_generation",
                &request,
                effect,
                payload,
                false,
            )?,
        )
    })();
    let result = match result {
        Err(JobError::Store(primary)) if primary.0 == "STORE_COMMIT_UNKNOWN" => {
            prepared.state.set("UNKNOWN");
            Err(JobError::Store(primary))
        }
        Err(JobError::Store(primary)) if first => {
            prepared.state.set("REFUSED");
            _release(publisher, &prepared.retention).and(Err(JobError::Store(primary)))
        }
        other => other,
    };
    if let Some(lease) = &lease {
        lease.close();
    }
    let result = result?;
    prepared.state.set("PUBLISHED");
    Ok(result)
}

/// py: `_project/project_job_publication.py:709`
/// A RECORDED complete-result reference; reading its rows needs a fresh saved-read acceptance,
/// and current file integrity is a separate check.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Publication {
    pub job: String,
    pub generation: String,
    pub binding: String,
    pub checkpoint: String,
    pub extent: i64,
    pub members: i64,
    pub contract: String,
    pub scheme: String,
    pub closing: String,
    pub retention: String,
    pub descriptor: String,
    pub operation: String,
    pub publisher_epoch: i64,
    pub publisher_instance: String,
    pub integrity: String,
}

/// py: `_project/project_job_publication.py:730`
pub const _COLUMNS: &str = "p.job, p.generation, p.binding, p.checkpoint, p.extent, p.members, p.contract, p.scheme, p.closing, p.retention, p.descriptor, p.operation, p.publisher_epoch, p.publisher_instance";

/// `Publication(*row)` of a `_COLUMNS` row.
fn publication_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Publication> {
    Ok(Publication {
        job: r.get(0)?,
        generation: r.get(1)?,
        binding: r.get(2)?,
        checkpoint: r.get(3)?,
        extent: r.get(4)?,
        members: r.get(5)?,
        contract: r.get(6)?,
        scheme: r.get(7)?,
        closing: r.get(8)?,
        retention: r.get(9)?,
        descriptor: r.get(10)?,
        operation: r.get(11)?,
        publisher_epoch: r.get(12)?,
        publisher_instance: r.get(13)?,
        integrity: "RECORDED".to_owned(),
    })
}

/// py: `_project/project_job_publication.py:737`
/// The exact generation's publication, None when it is known NOT published; IO, corruption or an
/// unknown generation raise (never absence).
pub fn publication(
    workspace: &Workspace,
    job: &str,
    generation: &str,
) -> JobResult<Option<Publication>> {
    _publishing(workspace)?;
    if !valid_identity(job, "job") || !valid_identity(generation, "gen") {
        return Err(JobError::store("GENERATION_UNKNOWN"));
    }
    read(workspace, |c| {
        if c.query_row(
            "SELECT 1 FROM generation WHERE identity = ? AND job = ?",
            [generation, job],
            |_| Ok(()),
        )
        .optional()?
        .is_none()
        {
            return Err(JobError::store("GENERATION_UNKNOWN"));
        }
        Ok(c.query_row(
            &format!("SELECT {_COLUMNS} FROM publication p WHERE p.generation = ? AND p.job = ?"),
            [generation, job],
            publication_row,
        )
        .optional()?)
    })
}

/// py: `_project/project_job_publication.py:759`
/// Every publication of one job in commit order, from one read snapshot (bounded by the
/// generation limit).
pub fn publications(workspace: &Workspace, job: &str) -> JobResult<Vec<Publication>> {
    _publishing(workspace)?;
    if !valid_identity(job, "job") {
        return Err(JobError::store("JOB_UNKNOWN"));
    }
    read(workspace, |c| {
        Ok(c.prepare(&format!(
            "SELECT {_COLUMNS} FROM publication p JOIN operation o ON o.identity = p.operation WHERE p.job = ? ORDER BY o.sequence"
        ))?
        .query_map([job], publication_row)?
        .collect::<rusqlite::Result<_>>()?)
    })
}
