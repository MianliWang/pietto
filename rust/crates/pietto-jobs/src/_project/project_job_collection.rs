//! Mirror of `pietto._project.project_job_collection` (`src/pietto/_project/project_job_collection.py`, 704 lines; Pietto 191f0eed).
//!
//! S17 explicit unpublished-generation retirement and concurrent safe collection: candidates are
//! committed chunks of RETIRED unpublished generations outside every unreleased retention, or
//! ABANDONED claimed files; tombstones are pinned under the generation's EXCLUSIVE lease before
//! the exact objects are unlinked, and only a recorded removal returns bytes to the accounting.

use std::collections::BTreeSet;
use std::os::fd::AsFd;

use indexmap::IndexMap;
use pyvalue::json::Value as Json;
use pyvalue::{PyError, PyErrorKind, PyInt, PyStr};
use rusqlite::{Connection, OptionalExtension, params};
use rustix::fs::FileType;

use crate::_project::project_job_chunks as chunks;
use crate::_project::project_job_runtime::{RuntimeOwner, fence, owning};
use crate::_project::project_job_store::{
    _FENCE_CONTROL, _advance, _fence, _identity_request, _json, _operate, _stored, OperationResult,
    Publisher, limit_of, object,
};
use crate::_project::project_job_workspace::{
    CHUNKS, JobError, JobResult, STAGING, Workspace, new_identity, read, stat_at, supports,
    valid_identity, write,
};

/// py: `_project/project_job_collection.py:53`
pub const MAX_MEMBERS: i64 = 64;

/// py: `_project/project_job_collection.py:54`
pub const MAX_BYTES: i64 = 1024 * 1024 * 1024;

/// py: `_project/project_job_collection.py:55`
pub const MAX_GENERATIONS: i64 = 16;

/// One metadata root: (reason, subject, checkpoint).
pub type Root = (String, Option<String>, Option<String>);

/// One present alias of a claimed subject: [directory, name, device, inode, ctime, size].
pub type Object = (String, String, u64, u64, i64, i64);

/// A candidate: (chunk, basis, bytes, job).
pub type Candidate = (String, &'static str, i64, String);

fn exists(c: &Connection, sql: &str, value: &str) -> rusqlite::Result<bool> {
    Ok(c.query_row(sql, [value], |_| Ok(())).optional()?.is_some())
}

fn strings(c: &Connection, sql: &str, value: &str) -> rusqlite::Result<BTreeSet<String>> {
    c.prepare(sql)?.query_map([value], |r| r.get(0))?.collect()
}

fn text(t: &str) -> Json {
    Json::Str(PyStr::from(t))
}

/// py: `_project/project_job_collection.py:58`
pub fn _collecting(workspace: &Workspace) -> JobResult<()> {
    if !supports(workspace, "concurrent-gc") {
        return Err(JobError::store("WORKSPACE_COLLECTION_FORMAT"));
    }
    Ok(())
}

/// py: `_project/project_job_collection.py:63`
/// Explicitly remove one unpublished generation's implicit latest-checkpoint root and forbid its
/// further production, references and publication.
pub fn retire_generation(
    publisher: &Publisher,
    generation: &str,
    operation: &str,
) -> JobResult<OperationResult> {
    let workspace = publisher.r#use()?;
    _collecting(workspace)?;
    if !valid_identity(generation, "gen") {
        return Err(JobError::store("GENERATION_UNKNOWN"));
    }
    let effect = |c: &Connection| {
        let revision = _fence(c, publisher, _FENCE_CONTROL)?;
        let known = c
            .query_row(
                "SELECT 1 FROM generation WHERE identity = ? AND job = ?",
                [generation, publisher.job.as_str()],
                |_| Ok(()),
            )
            .optional()?;
        if known.is_none() {
            return Err(JobError::store("GENERATION_UNKNOWN"));
        }
        if exists(
            c,
            "SELECT 1 FROM publication WHERE generation = ?",
            generation,
        )? {
            return Err(JobError::store("GENERATION_PUBLISHED"));
        }
        if exists(
            c,
            "SELECT 1 FROM generation_retirement WHERE generation = ?",
            generation,
        )? {
            return Err(JobError::store("GENERATION_RETIRED"));
        }
        if exists(
            c,
            "SELECT 1 FROM attempt a WHERE a.generation = ? AND NOT EXISTS (SELECT 1 FROM attempt_terminal t WHERE t.attempt = a.identity)",
            generation,
        )? {
            return Err(JobError::store("ATTEMPT_OPEN"));
        }
        c.execute(
            "INSERT INTO generation_retirement(generation, job, publisher_epoch, publisher_instance) VALUES (?, ?, ?, ?)",
            params![generation, publisher.job, publisher.epoch, publisher.instance],
        )?;
        Ok((
            publisher.job.clone(),
            object(vec![
                ("generation", text(generation)),
                ("revision", Json::Int(PyInt::from(revision))),
            ]),
        ))
    };
    let request = _identity_request(publisher, vec![("generation", text(generation))]);
    let result = _operate(
        workspace,
        operation,
        "retire_generation",
        &request,
        effect,
        0,
        true,
    )?;
    _advance(publisher, result)
}

/// py: `_project/project_job_collection.py:115`
/// The original owner of one unreleased retention (inspection only).
pub fn _reason(c: &Connection, retention: &str, scope: &str) -> JobResult<String> {
    if exists(
        c,
        "SELECT 1 FROM publication WHERE retention = ?",
        retention,
    )? {
        return Ok("PUBLICATION".to_owned());
    }
    if exists(
        c,
        "SELECT 1 FROM stream_window WHERE retention = ?",
        retention,
    )? {
        return Ok("WINDOW".to_owned());
    }
    if exists(c, "SELECT 1 FROM consumer WHERE retention = ?", retention)? {
        return Ok("CONSUMER".to_owned());
    }
    // `_stored(scope).get("purpose")`; every retention the store writes has a dict scope.
    let scope = _stored(scope)?;
    let Json::Object(pairs) = &scope else {
        return Err(JobError::Py(PyError {
            kind: PyErrorKind::KitUnsupported,
            message: "AttributeError: object has no attribute 'get'".to_owned(),
        }));
    };
    let purpose = pairs.iter().find_map(|(k, v)| {
        matches!(k, pyvalue::json::Key::Str(k) if k.as_str() == Some("purpose")).then_some(v)
    });
    if purpose == Some(&text("publication-preparation")) {
        return Ok("PREPARATION".to_owned());
    }
    Ok("EXPLICIT".to_owned())
}

/// py: `_project/project_job_collection.py:132`
/// Every independently applicable metadata root of one generation (reason, subject,
/// checkpoint) and the union of the members they protect.
pub fn _roots(
    c: &Connection,
    _job: &str,
    generation: &str,
) -> JobResult<(Vec<Root>, BTreeSet<String>)> {
    let mut roots: Vec<Root> = Vec::new();
    let retired = exists(
        c,
        "SELECT 1 FROM generation_retirement WHERE generation = ?",
        generation,
    )?;
    let latest: Option<String> = c
        .query_row(
            "SELECT identity FROM checkpoint WHERE generation = ? ORDER BY ordinal DESC LIMIT 1",
            [generation],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(latest) = latest
        && !retired
    {
        roots.push(("LATEST".to_owned(), None, Some(latest)));
    }
    let retentions = c
        .prepare(
            "SELECT identity, checkpoint, scope FROM retention WHERE generation = ? AND identity NOT IN (SELECT retention FROM retention_release) ORDER BY identity",
        )?
        .query_map([generation], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (retention, checkpoint, scope) in retentions {
        roots.push((
            _reason(c, &retention, &scope)?,
            Some(retention),
            Some(checkpoint),
        ));
    }
    let streams = c
        .prepare(
            "SELECT DISTINCT i.stream FROM stream_issuance i JOIN stream s ON s.identity = i.stream WHERE s.generation = ? AND (SELECT count(*) FROM sink_observation o WHERE o.stream = i.stream AND o.position >= i.start AND o.position < i.stop) < i.stop - i.start",
        )?
        .query_map([generation], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for stream in streams {
        roots.push(("UNRESOLVED_WINDOW".to_owned(), Some(stream), None));
    }
    let checkpoints: Vec<&str> = roots.iter().filter_map(|r| r.2.as_deref()).collect();
    let sql = format!(
        "SELECT m.chunk FROM checkpoint_member m WHERE m.checkpoint IN ({})",
        vec!["?"; checkpoints.len()].join(", ")
    );
    let protected = c
        .prepare(&sql)?
        .query_map(rusqlite::params_from_iter(&checkpoints), |r| r.get(0))?
        .collect::<rusqlite::Result<BTreeSet<String>>>()?;
    Ok((roots, protected))
}

/// py: `_project/project_job_collection.py:176`
/// One generation's current roots and collection facts (inspection).
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct GenerationProtection {
    pub generation: String,
    pub retired: bool,
    pub published: bool,
    pub roots: Vec<Root>,
    pub protected: BTreeSet<String>,
    pub decided: BTreeSet<String>,
    pub removed: BTreeSet<String>,
}

/// py: `_project/project_job_collection.py:188`
/// The union of roots per generation of one job in ONE read snapshot.
pub fn protection(workspace: &Workspace, job: &str) -> JobResult<Vec<GenerationProtection>> {
    _collecting(workspace)?;
    if !valid_identity(job, "job") {
        return Err(JobError::store("JOB_UNKNOWN"));
    }
    read(workspace, |c| {
        let generations = c
            .prepare("SELECT identity FROM generation WHERE job = ? ORDER BY identity")?
            .query_map([job], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut result = Vec::new();
        for generation in generations {
            let (roots, protected) = _roots(c, job, &generation)?;
            result.push(GenerationProtection {
                retired: exists(
                    c,
                    "SELECT 1 FROM generation_retirement WHERE generation = ?",
                    &generation,
                )?,
                published: exists(c, "SELECT 1 FROM publication WHERE generation = ?", &generation)?,
                roots,
                protected,
                decided: strings(c, "SELECT chunk FROM tombstone WHERE generation = ?", &generation)?,
                removed: strings(
                    c,
                    "SELECT r.chunk FROM removal r JOIN tombstone t ON t.chunk = r.chunk WHERE t.generation = ?",
                    &generation,
                )?,
                generation,
            });
        }
        Ok(result)
    })
}

/// py: `_project/project_job_collection.py:241`
/// (candidates, blocked reasons) of one generation now, in a stable order. A blocked reason is
/// `[chunk or None, reason]` or `["ROOT", reason, subject]`.
pub fn _candidates(
    c: &Connection,
    generation: &str,
    limit: i64,
) -> JobResult<(Vec<Candidate>, Vec<Json>)> {
    let head = c
        .query_row(
            "SELECT g.job, EXISTS (SELECT 1 FROM generation_retirement r WHERE r.generation = g.identity), EXISTS (SELECT 1 FROM publication p WHERE p.generation = g.identity), j.publisher_epoch FROM generation g JOIN job j ON j.identity = g.job WHERE g.identity = ?",
            [generation],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, bool>(1)?,
                    r.get::<_, bool>(2)?,
                    r.get::<_, i64>(3)?,
                ))
            },
        )
        .optional()?;
    let Some((job, retired, published, epoch)) = head else {
        return Err(JobError::store("GENERATION_UNKNOWN"));
    };
    let (roots, protected) = _roots(c, &job, generation)?;
    let mut found: Vec<Candidate> = Vec::new();
    let mut blocked: Vec<Json> = Vec::new();
    if retired && !published {
        let committed = c
            .prepare(
                "SELECT k.chunk, k.bytes FROM chunk_claim k JOIN chunk h ON h.identity = k.chunk WHERE k.generation = ? AND NOT EXISTS (SELECT 1 FROM tombstone t WHERE t.chunk = k.chunk) ORDER BY k.chunk",
            )?
            .query_map([generation], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for (chunk, size) in committed {
            if protected.contains(&chunk) {
                blocked.push(Json::Array(vec![text(&chunk), text("PROTECTED")]));
            } else {
                found.push((chunk, "RETIRED", size, job.clone()));
            }
        }
    }
    let claims = c
        .prepare(
            "SELECT k.chunk, k.bytes, EXISTS (SELECT 1 FROM attempt_terminal t WHERE t.attempt = k.attempt), k.publisher_epoch FROM chunk_claim k WHERE k.generation = ? AND NOT EXISTS (SELECT 1 FROM chunk h WHERE h.identity = k.chunk) AND NOT EXISTS (SELECT 1 FROM tombstone t WHERE t.chunk = k.chunk) ORDER BY k.chunk",
        )?
        .query_map([generation], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, bool>(2)?,
                r.get::<_, i64>(3)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (chunk, size, terminal, claimed) in claims {
        if terminal || claimed < epoch {
            found.push((chunk, "ABANDONED", size, job.clone()));
        } else {
            blocked.push(Json::Array(vec![text(&chunk), text("OWNER_LIVE")]));
        }
    }
    if !retired && found.is_empty() {
        blocked.push(Json::Array(vec![Json::Null, text("NOT_RETIRED")]));
    }
    if published {
        blocked.push(Json::Array(vec![Json::Null, text("PUBLISHED")]));
    }
    // Every caller passes a positive bound.
    found.truncate(usize::try_from(limit).unwrap_or(0));
    let subject = |v: &Option<String>| v.as_deref().map_or(Json::Null, text);
    blocked.extend(
        roots
            .iter()
            .map(|r| Json::Array(vec![text("ROOT"), text(&r.0), subject(&r.1)])),
    );
    Ok((found, blocked))
}

/// `stat.S_ISREG(state.st_mode)`.
fn regular(state: &rustix::fs::Stat) -> bool {
    FileType::from_raw_mode(state.st_mode) == FileType::RegularFile
}

/// `os.stat(name, dir_fd=<a new descriptor of directory>, follow_symlinks=False)`; `None` on
/// `FileNotFoundError`.
fn stat_in(
    workspace: &Workspace,
    directory: &str,
    name: &str,
) -> JobResult<Option<rustix::fs::Stat>> {
    let fd = workspace.directory(directory)?;
    match stat_at(fd.as_fd(), name) {
        Ok(state) => Ok(Some(state)),
        Err(rustix::io::Errno::NOENT) => Ok(None),
        Err(error) => Err(error.into()),
    }
}

/// `st_ctime_ns`.
#[allow(clippy::unnecessary_cast)] // `st_ctime_nsec` is unsigned on Linux, `i64` on macOS
fn ctime_ns(state: &rustix::fs::Stat) -> i64 {
    state.st_ctime * 1_000_000_000 + state.st_ctime_nsec as i64
}

/// py: `_project/project_job_collection.py:290`
/// Every present alias of one claimed subject; a symlink, directory or foreign object refuses.
pub fn _objects(workspace: &Workspace, chunk: &str) -> JobResult<Vec<Object>> {
    let mut found: Vec<Object> = Vec::new();
    for (directory, name) in [
        (CHUNKS, format!("{chunk}{}", chunks::SUFFIX)),
        (STAGING, format!("{chunk}{}", chunks::STAGED)),
    ] {
        let Some(state) = stat_in(workspace, directory, &name)? else {
            continue;
        };
        if !regular(&state)
            || state.st_uid != rustix::process::geteuid().as_raw()
            || state.st_mode & 0o077 != 0
        {
            return Err(JobError::store("COLLECTION_OBJECT"));
        }
        let (device, inode) = crate::_project::project_job_workspace::identity_of(&state);
        found.push((
            directory.to_owned(),
            name,
            device,
            inode,
            ctime_ns(&state),
            state.st_size,
        ));
    }
    let identities: BTreeSet<(u64, u64)> = found.iter().map(|o| (o.2, o.3)).collect();
    if identities.len() > 1 {
        return Err(JobError::store("COLLECTION_OBJECT"));
    }
    Ok(found)
}

/// py: `_project/project_job_collection.py:327`
/// Unlink exactly the pinned aliases still present; true if this call unlinked something.
pub fn _remove(workspace: &Workspace, objects: &[Object]) -> JobResult<bool> {
    #[cfg(test)]
    BEFORE_REMOVE.with_borrow(|hook| hook.as_ref().map(|hook| hook()));
    let mut present: Vec<(&str, &str, i64, i64)> = Vec::new();
    for (directory, name, device, inode, changed, size) in objects {
        let Some(state) = stat_in(workspace, directory, name)? else {
            continue;
        };
        if !regular(&state)
            || (
                crate::_project::project_job_workspace::identity_of(&state),
                state.st_size,
            ) != ((*device, *inode), *size)
        {
            return Err(JobError::store("COLLECTION_OBJECT"));
        }
        present.push((directory, name, ctime_ns(&state), *changed));
    }
    if present.len() == objects.len() && present.iter().any(|p| p.2 != p.3) {
        return Err(JobError::store("COLLECTION_OBJECT"));
    }
    for (directory, name, _now, _then) in &present {
        let fd = workspace.directory(directory)?;
        #[cfg(test)]
        if cut::at("K2_committed_before_unlink") {
            cut::hold();
        }
        chunks::_unlink(name, fd.as_fd())?;
    }
    Ok(!present.is_empty())
}

/// py: `_project/project_job_collection.py:360`
/// Directory durability of the namespace change (honest-sync premise).
pub fn _synchronize(workspace: &Workspace) -> JobResult<()> {
    for directory in [CHUNKS, STAGING] {
        let fd = workspace.directory(directory)?;
        #[cfg(test)]
        if cut::at("K3_unlinked_before_sync") {
            cut::hold();
        }
        chunks::_sync(fd.as_fd())?;
    }
    Ok(())
}

/// py: `_project/project_job_collection.py:370`
pub fn _record_removals(
    workspace: &Workspace,
    owner: &RuntimeOwner,
    removed: &[(String, String)],
) -> JobResult<()> {
    #[cfg(test)]
    if cut::at("K4_synced_before_observation") {
        cut::hold();
    }
    #[cfg(test)]
    if chunks::fault::at("record_removals") {
        return Err(JobError::store("STORE_FULL"));
    }
    let recorded = write(workspace, |c| {
        fence(c, owner)?;
        for (chunk, basis) in removed {
            if !exists(c, "SELECT 1 FROM removal WHERE chunk = ?", chunk)? {
                c.execute(
                    "INSERT INTO removal(chunk, runtime, basis) VALUES (?, ?, ?)",
                    params![chunk, owner.epoch, basis],
                )?;
            }
        }
        Ok(())
    });
    // Python's K5 child commits this write, then stops before the reply.
    #[cfg(test)]
    if recorded.is_ok() && cut::at("K5_observed_before_reply") {
        cut::hold();
    }
    recorded
}

// Test-only SIGKILL cut points of a collection (L5 ruling Q2(b)).
#[cfg(test)]
use crate::_project::project_job_workspace::cut;

#[cfg(test)]
thread_local! {
    /// Test-only seam (L5 ruling Q2(b): Python wraps `_remove`): run first in each `_remove`
    /// of this thread.
    pub(crate) static BEFORE_REMOVE: std::cell::RefCell<Option<Box<dyn Fn()>>> =
        const { std::cell::RefCell::new(None) };
}

/// py: `_project/project_job_collection.py:388`
/// What one bounded pass actually did; protected/blocked reasons explicit.
#[derive(Debug, Clone, PartialEq)]
pub struct CollectionReport {
    pub decided: Vec<(String, String, i64, i64)>,
    pub removed: Vec<(String, String)>,
    pub resumed: Vec<(String, String)>,
    pub busy: Vec<String>,
    pub blocked: Vec<(String, Vec<Json>)>,
    pub refused: Vec<(String, String)>,
    pub yielded: bool,
}

/// py: `_project/project_job_collection.py:400`
/// Unlink each pinned tombstone's objects (a changed object is refused and preserved), sync the
/// directories, then record the removals. UNLINKED only for an unlink this call performed.
pub fn _delete(
    workspace: &Workspace,
    owner: &RuntimeOwner,
    pinned: &[(String, Vec<Object>)],
    refused: &mut Vec<(String, String)>,
) -> JobResult<Vec<(String, String)>> {
    let mut performed = Vec::new();
    for (chunk, objects) in pinned {
        let unlinked = match _remove(workspace, objects) {
            Ok(unlinked) => unlinked,
            Err(error) if error.category() == Some("COLLECTION_OBJECT") => {
                refused.push((chunk.clone(), "COLLECTION_OBJECT".to_owned()));
                continue;
            }
            Err(error) => return Err(error),
        };
        let basis = if unlinked { "UNLINKED" } else { "ABSENT" };
        performed.push((chunk.clone(), basis.to_owned()));
    }
    _synchronize(workspace)?;
    if !performed.is_empty() {
        _record_removals(workspace, owner, &performed)?;
    }
    Ok(performed)
}

/// A tombstone's pinned objects as `_stored` gives them back. Python's `_remove` reads an
/// alias's (device, inode, size) and ctime only when its name is present, comparing them with
/// the stat's integers, so any other JSON value there reads as a value no stat gives.
// shortcut: a row the store did not write (not six items, a non-text directory or name) raises
// one ValueError text, not Python's unpacking error, and a JSON float equal to the stat value
// (Python's `1.0 == 1`) never matches; upgrade if damaged rows need either.
fn pinned_objects(stored: &str) -> JobResult<Vec<Object>> {
    let value = _stored(stored)?;
    let damaged = || {
        JobError::Py(PyError {
            kind: PyErrorKind::ValueError,
            message: "damaged tombstone objects".to_owned(),
        })
    };
    let Json::Array(items) = value else {
        return Err(damaged());
    };
    let int = |v: &Json| match v {
        Json::Int(i) => i.decimal_unlimited().parse::<i128>().ok(),
        _ => None,
    };
    let string = |v: &Json| match v {
        Json::Str(s) => s.as_str().map(str::to_owned),
        _ => None,
    };
    items
        .iter()
        .map(|item| match item {
            Json::Array(o) if o.len() == 6 => Some((
                string(&o[0])?,
                string(&o[1])?,
                int(&o[2])
                    .and_then(|v| u64::try_from(v).ok())
                    .unwrap_or(u64::MAX),
                int(&o[3])
                    .and_then(|v| u64::try_from(v).ok())
                    .unwrap_or(u64::MAX),
                int(&o[4])
                    .and_then(|v| i64::try_from(v).ok())
                    .unwrap_or(i64::MIN),
                int(&o[5]).and_then(|v| i64::try_from(v).ok()).unwrap_or(-1),
            )),
            _ => None,
        })
        .collect::<Option<Vec<_>>>()
        .ok_or_else(damaged)
}

fn object_value(o: &Object) -> Json {
    let int = |i: i128| {
        Json::Int(PyInt::from_decimal(i < 0, &i.unsigned_abs().to_string()).expect("digits"))
    };
    Json::Array(vec![
        text(&o.0),
        text(&o.1),
        int(i128::from(o.2)),
        int(i128::from(o.3)),
        int(i128::from(o.4)),
        int(i128::from(o.5)),
    ])
}

/// `chunks.Lease(workspace, generation, exclusive=True)`; `None` when LEASE_BUSY.
fn exclusive(workspace: &Workspace, generation: &str) -> JobResult<Option<chunks::Lease>> {
    match chunks::Lease::new(workspace, generation, true, chunks::MAX_LEASE_WAIT) {
        Ok(lease) => Ok(Some(lease)),
        Err(error) if error.category() == Some("LEASE_BUSY") => Ok(None),
        Err(error) => Err(error),
    }
}

/// py: `_project/project_job_collection.py:420`
/// One bounded pass: first resume decided-but-unremoved tombstones (their pinned objects only),
/// then decide and remove new candidates generation by generation. A busy generation is
/// skipped; nothing waits for a lease. (The `int` type checks of the bounds are the Rust types.)
pub fn collect(
    workspace: &Workspace,
    owner: &std::sync::Arc<RuntimeOwner>,
    max_members: i64,
    max_bytes: i64,
    max_generations: i64,
    yielding: Option<&dyn Fn() -> bool>,
) -> JobResult<CollectionReport> {
    _collecting(workspace)?;
    let owner = owning(owner, workspace)?;
    if !(1..=MAX_MEMBERS).contains(&max_members)
        || !(1..=MAX_BYTES).contains(&max_bytes)
        || !(1..=MAX_GENERATIONS).contains(&max_generations)
    {
        return Err(JobError::store("COLLECTION_BOUND"));
    }
    let mut report = CollectionReport {
        decided: Vec::new(),
        removed: Vec::new(),
        resumed: Vec::new(),
        busy: Vec::new(),
        blocked: Vec::new(),
        refused: Vec::new(),
        yielded: false,
    };
    let pending = read(workspace, |c| {
        Ok(c.prepare(
            "SELECT t.generation, t.chunk, t.objects FROM tombstone t WHERE NOT EXISTS (SELECT 1 FROM removal r WHERE r.chunk = t.chunk) ORDER BY t.generation, t.chunk LIMIT ?",
        )?
        .query_map([max_members], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?)
    })?;
    let mut groups: IndexMap<String, Vec<(String, Vec<Object>)>> = IndexMap::new();
    for (generation, chunk, objects) in pending {
        let objects = pinned_objects(&objects)?;
        groups.entry(generation).or_default().push((chunk, objects));
    }
    for (generation, pinned) in &groups {
        let Some(lease) = exclusive(workspace, generation)? else {
            report.busy.push(generation.clone());
            continue;
        };
        let deleted = _delete(workspace, owner, pinned, &mut report.refused);
        lease.close();
        report.resumed.extend(deleted?);
    }
    let (mut members, mut size) = (report.resumed.len() as i64, 0i64);
    // Only generations that can hold a candidate take decision slots, so a crowd of protected
    // generations never starves a collectable one.
    let (possible, claimed) = read(workspace, |c| {
        let possible = c
            .prepare(
                "SELECT DISTINCT k.generation FROM chunk_claim k WHERE NOT EXISTS (SELECT 1 FROM tombstone t WHERE t.chunk = k.chunk) AND ((EXISTS (SELECT 1 FROM chunk h WHERE h.identity = k.chunk) AND EXISTS (SELECT 1 FROM generation_retirement r WHERE r.generation = k.generation) AND NOT EXISTS (SELECT 1 FROM publication p WHERE p.generation = k.generation)) OR (NOT EXISTS (SELECT 1 FROM chunk h WHERE h.identity = k.chunk) AND (EXISTS (SELECT 1 FROM attempt_terminal a WHERE a.attempt = k.attempt) OR k.publisher_epoch < (SELECT publisher_epoch FROM job j WHERE j.identity = k.job)))) ORDER BY k.generation",
            )?
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let claimed = c
            .prepare(
                "SELECT DISTINCT k.generation FROM chunk_claim k WHERE NOT EXISTS (SELECT 1 FROM tombstone t WHERE t.chunk = k.chunk) ORDER BY k.generation LIMIT ?",
            )?
            .query_map([max_generations], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok((possible, claimed))
    })?;
    let candidates = if possible.is_empty() {
        claimed
    } else {
        possible
    };
    for generation in candidates.iter().take(max_generations as usize) {
        if members >= max_members || size >= max_bytes {
            break;
        }
        if yielding.is_some_and(|y| y()) {
            report.yielded = true;
            break;
        }
        let Some(lease) = exclusive(workspace, generation)? else {
            report.busy.push(generation.clone());
            continue;
        };
        let decision = decide(
            workspace,
            owner,
            generation,
            max_members - members,
            max_bytes,
            &mut size,
            &mut report,
        );
        lease.close();
        members += decision?;
    }
    Ok(report)
}

/// The body of `collect`'s per-generation loop under the exclusive lease: decide, pin and
/// remove; the number of members decided (0 when the generation is blocked).
fn decide(
    workspace: &Workspace,
    owner: &RuntimeOwner,
    generation: &str,
    limit: i64,
    max_bytes: i64,
    size: &mut i64,
    report: &mut CollectionReport,
) -> JobResult<i64> {
    let (found, reasons) = read(workspace, |c| _candidates(c, generation, limit))?;
    let mut picked: Vec<Candidate> = Vec::new();
    let mut objects: IndexMap<String, Vec<Object>> = IndexMap::new();
    for (chunk, basis, nbytes, job) in found {
        if *size + nbytes > max_bytes && !picked.is_empty() {
            break;
        }
        let present = match _objects(workspace, &chunk) {
            Ok(present) => present,
            Err(JobError::Store(_)) => {
                report.refused.push((chunk, "COLLECTION_OBJECT".to_owned()));
                continue;
            }
            Err(error) => return Err(error),
        };
        let in_chunks = present.iter().any(|o| o.0 == CHUNKS);
        objects.insert(chunk.clone(), present);
        if basis == "RETIRED" && !in_chunks {
            // A committed file already absent is corruption, never converted into a collection.
            report.refused.push((chunk, "CHUNK_MISSING".to_owned()));
            continue;
        }
        picked.push((chunk, basis, nbytes, job));
        *size += nbytes;
    }
    if picked.is_empty() {
        report.blocked.push((generation.to_owned(), reasons));
        return Ok(0);
    }
    let identity = new_identity("gcd");
    let kept = write(workspace, |c| {
        fence(c, owner)?;
        if c.query_row("SELECT count(*) FROM collection", [], |r| {
            r.get::<_, i64>(0)
        })? >= limit_of("collection")
        {
            return Err(JobError::store("STORE_LIMIT"));
        }
        // Recompute under the writer lock: only still-eligible members.
        let now = _candidates(c, generation, MAX_MEMBERS)?.0;
        let basis_now = |chunk: &str| now.iter().rev().find(|n| n.0 == chunk).map(|n| n.1);
        let kept: Vec<Candidate> = picked
            .iter()
            .filter(|p| basis_now(&p.0) == Some(p.1))
            .cloned()
            .collect();
        if kept.is_empty() {
            return Ok(kept);
        }
        c.execute(
            "INSERT INTO collection(identity, job, generation, runtime, members) VALUES (?, ?, ?, ?, ?)",
            params![identity, kept[0].3, generation, owner.epoch, kept.len() as i64],
        )?;
        let mut insert = c.prepare(
            "INSERT INTO tombstone(chunk, collection, generation, basis, objects, bytes) VALUES (?, ?, ?, ?, ?, ?)",
        )?;
        for (chunk, basis, n, _job) in &kept {
            let pinned = _json(&Json::Array(
                objects[chunk].iter().map(object_value).collect(),
            ))?;
            let pinned = pinned.as_str().expect("names and numbers");
            insert.execute(params![chunk, identity, generation, basis, pinned, n])?;
        }
        Ok(kept)
    })?;
    if kept.is_empty() {
        report.blocked.push((generation.to_owned(), reasons));
        return Ok(0);
    }
    report.decided.push((
        identity,
        generation.to_owned(),
        kept.len() as i64,
        kept.iter().map(|k| k.2).sum(),
    ));
    let pinned: Vec<(String, Vec<Object>)> = kept
        .iter()
        .map(|k| (k.0.clone(), objects[&k.0].clone()))
        .collect();
    let removed = _delete(workspace, owner, &pinned, &mut report.refused)?;
    report.removed.extend(removed);
    Ok(kept.len() as i64)
}

/// A collection decision's head `(job, generation, runtime, members)` and its members
/// `(chunk, basis, bytes, removal basis)`.
pub type CollectionState = (
    (String, String, i64, i64),
    Vec<(String, String, i64, Option<String>)>,
);

/// py: `_project/project_job_collection.py:602`
/// A lost reply's query: the pinned tombstones and recorded removals of one decision, or None
/// when it is known absent (never on IO failure).
pub fn collection_state(
    workspace: &Workspace,
    identity: &str,
) -> JobResult<Option<CollectionState>> {
    _collecting(workspace)?;
    if !valid_identity(identity, "gcd") {
        return Err(JobError::store("COLLECTION_UNKNOWN"));
    }
    read(workspace, |c| {
        let head = c
            .query_row(
                "SELECT job, generation, runtime, members FROM collection WHERE identity = ?",
                [identity],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()?;
        let Some(head) = head else {
            return Ok(None);
        };
        let members = c
            .prepare(
                "SELECT t.chunk, t.basis, t.bytes, r.basis FROM tombstone t LEFT JOIN removal r ON r.chunk = t.chunk WHERE t.collection = ? ORDER BY t.chunk",
            )?
            .query_map([identity], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(Some((head, members)))
    })
}

/// py: `_project/project_job_collection.py:628`
/// Per claimed chunk of one generation: (chunk, state, present).
pub fn availability(
    workspace: &Workspace,
    job: &str,
    generation: &str,
) -> JobResult<Vec<(String, &'static str, bool)>> {
    _collecting(workspace)?;
    let (retired, protected, rows) = read(workspace, |c| {
        let (_roots, protected) = _roots(c, job, generation)?;
        let retired = exists(
            c,
            "SELECT 1 FROM generation_retirement WHERE generation = ?",
            generation,
        )?;
        let rows = c
            .prepare(
                "SELECT k.chunk, EXISTS (SELECT 1 FROM chunk h WHERE h.identity = k.chunk), EXISTS (SELECT 1 FROM tombstone t WHERE t.chunk = k.chunk), EXISTS (SELECT 1 FROM removal r WHERE r.chunk = k.chunk) FROM chunk_claim k WHERE k.generation = ? AND k.job = ? ORDER BY k.chunk",
            )?
            .query_map([generation, job], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, bool>(1)?,
                    r.get::<_, bool>(2)?,
                    r.get::<_, bool>(3)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok((retired, protected, rows))
    })?;
    let mut result = Vec::new();
    for (chunk, committed, decided, gone) in rows {
        let present = match _objects(workspace, &chunk) {
            Ok(objects) => !objects.is_empty(),
            Err(JobError::Store(_)) => {
                result.push((chunk, "FOREIGN_OBJECT", true));
                continue;
            }
            Err(error) => return Err(error),
        };
        let mut state = if gone {
            if present {
                "REAPPEARED"
            } else {
                "REMOVED_OBSERVED"
            }
        } else if decided {
            "COLLECTION_DECIDED"
        } else if !committed {
            "CLAIMED"
        } else if retired {
            if protected.contains(&chunk) {
                "RETIRED_PROTECTED"
            } else {
                "RETIRED_UNPROTECTED"
            }
        } else {
            "AVAILABLE"
        };
        if ["AVAILABLE", "RETIRED_PROTECTED", "RETIRED_UNPROTECTED"].contains(&state) && !present {
            state = "MISSING";
        }
        result.push((chunk, state, present));
    }
    Ok(result)
}

/// py: `_project/project_job_collection.py:681`
/// The current accounting split (one snapshot): logically unavailable bytes still present,
/// observed removed bytes and outstanding allowances.
pub fn charged(workspace: &Workspace) -> JobResult<Vec<(&'static str, i64)>> {
    _collecting(workspace)?;
    let row = read(workspace, |c| {
        Ok(c.query_row(
            "SELECT (SELECT coalesce(sum(bytes), 0) FROM chunk_claim), (SELECT coalesce(sum(t.bytes), 0) FROM tombstone t WHERE NOT EXISTS (SELECT 1 FROM removal r WHERE r.chunk = t.chunk)), (SELECT coalesce(sum(t.bytes), 0) FROM tombstone t JOIN removal r ON r.chunk = t.chunk), (SELECT coalesce(sum(max(a.durable - (SELECT coalesce(sum(k.bytes), 0) FROM chunk_claim k WHERE k.admission = a.identity), 0)), 0) FROM admission a WHERE NOT EXISTS (SELECT 1 FROM admission_settlement s WHERE s.admission = a.identity))",
            [],
            |r| Ok([r.get::<_, i64>(0)?, r.get(1)?, r.get(2)?, r.get(3)?]),
        )?)
    })?;
    Ok(
        ["claimed", "decided_unremoved", "removed", "open_allowance"]
            .into_iter()
            .zip(row)
            .collect(),
    )
}
