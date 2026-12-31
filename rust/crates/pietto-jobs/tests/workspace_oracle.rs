//! Differential test of `project_job_workspace` against `tools/jobs/workspace_dump.py`.
//!
//! The pure dumps' records are read from `tests/fixtures` (subsets picked by
//! `tools/l3tests/jobs_subsets.py`, listed in `tools/l3tests/jobs.tsv`) or, when `PIETTO_JOBS_WORK`
//! is set, from the whole dumps there (`dump`). The cross cases run the live oracle
//! (`PIETTO_ORACLE_PYTHON`, `PIETTO_JOBS_DUMP` the script) in tests of their own, ignored, under
//! `CARGO_TARGET_TMPDIR`. The dumps whose records name the oracle's workspaces come whole, with
//! those workspaces, from `jobs-work.tar.xz` (`jobs_work`).
//! The collection, capture and runtime cross cases and the store scenario, with no live oracle
//! named, compare with that oracle's outputs recorded in `tests/fixtures/live` (`live_or_recorded`).
#![cfg(target_os = "linux")]
#![recursion_limit = "1024"] // drop-check walks the deep compiled-output type graph
#![allow(clippy::arc_with_non_send_sync)] // sinks and attempts stay on the test thread

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::PoisonError;

use pietto_jobs::_project::project_job_workspace as w;
use pyvalue::json::{Key, Value};

#[path = "../../pietto-compiled/tests/common/recorded_reliances.rs"]
mod recorded_reliances;

fn parse(text: &str) -> Value {
    pyvalue::json_read::loads(&pyvalue::PyStr::from(text), &mut Default::default()).expect("json")
}

fn get<'a>(v: &'a Value, key: &str) -> &'a Value {
    let Value::Object(items) = v else {
        panic!("not an object: {v:?}")
    };
    items
        .iter()
        .find_map(|(k, v)| matches!(k, Key::Str(k) if k.as_str() == Some(key)).then_some(v))
        .unwrap_or_else(|| panic!("no key {key}"))
}

fn s(v: &Value) -> String {
    match v {
        Value::Str(s) => s.as_str().expect("utf-8").to_owned(),
        other => panic!("not a str: {other:?}"),
    }
}

fn int(v: &Value) -> i64 {
    match v {
        Value::Int(i) => i.decimal_unlimited().parse().expect("i64"),
        other => panic!("not an int: {other:?}"),
    }
}

fn hex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
        .collect()
}

fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn str_value(text: &str) -> Value {
    Value::Str(pyvalue::PyStr::from(text))
}

fn int_value(i: i64) -> Value {
    Value::Int(pyvalue::PyInt::from(i))
}

/// The dump's `outcome` record of a Rust result.
fn outcome<T>(result: w::JobResult<T>, ok: impl FnOnce(T) -> Value) -> Value {
    let key = |k: &str| Key::Str(pyvalue::PyStr::from(k));
    match result {
        Ok(value) => Value::Object(vec![(key("ok"), ok(value))]),
        Err(w::JobError::Store(e)) => Value::Object(vec![(
            key("error"),
            str_value(&format!("JobStoreError: {}", e.0)),
        )]),
        Err(w::JobError::Os(e)) => Value::Object(vec![(
            key("error"),
            str_value(&format!(
                "OSError: errno {}",
                e.raw_os_error().unwrap_or(-1)
            )),
        )]),
        Err(other) => Value::Object(vec![(key("error"), str_value(&other.to_string()))]),
    }
}

fn strings(values: &[String]) -> Value {
    Value::Array(values.iter().map(|v| str_value(v)).collect())
}

fn sql_value(v: &rusqlite::types::Value) -> Value {
    match v {
        rusqlite::types::Value::Null => Value::Null,
        rusqlite::types::Value::Text(t) => str_value(t),
        rusqlite::types::Value::Integer(i) => int_value(*i),
        other => panic!("unexpected schema value {other:?}"),
    }
}

#[test]
fn workspace_matches_the_oracle() {
    check_workspace(None);
}

/// Workspaces each implementation creates and the other opens, healthy and damaged.
#[test]
#[ignore = "needs PIETTO_ORACLE_PYTHON and PIETTO_JOBS_DUMP, the live oracle"]
fn workspace_cross_opens_match_the_oracle() {
    check_workspace(Some(live_scratch("cross")));
}

fn check_workspace(cross_base: Option<PathBuf>) {
    let mut counts: std::collections::BTreeMap<String, (usize, usize)> = Default::default();
    let mut tally = |kind: &str, equal: bool, detail: &dyn Fn() -> String| {
        let entry = counts.entry(kind.to_owned()).or_default();
        entry.0 += 1;
        if equal {
            entry.1 += 1;
        } else if entry.0 - entry.1 <= 5 {
            eprintln!("DIFF {kind}: {}", detail());
        }
    };
    for text in [
        std::fs::read_to_string(dump("ws_pure.jsonl")).expect("dump"),
        fs_dump(),
    ] {
        for line in text.lines() {
            let record = parse(line);
            let kind = s(get(&record, "kind"));
            let expected = if kind == "paths" {
                &Value::Null
            } else {
                get(&record, "result")
            };
            let actual = match kind.as_str() {
                "read_envelope" => outcome(
                    w::read_envelope(&hex(&s(get(&record, "raw")))),
                    |(i, b, f)| Value::Array(vec![str_value(&i), int_value(b), str_value(&f)]),
                ),
                "envelope_bytes" => str_value(&to_hex(&w::envelope_bytes(
                    &s(get(&record, "identity")),
                    int(get(&record, "budget")),
                    &s(get(&record, "format")),
                ))),
                "valid_identity" => Value::Bool(w::valid_identity(
                    &s(get(&record, "value")),
                    &s(get(&record, "asked")),
                )),
                "paths" => {
                    let text = s(get(&record, "text"));
                    let (head, tail) = w::split(&text);
                    let equal = str_value(&w::normpath(&text)) == *get(&record, "normpath")
                        && strings(&[head, tail]) == *get(&record, "split")
                        && str_value(&w::quote(&text)) == *get(&record, "quote");
                    tally("paths", equal, &|| text.clone());
                    continue;
                }
                "canonical_root" => {
                    outcome(w::_canonical_root(&s(get(&record, "root"))), |(a, b, c)| {
                        strings(&[a, b, c])
                    })
                }
                "realpath" => {
                    let path = s(get(&record, "path"));
                    // A relative path resolves against the process's own directory.
                    if path.contains('\0') || !path.starts_with('/') {
                        continue;
                    }
                    outcome(Ok(w::realpath(&path)), |p| str_value(&p))
                }
                "mount" => outcome(
                    w::_mount(&s(get(&record, "path")), int(get(&record, "device")) as u64),
                    |(a, b, c, d)| strings(&[a, b, c, d]),
                ),
                "expected_schema" => {
                    let rows = w::expected_schema(&s(get(&record, "format"))).expect("schema");
                    Value::Array(
                        rows.iter()
                            .map(|r| Value::Array(r.iter().map(sql_value).collect()))
                            .collect(),
                    )
                }
                other => panic!("unknown kind {other}"),
            };
            tally(&kind, actual == *expected, &|| {
                format!("{line}\n  rust: {actual:?}")
            });
        }
    }
    if let Some(base) = cross_base {
        cross(&base, &mut tally);
    }
    for (kind, (total, equal)) in &counts {
        eprintln!("{kind}: {equal}/{total}");
    }
    assert!(
        !counts.is_empty() && counts.values().all(|(total, equal)| total == equal),
        "divergences: {counts:?}"
    );
}

fn oracle(args: &[&str]) -> Option<Value> {
    let python = std::env::var("PIETTO_ORACLE_PYTHON").ok()?;
    let script = std::env::var("PIETTO_JOBS_DUMP").ok()?;
    let output = Command::new(python)
        .arg("-I")
        .arg(script)
        .args(args)
        .env_clear()
        .env("LANG", "C.UTF-8")
        .env("PYTHONHASHSEED", "0")
        .output()
        .expect("oracle runs");
    assert!(
        output.status.success(),
        "oracle failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    Some(parse(String::from_utf8(output.stdout).unwrap().trim()))
}

fn profile() -> w::StorageProfile {
    w::StorageProfile::new(
        "3.53.2".into(),
        "test".into(),
        "ext4".into(),
        "/".into(),
        "rw".into(),
    )
}

/// The store's open, past a refused profile with the profile injected (as
/// a_file_another_descriptor_holds_is_refused): the dumps below test what sits past the profile,
/// which the_store_follows_the_linked_sqlite witnesses on every build, and a runner's SQLite is not
/// the qualified build. A profile refusal means every check before it passed. The oracle's jobs
/// hold the recorded text of their descriptions, which the store then takes back.
fn open_profiled(root: &str, identity: &str, busy: w::Number) -> w::JobResult<w::Workspace> {
    pietto_jobs::_project::forge_seam::RECORDED_JOB.get_or_init(|| recorded_job);
    match w::open_workspace(root, identity, busy) {
        Err(w::JobError::Store(e)) if e.0 == "WORKSPACE_PROFILE_SQLITE" => {
            let (root, _, _) = w::_canonical_root(root)?;
            w::_open_checked(root, identity, w::_busy(busy)?, |_| Ok(profile()))
        }
        opened => opened,
    }
}

/// The store's create, as open_profiled.
fn create_profiled(root: &str, format: &str) -> w::JobResult<w::Workspace> {
    let busy = w::Number::Float(5.0);
    match w::create_workspace(root, w::DEFAULT_BUDGET, busy, format) {
        Err(w::JobError::Store(e)) if e.0 == "WORKSPACE_PROFILE_SQLITE" => {
            let (root, parent, name) = w::_canonical_root(root)?;
            w::_create_profiled(
                root,
                parent,
                name,
                w::DEFAULT_BUDGET,
                5.0,
                format,
                profile(),
            )
        }
        created => created,
    }
}

/// The sink's create and open, as open_profiled.
fn create_sink_profiled(
    root: &str,
    namespace: &str,
    epoch: i128,
    retention_seconds: i64,
    budget_bytes: i64,
    busy: w::Number,
) -> w::JobResult<pietto_jobs::_project::project_job_sink::Sink> {
    use pietto_jobs::_project::project_job_sink as sk;
    match sk::create_sink(
        root,
        namespace,
        epoch,
        retention_seconds,
        budget_bytes,
        busy,
    ) {
        Err(w::JobError::Store(e)) if e.0 == "WORKSPACE_PROFILE_SQLITE" => {
            let (root, parent, name) = w::_canonical_root(root)?;
            let busy = w::_busy(busy)?;
            let (epoch, retention) = (i64::try_from(epoch).expect("checked"), retention_seconds);
            sk::_create_sink_profiled(
                root,
                parent,
                name,
                namespace,
                epoch,
                retention,
                budget_bytes,
                busy,
                profile(),
            )
        }
        created => created,
    }
}

fn open_sink_profiled(
    root: &str,
    identity: &str,
    busy: w::Number,
) -> w::JobResult<pietto_jobs::_project::project_job_sink::Sink> {
    use pietto_jobs::_project::project_job_sink as sk;
    match sk::open_sink(root, identity, busy) {
        Err(w::JobError::Store(e)) if e.0 == "WORKSPACE_PROFILE_SQLITE" => {
            let (root, _, _) = w::_canonical_root(root)?;
            sk::_open_sink_checked(root, identity, w::_busy(busy)?, |_| Ok(profile()))
        }
        opened => opened,
    }
}

fn rust_open(root: &str, identity: &str) -> Value {
    let opened = w::open_workspace(root, identity, w::Number::Float(5.0)).and_then(|ws| {
        let mut directories: Vec<String> = ws._directories.keys().cloned().collect();
        directories.sort();
        let record = Value::Array(vec![
            str_value(&ws.identity),
            int_value(ws.budget),
            str_value(&ws.format),
            strings(&directories),
            Value::Bool(w::metadata_bytes(&ws)? > 0),
            Value::Bool(w::supports(&ws, "result-chunks")),
        ]);
        ws.close()?;
        Ok(record)
    });
    outcome(opened, |v| v)
}

/// A dump that needs no file tree: `$PIETTO_JOBS_WORK/<name>`, else the stored subset in
/// `tests/fixtures`.
fn dump(name: &str) -> PathBuf {
    std::env::var_os("PIETTO_JOBS_WORK").map_or_else(
        || {
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures")
                .join(name)
        },
        |work| Path::new(&work).join(name),
    )
}

/// `ws_fs.jsonl`: a `$PIETTO_JOBS_WORK` dump names the tree it ran on; the stored copy (no
/// `mount` records, host facts) names its dump directory `@WORK@`, rebuilt here as
/// `tools/jobs/workspace_dump.py`'s `build_tree` builds `@WORK@/fs-tree`.
fn fs_dump() -> String {
    use std::fs::{Permissions, create_dir, set_permissions};
    use std::os::unix::fs::symlink;
    let text = std::fs::read_to_string(dump("ws_fs.jsonl")).expect("dump");
    if !text.contains("@WORK@") {
        return text;
    }
    let work = Path::new(env!("CARGO_TARGET_TMPDIR")).join("jobs-ws-fs");
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).unwrap();
    set_permissions(&work, Permissions::from_mode(0o700)).unwrap();
    let work = std::fs::canonicalize(work).unwrap();
    let base = work.join("fs-tree");
    for (dir, mode) in [
        ("", 0o700),
        ("d", 0o700),
        ("d/inner", 0o700),
        ("open", 0o777),
        ("group", 0o750),
    ] {
        create_dir(base.join(dir)).unwrap();
        set_permissions(base.join(dir), Permissions::from_mode(mode)).unwrap();
    }
    std::fs::write(base.join("f"), b"").unwrap();
    symlink("d", base.join("link")).unwrap();
    symlink(base.join("d/inner"), base.join("abslink")).unwrap();
    symlink("loop2", base.join("loop1")).unwrap();
    symlink("loop1", base.join("loop2")).unwrap();
    symlink("missing/x", base.join("dangle")).unwrap();
    symlink("../d", base.join("d/up")).unwrap();
    let work = work.to_str().expect("a UTF-8 CARGO_TARGET_TMPDIR");
    assert!(
        !work.contains(['"', '\\']),
        "{work} is not a JSON string's text"
    );
    text.replace("@WORK@", work)
}

/// `command` run to its end holding `w::HOLDERS` (this binary links the library with
/// `forge-seam`), so no job lock is claimed while the child may hold a copy of one this process
/// released. `spawn` returns before `exec` has closed the child's copies, and the last close
/// releases a lock only when the child returns to user space, so the hold lasts the whole run.
fn spawned(command: &mut Command) -> std::process::ExitStatus {
    let _spawning = w::HOLDERS.write().unwrap_or_else(PoisonError::into_inner);
    command.status().expect("the child runs")
}

/// The dump directory of the tests whose records name the oracle's workspaces: `$PIETTO_JOBS_WORK`,
/// else `tests/fixtures/jobs-work.tar.xz` (those dumps whole and every workspace they name;
/// `tools/l3tests/jobs_subsets.py`) unpacked once under `CARGO_TARGET_TMPDIR`, `@WORK@` in each
/// dump replaced by that directory. Jobs whose query states an order are not in it: 0.2.3 recorded
/// no place of None there, so the loader refuses their bundles (`pietto-compiled`,
/// `an_order_without_the_place_of_none_is_refused`). The recorded extraction schemes hold `nulls`,
/// added by hand. The bundles hold the nullability that operators have today, and every pin,
/// contract, frame and effect digest follows from them.
fn jobs_work() -> String {
    static WORK: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    if let Ok(work) = std::env::var("PIETTO_JOBS_WORK") {
        return work;
    }
    WORK.get_or_init(|| {
        let work = Path::new(env!("CARGO_TARGET_TMPDIR")).join("jobs-work");
        let _ = std::fs::remove_dir_all(&work);
        std::fs::create_dir_all(&work).unwrap();
        let archive = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/jobs-work.tar.xz");
        let status = spawned(
            Command::new("tar")
                .arg("-xpJf")
                .arg(&archive)
                .arg("-C")
                .arg(&work),
        );
        assert!(status.success(), "tar -xJf {}", archive.display());
        let work = std::fs::canonicalize(work).unwrap();
        let text = work
            .to_str()
            .expect("a UTF-8 CARGO_TARGET_TMPDIR")
            .to_owned();
        assert!(
            !text.contains(['"', '\\']),
            "{text} is not a JSON string's text"
        );
        for name in [
            "template",
            "stream",
            "attempt",
            "units",
            "session",
            "extraction",
        ] {
            let path = work.join(format!("{name}.jsonl"));
            let dump = std::fs::read_to_string(&path).expect("dump");
            std::fs::write(&path, dump.replace("@WORK@", &text)).unwrap();
        }
        text
    })
    .clone()
}

/// The live oracle (`PIETTO_ORACLE_PYTHON`) and `<name>_dump.py` beside `PIETTO_JOBS_DUMP`; without
/// it, `base` gets the files that oracle wrote, recorded from Pietto 0.2.3 in
/// `tests/fixtures/live/<name>` (`tools/jobs/record_live.py`), and its steps run nothing.
fn live_or_recorded(name: &str, base: &Path) -> Option<(String, String)> {
    let Ok(python) = std::env::var("PIETTO_ORACLE_PYTHON") else {
        let recorded = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/live")
            .join(name);
        for entry in std::fs::read_dir(&recorded).expect("recorded oracle outputs") {
            let entry = entry.unwrap();
            std::fs::copy(entry.path(), base.join(entry.file_name())).unwrap();
        }
        return None;
    };
    let script = std::env::var("PIETTO_JOBS_DUMP")
        .expect("PIETTO_JOBS_DUMP, tools/jobs/workspace_dump.py")
        .replace("workspace_dump.py", &format!("{name}_dump.py"));
    Some((python, script))
}

/// A cross case's directory under `CARGO_TARGET_TMPDIR`; the live oracle must be named.
fn live_scratch(name: &str) -> PathBuf {
    std::env::var("PIETTO_ORACLE_PYTHON").expect("PIETTO_ORACLE_PYTHON, the live oracle");
    std::env::var("PIETTO_JOBS_DUMP").expect("PIETTO_JOBS_DUMP, tools/jobs/workspace_dump.py");
    Path::new(env!("CARGO_TARGET_TMPDIR")).join(name)
}

/// Fails closed if the workspace build lost `rust/.cargo/config.toml`'s SQLite options.
#[test]
#[ignore = "needs the qualified SQLite build (PL.123 campaign)"]
fn linked_sqlite_is_qualified() {
    let (version, source, options) = w::sqlite_build().unwrap();
    let options: Vec<&str> = options.iter().map(String::as_str).collect();
    assert!(
        w::QUALIFIED_SQLITE
            .iter()
            .any(|(v, s, o)| *v == version && *s == source && *o == options.as_slice()),
        "linked SQLite {version} {source} {options:?}"
    );
}

/// The job store follows the linked SQLite: off the qualified build every workspace is refused
/// with WORKSPACE_PROFILE_SQLITE before the filesystem is looked at; on it, never.
#[test]
fn the_store_follows_the_linked_sqlite() {
    let (version, source, options) = w::sqlite_build().unwrap();
    let qualified = (w::QUALIFIED_SQLITE.iter()).any(|(v, s, o)| {
        *v == version && *s == source && o.iter().copied().eq(options.iter().map(String::as_str))
    });
    let profile = w::storage_profile(env!("CARGO_TARGET_TMPDIR"));
    let refused = matches!(&profile, Err(e) if e.category() == Some("WORKSPACE_PROFILE_SQLITE"));
    assert_eq!(
        refused, !qualified,
        "linked SQLite {version} {source} {options:?}"
    );
}

/// Pietto 42f5c674: a -wal/-shm sidecar that vanished after the listing passes; any other
/// missing child is still the stat's error, and a present sidecar is still checked.
#[test]
fn private_file_passes_only_a_vanished_sidecar() {
    use std::os::fd::AsFd;
    let base = Path::new(env!("CARGO_TARGET_TMPDIR")).join("private-file");
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir(&base).unwrap();
    let fd = std::fs::File::open(&base).unwrap();
    let private = |name: &str| w::_private_file(fd.as_fd(), name);
    for name in ["store.sqlite-wal", "store.sqlite-shm"] {
        assert!(private(name).is_ok());
    }
    assert!(matches!(private("store.sqlite"), Err(w::JobError::Os(_))));
    for name in ["store.sqlite", "store.sqlite-wal"] {
        let path = base.join(name);
        std::fs::write(&path, b"").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        assert!(private(name).is_ok());
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert!(matches!(private(name), Err(w::JobError::Store(e)) if e.0 == "WORKSPACE_OBJECT"));
    }
    std::fs::remove_dir_all(&base).unwrap();
}

/// Lead ruling R-W9-39: a store or sink file that another descriptor of this process holds is not
/// opened (another SQLite copy, such as CPython's sqlite3, may hold it); this copy's own
/// connections do not refuse each other. The storage profile is injected: the guard sits after
/// it, and a runner's SQLite is not the qualified build `storage_profile` requires.
#[test]
fn a_file_another_descriptor_holds_is_refused() {
    use pietto_jobs::_project::project_job_sink as sink;
    let base = Path::new(env!("CARGO_TARGET_TMPDIR")).join("in-process");
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir(&base).unwrap();
    std::fs::set_permissions(&base, std::fs::Permissions::from_mode(0o700)).unwrap();
    let refused = |result: Result<(), w::JobError>, word: &str| {
        assert!(matches!(result, Err(w::JobError::Store(e)) if e.0 == word));
    };

    let (root, parent, name) = w::_canonical_root(&base.join("ws").to_string_lossy()).unwrap();
    let ws = w::_create_profiled(
        root.clone(),
        parent,
        name,
        w::DEFAULT_BUDGET,
        5.0,
        w::FORMAT_V7,
        profile(),
    )
    .unwrap();
    let identity = ws.identity.clone();
    let open = || w::_open_checked(root.clone(), &identity, 5.0, |_| Ok(profile()));
    open().unwrap().close().unwrap();
    ws.close().unwrap();
    let other = std::fs::File::open(Path::new(&root).join(w::DATABASE)).unwrap();
    refused(open().map(drop), "WORKSPACE_IN_PROCESS");
    drop(other);
    open().unwrap().close().unwrap();

    let (root, parent, name) = w::_canonical_root(&base.join("sink").to_string_lossy()).unwrap();
    let created = sink::_create_sink_profiled(
        root.clone(),
        parent,
        name,
        "ns",
        1,
        3600,
        w::DEFAULT_BUDGET,
        5.0,
        profile(),
    )
    .unwrap();
    let identity = created.identity.clone();
    created.close().unwrap();
    let open = || sink::_open_sink_checked(root.clone(), &identity, 5.0, |_| Ok(profile()));
    let other = std::fs::File::open(Path::new(&root).join(sink::DATABASE)).unwrap();
    refused(open().map(drop), "SINK_IN_PROCESS");
    drop(other);
    open().unwrap().close().unwrap();
    std::fs::remove_dir_all(&base).unwrap();
}

type Tally<'a> = dyn FnMut(&str, bool, &dyn Fn() -> String) + 'a;

fn cross(base: &Path, tally: &mut Tally<'_>) {
    let _ = std::fs::remove_dir_all(base);
    std::fs::create_dir(base).unwrap();
    std::fs::set_permissions(base, std::fs::Permissions::from_mode(0o700)).unwrap();
    // Both runtimes qualify: version and source id are equal, so the profile is byte-equal.
    let at = base.to_string_lossy();
    let theirs = oracle(&["profile", &at]).unwrap();
    let ours = outcome(w::storage_profile(&at), |p| {
        strings(&[
            p.sqlite_version,
            p.sqlite_source_id,
            p.filesystem,
            p.mount_point,
            p.super_options,
            p.device_sync,
        ])
    });
    tally(
        "cross storage_profile",
        theirs == ours && get(&ours, "ok") != &Value::Null,
        &|| format!("oracle {theirs:?} rust {ours:?}"),
    );
    // The oracle is older than v8.
    let known = w::VERSIONS
        .iter()
        .filter(|(format, _)| *format != w::FORMAT_V8);
    for (index, (format, _)) in known.enumerate() {
        // Rust creates, the oracle opens.
        let root = base
            .join(format!("rs-{index}"))
            .to_string_lossy()
            .into_owned();
        let ws =
            w::create_workspace(&root, w::DEFAULT_BUDGET, w::Number::Float(5.0), format).unwrap();
        let identity = ws.identity.clone();
        w::admit(&ws, 1000, false).unwrap();
        w::write(&ws, |c| Ok(w::scalar(c, "SELECT count(*) FROM job")?)).unwrap();
        w::read(&ws, |c| Ok(w::scalar(c, "SELECT count(*) FROM workspace")?)).unwrap();
        ws.close().unwrap();
        let theirs = oracle(&["open", &root, &identity]).unwrap();
        let ours = rust_open(&root, &identity);
        tally(
            "cross rust-created",
            theirs == ours && get(&theirs, "ok") != &Value::Null,
            &|| format!("{format}: oracle {theirs:?} rust {ours:?}"),
        );
        // The oracle creates, Rust opens.
        let root = base
            .join(format!("py-{index}"))
            .to_string_lossy()
            .into_owned();
        let created = oracle(&["create", &root, format, &w::DEFAULT_BUDGET.to_string()]).unwrap();
        let identity = s(get(&created, "ok"));
        let theirs = oracle(&["open", &root, &identity]).unwrap();
        let ours = rust_open(&root, &identity);
        tally("cross oracle-created", theirs == ours, &|| {
            format!("{format}: oracle {theirs:?} rust {ours:?}")
        });
    }
    type Damage = fn(&Path);
    let damages: [(&str, Damage); 12] = [
        ("no envelope", |r| {
            std::fs::remove_file(r.join("workspace.json")).unwrap()
        }),
        ("creating marker", |r| {
            std::fs::write(r.join("CREATING"), b"x").unwrap()
        }),
        ("extra file", |r| {
            std::fs::write(r.join("extra"), b"x").unwrap()
        }),
        ("envelope 0644", |r| {
            std::fs::set_permissions(
                r.join("workspace.json"),
                std::fs::Permissions::from_mode(0o644),
            )
            .unwrap()
        }),
        ("root 0755", |r| {
            std::fs::set_permissions(r, std::fs::Permissions::from_mode(0o755)).unwrap()
        }),
        ("no chunks", |r| {
            std::fs::remove_dir(r.join("chunks")).unwrap()
        }),
        ("envelope hard link", |r| {
            std::fs::hard_link(r.join("workspace.json"), r.join("locks/alias")).unwrap()
        }),
        ("database symlink", |r| {
            std::fs::rename(r.join("store.sqlite"), r.join("locks/db")).unwrap();
            std::os::unix::fs::symlink("locks/db", r.join("store.sqlite")).unwrap();
        }),
        ("user_version", |r| {
            let c = rusqlite::Connection::open(r.join("store.sqlite")).unwrap();
            c.pragma_update(None, "user_version", 99).unwrap();
        }),
        ("extra table", |r| {
            let c = rusqlite::Connection::open(r.join("store.sqlite")).unwrap();
            c.execute_batch("CREATE TABLE extra(x)").unwrap();
        }),
        ("workspace row", |r| {
            let c = rusqlite::Connection::open(r.join("store.sqlite")).unwrap();
            c.execute_batch("UPDATE workspace SET format = 'x'")
                .unwrap();
        }),
        ("envelope budget", |r| {
            let text = std::fs::read_to_string(r.join("workspace.json")).unwrap();
            let text = text.replace("268435456", "268435457");
            std::fs::write(r.join("workspace.json"), text).unwrap();
        }),
    ];
    for (index, (label, damage)) in damages.iter().enumerate() {
        let root = base
            .join(format!("damage-{index}"))
            .to_string_lossy()
            .into_owned();
        let created = oracle(&[
            "create",
            &root,
            w::FORMAT_V7,
            &w::DEFAULT_BUDGET.to_string(),
        ])
        .unwrap();
        let identity = s(get(&created, "ok"));
        damage(Path::new(&root));
        let theirs = oracle(&["open", &root, &identity]).unwrap();
        let ours = rust_open(&root, &identity);
        tally("cross damaged", theirs == ours, &|| {
            format!("{label}: oracle {theirs:?} rust {ours:?}")
        });
        let other = format!("ws-{}", "0".repeat(32));
        let theirs = oracle(&["open", &root, &other]).unwrap();
        let ours = rust_open(&root, &other);
        tally("cross damaged, other identity", theirs == ours, &|| {
            format!("{label}: oracle {theirs:?} rust {ours:?}")
        });
    }
}

use pietto_jobs::_project::project_job_chunks as c;

fn list_value(entries: &[(String, String)]) -> Value {
    Value::Array(
        entries
            .iter()
            .map(|(a, b)| strings(&[a.clone(), b.clone()]))
            .collect(),
    )
}

/// `tools/jobs/chunks_dump.py pure` (`chunks_pure.jsonl`, see `dump`).
#[test]
fn chunks_match_the_oracle() {
    check_chunks(
        &std::fs::read_to_string(dump("chunks_pure.jsonl")).expect("dump"),
        None,
    );
}

/// The dump's one record over the subset's size cap, byte for byte: a 2 MiB `chunk` field.
#[test]
fn an_oversized_descriptor_is_the_oracles_chunk_limit() {
    let fields = [
        "attempt",
        "batches",
        "binding",
        "chunk",
        "contract",
        "coordinates",
    ]
    .iter()
    .chain(&[
        "generation",
        "job",
        "kind",
        "rows",
        "start",
        "stop",
        "terminal",
        "workspace",
    ])
    .map(|k| {
        let v = if *k == "chunk" {
            format!(r#""{}""#, "x".repeat(2 << 20))
        } else {
            "0".into()
        };
        format!(r#""{k}": {v}"#)
    })
    .collect::<Vec<_>>();
    let line = format!(
        r#"{{"kind": "encode", "descriptor": {{{}}}, "frame": "", "result": {{"error": "JobStoreError: CHUNK_LIMIT"}}}}"#,
        fields.join(", ")
    );
    check_chunks(&line, None);
}

/// A cross read/write of chunk files and a lease conflict between the two implementations.
#[test]
#[ignore = "needs PIETTO_ORACLE_PYTHON and PIETTO_JOBS_DUMP, the live oracle"]
fn chunks_cross_the_oracle() {
    check_chunks("", Some(live_scratch("cross-chunks")));
}

fn check_chunks(text: &str, cross_base: Option<PathBuf>) {
    let mut counts: std::collections::BTreeMap<&str, (usize, usize)> = Default::default();
    for line in text.lines() {
        let record = parse(line);
        let kind = s(get(&record, "kind"));
        let actual = match kind.as_str() {
            "encode" => outcome(
                c::encode_chunk(get(&record, "descriptor"), &hex(&s(get(&record, "frame")))),
                |(t, d)| strings(&[t, to_hex(&d)]),
            ),
            "decode" => outcome(
                c::decode_chunk(&hex(&s(get(&record, "data")))),
                |(t, _, f)| strings(&[t, to_hex(&f)]),
            ),
            other => panic!("unknown kind {other}"),
        };
        let entry = counts
            .entry(if kind == "encode" { "encode" } else { "decode" })
            .or_default();
        entry.0 += 1;
        if actual == *get(&record, "result") {
            entry.1 += 1;
        } else if entry.0 - entry.1 <= 5 {
            eprintln!(
                "DIFF {kind}: {}\n  rust: {actual:?}",
                &line[..line.len().min(600)]
            );
        }
    }
    if let Some(base) = cross_base {
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir(&base).unwrap();
        std::fs::set_permissions(&base, std::fs::Permissions::from_mode(0o700)).unwrap();
        let root = base.join("ws").to_string_lossy().into_owned();
        let (r, parent, name) = w::_canonical_root(&root).unwrap();
        let ws = w::_create_profiled(
            r,
            parent,
            name,
            w::DEFAULT_BUDGET,
            5.0,
            w::FORMAT_V7,
            profile(),
        )
        .unwrap();
        let descriptor = parse(
            r#"{"attempt":"a","batches":1,"binding":"b","chunk":"c","contract":"k","coordinates":[],"generation":"g","job":"j","kind":"ORDINARY","rows":2,"start":0,"stop":2,"terminal":false,"workspace":"w"}"#,
        );
        let (_, data) = c::encode_chunk(&descriptor, b"frame bytes").unwrap();
        let chunk = format!("chk-{}", "1".repeat(32));
        let facts = c::write_chunk(&ws, &chunk, &data).unwrap();
        let collision = c::write_chunk(&ws, &chunk, &data)
            .unwrap_err()
            .category()
            .map(str::to_owned);
        let lease = c::Lease::new(&ws, &format!("gen-{}1", "0".repeat(31)), true, 0.0).unwrap();
        let theirs_chunk = format!("chk-{}", "2".repeat(32));
        let script = std::env::var("PIETTO_JOBS_DUMP")
            .unwrap()
            .replace("workspace_dump.py", "chunks_dump.py");
        let output = Command::new(std::env::var("PIETTO_ORACLE_PYTHON").unwrap())
            .args([
                "-I",
                &script,
                "io",
                &root,
                &ws.identity,
                &facts.name,
                &facts.size.to_string(),
                &facts.digest,
                &theirs_chunk,
            ])
            .env_clear()
            .env("LANG", "C.UTF-8")
            .output()
            .unwrap();
        let theirs = get(
            &parse(String::from_utf8(output.stdout).unwrap().trim()),
            "ok",
        )
        .clone();
        lease.close();
        let chunks = ws.directory(w::CHUNKS).unwrap();
        let ours_text = c::decode_chunk(
            &c::read_chunk_file(
                std::os::fd::AsFd::as_fd(&chunks),
                &facts.name,
                facts.size,
                &facts.digest,
            )
            .unwrap(),
        )
        .unwrap()
        .0;
        let their_facts = get(&theirs, "facts");
        let Value::Array(f) = their_facts else {
            panic!()
        };
        let their_facts = c::FileFacts {
            name: s(&f[0]),
            size: int(&f[1]),
            digest: s(&f[2]),
            device: int(&f[3]) as u64,
            inode: int(&f[4]) as u64,
            changed: int(&f[5]),
        };
        let identity_ok = c::file_identity(std::os::fd::AsFd::as_fd(&chunks), &their_facts).is_ok();
        let read_theirs = c::read_chunk_file(
            std::os::fd::AsFd::as_fd(&chunks),
            &their_facts.name,
            their_facts.size,
            &their_facts.digest,
        )
        .unwrap();
        let checks = [
            (
                "oracle reads the rust chunk",
                s(get(&theirs, "text")) == ours_text,
            ),
            (
                "oracle lists like rust",
                *get(&theirs, "listed")
                    == Value::Array(vec![
                        list_value(&c::list_names(&ws, w::CHUNKS).unwrap()[..1]),
                        list_value(&[]),
                    ]),
            ),
            (
                "oracle lease busy",
                *get(&theirs, "lease") == parse(r#"{"error":"JobStoreError: LEASE_BUSY"}"#),
            ),
            (
                "rust collision",
                collision.as_deref() == Some("CHUNK_COLLISION"),
            ),
            ("rust file_identity of oracle facts", identity_ok),
            ("rust reads the oracle chunk", read_theirs == data),
            (
                "rust lists both",
                c::list_names(&ws, w::CHUNKS).unwrap().len() == 2,
            ),
        ];
        for (label, ok) in checks {
            let entry = counts.entry(label).or_default();
            entry.0 += 1;
            entry.1 += usize::from(ok);
        }
        ws.close().unwrap();
    }
    for (kind, (total, equal)) in &counts {
        eprintln!("{kind}: {equal}/{total}");
    }
    assert!(
        !counts.is_empty() && counts.values().all(|(total, equal)| total == equal),
        "divergences: {counts:?}"
    );
}

/// `tools/jobs/chunks_dump.py coordinates` (`$PIETTO_JOBS_WORK/coordinates.jsonl`): every wire
/// reads (and writes back) as in the oracle.
#[test]
fn coordinates_match_the_oracle() {
    let text = std::fs::read_to_string(dump("coordinates.jsonl")).expect("dump");
    let (mut total, mut equal) = (0, 0);
    for line in text.lines() {
        let record = parse(line);
        let actual = outcome(c::read_coordinate(get(&record, "wire")), |v| {
            c::coordinate_wire(&v)
        });
        total += 1;
        let expected = get(&record, "result");
        let same = match (&actual, expected) {
            // `Value` equality is Python's for the round-tripped wire (NaN-free text).
            _ if actual == *expected => true,
            _ => format!("{actual:?}").replace("KitUnsupported: ", "") == format!("{expected:?}"),
        };
        if same {
            equal += 1;
        } else if total - equal <= 8 {
            eprintln!("DIFF {line}\n  rust: {actual:?}");
        }
    }
    eprintln!("coordinates: {equal}/{total}");
    assert_eq!(equal, total);
}

use pietto_jobs::_project::project_job_sink as sink;

fn reply_value(r: &sink::SinkReply) -> Value {
    let opt_s = |v: &Option<String>| v.as_deref().map_or(Value::Null, str_value);
    let opt_i = |v: &Option<i64>| v.map_or(Value::Null, int_value);
    Value::Array(vec![
        str_value(&r.kind),
        str_value(&r.status),
        str_value(&r.sink),
        str_value(&r.namespace),
        int_value(r.epoch),
        str_value(&r.retention),
        str_value(&r.workspace),
        str_value(&r.generation),
        int_value(r.position),
        opt_s(&r.digest),
        opt_s(&r.commit),
        opt_i(&r.sequence),
        opt_i(&r.committed_at),
    ])
}

/// `tools/jobs/sink_dump.py pure` (`$PIETTO_JOBS_WORK/sink_pure.jsonl`) and, with the oracle, a
/// sink created by Rust that both implementations submit to and query in turn.
#[test]
fn sink_matches_the_oracle() {
    check_sink(None);
}

/// A sink each implementation writes and the other reads, with the live oracle.
#[test]
#[ignore = "needs PIETTO_ORACLE_PYTHON and PIETTO_JOBS_DUMP, the live oracle"]
fn sink_cross_the_oracle() {
    check_sink(Some(live_scratch("cross-sink")));
}

fn check_sink(cross_base: Option<PathBuf>) {
    let mut counts: std::collections::BTreeMap<String, (usize, usize)> = Default::default();
    let mut tally = |kind: &str, ok: bool, detail: &dyn Fn() -> String| {
        let entry = counts.entry(kind.to_owned()).or_default();
        entry.0 += 1;
        entry.1 += usize::from(ok);
        if !ok && entry.0 - entry.1 <= 5 {
            eprintln!("DIFF {kind}: {}", detail());
        }
    };
    let text = std::fs::read_to_string(dump("sink_pure.jsonl")).expect("dump");
    for line in text.lines() {
        let record = parse(line);
        let kind = s(get(&record, "kind"));
        let expected = get(&record, "result");
        let actual = match kind.as_str() {
            "check_effect" => outcome(
                sink::check_effect(&s(get(&record, "layout")), &s(get(&record, "payload"))),
                |()| Value::Null,
            ),
            "digest" => str_value(&sink::effect_digest(
                &s(get(&record, "layout")),
                &s(get(&record, "payload")),
            )),
            "sink_envelope" => outcome(
                sink::read_envelope(&hex(&s(get(&record, "raw")))),
                |(a, b, c, d, e, f)| {
                    Value::Array(vec![
                        str_value(&a),
                        int_value(b),
                        str_value(&c),
                        int_value(d),
                        str_value(&e),
                        int_value(f),
                    ])
                },
            ),
            "namespace" => Value::Bool(sink::namespace_fullmatch(&s(get(&record, "value")))),
            other => panic!("unknown kind {other}"),
        };
        let same = actual == *expected
            || format!("{actual:?}").replace("KitUnsupported: ", "") == format!("{expected:?}");
        tally(&kind, same, &|| {
            format!("{}\n  rust: {actual:?}", &line[..line.len().min(500)])
        });
    }
    if let Some(base) = cross_base {
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir(&base).unwrap();
        std::fs::set_permissions(&base, std::fs::Permissions::from_mode(0o700)).unwrap();
        let root = base.join("sink").to_string_lossy().into_owned();
        let created = sink::create_sink(
            &root,
            "ns",
            1,
            3600,
            w::DEFAULT_BUDGET,
            w::Number::Float(5.0),
        )
        .unwrap();
        let identity = created.identity.clone();
        created.close().unwrap();
        let script = std::env::var("PIETTO_JOBS_DUMP")
            .unwrap()
            .replace("workspace_dump.py", "sink_dump.py");
        let run = |step: &str| {
            let output = Command::new(std::env::var("PIETTO_ORACLE_PYTHON").unwrap())
                .args(["-I", &script, "io", &root, &identity, step])
                .env_clear()
                .env("LANG", "C.UTF-8")
                .output()
                .unwrap();
            get(
                &parse(String::from_utf8(output.stdout).unwrap().trim()),
                "ok",
            )
            .clone()
        };
        let first = run("first");
        let Value::Array(replies) = get(&first, "replies") else {
            panic!("{first:?}")
        };
        let statuses: Vec<Value> = replies
            .iter()
            .map(|r| match r {
                Value::Array(r) => r[1].clone(),
                _ => Value::Null,
            })
            .collect();
        tally(
            "oracle statuses",
            statuses
                == [
                    "COMMITTED",
                    "DUPLICATE",
                    "CONFLICT",
                    "PRESENT_MATCHING",
                    "ACTIVE_NOT_FOUND",
                ]
                .map(str_value),
            &|| format!("{statuses:?}"),
        );
        let opened = sink::open_sink(&root, &identity, w::Number::Float(5.0)).unwrap();
        let described = opened.describe().unwrap();
        tally(
            "describe",
            *get(&first, "describe")
                == Value::Array(vec![
                    str_value(&described.identity),
                    str_value(&described.namespace),
                    int_value(described.epoch),
                    str_value(&described.retention),
                    int_value(described.retained_until),
                ]),
            &|| format!("{described:?}"),
        );
        let pair = |key: &str| {
            let Value::Array(p) = get(&first, key) else {
                panic!()
            };
            (s(&p[0]), s(&p[1]))
        };
        let effect = |position: i64, (layout, payload): (String, String)| sink::SinkEffect {
            sink: opened.identity.clone(),
            namespace: opened.namespace.clone(),
            epoch: opened.epoch,
            retention: opened.retention.clone(),
            workspace: format!("ws-{}1", "0".repeat(31)),
            generation: format!("gen-{}1", "0".repeat(31)),
            position,
            layout,
            payload,
        };
        let a = effect(0, pair("a"));
        let b = effect(1, pair("b"));
        let mut committed = replies[0].clone();
        if let Value::Array(items) = &mut committed {
            items[0] = str_value("query");
            items[1] = str_value("PRESENT_MATCHING");
        }
        let query_a = reply_value(&opened.query(&a).unwrap());
        tally(
            "rust query of the oracle's effect",
            query_a == committed,
            &|| format!("{query_a:?} vs {committed:?}"),
        );
        let again = opened.submit(&a).unwrap();
        tally("rust duplicate", reply_value(&again) == replies[1], &|| {
            format!("{again:?}")
        });
        let ours = opened.submit(&b).unwrap();
        tally(
            "rust commit",
            ours.status == "COMMITTED" && ours.sequence == Some(2),
            &|| format!("{ours:?}"),
        );
        opened.close().unwrap();
        let second = run("second");
        let Value::Array(seen) = get(&second, "replies") else {
            panic!("{second:?}")
        };
        let mut expected_b = reply_value(&ours);
        if let Value::Array(items) = &mut expected_b {
            items[0] = str_value("query");
            items[1] = str_value("PRESENT_MATCHING");
        }
        tally(
            "oracle query of the rust effect",
            seen[0] == expected_b,
            &|| format!("{:?} vs {expected_b:?}", seen[0]),
        );
    }
    for (kind, (total, equal)) in &counts {
        eprintln!("{kind}: {equal}/{total}");
    }
    assert!(
        !counts.is_empty() && counts.values().all(|(total, equal)| total == equal),
        "divergences: {counts:?}"
    );
}

// ---- project_job_store (`tools/jobs/store_dump.py`) ----

use pietto_jobs::_project::project_job_store as st;
use pietto_project_base::_project::project_compiled_schema as schema;
use std::sync::Arc;

const ZERO: &str = "00000000000000000000000000000000";

/// `outcome` with the KeyError/AttributeError convention (progress/jobs.md item 5) undone.
fn store_outcome<T>(result: w::JobResult<T>, ok: impl FnOnce(T) -> Value) -> Value {
    match outcome(result, ok) {
        Value::Object(mut items) => {
            if let Value::Str(text) = &mut items[0].1
                && let Some(rest) = text
                    .as_str()
                    .and_then(|t| t.strip_prefix("KitUnsupported: "))
            {
                *text = pyvalue::PyStr::from(rest);
            }
            Value::Object(items)
        }
        other => other,
    }
}

fn pairs_value(pairs: &st::Pairs) -> Value {
    Value::Array(
        pairs
            .iter()
            .map(|(k, v)| Value::Array(vec![Value::Str(k.clone()), v.clone()]))
            .collect(),
    )
}

fn opv(r: &st::OperationResult) -> Value {
    Value::Array(vec![
        str_value(&r.operation),
        str_value(&r.kind),
        str_value(&r.job),
        int_value(r.sequence),
        pairs_value(&r.result),
        str_value(&r.observation),
    ])
}

fn pv(p: &st::Publisher) -> Value {
    Value::Array(vec![
        str_value(&p.__repr__()),
        str_value(&p.job),
        int_value(p.epoch),
        str_value(&p.instance),
        int_value(p.revision.load(std::sync::atomic::Ordering::Relaxed)),
    ])
}

fn opt_str(value: &Option<String>) -> Value {
    value.as_deref().map_or(Value::Null, str_value)
}

fn rv(r: &st::JobRecord) -> Value {
    Value::Array(vec![
        str_value(&r.identity),
        str_value(&r.state),
        int_value(r.publisher_epoch),
        opt_str(&r.publisher_instance),
        int_value(r.revision),
        str_value(&r.pin),
        str_value(&r.producer),
        schema::_wire(&schema::Value::Tuple(r.compatibility.clone())).unwrap(),
        int_value(r.bundle_bytes),
        Value::Array(r.bindings.clone()),
        Value::Array(
            r.generations
                .iter()
                .map(|g| {
                    Value::Array(vec![
                        str_value(&g.identity),
                        str_value(&g.binding),
                        str_value(&g.route),
                        str_value(&g.isolation),
                    ])
                })
                .collect(),
        ),
        Value::Array(
            r.attempts
                .iter()
                .map(|a| {
                    Value::Array(vec![
                        str_value(&a.identity),
                        str_value(&a.generation),
                        int_value(a.ordinal),
                        int_value(a.publisher_epoch),
                        str_value(&a.publisher_instance),
                        opt_str(&a.terminal),
                        a.terminal_epoch.map_or(Value::Null, int_value),
                        a.outcome.as_ref().map_or(Value::Null, pairs_value),
                    ])
                })
                .collect(),
        ),
        Value::Array(r.operations.iter().map(opv).collect()),
    ])
}

/// `json.dumps(value)` (the default options): one comparable text, NaN included.
fn dumped(value: &Value) -> String {
    pyvalue::json::dumps(value, &Default::default())
        .map(|s| format!("{s:?}"))
        .unwrap_or_else(|e| format!("{e}"))
}

/// The oracle's `value` of step `name`: 0.2.3 gave `batch_rows` the label of `seconds`.
fn told(name: &str, value: &Value) -> Value {
    let bound = r#"{"error": "JobStoreError: ACCEPTANCE_BOUND"}"#;
    if name.contains(" rows") && *value == parse(bound) {
        return parse(&bound.replace("ACCEPTANCE_BOUND", "ACCEPTANCE_BATCH_ROWS"));
    }
    value.clone()
}

/// Replace each identity (`op-`, `job-`, ... and 32 hex digits) by its order of appearance.
fn normalize(value: &Value, seen: &mut Vec<String>) -> Value {
    match value {
        Value::Str(s) => {
            let s = s.as_str().expect("utf-8");
            let bytes = s.as_bytes();
            let (mut out, mut i) = (String::new(), 0);
            'scan: while i < s.len() {
                for kind in [
                    "op", "job", "pub", "bind", "gen", "att", "ws", "gcd", "run", "ret", "adm",
                    "rps", "dlv", "stm", "sts", "sti", "snk", "skc", "chk", "ckp",
                ] {
                    let end = i + kind.len() + 33;
                    if end <= s.len()
                        && s[i..].starts_with(kind)
                        && bytes[i + kind.len()] == b'-'
                        && bytes[i + kind.len() + 1..end]
                            .iter()
                            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(b))
                        && (i == 0 || !bytes[i - 1].is_ascii_alphanumeric())
                    {
                        let id = &s[i..end];
                        let index = seen.iter().position(|x| x == id).unwrap_or_else(|| {
                            seen.push(id.to_owned());
                            seen.len() - 1
                        });
                        out.push_str(&format!("<{kind}#{index}>"));
                        i = end;
                        continue 'scan;
                    }
                }
                let ch = s[i..].chars().next().unwrap();
                out.push(ch);
                i += ch.len_utf8();
            }
            str_value(&out)
        }
        Value::Array(items) => Value::Array(items.iter().map(|v| normalize(v, seen)).collect()),
        Value::Object(pairs) => Value::Object(
            pairs
                .iter()
                .map(|(k, v)| (k.clone(), normalize(v, seen)))
                .collect(),
        ),
        other => other.clone(),
    }
}

fn insert_job(
    ws: &w::Workspace,
    op: &str,
    bundle: &[u8],
    compatibility: Value,
) -> w::JobResult<st::OperationResult> {
    let request = st::object(vec![
        ("bytes", int_value(bundle.len() as i64)),
        ("compatibility", compatibility.clone()),
        ("pin", str_value("pin-1")),
        ("producer", str_value("producer-1")),
    ]);
    let effect = |c: &rusqlite::Connection| {
        st::_limit(c, "job")?;
        let job = w::new_identity("job");
        let text = st::_json(&compatibility)?.as_str().unwrap().to_owned();
        c.execute(
            "INSERT INTO job(identity, bundle, pin, producer, compatibility, state, publisher_epoch, publisher_instance, revision) VALUES (?, ?, ?, ?, ?, 'ACTIVE', 0, NULL, 1)",
            rusqlite::params![job, bundle, "pin-1", "producer-1", text],
        )?;
        Ok((
            job.clone(),
            st::object(vec![("job", str_value(&job)), ("revision", int_value(1))]),
        ))
    };
    st::_operate(
        ws,
        op,
        "register_job",
        &request,
        effect,
        bundle.len() as i64,
        false,
    )
}

fn bind(p: &st::Publisher, op: &str) -> w::JobResult<st::OperationResult> {
    let request = st::_identity_request(
        p,
        vec![
            ("job", str_value(&p.job)),
            ("pin", str_value("pin-1")),
            ("slots", str_value("[]")),
            ("vector", str_value("[]")),
        ],
    );
    let effect = |c: &rusqlite::Connection| {
        let revision = st::_fence(c, p, st::_FENCE)?;
        st::_limit(c, "binding")?;
        let identity = w::new_identity("bind");
        c.execute(
            "INSERT INTO binding(identity, job, slots, vector) VALUES (?, ?, ?, ?)",
            rusqlite::params![identity, p.job, "[]", "[]"],
        )?;
        Ok((
            p.job.clone(),
            st::object(vec![
                ("binding", str_value(&identity)),
                ("revision", int_value(revision)),
            ]),
        ))
    };
    let result = st::_operate(
        p.r#use()?,
        op,
        "register_binding",
        &request,
        effect,
        4,
        false,
    )?;
    st::_advance(p, result)
}

fn generate(p: &st::Publisher, op: &str, binding: &str) -> w::JobResult<st::OperationResult> {
    let request = st::_identity_request(
        p,
        vec![
            ("binding", str_value(binding)),
            ("route", str_value("postgres_rows")),
            ("isolation", str_value("stable")),
            ("description", str_value("[]")),
        ],
    );
    let effect = |c: &rusqlite::Connection| {
        let revision = st::_fence(c, p, st::_FENCE)?;
        st::_limit(c, "generation")?;
        let identity = w::new_identity("gen");
        c.execute(
            "INSERT INTO generation(identity, job, binding, route, isolation, description) VALUES (?, ?, ?, ?, ?, ?)",
            rusqlite::params![identity, p.job, binding, "postgres_rows", "stable", "[]"],
        )?;
        Ok((
            p.job.clone(),
            st::object(vec![
                ("generation", str_value(&identity)),
                ("revision", int_value(revision)),
            ]),
        ))
    };
    let result = st::_operate(
        p.r#use()?,
        op,
        "register_generation",
        &request,
        effect,
        2,
        false,
    )?;
    st::_advance(p, result)
}

fn attempt(p: &st::Publisher, op: &str, generation: &str) -> w::JobResult<st::OperationResult> {
    let ws = p.r#use()?;
    let request = st::_identity_request(
        p,
        vec![
            ("generation", str_value(generation)),
            ("binding_reference", str_value("ref-1")),
        ],
    );
    let effect = |c: &rusqlite::Connection| {
        let revision = st::_fence(c, p, st::_FENCE)?;
        st::_unpublished(c, ws, generation)?;
        st::_limit(c, "attempt")?;
        let ordinal: i64 = c.query_row(
            "SELECT coalesce(max(ordinal), 0) FROM attempt WHERE generation = ?",
            [generation],
            |r| r.get::<_, i64>(0),
        )? + 1;
        let identity = w::new_identity("att");
        c.execute(
            "INSERT INTO attempt(identity, generation, job, ordinal, publisher_epoch, publisher_instance, binding_reference) VALUES (?, ?, ?, ?, ?, ?, ?)",
            rusqlite::params![identity, generation, p.job, ordinal, p.epoch, p.instance, "ref-1"],
        )?;
        Ok((
            p.job.clone(),
            st::object(vec![
                ("attempt", str_value(&identity)),
                ("ordinal", int_value(ordinal)),
                ("revision", int_value(revision)),
            ]),
        ))
    };
    let result = st::_operate(ws, op, "open_attempt", &request, effect, 0, false)?;
    st::_advance(p, result)
}

/// The first result field of an operation (`[4][0][1]` of its transcript value).
fn first_field(result: &w::JobResult<st::OperationResult>) -> String {
    s(&result.as_ref().expect("the step succeeds").result[0].1)
}

/// `store_dump.py scenario`, step for step.
fn store_scenario(ws: &Arc<w::Workspace>) -> Vec<(String, Value)> {
    let mut log: Vec<(String, Value)> = Vec::new();
    let mut step = |name: &str, value: Value| log.push((name.to_owned(), value));
    let op = st::new_operation;
    let opo = |r: w::JobResult<st::OperationResult>| store_outcome(r, |r| opv(&r));
    let o1 = op();
    let a = insert_job(
        ws,
        &o1,
        b"bundle-a",
        Value::Array(vec![str_value("a"), int_value(1)]),
    );
    let job_a = a.as_ref().unwrap().job.clone();
    step("register a", opo(a));
    let compat_a = || Value::Array(vec![str_value("a"), int_value(1)]);
    step(
        "replay a",
        opo(insert_job(ws, &o1, b"bundle-a", compat_a())),
    );
    step(
        "conflict a",
        opo(insert_job(ws, &o1, b"bundle-bb", compat_a())),
    );
    step(
        "operation identity",
        opo(insert_job(ws, "op-x", b"x", Value::Array(vec![]))),
    );
    let b = insert_job(ws, &op(), b"b", str_value("x"));
    let job_b = b.as_ref().unwrap().job.clone();
    step("register b", opo(b));
    let c = insert_job(ws, &op(), b"", st::object(vec![("bad", int_value(1))]));
    let job_c = c.as_ref().unwrap().job.clone();
    step("register c", opo(c));
    let pvo = |r: w::JobResult<Arc<st::Publisher>>| store_outcome(r, |p| pv(&p));
    step(
        "claim bad job",
        pvo(st::claim_publisher(ws, "job-x", &op())),
    );
    step(
        "claim unknown job",
        pvo(st::claim_publisher(ws, &format!("job-{ZERO}"), &op())),
    );
    step("claim bad op", pvo(st::claim_publisher(ws, &job_a, "op-x")));
    let oc = op();
    let p1 = st::claim_publisher(ws, &job_a, &oc).unwrap();
    step("claim 1", store_outcome(Ok(()), |()| pv(&p1)));
    let unit = |r: w::JobResult<()>| store_outcome(r, |()| Value::Null);
    step("claim busy", pvo(st::claim_publisher(ws, &job_a, &op())));
    step("close 1", unit(p1.close()));
    step("use closed", unit(p1.r#use().map(|_| ())));
    step("close again", unit(p1.close()));
    step("claim replayed", pvo(st::claim_publisher(ws, &job_a, &oc)));
    let p2 = st::claim_publisher(ws, &job_a, &op()).unwrap();
    step("claim 2", store_outcome(Ok(()), |()| pv(&p2)));
    let r = bind(&p2, &op());
    let b1 = first_field(&r);
    step("bind 1", opo(r));
    let r = generate(&p2, &op(), &b1);
    let g1 = first_field(&r);
    step("generate 1", opo(r));
    let r = attempt(&p2, &op(), &g1);
    let a1 = first_field(&r);
    step("attempt 1", opo(r));
    let reference = |r: &str| st::object(vec![("binding_reference", str_value(r))]);
    step(
        "terminal a1",
        opo(st::_terminal(
            &p2,
            &a1,
            "OUTCOME",
            &st::object(vec![
                ("binding_reference", str_value("ref-1")),
                (
                    "x",
                    Value::Array(vec![
                        int_value(1),
                        Value::Float(2.5),
                        Value::Null,
                        Value::Bool(true),
                    ]),
                ),
            ]),
            &op(),
            Some(&st::object(vec![
                (
                    "cleanup",
                    Value::Array(vec![Value::Array(vec![str_value("a"), str_value("b")])]),
                ),
                ("closed", Value::Bool(true)),
                ("failure", Value::Null),
                ("rows", int_value(3)),
            ])),
            None,
        )),
    );
    let r = generate(&p2, &op(), &b1);
    let g2 = first_field(&r);
    step("generate 2", opo(r));
    let r = attempt(&p2, &op(), &g2);
    let a2 = first_field(&r);
    step("attempt 2", opo(r));
    step(
        "terminal wrong reference",
        opo(st::_terminal(
            &p2,
            &a2,
            "OUTCOME",
            &reference("ref-2"),
            &op(),
            None,
            None,
        )),
    );
    step(
        "terminal no reference",
        opo(st::_terminal(
            &p2,
            &a2,
            "OUTCOME",
            &st::object(vec![("x", int_value(1))]),
            &op(),
            None,
            None,
        )),
    );
    step(
        "terminal too big",
        opo(st::_terminal(
            &p2,
            &a2,
            "OUTCOME",
            &st::object(vec![
                ("binding_reference", str_value("ref-1")),
                ("x", str_value(&"y".repeat(70000))),
            ]),
            &op(),
            None,
            None,
        )),
    );
    step(
        "terminal a1 again",
        opo(st::_terminal(
            &p2,
            &a1,
            "OUTCOME",
            &reference("ref-1"),
            &op(),
            None,
            None,
        )),
    );
    step(
        "terminal unknown",
        opo(st::_terminal(
            &p2,
            &format!("att-{ZERO}"),
            "OUTCOME",
            &reference("ref-1"),
            &op(),
            None,
            None,
        )),
    );
    step(
        "interrupt same epoch",
        opo(st::interrupt_attempt(&p2, &a2, &op())),
    );
    step(
        "interrupt bad id",
        opo(st::interrupt_attempt(&p2, "att-x", &op())),
    );
    let r = attempt(&p2, &op(), &g2);
    let a3 = first_field(&r);
    step("attempt 3", opo(r));
    step(
        "terminal a3 failure",
        opo(st::_terminal(
            &p2,
            &a3,
            "OUTCOME",
            &reference("ref-1"),
            &op(),
            Some(&st::object(vec![
                ("cleanup", Value::Array(vec![])),
                ("closed", int_value(1)),
                ("failure", Value::Array(vec![str_value("f"), int_value(1)])),
                ("rows", int_value(0)),
            ])),
            None,
        )),
    );
    step("close 2", unit(p2.close()));
    let p3 = st::claim_publisher(ws, &job_a, &op()).unwrap();
    step("claim 3", store_outcome(Ok(()), |()| pv(&p3)));
    step("interrupt a2", opo(st::interrupt_attempt(&p3, &a2, &op())));
    step(
        "interrupt a2 again",
        opo(st::interrupt_attempt(&p3, &a2, &op())),
    );
    step("interrupt a3", opo(st::interrupt_attempt(&p3, &a3, &op())));
    let fake = |epoch: i64, instance: &str, revision: i64, job: &str| {
        let fd = std::os::fd::OwnedFd::from(std::fs::File::open("/dev/null").unwrap());
        st::Publisher::new(
            ws.clone(),
            job.to_owned(),
            epoch,
            instance.to_owned(),
            revision,
            fd,
        )
    };
    step(
        "cancel stale",
        opo(st::cancel_job(
            &fake(
                p2.epoch,
                &p2.instance,
                p3.revision.load(std::sync::atomic::Ordering::Relaxed),
                &job_a,
            ),
            &op(),
        )),
    );
    step(
        "cancel revision",
        opo(st::cancel_job(
            &fake(
                p3.epoch,
                &p3.instance,
                p3.revision.load(std::sync::atomic::Ordering::Relaxed) + 5,
                &job_a,
            ),
            &op(),
        )),
    );
    step(
        "cancel unknown job",
        opo(st::cancel_job(
            &fake(1, "pub-x", 1, &format!("job-{ZERO}")),
            &op(),
        )),
    );
    step("cancel", opo(st::cancel_job(&p3, &op())));
    step("cancel again", opo(st::cancel_job(&p3, &op())));
    step("bind after cancel", opo(bind(&p3, &op())));
    step(
        "retire g1",
        unit(w::write(ws, |c| {
            c.execute(
                "INSERT INTO generation_retirement(generation, job, publisher_epoch, publisher_instance) VALUES (?, ?, 1, 'pub-x')",
                [&g1, &job_a],
            )?;
            Ok(())
        })),
    );
    step(
        "unpublished g1",
        unit(w::write(ws, |c| st::_unpublished(c, ws, &g1))),
    );
    step(
        "unpublished g2",
        unit(w::write(ws, |c| st::_unpublished(c, ws, &g2))),
    );
    step(
        "charge budget",
        unit(w::write(ws, |c| st::charge(c, ws, ws.budget, false))),
    );
    step(
        "charge control",
        unit(w::write(ws, |c| st::charge(c, ws, 0, true))),
    );
    step("limit job", unit(w::write(ws, |c| st::_limit(c, "job"))));
    let request_a = |bytes: Value, pin: &str| {
        st::object(vec![
            ("bytes", bytes),
            ("compatibility", compat_a()),
            ("pin", str_value(pin)),
            ("producer", str_value("producer-1")),
        ])
    };
    let qo = |r: w::JobResult<Option<st::OperationResult>>| {
        store_outcome(r, |r| r.as_ref().map_or(Value::Null, opv))
    };
    step("query a", qo(st::query_operation(ws, &o1, None, None)));
    step(
        "query a expected",
        qo(st::query_operation(
            ws,
            &o1,
            Some("register_job"),
            Some(&request_a(int_value(8), "pin-1")),
        )),
    );
    step(
        "query a mismatch",
        qo(st::query_operation(
            ws,
            &o1,
            Some("register_job"),
            Some(&request_a(int_value(8), "pin-2")),
        )),
    );
    step(
        "query a float",
        qo(st::query_operation(
            ws,
            &o1,
            Some("register_job"),
            Some(&request_a(Value::Float(8.0), "pin-1")),
        )),
    );
    step(
        "query kind only",
        qo(st::query_operation(ws, &o1, Some("register_job"), None)),
    );
    step(
        "query unknown",
        qo(st::query_operation(ws, &format!("op-{ZERO}"), None, None)),
    );
    step("query bad", qo(st::query_operation(ws, "op-x", None, None)));
    step(
        "query claim",
        qo(st::query_operation(
            ws,
            &oc,
            Some("claim"),
            Some(&st::object(vec![("job", str_value(&job_a))])),
        )),
    );
    let ob = {
        let (_, value) = log.iter().find(|(name, _)| name == "bind 1").unwrap();
        let Value::Array(items) = get(value, "ok") else {
            panic!()
        };
        s(&items[0])
    };
    let mut step = |name: &str, value: Value| log.push((name.to_owned(), value));
    let request_b = |job: &str| {
        st::object(vec![
            ("job", str_value(job)),
            ("pin", str_value("pin-1")),
            ("slots", str_value("[]")),
            ("vector", str_value("[]")),
        ])
    };
    step(
        "query binding",
        qo(st::query_operation(
            ws,
            &ob,
            Some("register_binding"),
            Some(&request_b(&job_a)),
        )),
    );
    let ox = op();
    step(
        "crafted",
        opo(st::_operate(
            ws,
            &ox,
            "register_binding",
            &st::object(vec![
                ("job", str_value(&job_b)),
                ("pin", str_value("pin-1")),
                (
                    "publisher",
                    Value::Array(vec![int_value(9), str_value("pub-x")]),
                ),
                ("slots", str_value("[]")),
                ("vector", str_value("[]")),
            ]),
            |_| {
                Ok((
                    job_a.clone(),
                    st::object(vec![
                        ("binding", str_value("bind-x")),
                        ("revision", int_value(0)),
                    ]),
                ))
            },
            0,
            false,
        )),
    );
    step(
        "query binding job",
        qo(st::query_operation(
            ws,
            &ox,
            Some("register_binding"),
            Some(&request_b(&job_b)),
        )),
    );
    let ro = |r: w::JobResult<st::JobRecord>| store_outcome(r, |r| rv(&r));
    step("record a", ro(st::job_record(ws, &job_a)));
    step("record b", ro(st::job_record(ws, &job_b)));
    step("record c", ro(st::job_record(ws, &job_c)));
    step("record bad", ro(st::job_record(ws, "job-x")));
    step(
        "record unknown",
        ro(st::job_record(ws, &format!("job-{ZERO}"))),
    );
    p3.close().unwrap();
    log
}

#[test]
fn store_matches_the_oracle() {
    check_store(None);
}

/// Stores each implementation writes and the other reads, with the live oracle.
#[test]
#[ignore = "needs PIETTO_ORACLE_PYTHON and PIETTO_JOBS_DUMP, the live oracle"]
fn store_cross_the_oracle() {
    check_store(Some(live_scratch("cross-store")));
}

fn check_store(cross_base: Option<PathBuf>) {
    let mut counts: std::collections::BTreeMap<String, (usize, usize)> = Default::default();
    let mut tally = |kind: &str, ok: bool, detail: &dyn Fn() -> String| {
        let entry = counts.entry(kind.to_owned()).or_default();
        entry.0 += 1;
        entry.1 += usize::from(ok);
        if !ok && entry.0 - entry.1 <= 5 {
            eprintln!("DIFF {kind}: {}", detail());
        }
    };
    let text = std::fs::read_to_string(dump("store_pure.jsonl")).expect("dump");
    for line in text.lines() {
        let record = parse(line);
        let kind = s(get(&record, "kind"));
        let actual = match kind.as_str() {
            "stored" => store_outcome(
                st::_stored(&s(get(&record, "text"))).map_err(Into::into),
                |v| v,
            ),
            "pairs" => store_outcome(st::_pairs(&s(get(&record, "text"))), |p| pairs_value(&p)),
            "json" => store_outcome(
                st::_json(get(&record, "value")).map_err(Into::into),
                Value::Str,
            ),
            "same" => Value::Object(vec![(
                Key::Str(pyvalue::PyStr::from("ok")),
                Value::Bool(st::_same_caller_request(
                    &s(get(&record, "op")),
                    get(&record, "expected"),
                    Some(get(&record, "actual")),
                )),
            )]),
            other => panic!("unknown kind {other}"),
        };
        let expected = get(&record, "result");
        tally(&kind, dumped(&actual) == dumped(expected), &|| {
            format!(
                "{}\n  rust: {}",
                &line[..line.len().min(400)],
                dumped(&actual)
            )
        });
    }
    // The scenario: with the live oracle (and then the cross reads), or against its recorded
    // transcripts (`live_or_recorded`).
    let base =
        cross_base.unwrap_or_else(|| Path::new(env!("CARGO_TARGET_TMPDIR")).join("recorded-store"));
    {
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir(&base).unwrap();
        std::fs::set_permissions(&base, std::fs::Permissions::from_mode(0o700)).unwrap();
        let live = live_or_recorded("store", &base);
        let formats = [
            w::FORMAT,
            w::FORMAT_V2,
            w::FORMAT_V3,
            w::FORMAT_V4,
            w::FORMAT_V5,
            w::FORMAT_V6,
            w::FORMAT_V7,
        ];
        let create = |name: String, format: &str| {
            let root = base.join(name).to_string_lossy().into_owned();
            let (r, parent, name) = w::_canonical_root(&root).unwrap();
            let ws =
                w::_create_profiled(r, parent, name, w::DEFAULT_BUDGET, 5.0, format, profile())
                    .unwrap();
            let identity = ws.identity.clone();
            ws.close().unwrap();
            (root, identity)
        };
        let open = |root: &str, identity: &str| {
            let (root, _, _) = w::_canonical_root(root).unwrap();
            Arc::new(w::_open_checked(root, identity, 5.0, |_| Ok(profile())).unwrap())
        };
        let oracle_run = |args: &[&str]| {
            let (python, script) = live.as_ref().expect("the live oracle");
            let output = Command::new(python)
                .arg("-I")
                .arg(script)
                .args(args)
                .env_clear()
                .env("LANG", "C.UTF-8")
                .env("PYTHONHASHSEED", "0")
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            String::from_utf8(output.stdout).unwrap()
        };
        for (n, format) in formats.iter().enumerate() {
            let (oracle_root, oracle_identity) = create(format!("o{n}"), format);
            let (rust_root, rust_identity) = create(format!("r{n}"), format);
            let out = base
                .join(format!("o{n}.json"))
                .to_string_lossy()
                .into_owned();
            if live.is_some() {
                oracle_run(&["scenario", &oracle_root, &oracle_identity, &out]);
            }
            let Value::Array(oracle_log) = parse(&std::fs::read_to_string(&out).unwrap()) else {
                panic!("transcript")
            };
            let ws = open(&rust_root, &rust_identity);
            let rust_log = store_scenario(&ws);
            ws.close().unwrap();
            let (mut seen_o, mut seen_r) = (Vec::new(), Vec::new());
            tally(
                "scenario steps",
                oracle_log.len() == rust_log.len(),
                &|| format!("{} vs {}", oracle_log.len(), rust_log.len()),
            );
            for (entry, (name, value)) in oracle_log.iter().zip(&rust_log) {
                let Value::Array(entry) = entry else { panic!() };
                let expected = normalize(&entry[1], &mut seen_o);
                let actual = normalize(value, &mut seen_r);
                tally(
                    &format!("scenario {name}"),
                    s(&entry[0]) == *name && dumped(&expected) == dumped(&actual),
                    &|| {
                        format!(
                            "{format}\n  oracle: {}\n  rust:   {}",
                            dumped(&expected),
                            dumped(&actual)
                        )
                    },
                );
            }
            if live.is_none() {
                continue;
            }
            // Cross: Rust reads the oracle's store; the oracle reads (and claims in) Rust's.
            let raw = |log: &[Value], step: &str| {
                log.iter()
                    .find_map(|e| match e {
                        Value::Array(e) if s(&e[0]) == step => Some(e[1].clone()),
                        _ => None,
                    })
                    .unwrap()
            };
            let oracle_record = raw(&oracle_log, "record a");
            let Value::Array(fields) = get(&oracle_record, "ok") else {
                panic!()
            };
            let job_a = s(&fields[0]);
            let ws = open(&oracle_root, &oracle_identity);
            let ours = store_outcome(st::job_record(&ws, &job_a), |r| rv(&r));
            tally(
                "cross: rust job_record of the oracle store",
                ours == oracle_record,
                &|| format!("{}\n  vs {}", dumped(&ours), dumped(&oracle_record)),
            );
            let o1 = {
                let registered = raw(&oracle_log, "register a");
                let Value::Array(fields) = get(&registered, "ok") else {
                    panic!()
                };
                s(&fields[0])
            };
            let ours = store_outcome(st::query_operation(&ws, &o1, None, None), |r| {
                r.as_ref().map_or(Value::Null, opv)
            });
            let theirs = raw(&oracle_log, "query a");
            tally(
                "cross: rust query of the oracle store",
                ours == theirs,
                &|| format!("{}\n  vs {}", dumped(&ours), dumped(&theirs)),
            );
            ws.close().unwrap();
            let rust_record = rust_log
                .iter()
                .find(|(n, _)| n == "record a")
                .unwrap()
                .1
                .clone();
            let Value::Array(fields) = get(&rust_record, "ok") else {
                panic!()
            };
            let rust_job = s(&fields[0]);
            let printed = oracle_run(&["record", &rust_root, &rust_identity, &rust_job]);
            let Value::Array(seen) = parse(printed.trim()) else {
                panic!()
            };
            tally(
                "cross: oracle job_record of the rust store",
                seen[0] == rust_record,
                &|| format!("{}\n  vs {}", dumped(&seen[0]), dumped(&rust_record)),
            );
            let ws = open(&rust_root, &rust_identity);
            let after = store_outcome(st::job_record(&ws, &rust_job), |r| rv(&r));
            tally(
                "cross: oracle claim in the rust store",
                after == seen[2],
                &|| format!("{}\n  vs {}", dumped(&after), dumped(&seen[2])),
            );
            ws.close().unwrap();
        }
    }
    for (kind, (total, equal)) in &counts {
        eprintln!("{kind}: {equal}/{total}");
    }
    assert!(
        !counts.is_empty() && counts.values().all(|(total, equal)| total == equal),
        "divergences: {counts:?}"
    );
}

// ---- project_job_collection (`tools/jobs/collection_dump.py`) ----

use pietto_jobs::_project::project_job_chunks as chunks;
use pietto_jobs::_project::project_job_collection as gc;
use pietto_jobs::_project::project_job_runtime as rt;

fn strs<'a>(items: impl IntoIterator<Item = &'a String>) -> Value {
    Value::Array(items.into_iter().map(|s| str_value(s)).collect())
}

fn opt_value(value: Option<&str>) -> Value {
    value.map_or(Value::Null, str_value)
}

fn protection_value(ws: &w::Workspace, job: &str) -> w::JobResult<Value> {
    Ok(Value::Array(
        gc::protection(ws, job)?
            .iter()
            .map(|g| {
                Value::Array(vec![
                    str_value(&g.generation),
                    Value::Bool(g.retired),
                    Value::Bool(g.published),
                    Value::Array(
                        g.roots
                            .iter()
                            .map(|r| {
                                Value::Array(vec![
                                    str_value(&r.0),
                                    opt_value(r.1.as_deref()),
                                    opt_value(r.2.as_deref()),
                                ])
                            })
                            .collect(),
                    ),
                    strs(&g.protected),
                    strs(&g.decided),
                    strs(&g.removed),
                ])
            })
            .collect(),
    ))
}

fn pair_values(items: &[(String, String)]) -> Value {
    Value::Array(
        items
            .iter()
            .map(|(a, b)| Value::Array(vec![str_value(a), str_value(b)]))
            .collect(),
    )
}

fn report_value(r: &gc::CollectionReport) -> Value {
    Value::Array(vec![
        Value::Array(
            r.decided
                .iter()
                .map(|d| {
                    Value::Array(vec![
                        str_value(&d.0),
                        str_value(&d.1),
                        int_value(d.2),
                        int_value(d.3),
                    ])
                })
                .collect(),
        ),
        pair_values(&r.removed),
        pair_values(&r.resumed),
        strs(&r.busy),
        Value::Array(
            r.blocked
                .iter()
                .map(|(g, reasons)| Value::Array(vec![str_value(g), Value::Array(reasons.clone())]))
                .collect(),
        ),
        pair_values(&r.refused),
        Value::Bool(r.yielded),
    ])
}

fn state_value(state: Option<gc::CollectionState>) -> Value {
    state.map_or(Value::Null, |(head, members)| {
        Value::Array(vec![
            Value::Array(vec![
                str_value(&head.0),
                str_value(&head.1),
                int_value(head.2),
                int_value(head.3),
            ]),
            Value::Array(
                members
                    .iter()
                    .map(|m| {
                        Value::Array(vec![
                            str_value(&m.0),
                            str_value(&m.1),
                            int_value(m.2),
                            opt_value(m.3.as_deref()),
                        ])
                    })
                    .collect(),
            ),
        ])
    })
}

fn sql_param(v: &Value) -> rusqlite::types::Value {
    match v {
        Value::Str(_) => rusqlite::types::Value::Text(s(v)),
        Value::Int(_) => rusqlite::types::Value::Integer(int(v)),
        other => panic!("fixture parameter {other:?}"),
    }
}

/// `collection_dump.py scenario`, step for step, with the fixture the oracle printed.
fn collection_scenario(ws: &Arc<w::Workspace>, fixture: &Value) -> Vec<(String, Value)> {
    let mut log: Vec<(String, Value)> = Vec::new();
    let ident = |kind: &str, n: u32| format!("{kind}-{n:032x}");
    let job = ident("job", 1);
    let generation = |n: u32| ident("gen", n);
    let mut step = |name: &str, value: Value| log.push((name.to_owned(), value));
    let report = |r: w::JobResult<gc::CollectionReport>| store_outcome(r, |r| report_value(&r));
    let policy = rt::Policy {
        connections: 0,
        ..Default::default()
    };
    step(
        "policy bad",
        store_outcome(rt::claim_runtime(ws, &policy), |o| str_value(&o.__repr__())),
    );
    let owner = rt::claim_runtime(ws, &rt::Policy::default()).unwrap();
    step(
        "claim runtime",
        Value::Object(vec![(
            Key::Str(pyvalue::PyStr::from("ok")),
            Value::Array(vec![
                str_value(&owner.__repr__()),
                int_value(owner.epoch),
                Value::Bool(owner.workspace == ws.identity),
            ]),
        )]),
    );
    step(
        "claim runtime busy",
        store_outcome(rt::claim_runtime(ws, &rt::Policy::default()), |o| {
            str_value(&o.__repr__())
        }),
    );
    let Value::Array(statements) = get(fixture, "sql") else {
        panic!()
    };
    w::write(ws, |c| {
        for statement in statements {
            let Value::Array(statement) = statement else {
                panic!()
            };
            let Value::Array(params) = &statement[1] else {
                panic!()
            };
            c.execute(
                &s(&statement[0]),
                rusqlite::params_from_iter(params.iter().map(sql_param)),
            )?;
        }
        Ok(())
    })
    .unwrap();
    let Value::Array(files) = get(fixture, "files") else {
        panic!()
    };
    for file in files {
        let Value::Array(file) = file else { panic!() };
        let path = Path::new(&ws.root).join(s(&file[0])).join(s(&file[1]));
        if s(&file[2]) == "symlink" {
            std::os::unix::fs::symlink(s(&file[3]), &path).unwrap();
        } else {
            use std::io::Write;
            use std::os::unix::fs::OpenOptionsExt;
            std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&path)
                .unwrap()
                .write_all(s(&file[3]).as_bytes())
                .unwrap();
        }
    }
    let views = |suffix: &str, step: &mut dyn FnMut(&str, Value)| {
        step(
            &format!("protection{suffix}"),
            store_outcome(protection_value(ws, &job), |v| v),
        );
        for n in 1..=4 {
            step(
                &format!("availability {n}{suffix}"),
                store_outcome(gc::availability(ws, &job, &generation(n)), |rows| {
                    Value::Array(
                        rows.iter()
                            .map(|(c, state, present)| {
                                Value::Array(vec![
                                    str_value(c),
                                    str_value(state),
                                    Value::Bool(*present),
                                ])
                            })
                            .collect(),
                    )
                }),
            );
        }
        step(
            &format!("charged{suffix}"),
            store_outcome(gc::charged(ws), |items| {
                Value::Array(
                    items
                        .iter()
                        .map(|(k, v)| Value::Array(vec![str_value(k), int_value(*v)]))
                        .collect(),
                )
            }),
        );
    };
    views("", &mut step);
    step(
        "protection bad job",
        store_outcome(protection_value(ws, "job-x"), |v| v),
    );
    let defaults = (gc::MAX_MEMBERS, gc::MAX_BYTES, gc::MAX_GENERATIONS);
    step(
        "collect bound",
        report(gc::collect(ws, &owner, 0, defaults.1, defaults.2, None)),
    );
    step(
        "collect bytes bound",
        report(gc::collect(
            ws,
            &owner,
            defaults.0,
            gc::MAX_BYTES + 1,
            defaults.2,
            None,
        )),
    );
    let lease = chunks::Lease::new(ws, &generation(2), false, chunks::MAX_LEASE_WAIT).unwrap();
    let first = gc::collect(ws, &owner, 1, defaults.1, defaults.2, None);
    let mut decisions: Vec<String> = first
        .as_ref()
        .map(|r| r.decided.iter().map(|d| d.0.clone()).collect())
        .unwrap_or_default();
    step("collect busy", report(first));
    lease.close();
    let yes = || true;
    step(
        "collect yield",
        report(gc::collect(
            ws,
            &owner,
            defaults.0,
            defaults.1,
            defaults.2,
            Some(&yes),
        )),
    );
    let second = gc::collect(ws, &owner, defaults.0, defaults.1, defaults.2, None);
    decisions.extend(
        second
            .as_ref()
            .map(|r| r.decided.iter().map(|d| d.0.clone()).collect::<Vec<_>>())
            .unwrap_or_default(),
    );
    step("collect", report(second));
    step(
        "collect small bytes",
        report(gc::collect(ws, &owner, defaults.0, 1, defaults.2, None)),
    );
    step(
        "collect again",
        report(gc::collect(
            ws, &owner, defaults.0, defaults.1, defaults.2, None,
        )),
    );
    for (n, decision) in decisions.iter().enumerate() {
        step(
            &format!("collection state {n}"),
            store_outcome(gc::collection_state(ws, decision), state_value),
        );
    }
    step(
        "collection state unknown",
        store_outcome(gc::collection_state(ws, &ident("gcd", 9)), state_value),
    );
    step(
        "collection state bad",
        store_outcome(gc::collection_state(ws, "gcd-x"), state_value),
    );
    views(" after", &mut step);
    let p = st::claim_publisher(ws, &job, &st::new_operation()).unwrap();
    let ret = |g: &str| {
        store_outcome(gc::retire_generation(&p, g, &st::new_operation()), |r| {
            Value::Array(vec![
                str_value(&r.kind),
                str_value(&r.job),
                pairs_value(&r.result),
                str_value(&r.observation),
            ])
        })
    };
    step("retire 4", ret(&generation(4)));
    step("retire 4 again", ret(&generation(4)));
    step("retire 2 open", ret(&generation(2)));
    step("retire unknown", ret(&ident("gen", 9)));
    step("retire bad", ret("gen-x"));
    p.close().unwrap();
    owner.release();
    step(
        "collect released",
        report(gc::collect(
            ws, &owner, defaults.0, defaults.1, defaults.2, None,
        )),
    );
    let owner2 = rt::claim_runtime(ws, &rt::Policy::default()).unwrap();
    step(
        "claim runtime 2",
        Value::Object(vec![(
            Key::Str(pyvalue::PyStr::from("ok")),
            Value::Array(vec![str_value(&owner2.__repr__()), int_value(owner2.epoch)]),
        )]),
    );
    step(
        "collect owner 2",
        report(gc::collect(
            ws, &owner2, defaults.0, defaults.1, defaults.2, None,
        )),
    );
    views(" final", &mut step);
    let vector = |durable: i64, operations: i64| rt::Vector {
        connections: 1,
        workers: 1,
        memory: 1,
        durable,
        operations,
    };
    let admit = |identity: &str, job: &str, vector: rt::Vector| {
        store_outcome(
            w::write(ws, |c| {
                rt::_insert_admission(c, ws, &owner2, identity, job, "CAPTURE", &vector)
            }),
            |()| Value::Null,
        )
    };
    let fact = |f: Option<rt::AdmissionFact>| {
        f.map_or(Value::Null, |f| {
            Value::Array(vec![
                str_value(&f.identity),
                str_value(&f.job),
                int_value(f.runtime),
                str_value(&f.mode),
                str_value(&f.vector),
                int_value(f.durable),
                int_value(f.operations),
                int_value(f.claimed),
                f.settlement.map_or(Value::Null, |(r, k, c)| {
                    Value::Array(vec![int_value(r), str_value(&k), int_value(c)])
                }),
            ])
        })
    };
    let settled = |r: w::JobResult<Vec<(String, i64)>>| {
        store_outcome(r, |rows| {
            Value::Array(
                rows.iter()
                    .map(|(a, c)| Value::Array(vec![str_value(a), int_value(*c)]))
                    .collect(),
            )
        })
    };
    step("admit", admit(&ident("adm", 17), &job, vector(100, 10)));
    step(
        "admit unknown job",
        admit(&ident("adm", 18), &ident("job", 9), vector(100, 10)),
    );
    step(
        "admit budget",
        admit(&ident("adm", 19), &job, vector(1_000_000_000_000, 0)),
    );
    step(
        "admit operations",
        admit(&ident("adm", 20), &job, vector(0, 1_000_000)),
    );
    step(
        "admit duplicate",
        admit(&ident("adm", 17), &job, vector(100, 10)),
    );
    step(
        "fact",
        store_outcome(rt::admission_fact(ws, &ident("adm", 17)), fact),
    );
    step(
        "fact unknown",
        store_outcome(rt::admission_fact(ws, &ident("adm", 99)), fact),
    );
    step(
        "fact bad",
        store_outcome(rt::admission_fact(ws, "adm-1"), fact),
    );
    step(
        "settle",
        store_outcome(rt::settle(ws, &owner2, &ident("adm", 17)), |f| {
            fact(Some(f))
        }),
    );
    step(
        "settle again",
        store_outcome(rt::settle(ws, &owner2, &ident("adm", 17)), |f| {
            fact(Some(f))
        }),
    );
    step(
        "settle unknown",
        store_outcome(rt::settle(ws, &owner2, &ident("adm", 99)), |f| {
            fact(Some(f))
        }),
    );
    step("reconcile bound", settled(rt::reconcile(ws, &owner2, 0)));
    step("reconcile", settled(rt::reconcile(ws, &owner2, 256)));
    step("reconcile again", settled(rt::reconcile(ws, &owner2, 256)));
    step(
        "charged admissions",
        store_outcome(gc::charged(ws), |items| {
            Value::Array(
                items
                    .iter()
                    .map(|(k, v)| Value::Array(vec![str_value(k), int_value(*v)]))
                    .collect(),
            )
        }),
    );
    // Rows past the store's 32 levels (R-REPAIR aee68173): a retention scope and pinned objects.
    for (label, depth) in [("32", 31), ("33", 32)] {
        let scope = format!("{{\"purpose\":{}{}}}", "[".repeat(depth), "]".repeat(depth));
        w::write(ws, |c| {
            c.execute(
                "INSERT INTO retention(identity, job, generation, checkpoint, scope, publisher_epoch, publisher_instance) VALUES (?, ?, ?, ?, ?, 2, ?)",
                rusqlite::params![ident("ret", 9), job, generation(1), ident("ckp", 1), scope, ident("pub", 10)],
            )?;
            Ok(())
        })
        .unwrap();
        step(
            &format!("protection scope {label}"),
            store_outcome(protection_value(ws, &job), |v| v),
        );
        w::write(ws, |c| {
            c.execute(
                "DELETE FROM retention WHERE identity = ?",
                [ident("ret", 9)],
            )?;
            Ok(())
        })
        .unwrap();
    }
    let (tomb, objects): (String, String) = w::read(ws, |c| {
        Ok(c.query_row(
            "SELECT chunk, objects FROM tombstone ORDER BY chunk LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?)
    })
    .unwrap();
    let unremove = |stored: &str| {
        w::write(ws, |c| {
            c.execute("DELETE FROM removal WHERE chunk = ?", [&tomb])?;
            c.execute(
                "UPDATE tombstone SET objects = ? WHERE chunk = ?",
                rusqlite::params![stored, tomb],
            )?;
            Ok(())
        })
        .unwrap();
    };
    unremove(&format!("{}{}", "[".repeat(33), "]".repeat(33)));
    step(
        "collect deep objects",
        report(gc::collect(
            ws, &owner2, defaults.0, defaults.1, defaults.2, None,
        )),
    );
    unremove(&objects);
    step(
        "collect resumed",
        report(gc::collect(
            ws, &owner2, defaults.0, defaults.1, defaults.2, None,
        )),
    );
    owner2.release();
    log
}

#[test]
fn collection_matches_the_oracle() {
    let base = Path::new(env!("CARGO_TARGET_TMPDIR")).join("cross-collection");
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir(&base).unwrap();
    std::fs::set_permissions(&base, std::fs::Permissions::from_mode(0o700)).unwrap();
    let live = live_or_recorded("collection", &base);
    let run = |args: &[&str]| {
        let Some((python, script)) = &live else {
            return;
        };
        let output = Command::new(python)
            .arg("-I")
            .arg(script)
            .args(args)
            .env_clear()
            .env("LANG", "C.UTF-8")
            .env("PYTHONHASHSEED", "0")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    };
    let path = |name: &str| base.join(name).to_string_lossy().into_owned();
    run(&["fixture", &path("fixture.json")]);
    let fixture = parse(&std::fs::read_to_string(path("fixture.json")).unwrap());
    let create = |name: &str| {
        let (r, parent, n) = w::_canonical_root(&path(name)).unwrap();
        let ws = w::_create_profiled(
            r.clone(),
            parent,
            n,
            w::DEFAULT_BUDGET,
            5.0,
            w::FORMAT_V7,
            profile(),
        )
        .unwrap();
        let identity = ws.identity.clone();
        ws.close().unwrap();
        (r, identity)
    };
    let (oracle_root, oracle_identity) = create("oracle");
    let (rust_root, rust_identity) = create("rust");
    run(&[
        "scenario",
        &oracle_root,
        &oracle_identity,
        &path("oracle.json"),
    ]);
    let Value::Array(oracle_log) = parse(&std::fs::read_to_string(path("oracle.json")).unwrap())
    else {
        panic!()
    };
    let open = |root: &str, identity: &str| {
        Arc::new(w::_open_checked(root.to_owned(), identity, 5.0, |_| Ok(profile())).unwrap())
    };
    let ws = open(&rust_root, &rust_identity);
    let rust_log = collection_scenario(&ws, &fixture);
    ws.close().unwrap();
    let (mut equal, mut seen_o, mut seen_r) = (0, Vec::new(), Vec::new());
    assert_eq!(oracle_log.len(), rust_log.len(), "step counts");
    for (entry, (name, value)) in oracle_log.iter().zip(&rust_log) {
        let Value::Array(entry) = entry else { panic!() };
        let expected = normalize(&entry[1], &mut seen_o);
        let actual = normalize(value, &mut seen_r);
        if s(&entry[0]) == *name && dumped(&expected) == dumped(&actual) {
            equal += 1;
        } else {
            eprintln!(
                "DIFF {name}\n  oracle: {}\n  rust:   {}",
                dumped(&expected),
                dumped(&actual)
            );
        }
    }
    eprintln!("collection scenario: {equal}/{}", rust_log.len());
    if live.is_none() {
        assert_eq!(equal, rust_log.len(), "divergences");
        return;
    }
    // Cross: Rust reads the oracle's final store exactly as the oracle last read it.
    let ws = open(&oracle_root, &oracle_identity);
    let job = format!("job-{:032x}", 1);
    let raw = |step: &str| {
        oracle_log
            .iter()
            .find_map(|e| match e {
                Value::Array(e) if s(&e[0]) == step => Some(e[1].clone()),
                _ => None,
            })
            .unwrap()
    };
    let ours = store_outcome(protection_value(&ws, &job), |v| v);
    let cross_protection = ours == raw("protection final");
    let ours = store_outcome(gc::charged(&ws), |items| {
        Value::Array(
            items
                .iter()
                .map(|(k, v)| Value::Array(vec![str_value(k), int_value(*v)]))
                .collect(),
        )
    });
    let cross_charged = ours == raw("charged admissions");
    let state = raw("collection state 1");
    let decision = {
        let collected = raw("collect");
        let Value::Array(report) = get(&collected, "ok") else {
            panic!()
        };
        let Value::Array(decided) = &report[0] else {
            panic!()
        };
        let Value::Array(first) = &decided[0] else {
            panic!()
        };
        s(&first[0])
    };
    let cross_state = store_outcome(gc::collection_state(&ws, &decision), state_value) == state;
    ws.close().unwrap();
    eprintln!("cross: protection {cross_protection}, charged {cross_charged}, state {cross_state}");
    assert!(
        equal == rust_log.len() && cross_protection && cross_charged && cross_state,
        "divergences"
    );
}

use pietto_jobs::_project::project_job_capture as cap;

fn ok_value(value: Value) -> Value {
    Value::Object(vec![(Key::Str(pyvalue::PyStr::from("ok")), value)])
}

fn ranges_value(ranges: &[(i64, i64)]) -> Value {
    Value::Array(
        ranges
            .iter()
            .map(|(a, b)| Value::Array(vec![int_value(*a), int_value(*b)]))
            .collect(),
    )
}

fn snapshot_value(s: &cap::CheckpointSnapshot, ws: &w::Workspace) -> Value {
    Value::Array(vec![
        Value::Bool(s.workspace == ws.identity),
        str_value(&s.job),
        str_value(&s.generation),
        str_value(&s.binding),
        str_value(&s.attempt),
        str_value(&s.kind),
        str_value(&s.contract),
        str_value(&s.scheme),
        opt_str(&s.checkpoint),
        int_value(s.ordinal),
        int_value(s.frontier),
        Value::Array(
            s.members
                .iter()
                .map(|m| {
                    Value::Array(vec![
                        str_value(&m.chunk),
                        int_value(m.start),
                        int_value(m.stop),
                        int_value(m.batches),
                        str_value(&m.file),
                        int_value(m.bytes),
                        str_value(&m.digest),
                        str_value(&m.descriptor),
                        str_value(&m.attempt),
                    ])
                })
                .collect(),
        ),
        ranges_value(&s.committed),
        ranges_value(&s.holes),
        s.observed_end.map_or(Value::Null, int_value),
        opt_str(&s.session_source),
        Value::Array(
            s.layers
                .iter()
                .map(|(n, v)| Value::Array(vec![str_value(n), v.clone()]))
                .collect(),
        ),
        opt_str(&s.retention),
        str_value(&s.integrity),
    ])
}

/// `capture_dump.py SCOPES`, built by hand (NaN, an int key and a lone surrogate are not JSON).
fn capture_scopes() -> Vec<(&'static str, Value)> {
    let one = |v: Value| st::object(vec![("a", v)]);
    vec![
        ("scope empty", Value::Object(vec![])),
        ("scope float", one(Value::Float(1.5))),
        ("scope none", one(Value::Null)),
        ("scope list value", one(Value::Array(vec![int_value(1)]))),
        ("scope long", one(str_value(&"x".repeat(5000)))),
        (
            "scope int key",
            Value::Object(vec![(Key::Int(pyvalue::PyInt::from(1)), str_value("a"))]),
        ),
        (
            "scope surrogate",
            one(Value::Str(
                pyvalue::PyStr::from_code_points([0xD800]).unwrap(),
            )),
        ),
        ("scope nan", one(Value::Float(f64::NAN))),
        ("scope not dict", Value::Array(vec![str_value("a")])),
        (
            "scope ok",
            st::object(vec![
                ("z", str_value("é")),
                ("a", int_value(7)),
                ("b", Value::Bool(false)),
            ]),
        ),
    ]
}

const CAPTURE_RANGES: &[&[(i64, i64)]] = &[
    &[],
    &[(0, 5)],
    &[(5, 10), (0, 5)],
    &[(0, 5), (6, 8)],
    &[(1, 2)],
    &[(0, 10), (2, 4), (10, 12)],
    &[(0, 0), (0, 3)],
    &[(3, 3)],
];
const CAPTURE_ENDS: &[Option<i64>] = &[None, Some(0), Some(4), Some(20)];

/// `capture_dump.py scenario`, step for step, with the fixture the oracle printed.
fn capture_scenario(ws: &Arc<w::Workspace>, fixture: &Value, version: i64) -> Vec<(String, Value)> {
    let mut log: Vec<(String, Value)> = Vec::new();
    let ident = |kind: &str, n: u32| format!("{kind}-{n:032x}");
    let job = ident("job", 1);
    let g = |n: u32| ident("gen", n);
    let k = |n: u32| ident("ckp", n);
    let r = |n: u32| ident("ret", n);
    let mut step = |name: &str, value: Value| log.push((name.to_owned(), value));
    let param = |v: &Value, epoch: i64, instance: &str| match v {
        Value::Null => rusqlite::types::Value::Null,
        Value::Str(_) if s(v) == "@E" => rusqlite::types::Value::Integer(epoch),
        Value::Str(_) if s(v) == "@I" => rusqlite::types::Value::Text(instance.to_owned()),
        other => sql_param(other),
    };
    let rows = |key: &str| match get(fixture, key) {
        Value::Array(rows) => rows.clone(),
        other => panic!("{other:?}"),
    };
    w::write(ws, |c| {
        for row in rows("pre") {
            let Value::Array(row) = row else { panic!() };
            let Value::Array(params) = &row[1] else {
                panic!()
            };
            c.execute(
                &s(&row[0]),
                rusqlite::params_from_iter(params.iter().map(|v| param(v, 0, ""))),
            )?;
        }
        Ok(())
    })
    .unwrap();
    let p = st::claim_publisher(ws, &job, &st::new_operation()).unwrap();
    step(
        "publisher",
        ok_value(Value::Array(vec![
            str_value(&p.__repr__()),
            int_value(p.epoch),
            int_value(p.revision.load(std::sync::atomic::Ordering::Relaxed)),
        ])),
    );
    w::write(ws, |c| {
        for row in rows("sql") {
            let Value::Array(row) = row else { panic!() };
            let Value::Array(params) = &row[2] else {
                panic!()
            };
            if version >= int(&row[0]) {
                c.execute(
                    &s(&row[1]),
                    rusqlite::params_from_iter(
                        params.iter().map(|v| param(v, p.epoch, &p.instance)),
                    ),
                )?;
            }
        }
        Ok(())
    })
    .unwrap();
    if version >= 2 {
        for file in rows("files") {
            let Value::Array(file) = file else { panic!() };
            let path = Path::new(&ws.root).join(s(&file[0])).join(s(&file[1]));
            if s(&file[2]) == "symlink" {
                std::os::unix::fs::symlink(
                    format!("{}{}", ident("chunk", 1), chunks::SUFFIX),
                    &path,
                )
                .unwrap();
            } else {
                use std::io::Write;
                use std::os::unix::fs::OpenOptionsExt;
                std::fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .mode(0o600)
                    .open(&path)
                    .unwrap()
                    .write_all(b"x")
                    .unwrap();
            }
        }
    }
    let snap = |job: &str, generation: &str, checkpoint: Option<&str>| {
        store_outcome(
            cap::checkpoint_snapshot(ws, job, generation, checkpoint),
            |s| snapshot_value(&s, ws),
        )
    };
    for n in 1..=6 {
        step(&format!("snapshot G{n}"), snap(&job, &g(n), None));
    }
    step("snapshot G1 K1", snap(&job, &g(1), Some(&k(1))));
    step("snapshot G1 bad ckp", snap(&job, &g(1), Some("ckp-x")));
    step("snapshot G1 unknown ckp", snap(&job, &g(1), Some(&k(99))));
    step("snapshot G1 K3", snap(&job, &g(1), Some(&k(3))));
    step("snapshot G6 K7", snap(&job, &g(6), Some(&k(7))));
    step("snapshot unknown gen", snap(&job, &g(99), None));
    step("snapshot unknown job", snap(&ident("job", 99), &g(1), None));
    step("snapshot bad job", snap("job-x", &g(1), None));
    step("snapshot bad gen", snap(&job, "gen-x", None));
    let extent = |o: Option<i64>| o.map_or(Value::Null, int_value);
    for n in 1..=6 {
        step(
            &format!("known extent G{n}"),
            store_outcome(w::read(ws, |c| cap::known_extent(c, ws, &g(n))), extent),
        );
    }
    let bound = any_binding();
    for (a, gn) in [
        (1, 1),
        (2, 2),
        (3, 3),
        (4, 4),
        (6, 5),
        (7, 5),
        (8, 1),
        (10, 6),
        (11, 5),
        (99, 1),
    ] {
        let handle = st::AttemptHandle {
            publisher: p.clone(),
            identity: ident("att", a),
            generation: g(gn),
            ordinal: 1,
            route: "postgres_rows".into(),
            isolation: "stable".into(),
            binding: bound.clone(),
            reason: Default::default(),
        };
        step(
            &format!("claimant A{a}"),
            store_outcome(w::read(ws, |c| cap::_claimant(c, ws, &p, &handle)), |()| {
                Value::Null
            }),
        );
        step(
            &format!("writer A{a}"),
            store_outcome(w::read(ws, |c| cap::_writer(c, ws, &p, &handle)), extent),
        );
    }
    let retain = |generation: &str, scope: &Value, operation: &str, checkpoint: Option<&str>| {
        store_outcome(
            cap::retain_checkpoint(&p, generation, scope, operation, checkpoint),
            |s| snapshot_value(&s, ws),
        )
    };
    let purpose = |text: &str| st::object(vec![("purpose", str_value(text))]);
    let hold = st::object(vec![
        ("purpose", str_value("hold")),
        ("n", int_value(1)),
        ("flag", Value::Bool(true)),
    ]);
    let op1 = st::new_operation();
    step("retain G1", retain(&g(1), &hold, &op1, None));
    step("retain G1 replay", retain(&g(1), &hold, &op1, None));
    step(
        "retain G1 conflict",
        retain(&g(1), &purpose("other"), &op1, None),
    );
    step(
        "retain G1 K1",
        retain(&g(1), &purpose("k1"), &st::new_operation(), Some(&k(1))),
    );
    for n in [4, 3, 6] {
        step(
            &format!("retain G{n}"),
            retain(&g(n), &purpose("x"), &st::new_operation(), None),
        );
    }
    step(
        "retain bad gen",
        retain("gen-x", &purpose("x"), &st::new_operation(), None),
    );
    step(
        "retain unknown ckp",
        retain(&g(1), &purpose("x"), &st::new_operation(), Some(&k(99))),
    );
    step("retain bad op", retain(&g(1), &purpose("x"), "op-x", None));
    for (name, scope) in capture_scopes() {
        step(
            &format!("retain {name}"),
            retain(&g(1), &scope, &st::new_operation(), None),
        );
        step(
            &format!("request {name}"),
            store_outcome(
                cap::retain_checkpoint_request(&job, &g(1), None, &scope),
                |v| v,
            ),
        );
    }
    let revision = |p: &st::Publisher| {
        ok_value(Value::Array(vec![
            int_value(p.epoch),
            int_value(p.revision.load(std::sync::atomic::Ordering::Relaxed)),
        ]))
    };
    step("publisher after retain", revision(&p));
    let release = |retention: &str, operation: &str| {
        store_outcome(cap::release_retention(&p, retention, operation), |r| {
            opv(&r)
        })
    };
    let rel1 = st::new_operation();
    step("release R1", release(&r(1), &rel1));
    step("release R1 replay", release(&r(1), &rel1));
    step("release R1 again", release(&r(1), &st::new_operation()));
    for n in [2, 3, 4] {
        step(
            &format!("release R{n}"),
            release(&r(n), &st::new_operation()),
        );
    }
    step("release bad", release("ret-x", &st::new_operation()));
    step("release unknown", release(&r(99), &st::new_operation()));
    step("release bad op", release(&r(1), "op-x"));
    step(
        "protected",
        store_outcome(cap::protected_chunks(ws, &job), |set| strs(set.iter())),
    );
    step(
        "protected unknown job",
        store_outcome(cap::protected_chunks(ws, &ident("job", 99)), |set| {
            strs(set.iter())
        }),
    );
    step(
        "classify",
        store_outcome(cap::classify_files(ws), |items| {
            Value::Array(
                items
                    .iter()
                    .map(|(key, names)| Value::Array(vec![str_value(key), strs(names.iter())]))
                    .collect(),
            )
        }),
    );
    for n in [1, 2, 99] {
        step(
            &format!("consumer state {n}"),
            store_outcome(rep::consumer_state(ws, &ident("csm", n)), |s| {
                consumer_value(&s)
            }),
        );
        step(
            &format!("reached {n}"),
            store_outcome(
                w::read(ws, |c| rep::_reached(c, &ident("csm", n))),
                int_value,
            ),
        );
    }
    step(
        "consumer state bad",
        store_outcome(rep::consumer_state(ws, "csm-x"), |s| consumer_value(&s)),
    );
    for (gn, scope, extent) in [
        (1, "committed_prefix", 20),
        (1, "committed_prefix", 30),
        (1, "complete_capture", 20),
        (2, "complete_capture", 5),
        (2, "committed_prefix", 5),
        (4, "complete_capture", 0),
        (6, "committed_prefix", 0),
    ] {
        step(
            &format!("covered G{gn} {scope} {extent}"),
            store_outcome(
                cap::checkpoint_snapshot(ws, &job, &g(gn), None)
                    .and_then(|s| rep::_covered(&s, scope, extent)),
                |()| Value::Null,
            ),
        );
    }
    for gn in [5, 6, 1, 99] {
        let gid = g(gn);
        step(
            &format!("extraction state G{gn}"),
            store_outcome(ext::extraction_state(ws, &job, &gid), |s| {
                extraction_value(&s)
            }),
        );
        step(
            &format!("recovery metadata G{gn}"),
            store_outcome(
                w::read(ws, |c| ext::_recovery_metadata(c, &job, &gid)),
                |(a, b, c)| Value::Array(vec![str_value(&a), str_value(&b), str_value(&c)]),
            ),
        );
    }
    step(
        "extraction state bad",
        store_outcome(ext::extraction_state(ws, &job, "gen-x"), |s| {
            extraction_value(&s)
        }),
    );
    step(
        "recovery request G5",
        store_outcome(cap::checkpoint_snapshot(ws, &job, &g(5), None), |s| {
            ext::_recovery_request(&job, &g(5), Some(&k(6)), Some(&s), "qual")
        }),
    );
    step(
        "recovery request none",
        ok_value(ext::_recovery_request(&job, &g(5), None, None, "qual")),
    );
    for n in [1, 2, 99] {
        let sid = ident("stm", n);
        step(
            &format!("stream state {n}"),
            store_outcome(dlv::stream_state(ws, &sid), |s| stream_value(&s)),
        );
        step(
            &format!("stream facts {n}"),
            store_outcome(w::read(ws, |c| dlv::_stream(c, ws, &job, &sid)), |f| {
                stream_facts_value(&f)
            }),
        );
        step(
            &format!("stream ledger {n}"),
            store_outcome(
                w::read(ws, |c| {
                    Ok(Value::Array(vec![
                        int_value(dlv::_frontier(c, &sid)?),
                        Value::Array(
                            dlv::_unresolved(c, &sid)?
                                .into_iter()
                                .map(int_value)
                                .collect(),
                        ),
                        dlv::_latest_window(c, &sid)?.map_or(Value::Null, |x| {
                            Value::Array(vec![
                                int_value(x.ordinal),
                                str_value(&x.checkpoint),
                                str_value(&x.retention),
                                int_value(x.start),
                                int_value(x.stop),
                            ])
                        }),
                    ]))
                }),
                |v| v,
            ),
        );
    }
    step(
        "stream state bad",
        store_outcome(dlv::stream_state(ws, "stm-x"), |s| stream_value(&s)),
    );
    step(
        "released",
        store_outcome(
            w::read(ws, |c| {
                [1, 2, 3]
                    .iter()
                    .map(|n| dlv::_released(c, &r(*n)).map(Value::Bool))
                    .collect::<w::JobResult<Vec<_>>>()
            }),
            Value::Array,
        ),
    );
    for sink in ["sink", "sink2", "x"] {
        step(
            &format!("find stream {sink}"),
            store_outcome(dlv::find_stream(ws, &job, &g(1), sink, "ns", 1), |s| {
                s.as_deref().map_or(Value::Null, str_value)
            }),
        );
    }
    let retire = |stream: &str, operation: &str| {
        store_outcome(dlv::retire_stream(&p, stream, operation), |r| opv(&r))
    };
    step("retire 1", retire(&ident("stm", 1), &st::new_operation()));
    let rop = st::new_operation();
    step("retire 2", retire(&ident("stm", 2), &rop));
    step("retire 2 replay", retire(&ident("stm", 2), &rop));
    step(
        "retire 2 again",
        retire(&ident("stm", 2), &st::new_operation()),
    );
    step(
        "retire unknown",
        retire(&ident("stm", 99), &st::new_operation()),
    );
    step("retire bad", retire("stm-x", &st::new_operation()));
    step(
        "stream state 2 after",
        store_outcome(dlv::stream_state(ws, &ident("stm", 2)), |s| {
            stream_value(&s)
        }),
    );
    step("publisher final", revision(&p));
    p.close().unwrap();
    step(
        "retain closed",
        retain(&g(1), &purpose("x"), &st::new_operation(), None),
    );
    step("release closed", release(&r(1), &st::new_operation()));
    step(
        "frontier",
        ok_value(Value::Array(
            CAPTURE_RANGES
                .iter()
                .map(|r| int_value(cap::frontier(r)))
                .collect(),
        )),
    );
    step(
        "holes",
        ok_value(Value::Array(
            CAPTURE_RANGES
                .iter()
                .flat_map(|r| {
                    CAPTURE_ENDS
                        .iter()
                        .map(|e| ranges_value(&cap::holes(r, *e)))
                })
                .collect(),
        )),
    );
    step(
        "progress",
        ok_value(Value::Array(
            CAPTURE_RANGES
                .iter()
                .flat_map(|r| {
                    [None, Some(3), Some(12)]
                        .into_iter()
                        .map(|e| store_outcome(rep::_progress(r, e), int_value))
                })
                .collect(),
        )),
    );
    let members: [&[(i64, i64)]; 4] = [
        &[],
        &[(0, 10), (10, 20), (30, 40)],
        &[(0, 0), (0, 5)],
        &[(2, 4)],
    ];
    let slices = [
        (0, 0),
        (0, 5),
        (0, 20),
        (5, 15),
        (15, 20),
        (0, 40),
        (20, 30),
        (30, 40),
        (25, 35),
        (3, 3),
        (2, 4),
    ];
    step(
        "plan",
        ok_value(Value::Array(
            members
                .iter()
                .flat_map(|m| {
                    let m: Vec<cap::Member> = m
                        .iter()
                        .map(|(start, stop)| cap::Member {
                            chunk: "k".into(),
                            start: *start,
                            stop: *stop,
                            batches: 1,
                            file: "f".into(),
                            bytes: 1,
                            digest: "d".into(),
                            descriptor: "{}".into(),
                            attempt: "a".into(),
                        })
                        .collect();
                    slices
                        .iter()
                        .map(|(a, b)| {
                            store_outcome(rep::plan(&m, *a, *b), |p| {
                                Value::Array(
                                    p.iter()
                                        .map(|(i, o, n)| {
                                            Value::Array(vec![
                                                int_value(*i),
                                                int_value(*o),
                                                int_value(*n),
                                            ])
                                        })
                                        .collect(),
                                )
                            })
                        })
                        .collect::<Vec<_>>()
                })
                .collect(),
        )),
    );
    let positions: [&[i64]; 4] = [&[], &[3], &[0, 1, 2, 5], &[5, 0, 1, 7, 6]];
    step(
        "ranges",
        ok_value(Value::Array(
            positions
                .iter()
                .map(|p| ranges_value(&dlv::_ranges(p.iter().copied())))
                .collect(),
        )),
    );
    let purposes = [
        pyvalue::PyStr::from(""),
        pyvalue::PyStr::from("ok"),
        pyvalue::PyStr::from("a\nb"),
        pyvalue::PyStr::from("x".repeat(256)),
        pyvalue::PyStr::from("x".repeat(257)),
        pyvalue::PyStr::from("é".repeat(128)),
        pyvalue::PyStr::from("é".repeat(129)),
        pyvalue::PyStr::from_code_points([0xD800]).unwrap(),
        pyvalue::PyStr::from(" "),
    ];
    step(
        "purpose",
        ok_value(Value::Array(
            purposes
                .iter()
                .map(|x| store_outcome(dlv::_purpose(x), |()| Value::Null))
                .collect(),
        )),
    );
    step(
        "seconds",
        ok_value(Value::Array(
            [-5, 0, 1, 86400, 86401]
                .into_iter()
                .map(|x| store_outcome(dlv::_seconds(x), |()| Value::Null))
                .collect(),
        )),
    );
    let times = [
        r#"{"statement_time": "2026-01-01"}"#.to_owned(),
        "{}".to_owned(),
        "[]".to_owned(),
        "x".to_owned(),
        r#"{"statement_time": 5}"#.to_owned(),
        r#"{"statement_time": null}"#.to_owned(),
        format!("{}{}", "[".repeat(40), "]".repeat(40)),
        r#"{"statement_time":1,"statement_time":2}"#.to_owned(),
        r#"{"a": NaN, "statement_time": [1.5]}"#.to_owned(),
        String::new(),
    ];
    step(
        "recorded time",
        ok_value(Value::Array(
            times
                .iter()
                .map(|t| store_outcome(ext::recorded_time(t), |v| v))
                .collect(),
        )),
    );
    step(
        "segments",
        ok_value(Value::Array(
            members
                .iter()
                .flat_map(|m| {
                    let m: Vec<cap::Member> = m
                        .iter()
                        .map(|(start, stop)| cap::Member {
                            chunk: "k".into(),
                            start: *start,
                            stop: *stop,
                            batches: 1,
                            file: "f".into(),
                            bytes: 1,
                            digest: "d".into(),
                            descriptor: "{}".into(),
                            attempt: "a".into(),
                        })
                        .collect();
                    slices
                        .iter()
                        .map(|(a, b)| {
                            Value::Array(
                                ext::segments(&m, *a, *b)
                                    .into_iter()
                                    .map(|(kind, a, b, index)| {
                                        Value::Array(vec![
                                            str_value(kind),
                                            int_value(a),
                                            int_value(b),
                                            index.map_or(Value::Null, int_value),
                                        ])
                                    })
                                    .collect(),
                            )
                        })
                        .collect::<Vec<_>>()
                })
                .collect(),
        )),
    );
    for (gn, kn, an) in [
        (2, 3, 2),
        (1, 2, 1),
        (5, 6, 6),
        (5, 6, 11),
        (1, 2, 99),
        (99, 1, 1),
        (3, 4, 3),
        (6, 8, 10),
    ] {
        step(
            &format!("facts G{gn} K{kn} A{an}"),
            store_outcome(
                w::read(ws, |c| {
                    pubn::_facts(c, ws, &job, &g(gn), &k(kn), &ident("att", an))
                }),
                |f| {
                    Value::Array(vec![
                        facts_value(&f),
                        snapshot_value(&f.snapshot, ws),
                        eligibility_value(&f),
                    ])
                },
            ),
        );
    }
    // Closing rows past the store's 32 levels (R-REPAIR aee68173), then the row put back.
    let a2 = ident("att", 2);
    let nest = |n: usize| format!("{}{}", "[".repeat(n), "]".repeat(n));
    let dict = |n: usize| format!("{}{{}}{}", "{\"a\":".repeat(n - 1), "}".repeat(n - 1));
    for (since, table, column, shallow, deep) in [
        (2, "attempt_terminal", "outcome", dict(32), dict(33)),
        (6, "closing_observation", "failure", nest(32), nest(33)),
        (6, "closing_observation", "cleanup", nest(32), nest(33)),
    ] {
        if version < since {
            continue;
        }
        let kept: Option<String> = w::read(ws, |c| {
            Ok(c.query_row(
                &format!("SELECT {column} FROM {table} WHERE attempt = ?"),
                [&a2],
                |r| r.get(0),
            )?)
        })
        .unwrap();
        for (label, stored) in [("32", Some(shallow)), ("33", Some(deep)), ("kept", kept)] {
            w::write(ws, |c| {
                c.execute(
                    &format!("UPDATE {table} SET {column} = ? WHERE attempt = ?"),
                    rusqlite::params![stored, a2],
                )?;
                Ok(())
            })
            .unwrap();
            step(
                &format!("facts {column} {label}"),
                store_outcome(
                    w::read(ws, |c| pubn::_facts(c, ws, &job, &g(2), &k(3), &a2)),
                    |f| {
                        Value::Array(vec![
                            facts_value(&f),
                            snapshot_value(&f.snapshot, ws),
                            eligibility_value(&f),
                        ])
                    },
                ),
            );
        }
    }
    let one = |p: w::JobResult<Option<pubn::Publication>>| {
        store_outcome(p, |p| p.as_ref().map_or(Value::Null, publication_value))
    };
    for gn in [2, 1, 99] {
        step(
            &format!("publication G{gn}"),
            one(pubn::publication(ws, &job, &g(gn))),
        );
    }
    step(
        "publication bad job",
        one(pubn::publication(ws, "job-x", &g(2))),
    );
    let all = |p: w::JobResult<Vec<pubn::Publication>>| {
        store_outcome(p, |p| {
            Value::Array(p.iter().map(publication_value).collect())
        })
    };
    step("publications", all(pubn::publications(ws, &job)));
    step("publications bad job", all(pubn::publications(ws, "job-x")));
    log
}

use pietto_jobs::_project::project_job_publication as pubn;

fn publication_value(p: &pubn::Publication) -> Value {
    Value::Array(vec![
        str_value(&p.job),
        str_value(&p.generation),
        str_value(&p.binding),
        str_value(&p.checkpoint),
        int_value(p.extent),
        int_value(p.members),
        str_value(&p.contract),
        str_value(&p.scheme),
        str_value(&p.closing),
        str_value(&p.retention),
        str_value(&p.descriptor),
        str_value(&p.operation),
        int_value(p.publisher_epoch),
        str_value(&p.publisher_instance),
        str_value(&p.integrity),
    ])
}

fn facts_value(f: &pubn::Facts) -> Value {
    let opt_int = |v: Option<i64>| v.map_or(Value::Null, int_value);
    Value::Array(vec![
        str_value(&f.route),
        str_value(&f.binding),
        str_value(&f.kind),
        str_value(&f.checkpoint),
        str_value(&f.closing),
        str_value(&f.binding_reference),
        opt_str(&f.terminal),
        f.outcome.clone().unwrap_or(Value::Null),
        f.observation.as_ref().map_or(Value::Null, |o| {
            Value::Array(vec![
                Value::Bool(o.closed),
                int_value(o.rows),
                o.failure.clone(),
                o.cleanup.clone(),
            ])
        }),
        opt_str(&f.basis),
        f.end.as_ref().map_or(Value::Null, |(observed, source)| {
            Value::Array(vec![int_value(*observed), str_value(source)])
        }),
        Value::Bool(f.reconciled),
        opt_str(&f.end_checkpoint),
        strs(f.predecessor.iter()),
        Value::Array(
            f.members
                .iter()
                .map(|(chunk, start, stop, attempt)| {
                    Value::Array(vec![
                        str_value(chunk),
                        int_value(*start),
                        int_value(*stop),
                        str_value(attempt),
                    ])
                })
                .collect(),
        ),
        ranges_value(&f.ranges),
        opt_str(&f.latest),
        opt_int(f.known),
        opt_int(f.extent),
        int_value(f.open),
        Value::Bool(f.published),
    ])
}

/// The dump's `eligibility_value`: the refusal codes, or the exception text.
fn eligibility_value(f: &pubn::Facts) -> Value {
    match pubn::eligibility(f) {
        Ok(codes) => Value::Array(codes.into_iter().map(str_value).collect()),
        Err(w::JobError::Py(e)) if e.kind == pyvalue::PyErrorKind::KitUnsupported => {
            str_value(&e.message)
        }
        Err(other) => str_value(&other.to_string()),
    }
}

/// `facts_value` read back into `Facts` (an absent snapshot: eligibility never reads it).
fn facts_from(value: &Value) -> pubn::Facts {
    let Value::Array(f) = value else { panic!() };
    let opt_s = |v: &Value| (*v != Value::Null).then(|| s(v));
    let opt_i = |v: &Value| (*v != Value::Null).then(|| int(v));
    let items = |v: &Value| match v {
        Value::Array(items) => items.clone(),
        other => panic!("{other:?}"),
    };
    pubn::Facts {
        route: s(&f[0]),
        binding: s(&f[1]),
        kind: s(&f[2]),
        checkpoint: s(&f[3]),
        closing: s(&f[4]),
        binding_reference: s(&f[5]),
        terminal: opt_s(&f[6]),
        outcome: (f[7] != Value::Null).then(|| f[7].clone()),
        observation: (f[8] != Value::Null).then(|| {
            let o = items(&f[8]);
            pubn::Observation {
                closed: o[0] == Value::Bool(true),
                rows: int(&o[1]),
                failure: o[2].clone(),
                cleanup: o[3].clone(),
            }
        }),
        basis: opt_s(&f[9]),
        end: (f[10] != Value::Null).then(|| {
            let e = items(&f[10]);
            (int(&e[0]), s(&e[1]))
        }),
        reconciled: f[11] == Value::Bool(true),
        end_checkpoint: opt_s(&f[12]),
        predecessor: items(&f[13]).iter().map(s).collect(),
        members: items(&f[14])
            .iter()
            .map(|m| {
                let m = items(m);
                (s(&m[0]), int(&m[1]), int(&m[2]), s(&m[3]))
            })
            .collect(),
        ranges: items(&f[15])
            .iter()
            .map(|r| {
                let r = items(r);
                (int(&r[0]), int(&r[1]))
            })
            .collect(),
        latest: opt_s(&f[16]),
        known: opt_i(&f[17]),
        extent: opt_i(&f[18]),
        open: int(&f[19]),
        published: f[20] == Value::Bool(true),
        snapshot: Default::default(),
    }
}

#[test]
fn capture_matches_the_oracle() {
    let base = Path::new(env!("CARGO_TARGET_TMPDIR")).join("cross-capture");
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir(&base).unwrap();
    std::fs::set_permissions(&base, std::fs::Permissions::from_mode(0o700)).unwrap();
    let live = live_or_recorded("capture", &base);
    let run = |args: &[&str]| {
        let Some((python, script)) = &live else {
            return;
        };
        let output = Command::new(python)
            .arg("-I")
            .arg(script)
            .args(args)
            .env_clear()
            .env("LANG", "C.UTF-8")
            .env("PYTHONHASHSEED", "0")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    };
    let path = |name: &str| base.join(name).to_string_lossy().into_owned();
    run(&["fixture", &path("fixture.json")]);
    let fixture = parse(&std::fs::read_to_string(path("fixture.json")).unwrap());
    run(&["eligibility", &path("eligibility.json")]);
    let Value::Array(cases) = parse(&std::fs::read_to_string(path("eligibility.json")).unwrap())
    else {
        panic!()
    };
    let mut eligible = 0;
    for case in &cases {
        let Value::Array(case) = case else { panic!() };
        let facts = facts_from(&case[0]);
        assert_eq!(
            dumped(&facts_value(&facts)),
            dumped(&case[0]),
            "facts round trip"
        );
        let ours = eligibility_value(&facts);
        if dumped(&ours) == dumped(&case[1]) {
            eligible += 1;
        } else {
            eprintln!(
                "DIFF eligibility {}\n  oracle: {}\n  rust:   {}",
                dumped(&case[0]),
                dumped(&case[1]),
                dumped(&ours)
            );
        }
    }
    eprintln!("eligibility: {eligible}/{}", cases.len());
    let formats = [
        w::FORMAT,
        w::FORMAT_V2,
        w::FORMAT_V3,
        w::FORMAT_V4,
        w::FORMAT_V5,
        w::FORMAT_V6,
        w::FORMAT_V7,
    ];
    let (mut equal, mut total) = (0, 0);
    for (index, format) in formats.into_iter().enumerate() {
        let version = index as i64 + 1;
        let create = |name: &str| {
            let (r, parent, n) = w::_canonical_root(&path(name)).unwrap();
            let ws = w::_create_profiled(
                r.clone(),
                parent,
                n,
                w::DEFAULT_BUDGET,
                5.0,
                format,
                profile(),
            )
            .unwrap();
            let identity = ws.identity.clone();
            ws.close().unwrap();
            (r, identity)
        };
        let (oracle_root, oracle_identity) = create(&format!("oracle-v{version}"));
        let (rust_root, rust_identity) = create(&format!("rust-v{version}"));
        let out = path(&format!("oracle-v{version}.json"));
        run(&[
            "scenario",
            &oracle_root,
            &oracle_identity,
            &version.to_string(),
            &out,
        ]);
        let Value::Array(oracle_log) = parse(&std::fs::read_to_string(&out).unwrap()) else {
            panic!()
        };
        let ws = Arc::new(
            w::_open_checked(rust_root.clone(), &rust_identity, 5.0, |_| Ok(profile())).unwrap(),
        );
        let rust_log = capture_scenario(&ws, &fixture, version);
        ws.close().unwrap();
        assert_eq!(oracle_log.len(), rust_log.len(), "v{version} step counts");
        let (mut seen_o, mut seen_r) = (Vec::new(), Vec::new());
        for (entry, (name, value)) in oracle_log.iter().zip(&rust_log) {
            let Value::Array(entry) = entry else { panic!() };
            let expected = normalize(&entry[1], &mut seen_o);
            let actual = normalize(value, &mut seen_r);
            total += 1;
            if s(&entry[0]) == *name && dumped(&expected) == dumped(&actual) {
                equal += 1;
            } else {
                eprintln!(
                    "DIFF v{version} {name}\n  oracle: {}\n  rust:   {}",
                    dumped(&expected),
                    dumped(&actual)
                );
            }
        }
    }
    eprintln!("capture scenario: {equal}/{total}");
    assert!(equal == total && eligible == cases.len(), "divergences");
}

use pietto_jobs::_project::project_job_delivery as dlv;
use pietto_jobs::_project::project_job_replay as rep;

fn pairs3(items: &[(String, i64, i64)]) -> Value {
    Value::Array(
        items
            .iter()
            .map(|(a, b, c)| Value::Array(vec![str_value(a), int_value(*b), int_value(*c)]))
            .collect(),
    )
}

fn consumer_value(s: &rep::ConsumerState) -> Value {
    Value::Array(vec![
        str_value(&s.consumer),
        str_value(&s.job),
        str_value(&s.generation),
        str_value(&s.checkpoint),
        str_value(&s.binding),
        str_value(&s.retention),
        Value::Bool(s.released),
        str_value(&s.scope),
        int_value(s.extent),
        str_value(&s.purpose),
        s.not_after.map_or(Value::Null, int_value),
        int_value(s.position),
        ranges_value(&s.acknowledged),
        pairs3(&s.sessions),
        Value::Array(
            s.issued
                .iter()
                .map(|(i, session, start, stop, acked)| {
                    Value::Array(vec![
                        str_value(i),
                        str_value(session),
                        int_value(*start),
                        int_value(*stop),
                        Value::Bool(*acked),
                    ])
                })
                .collect(),
        ),
    ])
}

fn stream_value(s: &dlv::StreamState) -> Value {
    Value::Array(vec![
        str_value(&s.stream),
        str_value(&s.job),
        str_value(&s.generation),
        str_value(&s.sink),
        str_value(&s.namespace),
        int_value(s.epoch),
        str_value(&s.retention),
        Value::Bool(s.retired),
        int_value(s.position),
        ranges_value(&s.observed),
        ranges_value(&s.unresolved),
        Value::Array(
            s.windows
                .iter()
                .map(|(o, k, r, a, b, released)| {
                    Value::Array(vec![
                        int_value(*o),
                        str_value(k),
                        str_value(r),
                        int_value(*a),
                        int_value(*b),
                        Value::Bool(*released),
                    ])
                })
                .collect(),
        ),
        pairs3(&s.sessions),
        Value::Array(
            s.issuances
                .iter()
                .map(|(i, session, window, delivery, a, b)| {
                    Value::Array(vec![
                        str_value(i),
                        str_value(session),
                        window.map_or(Value::Null, int_value),
                        delivery.as_deref().map_or(Value::Null, str_value),
                        int_value(*a),
                        int_value(*b),
                    ])
                })
                .collect(),
        ),
    ])
}

fn stream_facts_value(f: &dlv::StreamFacts) -> Value {
    Value::Array(vec![
        str_value(&f.identity),
        str_value(&f.workspace),
        str_value(&f.job),
        str_value(&f.generation),
        str_value(&f.binding),
        str_value(&f.route),
        str_value(&f.contract),
        str_value(&f.scheme),
        str_value(&f.layout),
        str_value(&f.sink),
        str_value(&f.namespace),
        int_value(f.epoch),
        str_value(&f.retention),
    ])
}

use pietto_jobs::_project::project_job_extraction as ext;

fn extraction_value(s: &ext::ExtractionState) -> Value {
    let oi = |v: Option<i64>| v.map_or(Value::Null, int_value);
    let os = |v: &Option<String>| v.as_deref().map_or(Value::Null, str_value);
    Value::Array(vec![
        str_value(&s.job),
        str_value(&s.generation),
        str_value(&s.attempt),
        os(&s.checkpoint),
        int_value(s.frontier),
        ranges_value(&s.committed),
        ranges_value(&s.holes),
        oi(s.known),
        Value::Bool(s.complete_coverage),
        Value::Array(
            s.continuations
                .iter()
                .map(|c| {
                    Value::Array(vec![
                        str_value(&c.0),
                        os(&c.1),
                        int_value(c.2),
                        int_value(c.3),
                        int_value(c.4),
                        int_value(c.5),
                        oi(c.6),
                        oi(c.7),
                        oi(c.8),
                        os(&c.9),
                        os(&c.10),
                        os(&c.11),
                    ])
                })
                .collect(),
        ),
    ])
}

use pietto_exec::_project::project_execution::ExecutionLimits;
use pietto_jobs::_project::project_public_jobs as pj;

/// The runtime's opener: the public, qualified one.
/// The scenarios' `NativeSource` access (Python passes `None`; no unit reaches an owner).
fn no_access() -> pietto_exec::py::PostgresAccessOrMySQLAccess {
    pietto_exec::py::PostgresAccessOrMySQLAccess::PostgresAccess(Arc::new(
        pietto_exec::_project::project_execution::PostgresAccess {
            host: String::new(),
            port: 0,
            database: String::new(),
            user: String::new(),
            password: String::new(),
            sslmode: String::new(),
            ca_file: None,
        },
    ))
}

fn runtime_opener(root: &str, identity: &str, busy: w::Number) -> w::JobResult<w::Workspace> {
    open_profiled(root, identity, busy)
}

fn policy_value(p: &rt::Policy) -> Value {
    Value::Array(
        [
            p.connections,
            p.workers,
            p.queue,
            p.memory,
            p.durable,
            p.operations,
            p.overtakes,
        ]
        .into_iter()
        .map(int_value)
        .collect(),
    )
}

fn opt_text(value: &Option<String>) -> Value {
    value.as_deref().map_or(Value::Null, str_value)
}

fn unit_value(u: &rt::UnitState) -> Value {
    assert!(u.cancel.1.is_none(), "no native owner exists yet");
    Value::Array(vec![
        str_value(&u.handle),
        str_value(&u.mode),
        str_value(&u.job),
        str_value(&u.generation),
        str_value(&u.state),
        opt_text(&u.activity),
        opt_text(&u.limiting),
        opt_text(&u.terminal),
        opt_text(&u.failure),
        Value::Array(vec![Value::Bool(u.cancel.0), Value::Null]),
        str_value(&u.durable_cancel),
        str_value(&u.settlement),
        Value::Array(
            u.counters
                .iter()
                .map(|(k, v)| Value::Array(vec![str_value(k), int_value(*v)]))
                .collect(),
        ),
        Value::Array(u.events.iter().map(|(_, kind)| str_value(kind)).collect()),
    ])
}

fn admission_value(a: &rt::Admission) -> Value {
    Value::Array(vec![
        str_value(&a.identity),
        str_value(&a.workspace),
        str_value(&a.job),
        int_value(a.runtime),
        str_value(&a.mode),
        int_value(a.durable),
    ])
}

fn admission_fact_value(f: &rt::AdmissionFact) -> Value {
    Value::Array(vec![
        str_value(&f.identity),
        str_value(&f.job),
        int_value(f.runtime),
        str_value(&f.mode),
        str_value(&f.vector),
        int_value(f.durable),
        int_value(f.operations),
        int_value(f.claimed),
        f.settlement
            .as_ref()
            .map_or(Value::Null, |(runtime, kind, claimed)| {
                Value::Array(vec![
                    int_value(*runtime),
                    str_value(kind),
                    int_value(*claimed),
                ])
            }),
    ])
}

fn cancel_value(reply: &rt::CancelReply) -> Value {
    let pair = |k: &str, v: Value| Value::Array(vec![str_value(k), v]);
    match reply {
        rt::CancelReply::Late { requested } => Value::Array(vec![
            pair("requested", Value::Bool(*requested)),
            pair("late", Value::Bool(true)),
        ]),
        rt::CancelReply::Accepted { signal } => {
            assert!(signal.is_none(), "no native owner exists yet");
            Value::Array(vec![
                pair("requested", Value::Bool(true)),
                pair("late", Value::Bool(false)),
                pair("signal", Value::Null),
            ])
        }
    }
}

fn close_value(report: &rt::CloseReport) -> Value {
    Value::Array(vec![
        Value::Array(report.unjoined.iter().map(|n| str_value(n)).collect()),
        Value::Array(
            report
                .units
                .iter()
                .map(|(h, u)| Value::Array(vec![str_value(h), unit_value(u)]))
                .collect(),
        ),
        opt_text(&report.control_failure),
    ])
}

/// Rows of one query as dump values.
fn rows_value(ws: &w::Workspace, sql: &str) -> w::JobResult<Value> {
    w::read(ws, |c| {
        let mut statement = c.prepare(sql)?;
        let width = statement.column_count();
        let rows = statement
            .query_map([], |r| {
                (0..width)
                    .map(|i| r.get::<_, rusqlite::types::Value>(i))
                    .collect::<rusqlite::Result<Vec<_>>>()
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(Value::Array(
            rows.iter()
                .map(|row| Value::Array(row.iter().map(sql_value).collect()))
                .collect(),
        ))
    })
}

/// `tools/jobs/runtime_dump.py scenario`, step for step.
fn runtime_scenario(root: &str, identity: &str, fixture: &Value) -> Vec<(String, Value)> {
    let mut log: Vec<(String, Value)> = Vec::new();
    let ident = |kind: &str, n: u32| format!("{kind}-{n:032x}");
    let (j1, j2, generation) = (ident("job", 1), ident("job", 2), ident("gen", 1));
    let mib = rt::MIB;
    let mut step = |name: &str, value: Value| log.push((name.to_owned(), value));
    let ws = Arc::new(runtime_opener(root, identity, w::Number::Float(5.0)).unwrap());
    let Value::Array(statements) = get(fixture, "sql") else {
        panic!()
    };
    w::write(&ws, |c| {
        for statement in statements {
            let Value::Array(statement) = statement else {
                panic!()
            };
            let Value::Array(params) = &statement[1] else {
                panic!()
            };
            c.execute(
                &s(&statement[0]),
                rusqlite::params_from_iter(params.iter().map(sql_param)),
            )?;
        }
        Ok(())
    })
    .unwrap();
    let capacity = |step: &mut dyn FnMut(&str, Value), name: &str| {
        let result = pj::_runtime_capacity(root, identity, runtime_opener);
        let pair = result.as_ref().ok().copied();
        step(
            name,
            store_outcome(result, |(b, a)| {
                Value::Array(vec![int_value(b), int_value(a)])
            }),
        );
        pair.expect("capacity")
    };
    let (budget, available) = capacity(&mut step, "capacity");
    step(
        "policy_for",
        ok_value(policy_value(&pj::policy_for(budget, available))),
    );
    step(
        "policy_for small",
        ok_value(policy_value(&pj::policy_for(w::CONTROL_RESERVE + 3, 7))),
    );
    step(
        "policy_for odd",
        ok_value(policy_value(&pj::policy_for(w::CONTROL_RESERVE - 3, 7))),
    );
    let policy = rt::Policy {
        workers: 2,
        memory: 64 * mib,
        queue: 2,
        overtakes: 1,
        operations: 10000,
        ..Default::default()
    };
    let open = |p: &rt::Policy| {
        rt::_open_runtime(root, identity, p, w::Number::Float(5.0), runtime_opener)
    };
    step(
        "open bad policy",
        store_outcome(
            open(&rt::Policy {
                connections: 0,
                ..Default::default()
            }),
            |r| str_value(&r.__repr__()),
        ),
    );
    let opened = open(&policy).unwrap();
    step(
        "open",
        ok_value(Value::Array(vec![
            str_value(&opened.__repr__()),
            policy_value(&opened.policy),
            int_value(opened.owner.epoch),
        ])),
    );
    step(
        "open busy",
        store_outcome(open(&policy), |r| str_value(&r.__repr__())),
    );
    let unit = |mode: &str, job: &str| rt::Unit::new(mode, root, identity, job, &generation, None);
    let source = |route: &str, batch: i64| {
        Some(Arc::new(rt::NativeSource {
            route: route.to_owned(),
            access: no_access(),
            verify: pietto_exec::_project::project_execution::Verify::Trust,
            schemas: Vec::new(),
            limits: ExecutionLimits {
                batch_bytes: batch,
                ..Default::default()
            },
            isolation: "stable".to_owned(),
            refinement: None,
            live_r2: None,
            witness: None,
            clock: None,
            supported: Vec::new(),
        }))
    };
    let refusals: Vec<(&str, rt::Unit)> = vec![
        (
            "foreign root",
            rt::Unit {
                root: format!("{root}/x"),
                ..unit("REPLAY", &j1)
            },
        ),
        (
            "foreign workspace",
            rt::Unit {
                workspace: ident("ws", 9),
                ..unit("REPLAY", &j1)
            },
        ),
        ("bad job", unit("REPLAY", "job-x")),
        (
            "bad generation",
            rt::Unit {
                generation: "gen-x".into(),
                ..unit("REPLAY", &j1)
            },
        ),
        (
            "seconds 0",
            rt::Unit {
                seconds: 0,
                ..unit("REPLAY", &j1)
            },
        ),
        (
            "seconds over",
            rt::Unit {
                seconds: 86401,
                ..unit("REPLAY", &j1)
            },
        ),
        ("mode", unit("NOPE", &j1)),
        (
            "operations 0",
            rt::Unit {
                operations: 0,
                ..unit("REPLAY", &j1)
            },
        ),
        (
            "operations over",
            rt::Unit {
                operations: 65537,
                ..unit("REPLAY", &j1)
            },
        ),
        (
            "operations policy",
            rt::Unit {
                operations: 20000,
                ..unit("REPLAY", &j1)
            },
        ),
        (
            "replay durable",
            rt::Unit {
                durable: 1,
                ..unit("REPLAY", &j1)
            },
        ),
        (
            "publish durable",
            rt::Unit {
                durable: -1,
                ..unit("PUBLISH", &j1)
            },
        ),
        ("capture no source", unit("CAPTURE", &j1)),
        (
            "capture batch 0",
            rt::Unit {
                source: source("postgres_rows", 0),
                ..unit("CAPTURE", &j1)
            },
        ),
        (
            "capture durable",
            rt::Unit {
                source: source("postgres_rows", mib),
                durable: -1,
                ..unit("CAPTURE", &j1)
            },
        ),
        (
            "capture memory",
            rt::Unit {
                source: source("postgres_rows", 32 * mib),
                ..unit("CAPTURE", &j1)
            },
        ),
        (
            "relay memory",
            rt::Unit {
                source: source("postgres_rows", 9 * mib),
                ..unit("RELAY", &j1)
            },
        ),
        (
            "capture durable policy",
            rt::Unit {
                source: source("postgres_rows", mib),
                durable: 65 * mib,
                ..unit("CAPTURE", &j1)
            },
        ),
        (
            "capture route",
            rt::Unit {
                source: source("nope", mib),
                ..unit("CAPTURE", &j1)
            },
        ),
        (
            "recover route",
            rt::Unit {
                source: source("sqlite", mib),
                ..unit("RECOVER", &j1)
            },
        ),
    ];
    for (name, u) in refusals {
        step(
            &format!("submit {name}"),
            store_outcome(opened.submit(Arc::new(u)), |h| str_value(&h)),
        );
    }
    let probe = ws;
    let g1 = opened.grant(&j1, Arc::new(unit("PUBLISH", &j1))).unwrap();
    step("grant", ok_value(admission_value(&g1)));
    step(
        "grant state",
        store_outcome(opened.query(&g1.identity), |u| unit_value(&u)),
    );
    step(
        "admitted",
        store_outcome(rt::admitted(&g1, &probe, &j1), |a| {
            Value::Bool(Arc::ptr_eq(a, &g1))
        }),
    );
    step(
        "admitted other job",
        store_outcome(rt::admitted(&g1, &probe, &j2), |a| {
            Value::Bool(Arc::ptr_eq(a, &g1))
        }),
    );
    let admission = |r: w::JobResult<Arc<rt::Admission>>| store_outcome(r, |a| admission_value(&a));
    step(
        "grant capacity",
        admission(opened.grant(&j1, Arc::new(unit("REPLAY", &j1)))),
    );
    step(
        "grant unknown job",
        admission(opened.grant(&ident("job", 9), Arc::new(unit("PUBLISH", &j1)))),
    );
    step(
        "grant bad unit",
        admission(opened.grant(&j1, Arc::new(unit("NOPE", &j1)))),
    );
    let held = st::claim_publisher(&probe, &j2, &st::new_operation()).unwrap();
    let settled = |handle: &str| {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while opened.query(handle).unwrap().state == "QUEUED"
            && std::time::Instant::now() < deadline
        {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        store_outcome(opened.query(handle), |u| unit_value(&u))
    };
    let unit_of = |r: w::JobResult<rt::UnitState>| store_outcome(r, |u| unit_value(&u));
    let h_replay = opened.submit(Arc::new(unit("REPLAY", &j2))).unwrap();
    step("replay waits", settled(&h_replay));
    let h_pub = opened.submit(Arc::new(unit("PUBLISH", &j2))).unwrap();
    step("publish overtakes", unit_of(opened.wait(&h_pub, 10.0)));
    step("replay overtaken", unit_of(opened.query(&h_replay)));
    let h_pub2 = opened.submit(Arc::new(unit("PUBLISH", &j2))).unwrap();
    step("publish bound", settled(&h_pub2));
    step(
        "queue full",
        store_outcome(opened.submit(Arc::new(unit("PUBLISH", &j2))), |h| {
            str_value(&h)
        }),
    );
    step(
        "cancel queued",
        store_outcome(opened.cancel(&h_pub2), |r| cancel_value(&r)),
    );
    step("cancelled queued", unit_of(opened.wait(&h_pub2, 10.0)));
    step(
        "cancel late",
        store_outcome(opened.cancel(&h_pub2), |r| cancel_value(&r)),
    );
    let h_dead = opened
        .submit(Arc::new(rt::Unit {
            seconds: 1,
            ..unit("PUBLISH", &j2)
        }))
        .unwrap();
    step("deadline", unit_of(opened.wait(&h_dead, 10.0)));
    let fact = |r: w::JobResult<rt::AdmissionFact>| store_outcome(r, |f| admission_fact_value(&f));
    step("release", fact(opened.release(&g1)));
    step("release state", unit_of(opened.query(&g1.identity)));
    step("release again", fact(opened.release(&g1)));
    step(
        "admitted released",
        store_outcome(rt::admitted(&g1, &probe, &j1), |a| {
            Value::Bool(Arc::ptr_eq(a, &g1))
        }),
    );
    step("replay fails", unit_of(opened.wait(&h_replay, 10.0)));
    let h_unknown = opened
        .submit(Arc::new(unit("PUBLISH", &ident("job", 9))))
        .unwrap();
    step("admission refused", unit_of(opened.wait(&h_unknown, 10.0)));
    step("query unknown", unit_of(opened.query(&ident("adm", 99))));
    let taken =
        |r: w::JobResult<Option<Arc<pietto_jobs::_project::project_job_replay::Delivery>>>| {
            store_outcome(r, |d| {
                assert!(d.is_none());
                Value::Null
            })
        };
    step("take ended", taken(opened.take(&h_replay, 0.01)));
    step("take unknown", taken(opened.take(&ident("adm", 99), 0.01)));
    step(
        "resume",
        store_outcome(opened.resume(&h_replay), |()| Value::Null),
    );
    step(
        "wait activity",
        unit_of(opened.wait_activity(&h_replay, "STEPPING", 0.01)),
    );
    step("wait short", unit_of(opened.wait(&h_replay, -1.0)));
    let rows = |r: w::JobResult<Vec<(String, i64)>>| {
        store_outcome(r, |rows| {
            Value::Array(
                rows.iter()
                    .map(|(a, c)| Value::Array(vec![str_value(a), int_value(*c)]))
                    .collect(),
            )
        })
    };
    step("reconcile", rows(opened.reconcile()));
    step(
        "collect",
        store_outcome(
            opened.collect(gc::MAX_MEMBERS, gc::MAX_BYTES, gc::MAX_GENERATIONS),
            |r| report_value(&r),
        ),
    );
    held.close().unwrap();
    step("close", ok_value(close_value(&opened.close(60.0))));
    step(
        "submit closed",
        store_outcome(opened.submit(Arc::new(unit("PUBLISH", &j1))), |h| {
            str_value(&h)
        }),
    );
    step(
        "grant closed",
        admission(opened.grant(&j1, Arc::new(unit("PUBLISH", &j1)))),
    );
    step("close again", ok_value(close_value(&opened.close(60.0))));
    let opened2 = open(&policy).unwrap();
    step(
        "reopen",
        ok_value(Value::Array(vec![
            str_value(&opened2.__repr__()),
            int_value(opened2.owner.epoch),
        ])),
    );
    let g2 = opened2.grant(&j1, Arc::new(unit("PUBLISH", &j1))).unwrap();
    step("grant 2", ok_value(admission_value(&g2)));
    step("close granted", ok_value(close_value(&opened2.close(60.0))));
    let opened3 = open(&policy).unwrap();
    step("reconcile earlier", rows(opened3.reconcile()));
    step("reconcile earlier again", rows(opened3.reconcile()));
    step("release foreign", fact(opened3.release(&g2)));
    let h3 = opened3
        .submit(Arc::new(unit("PUBLISH", &ident("job", 9))))
        .unwrap();
    opened3.wait(&h3, 10.0).unwrap();
    let pending = pj::PendingClose::new(Arc::clone(&opened3), &h3);
    let pending_value = |r: w::JobResult<Option<rt::UnitState>>| {
        store_outcome(r, |u| u.as_ref().map_or(Value::Null, unit_value))
    };
    step("pending close", pending_value(pending.close()));
    step("pending close again", pending_value(pending.close()));
    let public = |r: w::JobResult<(rt::UnitState, Option<pj::PendingClose>)>| {
        store_outcome(r, |(u, p)| {
            Value::Array(vec![unit_value(&u), Value::Bool(p.is_some())])
        })
    };
    let limits = |seconds: f64| ExecutionLimits {
        seconds,
        ..Default::default()
    };
    // pj::capture and its siblings over the test opener: the same units through `_unit_run`.
    let run = |waiting: &str, unit: &dyn Fn(&rt::Policy) -> w::JobResult<rt::Unit>| {
        pj::_unit_run(root, identity, waiting, unit, runtime_opener)
    };
    let native = |route: &str, seconds: f64| {
        source(route, mib).map(|s| {
            Arc::new(rt::NativeSource {
                limits: limits(seconds),
                ..Arc::into_inner(s).unwrap()
            })
        })
    };
    let capture = |policy: &rt::Policy, route: &str, seconds: f64, extraction: bool| {
        Ok(rt::Unit {
            seconds: pj::_ceil_seconds(seconds)?,
            source: native(route, seconds),
            durable: policy.durable,
            operations: policy.operations,
            extraction,
            ..unit("CAPTURE", &j1)
        })
    };
    step(
        "public capture route",
        public(run("WAITING_FOR_CLEANUP", &|p| {
            capture(p, "nope", 20.0, false)
        })),
    );
    step(
        "public capture nan",
        public(run("WAITING_FOR_CLEANUP", &|p| {
            capture(p, "postgres_rows", f64::NAN, false)
        })),
    );
    step(
        "public relay inf",
        public(run("WAITING_FOR_DOWNSTREAM", &|policy| {
            Ok(rt::Unit {
                seconds: pj::_ceil_seconds(f64::INFINITY)?,
                source: native("postgres_rows", f64::INFINITY),
                durable: policy.durable,
                operations: policy.operations,
                rows: 1,
                purpose: "p".into(),
                batch_rows: 1,
                ..unit("RELAY", &j1)
            })
        })),
    );
    let recover = |policy: &rt::Policy, seconds: i64| {
        Ok(rt::Unit {
            seconds,
            source: native("sqlite", 20.0),
            durable: policy.durable,
            operations: policy.operations,
            purpose: "p".into(),
            ..unit("RECOVER", &j1)
        })
    };
    step(
        "public recover route",
        public(run("WAITING_FOR_CLEANUP", &|p| recover(p, 5))),
    );
    step(
        "public recover seconds",
        public(run("WAITING_FOR_CLEANUP", &|p| recover(p, 0))),
    );
    step(
        "public capture_recoverable route",
        public(run("WAITING_FOR_CLEANUP", &|p| {
            capture(p, "nope", 0.2, true)
        })),
    );
    for x in [0.0, 0.2, -5.5, 1.0, 2.0000001, 86400.5] {
        let name = format!("ceil {}", pyvalue::float::repr(x));
        step(&name, store_outcome(pj::_ceil_seconds(x), int_value));
    }
    capacity(&mut step, "capacity after");
    step(
        "admissions",
        store_outcome(
            rows_value(
                &probe,
                "SELECT job, runtime, mode, vector, durable, operations FROM admission ORDER BY runtime, job, mode, vector",
            ),
            |v| v,
        ),
    );
    step(
        "settlements",
        store_outcome(
            rows_value(
                &probe,
                "SELECT runtime, kind, claimed FROM admission_settlement ORDER BY runtime, kind",
            ),
            |v| v,
        ),
    );
    step(
        "owners",
        store_outcome(
            rows_value(
                &probe,
                "SELECT epoch, instance, policy FROM runtime_owner ORDER BY epoch",
            ),
            |v| v,
        ),
    );
    // Pietto 42f5c674: the control lane's first open fails while two units are queued.
    step("close 3", ok_value(close_value(&opened3.close(60.0))));
    let opened4 = rt::_open_runtime(
        root,
        identity,
        &policy,
        w::Number::Float(5.0),
        control_gated_opener,
    )
    .unwrap();
    let h_a = opened4.submit(Arc::new(unit("PUBLISH", &j2))).unwrap();
    let h_b = opened4.submit(Arc::new(unit("REPLAY", &j1))).unwrap();
    step("control queued a", unit_of(opened4.query(&h_a)));
    step("control queued b", unit_of(opened4.query(&h_b)));
    {
        let (lock, cond) = &CONTROL_GATE;
        lock.lock().unwrap().1 = true;
        cond.notify_all();
    }
    step("control failed a", unit_of(opened4.wait(&h_a, 10.0)));
    step("control failed b", unit_of(opened4.wait(&h_b, 10.0)));
    step(
        "control submit",
        store_outcome(opened4.submit(Arc::new(unit("PUBLISH", &j1))), |h| {
            str_value(&h)
        }),
    );
    step(
        "control grant",
        admission(opened4.grant(&j1, Arc::new(unit("PUBLISH", &j1)))),
    );
    step("control close", ok_value(close_value(&opened4.close(60.0))));
    // Pietto bae16d65: a unit re-queued for STORE_LIMIT returns its second reservation.
    let big = rt::Policy {
        workers: 4,
        memory: 64 * mib,
        queue: 2,
        overtakes: 1,
        operations: 3 * 65536,
        ..Default::default()
    };
    let wide = |mode: &str, job: &str| rt::Unit {
        operations: 65536,
        ..unit(mode, job)
    };
    let opened5 = open(&big).unwrap();
    for n in 0..3 {
        step(
            &format!("store grant {n}"),
            admission(opened5.grant(&j1, Arc::new(wide("PUBLISH", &j1)))),
        );
    }
    step("store close 5", ok_value(close_value(&opened5.close(60.0))));
    let opened6 = open(&big).unwrap();
    let h_s = opened6.submit(Arc::new(wide("PUBLISH", &j2))).unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while opened6.query(&h_s).unwrap().terminal.is_none()
        && opened6.query(&h_s).unwrap().state != "WAITING_FOR_ADMISSION"
        && std::time::Instant::now() < deadline
    {
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    step("store waits", unit_of(opened6.query(&h_s)));
    step("store reconcile", rows(opened6.reconcile()));
    step("store readmitted", unit_of(opened6.wait(&h_s, 10.0)));
    let used = opened6._used();
    step(
        "store used",
        ok_value(Value::Array(
            [
                used.connections,
                used.workers,
                used.memory,
                used.durable,
                used.operations,
            ]
            .into_iter()
            .map(int_value)
            .collect(),
        )),
    );
    step("store close", ok_value(close_value(&opened6.close(60.0))));
    probe.close().unwrap();
    log
}

/// (opens so far, released): the control lane's open (the second) waits for the release.
static CONTROL_GATE: (std::sync::Mutex<(usize, bool)>, std::sync::Condvar) =
    (std::sync::Mutex::new((0, false)), std::sync::Condvar::new());

fn control_gated_opener(root: &str, identity: &str, busy: w::Number) -> w::JobResult<w::Workspace> {
    let (lock, cond) = &CONTROL_GATE;
    let mut gate = lock.lock().unwrap();
    gate.0 += 1;
    if gate.0 == 2 {
        let (_gate, _) = cond
            .wait_timeout_while(gate, std::time::Duration::from_secs(30), |g| !g.1)
            .unwrap();
        return Err(w::JobError::Os(std::io::Error::from_raw_os_error(24)));
    }
    drop(gate);
    open_profiled(root, identity, busy)
}

#[test]
fn runtime_matches_the_oracle() {
    let base = Path::new(env!("CARGO_TARGET_TMPDIR")).join("cross-runtime");
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir(&base).unwrap();
    std::fs::set_permissions(&base, std::fs::Permissions::from_mode(0o700)).unwrap();
    let live = live_or_recorded("runtime", &base);
    let run = |args: &[&str]| {
        let Some((python, script)) = &live else {
            return;
        };
        let output = Command::new(python)
            .arg("-I")
            .arg(script)
            .args(args)
            .env_clear()
            .env("LANG", "C.UTF-8")
            .env("PYTHONHASHSEED", "0")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    };
    let path = |name: &str| base.join(name).to_string_lossy().into_owned();
    run(&["fixture", &path("fixture.json")]);
    let fixture = parse(&std::fs::read_to_string(path("fixture.json")).unwrap());
    let create = |name: &str| {
        let (r, parent, n) = w::_canonical_root(&path(name)).unwrap();
        let ws = w::_create_profiled(
            r.clone(),
            parent,
            n,
            w::DEFAULT_BUDGET,
            5.0,
            w::FORMAT_V7,
            profile(),
        )
        .unwrap();
        let identity = ws.identity.clone();
        ws.close().unwrap();
        (r, identity)
    };
    let (oracle_root, oracle_identity) = create("oracle");
    let (rust_root, rust_identity) = create("rust");
    run(&[
        "scenario",
        &oracle_root,
        &oracle_identity,
        &path("oracle.json"),
    ]);
    let Value::Array(oracle_log) = parse(&std::fs::read_to_string(path("oracle.json")).unwrap())
    else {
        panic!()
    };
    let rust_log = runtime_scenario(&rust_root, &rust_identity, &fixture);
    let (mut equal, mut seen_o, mut seen_r) = (0, Vec::new(), Vec::new());
    assert_eq!(oracle_log.len(), rust_log.len(), "step counts");
    // `reconcile` lists admissions in identity order, and identities are random: a set.
    let unordered = |name: &str, value: Value| match value {
        Value::Object(pairs) if name == "store reconcile" => Value::Object(
            pairs
                .into_iter()
                .map(|(k, v)| match v {
                    Value::Array(mut items) => {
                        items.sort_by_key(dumped);
                        (k, Value::Array(items))
                    }
                    other => (k, other),
                })
                .collect(),
        ),
        other => other,
    };
    for (entry, (name, value)) in oracle_log.iter().zip(&rust_log) {
        let Value::Array(entry) = entry else { panic!() };
        let expected = unordered(name, normalize(&entry[1], &mut seen_o));
        let actual = unordered(name, normalize(value, &mut seen_r));
        if s(&entry[0]) == *name && dumped(&expected) == dumped(&actual) {
            equal += 1;
        } else {
            eprintln!(
                "DIFF {name}\n  oracle: {}\n  rust:   {}",
                dumped(&expected),
                dumped(&actual)
            );
        }
    }
    eprintln!("runtime scenario: {equal}/{}", rust_log.len());
    assert_eq!(equal, rust_log.len(), "divergences");
}

// ---- The store's S10 template and binding half (tools/jobs/template_dump.py). ----

/// A real binding for handles whose binding a scenario never reads: the first bindable owner of
/// the first `compiled_binding_projects` fixture, each header parameter at a plain value.
fn any_binding() -> Arc<ExecutionBinding> {
    use pietto_emit::_project::project_sql_emission_cli::{
        _emit_owner, _prepare_emission_context, POLICIES,
    };
    use pietto_emit::py::EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome;
    use pietto_exec::_project::project_execution_template::prepare_live_template;
    use pietto_exec::py::EmissionArtifactOrCompiledEmissionArtifact as Artifact;

    let fixtures = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../pietto-exec/tests/fixtures/compiled_binding_projects.jsonl"
    );
    let text = std::fs::read_to_string(fixtures).unwrap();
    let record = parse(text.lines().next().unwrap());
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join("jobs-any-binding");
    let Value::Object(files) = get(&record, "files") else {
        panic!()
    };
    for (name, content) in files {
        let Key::Str(name) = name else { panic!() };
        let path = root.join(name.as_str().unwrap());
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, s(content)).unwrap();
    }
    // `supported_compatibility()` as the exec fixture's oracle recorded it.
    let line = std::fs::read_to_string(fixtures.replace("_projects", "")).unwrap();
    let Value::Array(supported) =
        get(&parse(line.lines().next().unwrap()), "compatibility").clone()
    else {
        panic!()
    };
    let supported: Vec<schema::Value> = (supported.iter())
        .map(|item| match item {
            Value::Int(i) => schema::Value::Int(i.decimal_unlimited().parse().unwrap()),
            other => schema::Value::Str(s(other)),
        })
        .collect();
    let context = _prepare_emission_context(&root, &"contract.json".into())
        .ok()
        .unwrap();
    let mut why = Vec::new();
    for owner in &context.owners {
        let Outcome::EmissionOutcome(outcome) = _emit_owner(
            &context,
            owner,
            &s(get(&record, "family")),
            POLICIES[0].1,
            false,
        ) else {
            continue;
        };
        let Some(artifact) = outcome.artifact.clone() else {
            continue;
        };
        let template = match prepare_live_template(
            &Artifact::EmissionArtifact(artifact),
            None,
            None,
            &supported,
        ) {
            Ok(template) => template,
            Err(raised) => {
                why.push(format!("{}: {}", raised.class, raised.message));
                continue;
            }
        };
        if !template.slots.is_empty() {
            continue;
        }
        let named: Vec<_> = (template.parameters.iter())
            .map(|p| {
                let value = match p.tag.as_str() {
                    _ if p.nullable => PyValue::None,
                    "Int" => PyValue::Int(pyvalue::PyInt::from(0)),
                    "Text" => PyValue::Str(pyvalue::PyStr::from("")),
                    other => panic!("no plain value for {other}"),
                };
                (p.clone(), value)
            })
            .collect();
        match bind_values(&template, &[], Some(&named)) {
            Ok(binding) => return binding,
            Err(raised) => why.push(format!("{}: {}", raised.class, raised.message)),
        }
    }
    panic!("no bindable owner: {why:?}")
}

use pietto_compiled::ports::DescriptionCheckImpl;
use pietto_exec::_project::project_execution_template::prepare_compiled_template;
use pietto_exec::_project::project_execution_template::{
    ExecutionBinding, ExecutionTemplate, bind_values,
};
use pietto_exec::ports::ExecArtifactPortImpl;
use pietto_plan::_project::project_sql_emission_parameters::{
    PARAMETER_VALUE_TYPES, PyValue, parameter_text,
};
use pietto_project_base::_project::recorded_payload::decode;
use pietto_project_core::_project::model::CompiledProjectInput;

/// The template of a job as the oracle's workspaces hold it, with the recorded text of the
/// compiled description as its bundle; None for other bytes.
fn recorded_template(
    bundle: &schema::QueryBundle,
    supported: &[schema::Value],
) -> Option<Result<Arc<ExecutionTemplate>, pietto_plan::_project::project_sql_plan::Raised>> {
    let (description, _) = decode(&bundle.payload).ok()?;
    let check = Arc::new(DescriptionCheckImpl(ExecArtifactPortImpl));
    let description = recorded_reliances::relied(description);
    let root = CompiledProjectInput::new(Arc::new(description), check).ok()?;
    root.bundle.get_or_init(|| Arc::new(bundle.clone()));
    Some(prepare_compiled_template(&root, supported))
}

/// The store's test seam for the oracle's jobs.
fn recorded_job(bundle: &schema::QueryBundle) -> Option<Arc<ExecutionTemplate>> {
    let (description, _) = decode(&bundle.payload).ok()?;
    recorded_template(bundle, &description.compatibility)?.ok()
}

fn ok_of(v: &Value) -> Option<&Value> {
    let Value::Object(items) = v else { return None };
    items
        .iter()
        .find_map(|(k, v)| matches!(k, Key::Str(k) if k.as_str() == Some("ok")).then_some(v))
}

fn op_id(n: u32) -> String {
    format!("op-{n:032x}")
}

/// `rendered(parameter_read(item))` of the dump.
fn read_rendered(item: &Value) -> w::JobResult<Value> {
    let (tag, value) = st::parameter_read(item)?;
    if PARAMETER_VALUE_TYPES.contains(&tag.as_str()) {
        return Ok(Value::Array(vec![
            str_value(&tag),
            str_value(&parameter_text(&tag, &value)?),
        ]));
    }
    let value = match value {
        PyValue::Bool(b) => schema::ScalarValue::Bool(b),
        PyValue::Int(i) => schema::ScalarValue::Int(i.decimal_unlimited().parse().unwrap()),
        PyValue::Float(f) => schema::ScalarValue::Float(f),
        PyValue::Str(s) => schema::ScalarValue::Str(s.as_str().unwrap().to_owned()),
        other => panic!("{other:?}"),
    };
    Ok(schema::scalar_wire(&schema::Scalar { tag, value })?)
}

/// The binding the oracle bound, rebuilt from its vector (slot and header values by type).
fn binding_from(template: &Arc<ExecutionTemplate>, vector: &str) -> Arc<ExecutionBinding> {
    let stored = st::_stored(vector).unwrap();
    let (header, slots) = if template.parameters.is_empty() {
        (Vec::new(), stored)
    } else {
        let Value::Array(header) = get(&stored, "parameters").clone() else {
            panic!()
        };
        (header, get(&stored, "slots").clone())
    };
    let Value::Array(slots) = slots else { panic!() };
    let named: Vec<_> = (template.parameters.iter().zip(&header))
        .map(|(p, item)| match item {
            Value::Array(pair) if pair.len() == 2 && pair[1] == Value::Null => {
                (p.clone(), PyValue::None)
            }
            _ => (p.clone(), st::parameter_read(item).unwrap().1),
        })
        .collect();
    let supplied: Vec<_> = (template.slots.iter().zip(&slots))
        .map(|(slot, item)| {
            let (_, value) = st::parameter_read(item).unwrap();
            (slot.clone(), value)
        })
        .collect();
    bind_values(template, &supplied, Some(&named)).unwrap()
}

/// The str value of `name` in an `opv` result's pairs.
fn pair_field(pairs: &Value, name: &str) -> String {
    let Value::Array(pairs) = pairs else { panic!() };
    pairs
        .iter()
        .find_map(|pair| match pair {
            Value::Array(p) if s(&p[0]) == name => Some(s(&p[1])),
            _ => None,
        })
        .unwrap()
}

/// `restated`'s (values, header dict or None) of a binding.
fn stated(
    template: &ExecutionTemplate,
    binding: &ExecutionBinding,
) -> (Vec<PyValue>, Option<indexmap::IndexMap<String, PyValue>>) {
    let header = (!template.parameters.is_empty()).then(|| {
        (template.parameters.iter().zip(&binding.parameters))
            .map(|(p, v)| (p.name.clone(), v.clone()))
            .collect()
    });
    (binding.values.clone(), header)
}

fn short_record(r: &st::JobRecord) -> Value {
    Value::Array(vec![
        str_value(&r.identity),
        str_value(&r.state),
        int_value(r.publisher_epoch),
        opt_str(&r.publisher_instance),
        int_value(r.revision),
        str_value(&r.pin),
        str_value(&r.producer),
        schema::_wire(&schema::Value::Tuple(r.compatibility.clone())).unwrap(),
        int_value(r.bundle_bytes),
        Value::Array(r.bindings.clone()),
        Value::Array(r.operations.iter().map(opv).collect()),
    ])
}

/// The dump's `scenario`, step for step.
fn template_scenario(
    template: &Arc<ExecutionTemplate>,
    bindings: &[Arc<ExecutionBinding>],
    line: &Value,
    supported: &[schema::Value],
    root: &str,
) -> Vec<(String, Value)> {
    let mut steps: Vec<(String, Value)> = Vec::new();
    let mut step = |name: &str, v: Value| {
        let ok = ok_of(&v).cloned();
        steps.push((name.to_owned(), v));
        ok
    };
    let unit = |r: w::JobResult<()>| store_outcome(r, |()| Value::Null);
    let vector = |r: w::JobResult<Arc<ExecutionBinding>>| {
        store_outcome(r.and_then(|b| st::_vector(&b)), |v| str_value(&v))
    };
    let ws = Arc::new(create_profiled(root, w::FORMAT_V7).unwrap());
    let Some(first) = step(
        "register_job",
        store_outcome(st::register_job(&ws, template, &op_id(1)), |r| opv(&r)),
    ) else {
        ws.close().unwrap();
        return steps;
    };
    let Value::Array(first) = first else { panic!() };
    let job = s(&first[2]);
    step(
        "register_job replay",
        store_outcome(st::register_job(&ws, template, &op_id(1)), |r| opv(&r)),
    );
    let other = step(
        "register_job other",
        store_outcome(st::register_job(&ws, template, &op_id(2)), |r| opv(&r)),
    );
    let publisher = st::claim_publisher(&ws, &job, &op_id(3)).unwrap();
    let mut records = Vec::new();
    for (k, binding) in bindings.iter().enumerate() {
        let operation = op_id(10 + k as u32);
        let Some(Value::Array(r)) = step(
            &format!("register_binding {k}"),
            store_outcome(st::register_binding(&publisher, binding, &operation), |r| {
                opv(&r)
            }),
        ) else {
            continue;
        };
        let Value::Array(result) = &r[4] else {
            panic!()
        };
        let record = result
            .iter()
            .find_map(|pair| match pair {
                Value::Array(p) if s(&p[0]) == "binding" => Some(s(&p[1])),
                _ => None,
            })
            .unwrap();
        records.push(record.clone());
        step(
            &format!("replay binding {k}"),
            store_outcome(st::register_binding(&publisher, binding, &operation), |r| {
                opv(&r)
            }),
        );
        step(
            &format!("same {k}"),
            unit(st::_same_binding(&ws, &job, &record, binding)),
        );
        step(
            &format!("bind_record {k}"),
            vector(st::bind_record(&ws, &job, template, &record)),
        );
    }
    for (k, binding) in bindings.iter().enumerate() {
        for route in st::ROUTES {
            step(
                &format!("description {k} {route}"),
                store_outcome(st::_description(binding, route), |d| str_value(&d)),
            );
        }
    }
    if let Some(record) = records.first() {
        let generate = |route: &str,
                        n: u32,
                        isolation: &str,
                        record: &str,
                        binding: &Arc<ExecutionBinding>| {
            store_outcome(
                st::register_generation(&publisher, record, binding, route, isolation, &op_id(n)),
                |r| opv(&r),
            )
        };
        let first = &bindings[0];
        let mut generations = Vec::new();
        for (n, route) in st::ROUTES.iter().enumerate() {
            if let Some(Value::Array(made)) = step(
                &format!("register_generation {route}"),
                generate(route, 40 + n as u32, "stable", record, first),
            ) {
                generations.push(pair_field(&made[4], "generation"));
            }
        }
        let route = st::ROUTES[0];
        step(
            "register_generation replay",
            generate(route, 40, "stable", record, first),
        );
        step(
            "register_generation serializable",
            generate(route, 43, "serializable", record, first),
        );
        step(
            "register_generation isolation",
            generate(route, 44, "read_committed", record, first),
        );
        step(
            "register_generation route",
            generate("sqlite", 45, "stable", record, first),
        );
        let unknown = format!("bind-{}", "0".repeat(32));
        step(
            "register_generation unknown",
            generate(route, 46, "stable", &unknown, first),
        );
        if bindings.len() > 1 {
            step(
                "register_generation other",
                generate(route, 47, "stable", record, &bindings[1]),
            );
        }
        if let Some(generation) = generations.first() {
            let opened = std::cell::RefCell::new(Vec::new());
            let open = |n: u32, generation: &str, binding: &Arc<ExecutionBinding>| {
                store_outcome(
                    st::open_attempt(&publisher, generation, binding, &op_id(n)),
                    |h| {
                        let value = Value::Array(vec![
                            str_value(&h.identity),
                            str_value(&h.generation),
                            int_value(h.ordinal),
                            str_value(&h.route),
                            str_value(&h.isolation),
                            Value::Bool(Arc::ptr_eq(&h.binding, binding)),
                        ]);
                        opened.borrow_mut().push(h);
                        value
                    },
                )
            };
            let not_executed = |n: u32| {
                store_outcome(
                    st::record_not_executed(&publisher, &opened.borrow()[0], &op_id(n)),
                    |r| opv(&r),
                )
            };
            step("open_attempt", open(50, generation, first));
            step("open_attempt replay", open(50, generation, first));
            step("open_attempt open", open(51, generation, first));
            if !opened.borrow().is_empty() {
                step("record_not_executed", not_executed(52));
                step("record_not_executed replay", not_executed(52));
                step("record_not_executed again", not_executed(53));
            }
            step("open_attempt second", open(54, generation, first));
            let unknown = format!("gen-{}", "0".repeat(32));
            step("open_attempt unknown", open(55, &unknown, first));
            step("open_attempt bad", open(56, "x", first));
            if bindings.len() > 1 {
                step("open_attempt other", open(57, generation, &bindings[1]));
            }
            let (pin, producer) = (s(get(line, "pin")), s(get(line, "producer")));
            let stored = |generation: &str, job: &str, pin: &str| {
                store_outcome(
                    cap::stored_output(&ws, job, generation, pin, &producer, supported, supported),
                    |o| {
                        Value::Array(vec![
                            str_value(&o.job),
                            str_value(&o.generation),
                            str_value(&o.contract),
                            str_value(&o.scheme),
                        ])
                    },
                )
            };
            for (g, made) in generations.iter().enumerate() {
                step(&format!("stored_output {g}"), stored(made, &job, &pin));
            }
            let unknown = format!("gen-{}", "0".repeat(32));
            step("stored_output unknown", stored(&unknown, &job, &pin));
            step("stored_output bad", stored("x", &job, &pin));
            step(
                "stored_output pin",
                stored(generation, &job, &"0".repeat(64)),
            );
            if let Some(Value::Array(other)) = &other {
                step(
                    "stored_output other job",
                    stored(generation, &s(&other[2]), &pin),
                );
            }
            for (k, binding) in bindings.iter().enumerate() {
                let layout =
                    pietto_exec::_project::project_execution::compiled_output(binding, supported)
                        .map_err(w::JobError::from)
                        .and_then(|(output, refinement, _)| {
                            dlv::layout(&output, refinement.as_deref())
                        });
                step(
                    &format!("layout {k}"),
                    store_outcome(layout, |l| str_value(&l)),
                );
            }
            w::write(&ws, |c| {
                Ok(c.execute(
                    "UPDATE generation SET description = '[]' WHERE identity = ?",
                    [generation.as_str()],
                )?)
            })
            .unwrap();
            step("stored_output description", stored(generation, &job, &pin));
        }
        if bindings.len() > 1 {
            step(
                "same other binding",
                unit(st::_same_binding(&ws, &job, record, &bindings[1])),
            );
        }
        if let Some(Value::Array(other)) = &other {
            step(
                "same other job",
                unit(st::_same_binding(&ws, &s(&other[2]), record, &bindings[0])),
            );
        }
        let unknown = format!("bind-{}", "0".repeat(32));
        step(
            "bind unknown",
            vector(st::bind_record(&ws, &job, template, &unknown)),
        );
        step(
            "bind bad",
            vector(st::bind_record(&ws, &job, template, "x")),
        );
        let original = st::_vector(&bindings[0]).unwrap();
        let Value::Array(damages) = get(line, "damages") else {
            panic!()
        };
        for (d, text) in damages.iter().enumerate() {
            let text = s(text);
            w::write(&ws, |c| {
                Ok(c.execute(
                    "UPDATE binding SET vector = ? WHERE identity = ?",
                    [text.as_str(), record.as_str()],
                )?)
            })
            .unwrap();
            step(
                &format!("damage {d}"),
                vector(st::bind_record(&ws, &job, template, record)),
            );
        }
        w::write(&ws, |c| {
            Ok(c.execute(
                "UPDATE binding SET vector = ?, slots = '[]' WHERE identity = ?",
                [original.as_str(), record.as_str()],
            )?)
        })
        .unwrap();
        step(
            "damage slots",
            vector(st::bind_record(&ws, &job, template, record)),
        );
    }
    let (pin, producer) = (s(get(line, "pin")), s(get(line, "producer")));
    let load = |job: &str, pin: &str, producer: &str, accepted: &[schema::Value]| {
        store_outcome(
            st::load_job(&ws, job, pin, producer, accepted, supported).and_then(|t| {
                let root = st::_template_root(&t)?;
                let slots = st::_slots(&root)?;
                Ok(Value::Array(vec![
                    st::register_job_request(&t)?,
                    str_value(&slots),
                ]))
            }),
            |v| v,
        )
    };
    let zeros = "0".repeat(64);
    let mut foreign = supported.to_vec();
    *foreign.last_mut().unwrap() = schema::Value::Str(zeros.clone());
    step("load_job", load(&job, &pin, &producer, supported));
    step("load_job pin", load(&job, &zeros, &producer, supported));
    step("load_job producer", load(&job, &pin, &zeros, supported));
    step(
        "load_job compatibility",
        load(&job, &pin, &producer, &foreign),
    );
    step(
        "load_job unknown",
        load(
            &format!("job-{}", "0".repeat(32)),
            &pin,
            &producer,
            supported,
        ),
    );
    step("load_job bad", load("x", &pin, &producer, supported));
    step(
        "job_record",
        store_outcome(st::job_record(&ws, &job), |r| short_record(&r)),
    );
    drop(publisher);
    ws.close().unwrap();
    steps
}

#[test]
fn template_matches_the_oracle() {
    let work = jobs_work();
    let text = std::fs::read_to_string(Path::new(&work).join("template.jsonl"))
        .expect("template.jsonl (tools/jobs/template_dump.py)");
    let mut counts: std::collections::BTreeMap<String, (usize, usize)> = Default::default();
    let mut tally = |kind: &str, ok: bool, detail: &dyn Fn() -> String| {
        let entry = counts.entry(kind.to_owned()).or_default();
        entry.0 += 1;
        entry.1 += usize::from(ok);
        if !ok && entry.0 - entry.1 <= 5 {
            eprintln!("DIFF {kind}: {}", detail());
        }
    };
    let same = |a: &Value, b: &Value| dumped(a) == dumped(b);
    let mut pending = 0;
    let base = Path::new(&work).join("template-ws");
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir(&base).unwrap();
    std::fs::set_permissions(&base, std::fs::Permissions::from_mode(0o700)).unwrap();
    for (index, line) in text.lines().enumerate() {
        let line = parse(line);
        if s(get(&line, "id")) == "reads" {
            let Value::Array(reads) = get(&line, "reads") else {
                panic!()
            };
            for read in reads {
                let Value::Array(pair) = read else { panic!() };
                let actual = store_outcome(read_rendered(&pair[0]), |v| v);
                tally("parameter_read", same(&actual, &pair[1]), &|| {
                    format!(
                        "{}: oracle {} rust {}",
                        dumped(&pair[0]),
                        dumped(&pair[1]),
                        dumped(&actual)
                    )
                });
            }
            continue;
        }
        let id = s(get(&line, "id"));
        let supported: Vec<schema::Value> = match get(&line, "supported") {
            Value::Array(items) => items
                .iter()
                .map(|item| match item {
                    Value::Int(i) => schema::Value::Int(i.decimal_unlimited().parse().unwrap()),
                    other => schema::Value::Str(s(other)),
                })
                .collect(),
            _ => panic!(),
        };
        let bundle = schema::QueryBundle {
            payload: hex(&s(get(&line, "payload"))),
            pin: s(get(&line, "pin")),
            producer: s(get(&line, "producer")),
            compatibility: s(get(&line, "compatibility")),
        };
        let loaded = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            recorded_template(&bundle, &supported).expect("the recorded text")
        }));
        let template = match loaded {
            Ok(Ok(template)) => template,
            other => {
                let why = match other {
                    Ok(Err(raised)) => format!("{}: {}", raised.class, raised.message),
                    _ => "panic (todo!)".to_owned(),
                };
                eprintln!("PENDING {id}: {why}");
                pending += 1;
                continue;
            }
        };
        let request = store_outcome(st::register_job_request(&template), |v| v);
        tally(
            "register_job_request",
            same(&request, get(&line, "request")),
            &|| {
                format!(
                    "{id}: oracle {} rust {}",
                    dumped(get(&line, "request")),
                    dumped(&request)
                )
            },
        );
        let slots = store_outcome(
            st::_template_root(&template).and_then(|r| st::_slots(&r)),
            |v| str_value(&v),
        );
        tally("_slots", same(&slots, get(&line, "slots")), &|| {
            format!(
                "{id}: oracle {} rust {}",
                dumped(get(&line, "slots")),
                dumped(&slots)
            )
        });
        let Value::Array(cases) = get(&line, "cases") else {
            panic!()
        };
        let bindings: Vec<_> = cases
            .iter()
            .map(|case| binding_from(&template, &s(get(case, "vector"))))
            .collect();
        for (k, case) in cases.iter().enumerate() {
            let binding = &bindings[k];
            let vector = store_outcome(st::_vector(binding), |v| str_value(&v));
            tally(
                "_vector",
                ok_of(&vector) == Some(get(case, "vector")),
                &|| {
                    format!(
                        "{id} {k}: oracle {} rust {}",
                        dumped(get(case, "vector")),
                        dumped(&vector)
                    )
                },
            );
            let job0 = format!("job-{}", "0".repeat(32));
            let request = store_outcome(st::register_binding_request(&job0, binding), |v| v);
            tally(
                "register_binding_request",
                same(&request, get(case, "binding_request")),
                &|| {
                    format!(
                        "{id} {k}: oracle {} rust {}",
                        dumped(get(case, "binding_request")),
                        dumped(&request)
                    )
                },
            );
            for (name, other) in [
                ("restated", binding),
                ("restated_next", &bindings[(k + 1) % bindings.len()]),
            ] {
                let (values, header) = stated(&template, other);
                let actual = store_outcome(
                    st::restated(&template, binding, &values, header.as_ref()),
                    |()| Value::Null,
                );
                tally(name, same(&actual, get(case, name)), &|| {
                    format!(
                        "{id} {k}: oracle {} rust {}",
                        dumped(get(case, name)),
                        dumped(&actual)
                    )
                });
            }
        }
        let root = base
            .join(format!("ws-{index}"))
            .to_string_lossy()
            .into_owned();
        let ours = template_scenario(&template, &bindings, &line, &supported, &root);
        let Value::Array(theirs) = get(&line, "steps") else {
            panic!()
        };
        let (mut seen_ours, mut seen_theirs) = (Vec::new(), Vec::new());
        tally("scenario length", ours.len() == theirs.len(), &|| {
            format!("{id}: oracle {} rust {}", theirs.len(), ours.len())
        });
        for ((name, actual), expected) in ours.iter().zip(theirs) {
            let Value::Array(expected) = expected else {
                panic!()
            };
            let actual = normalize(actual, &mut seen_ours);
            let wanted = normalize(&expected[1], &mut seen_theirs);
            let label = name.split(' ').next().unwrap_or(name);
            tally(
                &format!("step {label}"),
                *name == s(&expected[0]) && same(&actual, &wanted),
                &|| {
                    format!(
                        "{id} {name}: oracle {} {} rust {}",
                        s(&expected[0]),
                        dumped(&wanted),
                        dumped(&actual)
                    )
                },
            );
        }
    }
    let mut failed = 0;
    for (kind, (total, equal)) in &counts {
        eprintln!("{kind}: {equal}/{total}");
        failed += total - equal;
    }
    eprintln!("templates pending (not loadable today): {pending}");
    assert_eq!(pending, 0, "templates the oracle loads and Rust does not");
    assert_eq!(failed, 0, "{failed} template cells differ");
    let _ = std::fs::remove_dir_all(&base);
}

/// `tools/jobs/payloads_dump.py` (`$PIETTO_JOBS_WORK/payloads.jsonl`, run on the exec oracle
/// venv, which has PyArrow): delivery's `_payloads` over each batch read from the oracle's IPC
/// bytes, then over the batch sliced past its first row (offsets never enter a row).
#[test]
fn payloads_match_the_oracle() {
    let text = std::fs::read_to_string(dump("payloads.jsonl"))
        .expect("payloads.jsonl (tools/jobs/payloads_dump.py)");
    let strs = |v: Vec<pyvalue::PyStr>| Value::Array(v.into_iter().map(Value::Str).collect());
    let (mut total, mut equal) = (0, 0);
    let mut check = |actual: Value, expected: &Value, line: &str| {
        total += 1;
        if actual == *expected {
            equal += 1;
        } else if total - equal <= 8 {
            eprintln!("DIFF {line}\n  rust: {actual:?}");
        }
    };
    for line in text.lines() {
        let record = parse(line);
        let bytes = hex(&s(get(&record, "ipc")));
        let mut reader =
            arrow_ipc::reader::StreamReader::try_new(std::io::Cursor::new(bytes), None).unwrap();
        let batch = reader.next().expect("one batch").expect("readable");
        let coordinates = match get(&record, "coordinates") {
            Value::Null => None,
            Value::Array(rows) => Some(
                rows.iter()
                    .map(|row| match row {
                        Value::Array(wires) => wires
                            .iter()
                            .map(|wire| c::read_coordinate(wire).expect("wire"))
                            .collect::<Vec<_>>(),
                        other => panic!("row {other:?}"),
                    })
                    .collect::<Vec<_>>(),
            ),
            other => panic!("coordinates {other:?}"),
        };
        let expected = get(&record, "out");
        check(
            outcome(dlv::_payloads(&batch, coordinates.as_deref()), strs),
            expected,
            line,
        );
        let ok = match expected {
            Value::Object(items) => items.iter().find_map(|(k, v)| {
                matches!(k, Key::Str(k) if k.as_str() == Some("ok")).then_some(v)
            }),
            _ => None,
        };
        if let (Some(Value::Array(rows)), true) = (ok, batch.num_rows() >= 2) {
            let rest = Value::Object(vec![(
                Key::Str(pyvalue::PyStr::from("ok")),
                Value::Array(rows[1..].to_vec()),
            )]);
            let sliced = batch.slice(1, batch.num_rows() - 1);
            let tail = coordinates.as_ref().map(|c| &c[1..]);
            check(outcome(dlv::_payloads(&sliced, tail), strs), &rest, line);
        }
    }
    eprintln!("payloads: {equal}/{total}");
    assert_eq!(equal, total);
}

/// `template_dump.py`'s `reader_scenario` (`$PIETTO_JOBS_WORK/template.jsonl` and the dump's
/// kept `rd-*` workspaces): each workspace opened, its stored outputs and checkpoint snapshots
/// read back, and the `SnapshotReader` steps replayed on the oracle's chunk files.
#[test]
fn reader_matches_the_oracle() {
    let work = jobs_work();
    let text = std::fs::read_to_string(Path::new(&work).join("template.jsonl"))
        .expect("template.jsonl (tools/jobs/template_dump.py)");
    let field = |v: &Value, key: &str| match v {
        Value::Object(items) => items.iter().find_map(|(k, v)| {
            matches!(k, Key::Str(k) if k.as_str() == Some(key)).then(|| v.clone())
        }),
        _ => None,
    };
    let strs = |v: &Value| match v {
        Value::Array(items) => items.iter().map(s).collect::<Vec<_>>(),
        other => panic!("not a list: {other:?}"),
    };
    let (mut total, mut equal, mut skipped) = (0, 0, 0);
    for text in text.lines() {
        let line = parse(text);
        let Some(facts) = field(&line, "reader").filter(|r| *r != Value::Null) else {
            continue;
        };
        let Some(checkpoints) = field(&facts, "checkpoints") else {
            skipped += 1;
            continue;
        };
        let supported: Vec<schema::Value> = match get(&line, "supported") {
            Value::Array(items) => (items.iter())
                .map(|item| match item {
                    Value::Int(i) => schema::Value::Int(i.decimal_unlimited().parse().unwrap()),
                    other => schema::Value::Str(s(other)),
                })
                .collect(),
            other => panic!("supported {other:?}"),
        };
        let (pin, producer) = (s(get(&line, "pin")), s(get(&line, "producer")));
        let root = s(get(&facts, "root"));
        let ws = open_profiled(&root, &s(get(&facts, "identity")), w::Number::Float(5.0))
            .expect("the oracle's workspace opens");
        let job = s(get(&facts, "job"));
        let generations = strs(get(&facts, "generations"));
        let stored_of = |generation: &str| {
            cap::stored_output(
                &ws, &job, generation, &pin, &producer, &supported, &supported,
            )
        };
        let stored = stored_of(&generations[0]).expect("stored output");
        let snaps: Vec<_> = (strs(&checkpoints).iter())
            .map(|k| cap::checkpoint_snapshot(&ws, &job, &generations[0], Some(k)).unwrap())
            .collect();
        let chunk_value = |c: cap::CheckedChunk| {
            let payloads = (c.table.iter())
                .map(|b| {
                    let rows = dlv::_payloads(b, c.coordinates.as_deref()).unwrap();
                    Value::Array(rows.into_iter().map(Value::Str).collect())
                })
                .collect();
            Value::Array(vec![
                str_value(&c.chunk),
                int_value(c.start),
                int_value(c.stop),
                c.terminal.as_deref().map_or(Value::Null, str_value),
                int_value(c.table.iter().map(|b| b.num_rows() as i64).sum()),
                Value::Array(payloads),
            ])
        };
        let mut reader: Option<cap::SnapshotReader> = None;
        let open = |reader: &mut Option<cap::SnapshotReader>,
                    snapshot: &cap::CheckpointSnapshot,
                    output: w::JobResult<Arc<cap::StoredOutput>>| {
            store_outcome(
                output.and_then(|o| cap::SnapshotReader::new(&ws, snapshot, &o)),
                |r| {
                    *reader = Some(r);
                    str_value("open")
                },
            )
        };
        let read = |reader: &Option<cap::SnapshotReader>, index: usize| {
            store_outcome(reader.as_ref().unwrap().read(index), chunk_value)
        };
        let verify = |reader: &Option<cap::SnapshotReader>| {
            store_outcome(reader.as_ref().unwrap().verify(), |v| v)
        };
        let mut actual: Vec<(&str, Value)> = vec![
            ("open", open(&mut reader, &snaps[0], Ok(stored.clone()))),
            ("verify", verify(&reader)),
            ("read 0", read(&reader, 0)),
            ("read 1", read(&reader, 1)),
            ("read 2", read(&reader, 2)),
        ];
        let path = Path::new(&root)
            .join("chunks")
            .join(&snaps[0].members[1].file);
        let original = std::fs::read(&path).unwrap();
        let mut corrupt = original.clone();
        *corrupt.last_mut().unwrap() ^= 1;
        std::fs::write(&path, &corrupt).unwrap();
        actual.push(("read corrupt", read(&reader, 1)));
        std::fs::write(&path, &original).unwrap();
        reader.as_ref().unwrap().close();
        actual.push(("read closed", read(&reader, 0)));
        let other = stored_of(generations.last().unwrap());
        actual.push(("open other", open(&mut reader, &snaps[0], other)));
        actual.push(("open bad", open(&mut reader, &snaps[1], Ok(stored.clone()))));
        actual.push(("read bad 0", read(&reader, 0)));
        actual.push(("read bad 2", read(&reader, 2)));
        actual.push(("verify bad", verify(&reader)));
        reader.as_ref().unwrap().close();
        let Value::Array(expected) = get(&facts, "steps") else {
            panic!()
        };
        let expected: Vec<_> = (expected.iter())
            .filter_map(|step| match step {
                Value::Array(pair) if s(&pair[0]) != "encode" => {
                    Some((s(&pair[0]), pair[1].clone()))
                }
                _ => None,
            })
            .collect();
        assert_eq!(expected.len(), actual.len(), "{root}: step count");
        for ((name, want), (got_name, got)) in expected.iter().zip(&actual) {
            assert_eq!(name, got_name);
            total += 1;
            if *want == *got {
                equal += 1;
            } else if total - equal <= 8 {
                eprintln!("DIFF {root} {name}\n  oracle: {want:?}\n  rust:   {got:?}");
            }
        }
        ws.close().unwrap();
    }
    eprintln!("reader: {equal}/{total} ({skipped} workspaces without a sample batch)");
    assert_eq!(equal, total);
}

/// `template_dump.py`'s `replay_scenario`: on the `-rs` copy of each reader workspace, the
/// dump's acceptance, consumer, session, delivery and acknowledgement steps, identities
/// normalized by order of appearance.
#[test]
fn replay_matches_the_oracle() {
    let work = jobs_work();
    let text = std::fs::read_to_string(Path::new(&work).join("template.jsonl"))
        .expect("template.jsonl (tools/jobs/template_dump.py)");
    let field = |v: &Value, key: &str| match v {
        Value::Object(items) => items.iter().find_map(|(k, v)| {
            matches!(k, Key::Str(k) if k.as_str() == Some(key)).then(|| v.clone())
        }),
        _ => None,
    };
    let strs = |v: &Value| match v {
        Value::Array(items) => items.iter().map(s).collect::<Vec<_>>(),
        other => panic!("not a list: {other:?}"),
    };
    let csm = |n: u32| format!("csm-{n:032x}");
    let (mut total, mut equal) = (0, 0);
    for text in text.lines() {
        let line = parse(text);
        let Some(facts) = field(&line, "replay").filter(|r| *r != Value::Null) else {
            continue;
        };
        let reader = get(&line, "reader");
        let supported: Vec<schema::Value> = match get(&line, "supported") {
            Value::Array(items) => (items.iter())
                .map(|item| match item {
                    Value::Int(i) => schema::Value::Int(i.decimal_unlimited().parse().unwrap()),
                    other => schema::Value::Str(s(other)),
                })
                .collect(),
            other => panic!("supported {other:?}"),
        };
        let (pin, producer) = (s(get(&line, "pin")), s(get(&line, "producer")));
        // A fresh copy each run: the steps write.
        let source = s(get(&facts, "root"));
        let root = format!(
            "{work}/replay-{}",
            Path::new(&source).file_name().unwrap().display()
        );
        let _ = std::fs::remove_dir_all(&root);
        assert!(spawned(Command::new("cp").args(["-a", &source, &root])).success());
        let ws = Arc::new(
            open_profiled(&root, &s(get(reader, "identity")), w::Number::Float(5.0))
                .expect("the oracle's workspace copy opens"),
        );
        let job = s(get(reader, "job"));
        let gens = strs(get(reader, "generations"));
        let checkpoints = strs(get(reader, "checkpoints"));
        let (k1, k2) = (checkpoints[0].clone(), checkpoints[1].clone());
        let (template, binding, route) =
            cap::stored_binding(&ws, &job, &gens[0], &pin, &producer, &supported, &supported)
                .expect("stored binding");
        let (values, header) = stated(&template, &binding);
        let other = *st::ROUTES.iter().find(|r| **r != route).unwrap();
        let mut actual: Vec<(String, Value)> = Vec::new();
        let mut held: std::collections::HashMap<String, Arc<rep::SavedReadAcceptance>> =
            Default::default();
        #[derive(Clone)]
        struct Accept<'a> {
            job: String,
            generation: String,
            checkpoint: String,
            scope: &'a str,
            extent: i64,
            purpose: String,
            route: String,
            values: Vec<PyValue>,
            pin: String,
            seconds: i64,
            batch_rows: i64,
        }
        let base = Accept {
            job: job.clone(),
            generation: gens[0].clone(),
            checkpoint: k1.clone(),
            scope: "committed_prefix",
            extent: 5,
            purpose: "replay test".to_owned(),
            route: route.clone(),
            values: values.clone(),
            pin: pin.clone(),
            seconds: 3600,
            batch_rows: 2,
        };
        let cases: Vec<(&str, String, Accept)> = vec![
            ("consumer", "csm-x".to_owned(), base.clone()),
            (
                "checkpoint",
                csm(1),
                Accept {
                    checkpoint: "ckp-x".into(),
                    ..base.clone()
                },
            ),
            (
                "scope",
                csm(1),
                Accept {
                    scope: "everything",
                    ..base.clone()
                },
            ),
            (
                "negative extent",
                csm(1),
                Accept {
                    extent: -1,
                    ..base.clone()
                },
            ),
            (
                "purpose empty",
                csm(1),
                Accept {
                    purpose: String::new(),
                    ..base.clone()
                },
            ),
            (
                "purpose newline",
                csm(1),
                Accept {
                    purpose: "a\nb".into(),
                    ..base.clone()
                },
            ),
            (
                "purpose format",
                csm(1),
                Accept {
                    purpose: "a\u{200b}b".into(),
                    ..base.clone()
                },
            ),
            (
                "purpose wide space",
                csm(1),
                Accept {
                    purpose: "\u{3000}".into(),
                    ..base.clone()
                },
            ),
            (
                "purpose long",
                csm(1),
                Accept {
                    purpose: "\u{e9}".repeat(129),
                    ..base.clone()
                },
            ),
            (
                "purpose 256",
                csm(1),
                Accept {
                    purpose: "\u{e9}".repeat(128),
                    extent: 4,
                    ..base.clone()
                },
            ),
            (
                "purpose space",
                csm(1),
                Accept {
                    purpose: "a b".into(),
                    extent: 4,
                    ..base.clone()
                },
            ),
            (
                "seconds 0",
                csm(1),
                Accept {
                    seconds: 0,
                    ..base.clone()
                },
            ),
            (
                "seconds max",
                csm(1),
                Accept {
                    seconds: rep::MAX_ACCEPTANCE_SECONDS + 1,
                    ..base.clone()
                },
            ),
            (
                "rows 0",
                csm(1),
                Accept {
                    batch_rows: 0,
                    ..base.clone()
                },
            ),
            (
                "rows max",
                csm(1),
                Accept {
                    batch_rows: 4097,
                    ..base.clone()
                },
            ),
            (
                "pin",
                csm(1),
                Accept {
                    pin: "x".into(),
                    ..base.clone()
                },
            ),
            (
                "job",
                csm(1),
                Accept {
                    job: format!("job-{ZERO}"),
                    ..base.clone()
                },
            ),
            (
                "generation",
                csm(1),
                Accept {
                    generation: format!("gen-{ZERO}"),
                    ..base.clone()
                },
            ),
            (
                "route",
                csm(1),
                Accept {
                    route: other.to_owned(),
                    ..base.clone()
                },
            ),
            (
                "values",
                csm(1),
                Accept {
                    values: values.iter().cloned().chain([PyValue::None]).collect(),
                    ..base.clone()
                },
            ),
            (
                "extent",
                csm(1),
                Accept {
                    extent: 4,
                    ..base.clone()
                },
            ),
            (
                "complete",
                csm(1),
                Accept {
                    scope: "complete_capture",
                    ..base.clone()
                },
            ),
            ("K1", csm(1), base.clone()),
            (
                "K2",
                csm(2),
                Accept {
                    checkpoint: k2.clone(),
                    extent: 7,
                    batch_rows: 4,
                    ..base.clone()
                },
            ),
            (
                "short",
                csm(3),
                Accept {
                    seconds: 1,
                    ..base.clone()
                },
            ),
        ];
        for (name, consumer, a) in cases {
            let result = rep::accept_saved_read(
                &ws,
                &a.job,
                &a.generation,
                &a.checkpoint,
                &consumer,
                a.scope,
                a.extent,
                &pyvalue::PyStr::from(a.purpose.as_str()),
                &a.route,
                &a.values,
                &a.pin,
                &producer,
                &supported,
                a.seconds,
                a.batch_rows,
                header.as_ref(),
                &supported,
            );
            let value = store_outcome(result, |a| {
                held.insert(consumer.clone(), a.clone());
                Value::Array(vec![
                    str_value(&a.workspace),
                    str_value(&a.job),
                    str_value(&a.generation),
                    str_value(&a.checkpoint),
                    str_value(&a.consumer),
                    str_value(&a.scope),
                    int_value(a.extent),
                    str_value(&a.purpose),
                    str_value(&a.route),
                    int_value(a.batch_rows),
                    int_value(a.seconds),
                ])
            });
            actual.push((format!("accept {name}"), value));
        }
        let (a1, a2, a3) = (
            held[&csm(1)].clone(),
            held[&csm(2)].clone(),
            held[&csm(3)].clone(),
        );
        actual.push((
            "copy".into(),
            store_outcome(a1.__reduce_ex__(4), |()| Value::Null),
        ));
        let publisher = st::claim_publisher(&ws, &job, &op_id(60)).expect("claim");
        let state =
            |n: u32| store_outcome(rep::consumer_state(&ws, &csm(n)), |s| consumer_value(&s));
        let register = |a: &rep::SavedReadAcceptance, n: u32, not_after: Option<i64>| {
            store_outcome(
                rep::register_consumer(&publisher, a, &op_id(n), not_after),
                |r| opv(&r),
            )
        };
        actual.push(("register expired".into(), register(&a1, 61, Some(1))));
        actual.push(("register zero".into(), register(&a1, 61, Some(0))));
        actual.push(("register".into(), register(&a1, 62, None)));
        actual.push(("register replayed".into(), register(&a1, 62, None)));
        actual.push(("register exists".into(), register(&a1, 63, None)));
        actual.push(("register far".into(), register(&a2, 64, Some(4102444800))));
        actual.push(("state".into(), state(1)));
        let sessions: std::cell::RefCell<std::collections::HashMap<&str, rep::ReplaySession>> =
            Default::default();
        let deliveries: std::cell::RefCell<std::collections::HashMap<&str, Arc<rep::Delivery>>> =
            Default::default();
        let opened = |name: &'static str, a: &Arc<rep::SavedReadAcceptance>, n: u32| {
            store_outcome(rep::open_replay(&publisher, a, &op_id(n)), |r| {
                let v = Value::Array(vec![
                    str_value(&r.__repr__()),
                    int_value(r.ordinal),
                    int_value(r.start),
                    int_value(r.position()),
                ]);
                sessions.borrow_mut().insert(name, r);
                v
            })
        };
        let issued = |name: &'static str, rows: i64, n: u32| {
            let next = sessions.borrow()[name].next(rows, &op_id(n));
            store_outcome(next, |d| match d {
                pietto_jobs::py::DeliveryOrSavedScopeEnd::SavedScopeEnd(e) => Value::Array(vec![
                    str_value("END"),
                    str_value(&e.terminal),
                    str_value(&e.consumer),
                    str_value(&e.generation),
                    str_value(&e.checkpoint),
                    str_value(&e.scope),
                    int_value(e.extent),
                    int_value(e.acknowledged),
                    Value::Array(vec![int_value(e.verified.0), int_value(e.verified.1)]),
                    Value::Bool(e.schema.is_none()),
                    e.observed_end.map_or(Value::Null, int_value),
                    ranges_value(&e.holes),
                    Value::Array(
                        (e.layers.iter())
                            .map(|(k, v)| Value::Array(vec![str_value(k), v.clone()]))
                            .collect(),
                    ),
                ]),
                pietto_jobs::py::DeliveryOrSavedScopeEnd::Delivery(d) => {
                    let batch = d.batch.lock().unwrap().__arrow_c_array__(None).unwrap();
                    let payloads = dlv::_payloads(&batch, d.coordinates.as_deref()).unwrap();
                    let v = Value::Array(vec![
                        str_value(&d.identity),
                        str_value(&d.session),
                        str_value(&d.operation),
                        str_value(&d.consumer),
                        str_value(&d.generation),
                        str_value(&d.checkpoint),
                        int_value(d.start),
                        int_value(d.stop),
                        int_value(d.held_bytes),
                        Value::Array(
                            (d.occurrences().iter())
                                .map(|(g, p)| Value::Array(vec![str_value(g), int_value(*p)]))
                                .collect(),
                        ),
                        Value::Bool(d.coordinates.is_none()),
                        Value::Array(payloads.into_iter().map(Value::Str).collect()),
                    ]);
                    let key = match name {
                        "s1" => "s1-d",
                        "s2" => "s2-d",
                        _ => "s3-d",
                    };
                    deliveries.borrow_mut().insert(key, d);
                    v
                }
            })
        };
        let acked = |name: &str, delivery: &str, n: u32| {
            let d = deliveries.borrow()[delivery].clone();
            store_outcome(sessions.borrow()[name].acknowledge(&d, &op_id(n)), |r| {
                opv(&r)
            })
        };
        actual.push(("open".into(), opened("s1", &a1, 65)));
        actual.push(("open replayed".into(), opened("s1x", &a1, 65)));
        actual.push(("next rows 0".into(), issued("s1", 0, 66)));
        actual.push(("next rows 3".into(), issued("s1", 3, 66)));
        actual.push(("next 1".into(), issued("s1", 2, 67)));
        actual.push(("next pending".into(), issued("s1", 2, 68)));
        actual.push(("ack 1".into(), acked("s1", "s1-d", 69)));
        actual.push(("ack 1 replayed".into(), acked("s1", "s1-d", 69)));
        actual.push(("ack 1 again".into(), acked("s1", "s1-d", 70)));
        actual.push((
            "position".into(),
            ok_value(int_value(sessions.borrow()["s1"].position())),
        ));
        actual.push(("next 2".into(), issued("s1", 2, 71)));
        actual.push(("open second".into(), opened("s2", &a1, 72)));
        actual.push(("ack stale".into(), acked("s1", "s1-d", 73)));
        actual.push(("ack foreign".into(), acked("s2", "s1-d", 74)));
        actual.push(("next 2 again".into(), issued("s2", 2, 75)));
        actual.push(("ack 2".into(), acked("s2", "s2-d", 76)));
        actual.push(("next 3".into(), issued("s2", 2, 77)));
        actual.push(("ack 3".into(), acked("s2", "s2-d", 78)));
        actual.push(("end".into(), issued("s2", 2, 79)));
        actual.push(("end again".into(), issued("s2", 2, 80)));
        actual.push(("state 2".into(), state(1)));
        sessions.borrow()["s2"].close();
        actual.push(("next closed".into(), issued("s2", 1, 81)));
        actual.push(("open K2".into(), opened("s3", &a2, 82)));
        actual.push(("next K2 a".into(), issued("s3", 4, 83)));
        actual.push(("ack K2 a".into(), acked("s3", "s3-d", 84)));
        actual.push(("next K2 b".into(), issued("s3", 4, 85)));
        actual.push(("state K2".into(), state(2)));
        std::thread::sleep(std::time::Duration::from_millis(1100));
        actual.push(("register short".into(), register(&a3, 86, None)));
        for session in sessions.borrow().values() {
            session.close();
        }
        publisher.close().unwrap();
        let Value::Array(expected) = get(&facts, "steps") else {
            panic!()
        };
        assert_eq!(expected.len(), actual.len(), "{root}: step count");
        let (mut seen_oracle, mut seen_rust) = (Vec::new(), Vec::new());
        for (step, (name, got)) in expected.iter().zip(&actual) {
            let Value::Array(pair) = step else { panic!() };
            assert_eq!(&s(&pair[0]), name);
            // The sink's retention text names its wall-clock `retained_until`.
            let want = unretained(&normalize(&told(name, &pair[1]), &mut seen_oracle));
            let got = unretained(&normalize(got, &mut seen_rust));
            total += 1;
            if want == got {
                equal += 1;
            } else if total - equal <= 12 {
                eprintln!(
                    "DIFF {root} {name}\n  oracle: {}\n  rust:   {}",
                    dumped(&want),
                    dumped(&got)
                );
            }
        }
        ws.close().unwrap();
        let _ = std::fs::remove_dir_all(&root);
    }
    eprintln!("replay: {equal}/{total}");
    assert_eq!(equal, total);
}

/// `value` with every `"retained_until":<digits>` of its texts masked.
fn unretained(value: &Value) -> Value {
    match value {
        Value::Str(text) => {
            let text = text.as_str().expect("utf-8");
            let key = "\"retained_until\":";
            let Some(at) = text.find(key) else {
                return value.clone();
            };
            let rest = &text[at + key.len()..];
            let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
            str_value(&format!("{}{key}<t>{}", &text[..at], &rest[digits..]))
        }
        Value::Array(items) => Value::Array(items.iter().map(unretained).collect()),
        Value::Object(pairs) => Value::Object(
            (pairs.iter())
                .map(|(k, v)| (k.clone(), unretained(v)))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// `template_dump.py`'s `publication_scenario`: on a copy of each staged `-pub-rs` workspace,
/// the publication acceptance refusals, prepare (refused, new, replayed), publish (new, replay,
/// second, used), the publication records, the verified export and a complete-capture replay,
/// identities normalized by order of appearance.
#[test]
fn publication_matches_the_oracle() {
    use pietto_jobs::_project::project_public_verified_export as vx;
    let work = jobs_work();
    let text = std::fs::read_to_string(Path::new(&work).join("template.jsonl"))
        .expect("template.jsonl (tools/jobs/template_dump.py)");
    let field = |v: &Value, key: &str| match v {
        Value::Object(items) => items.iter().find_map(|(k, v)| {
            matches!(k, Key::Str(k) if k.as_str() == Some(key)).then(|| v.clone())
        }),
        _ => None,
    };
    let strs = |v: &Value| match v {
        Value::Array(items) => items.iter().map(s).collect::<Vec<_>>(),
        other => panic!("not a list: {other:?}"),
    };
    let text_of = |t: &str| pyvalue::PyStr::from(t);
    let (mut total, mut equal) = (0, 0);
    for text in text.lines() {
        let line = parse(text);
        let Some(facts) = field(&line, "publication").filter(|r| *r != Value::Null) else {
            continue;
        };
        let reader = get(&line, "reader");
        let supported: Vec<schema::Value> = match get(&line, "supported") {
            Value::Array(items) => (items.iter())
                .map(|item| match item {
                    Value::Int(i) => schema::Value::Int(i.decimal_unlimited().parse().unwrap()),
                    other => schema::Value::Str(s(other)),
                })
                .collect(),
            other => panic!("supported {other:?}"),
        };
        let (pin, producer) = (s(get(&line, "pin")), s(get(&line, "producer")));
        let source = s(get(&facts, "root"));
        let root = format!(
            "{work}/pub-{}",
            Path::new(&source).file_name().unwrap().display()
        );
        let _ = std::fs::remove_dir_all(&root);
        assert!(spawned(Command::new("cp").args(["-a", &source, &root])).success());
        let ws = Arc::new(
            open_profiled(&root, &s(get(reader, "identity")), w::Number::Float(5.0))
                .expect("the staged workspace copy opens"),
        );
        let job = s(get(reader, "job"));
        let generation0 = strs(get(reader, "generations"))[0].clone();
        let k1 = strs(get(reader, "checkpoints"))[0].clone();
        let (template, binding, route) = cap::stored_binding(
            &ws,
            &job,
            &generation0,
            &pin,
            &producer,
            &supported,
            &supported,
        )
        .expect("stored binding");
        let (values, header) = stated(&template, &binding);
        let other = *st::ROUTES.iter().find(|r| **r != route).unwrap();
        let closing: String = w::read(&ws, |c| {
            Ok(c.query_row(
                "SELECT attempt FROM capture WHERE generation = ?",
                [&generation0],
                |r| r.get(0),
            )?)
        })
        .unwrap();
        let mut actual: Vec<(String, Value)> = Vec::new();
        let mut accepted: std::collections::HashMap<&str, Arc<pubn::PublicationAcceptance>> =
            Default::default();
        #[derive(Clone)]
        struct Accept {
            generation: String,
            checkpoint: String,
            closing: String,
            purpose: String,
            route: String,
            isolation: String,
            values: Vec<PyValue>,
            pin: String,
            seconds: i64,
        }
        let base = Accept {
            generation: generation0.clone(),
            checkpoint: k1.clone(),
            closing: closing.clone(),
            purpose: "publish test".into(),
            route: route.clone(),
            isolation: "stable".into(),
            values: values.clone(),
            pin: pin.clone(),
            seconds: 3600,
        };
        let cases: Vec<(&str, Accept)> = vec![
            (
                "checkpoint",
                Accept {
                    checkpoint: "ckp-x".into(),
                    ..base.clone()
                },
            ),
            (
                "closing",
                Accept {
                    closing: "att-x".into(),
                    ..base.clone()
                },
            ),
            (
                "purpose empty",
                Accept {
                    purpose: String::new(),
                    ..base.clone()
                },
            ),
            (
                "purpose delete",
                Accept {
                    purpose: "\x7f".into(),
                    ..base.clone()
                },
            ),
            (
                "seconds 0",
                Accept {
                    seconds: 0,
                    ..base.clone()
                },
            ),
            (
                "seconds max",
                Accept {
                    seconds: pubn::MAX_ACCEPTANCE_SECONDS + 1,
                    ..base.clone()
                },
            ),
            (
                "route",
                Accept {
                    route: other.into(),
                    ..base.clone()
                },
            ),
            (
                "isolation",
                Accept {
                    isolation: "serializable".into(),
                    ..base.clone()
                },
            ),
            (
                "values",
                Accept {
                    values: values.iter().cloned().chain([PyValue::None]).collect(),
                    ..base.clone()
                },
            ),
            (
                "generation",
                Accept {
                    generation: format!("gen-{ZERO}"),
                    ..base.clone()
                },
            ),
            (
                "checkpoint unknown",
                Accept {
                    checkpoint: format!("ckp-{ZERO}"),
                    ..base.clone()
                },
            ),
            (
                "pin",
                Accept {
                    pin: "x".into(),
                    ..base.clone()
                },
            ),
            ("ok", base.clone()),
            (
                "unknown closing",
                Accept {
                    closing: format!("att-{ZERO}"),
                    ..base.clone()
                },
            ),
            (
                "short",
                Accept {
                    seconds: 3,
                    ..base.clone()
                },
            ),
        ];
        for (name, a) in cases {
            if name == "short" {
                // accept_publication rechecks its bound: hold the clocks, or a slow host expires it.
                rep::WALL.set(Some(pubn::_wall()));
                rep::MONOTONIC.set(Some(pubn::_monotonic()));
            }
            let result = pubn::accept_publication(
                &ws,
                &job,
                &a.generation,
                &a.checkpoint,
                &a.closing,
                &text_of(&a.purpose),
                &a.route,
                &a.isolation,
                &a.values,
                &a.pin,
                &producer,
                &supported,
                a.seconds,
                header.as_ref(),
                &supported,
            );
            rep::WALL.set(None);
            rep::MONOTONIC.set(None);
            let value = store_outcome(result, |a| {
                accepted.insert(name, a.clone());
                Value::Array(vec![
                    str_value(&a.workspace),
                    str_value(&a.job),
                    str_value(&a.generation),
                    str_value(&a.checkpoint),
                    str_value(&a.closing),
                    str_value(&a.purpose),
                    str_value(&a.route),
                    str_value(&a.isolation),
                    str_value(&a.binding),
                    str_value(&a.contract),
                    int_value(a.seconds),
                ])
            });
            actual.push((format!("accept {name}"), value));
        }
        actual.push((
            "copy".into(),
            accepted.get("ok").map_or(str_value("no acceptance"), |a| {
                store_outcome(a.__reduce_ex__(4), |()| Value::Null)
            }),
        ));
        let publisher = st::claim_publisher(&ws, &job, &op_id(90)).expect("claim");
        let counts = || {
            store_outcome(
                w::read(&ws, |c| {
                    let n = |sql: &str| c.query_row(sql, [], |r| r.get::<_, i64>(0));
                    Ok(Value::Array(vec![
                        int_value(n("SELECT count(*) FROM retention")?),
                        int_value(n("SELECT count(*) FROM retention_release")?),
                    ]))
                }),
                |v| v,
            )
        };
        let prepared: std::cell::RefCell<
            std::collections::HashMap<&str, pubn::PreparedPublication>,
        > = Default::default();
        let prepare = |name: &'static str, a: &str, n: u32| {
            let Some(a) = accepted.get(a) else {
                return str_value("no acceptance");
            };
            store_outcome(pubn::prepare_publication(&publisher, a, &op_id(n)), |p| {
                let v = Value::Array(vec![
                    str_value(&p.generation),
                    str_value(&p.checkpoint),
                    str_value(&p.closing),
                    p.extent.map_or(Value::Null, int_value),
                    Value::Array(
                        (p.members.iter())
                            .map(|(c, a, b, t)| {
                                Value::Array(vec![
                                    str_value(c),
                                    int_value(*a),
                                    int_value(*b),
                                    str_value(t),
                                ])
                            })
                            .collect(),
                    ),
                    Value::Array(
                        (p.files.iter())
                            .map(|f| {
                                Value::Array(vec![
                                    str_value(&f.name),
                                    int_value(f.size),
                                    str_value(&f.digest),
                                ])
                            })
                            .collect(),
                    ),
                    str_value(&p.retention),
                    str_value(&p.descriptor),
                    str_value(&p.binding),
                    str_value(&p.contract),
                    str_value(p.state.get()),
                ]);
                prepared.borrow_mut().insert(name, p);
                v
            })
        };
        let publish = |name: &str, n: u32| {
            store_outcome(
                pubn::publish_generation(&publisher, &prepared.borrow()[name], &op_id(n)),
                |r| opv(&r),
            )
        };
        let pv_ = |p: &pubn::Publication| {
            Value::Array(vec![
                str_value(&p.job),
                str_value(&p.generation),
                str_value(&p.binding),
                str_value(&p.checkpoint),
                int_value(p.extent),
                int_value(p.members),
                str_value(&p.contract),
                str_value(&p.scheme),
                str_value(&p.closing),
                str_value(&p.retention),
                str_value(&p.descriptor),
                str_value(&p.operation),
                int_value(p.publisher_epoch),
                str_value(&p.publisher_instance),
                str_value(&p.integrity),
            ])
        };
        actual.push((
            "prepare unknown closing".into(),
            prepare("p0", "unknown closing", 91),
        ));
        actual.push(("retained".into(), counts()));
        actual.push(("prepare".into(), prepare("p1", "ok", 92)));
        actual.push(("prepare replayed".into(), prepare("p2", "ok", 92)));
        actual.push((
            "prepared copy".into(),
            store_outcome(prepared.borrow()["p1"].__reduce_ex__(4), |()| Value::Null),
        ));
        actual.push((
            "publication before".into(),
            store_outcome(pubn::publication(&ws, &job, &generation0), |p| {
                p.as_ref().map_or(Value::Null, pv_)
            }),
        ));
        actual.push(("publish".into(), publish("p1", 93)));
        actual.push(("publish replayed".into(), publish("p1", 93)));
        actual.push(("publish second".into(), publish("p2", 94)));
        actual.push((
            "states".into(),
            ok_value(Value::Array(vec![
                str_value(prepared.borrow()["p1"].state.get()),
                str_value(prepared.borrow()["p2"].state.get()),
            ])),
        ));
        actual.push(("publish used".into(), publish("p2", 95)));
        actual.push(("retained 2".into(), counts()));
        actual.push((
            "publication".into(),
            store_outcome(pubn::publication(&ws, &job, &generation0), |p| {
                pv_(&p.unwrap())
            }),
        ));
        actual.push((
            "publications".into(),
            store_outcome(pubn::publications(&ws, &job), |ps| {
                Value::Array(ps.iter().map(pv_).collect())
            }),
        ));
        actual.push(("prepare after".into(), prepare("p3", "ok", 96)));
        std::thread::sleep(std::time::Duration::from_millis(3100));
        actual.push(("prepare short".into(), prepare("p4", "short", 97)));
        let export = |extent: i64| {
            vx::open_verified_export(
                &ws,
                &job,
                &generation0,
                &k1,
                "complete_capture",
                extent,
                &text_of("export"),
                &route,
                &values,
                &pin,
                &producer,
                &supported,
                60,
                5,
                header.as_ref(),
                &supported,
            )
        };
        actual.push((
            "export".into(),
            store_outcome(
                export(5).and_then(|(a, reader)| {
                    let verified = reader.verify();
                    reader.close();
                    Ok(Value::Array(vec![
                        Value::Bool(a.consumer.starts_with("csm-")),
                        str_value(&a.scope),
                        int_value(a.extent),
                        str_value(&a.checkpoint),
                        verified?,
                    ]))
                }),
                |v| v,
            ),
        ));
        actual.push((
            "export partial".into(),
            store_outcome(export(4), |_| Value::Null),
        ));
        let a = rep::accept_saved_read(
            &ws,
            &job,
            &generation0,
            &k1,
            &format!("csm-{:032x}", 9),
            "complete_capture",
            5,
            &text_of("complete"),
            &route,
            &values,
            &pin,
            &producer,
            &supported,
            600,
            5,
            header.as_ref(),
            &supported,
        )
        .expect("complete acceptance");
        actual.push((
            "register".into(),
            store_outcome(
                rep::register_consumer(&publisher, &a, &op_id(98), None),
                |r| opv(&r),
            ),
        ));
        let session = rep::open_replay(&publisher, &a, &op_id(99)).expect("open");
        let delivery: std::cell::RefCell<Option<Arc<rep::Delivery>>> = Default::default();
        let issued = |n: u32| {
            store_outcome(session.next(5, &op_id(n)), |d| match d {
                pietto_jobs::py::DeliveryOrSavedScopeEnd::SavedScopeEnd(e) => Value::Array(vec![
                    str_value("END"),
                    str_value(&e.terminal),
                    str_value(&e.scope),
                    int_value(e.extent),
                    int_value(e.acknowledged),
                    Value::Array(vec![int_value(e.verified.0), int_value(e.verified.1)]),
                    Value::Bool(e.schema.is_none()),
                    e.observed_end.map_or(Value::Null, int_value),
                    ranges_value(&e.holes),
                    Value::Array(
                        (e.layers.iter())
                            .map(|(k, v)| Value::Array(vec![str_value(k), v.clone()]))
                            .collect(),
                    ),
                ]),
                pietto_jobs::py::DeliveryOrSavedScopeEnd::Delivery(d) => {
                    let batch = d.batch.lock().unwrap().__arrow_c_array__(None).unwrap();
                    let payloads = dlv::_payloads(&batch, d.coordinates.as_deref()).unwrap();
                    let v = Value::Array(vec![
                        int_value(d.start),
                        int_value(d.stop),
                        int_value(d.held_bytes),
                        Value::Array(payloads.into_iter().map(Value::Str).collect()),
                    ]);
                    *delivery.borrow_mut() = Some(d);
                    v
                }
            })
        };
        actual.push(("next".into(), issued(100)));
        let d = delivery.borrow().clone().expect("issued");
        actual.push((
            "ack".into(),
            store_outcome(session.acknowledge(&d, &op_id(101)), |r| opv(&r)),
        ));
        actual.push(("end".into(), issued(102)));
        session.close();
        {
            let sinks = format!("{work}/sinks");
            std::fs::create_dir_all(&sinks).unwrap();
            std::fs::set_permissions(&sinks, std::fs::Permissions::from_mode(0o700)).unwrap();
            let sink_root = format!(
                "{sinks}/{}",
                Path::new(&root).file_name().unwrap().display()
            );
            let _ = std::fs::remove_dir_all(&sink_root);
            let sink = Arc::new(
                create_sink_profiled(
                    &sink_root,
                    "ns",
                    1,
                    86400,
                    w::DEFAULT_BUDGET,
                    w::Number::Float(5.0),
                )
                .expect("sink"),
            );
            let described = sink.describe().unwrap();
            actual.push((
                "sink".into(),
                ok_value(Value::Array(vec![
                    str_value(&described.namespace),
                    int_value(described.epoch),
                    str_value(&described.retention),
                ])),
            ));
            let windows: std::cell::RefCell<
                std::collections::HashMap<String, Arc<dlv::WindowAcceptance>>,
            > = Default::default();
            let window = |name: &str,
                          checkpoint: Option<&str>,
                          purpose: &str,
                          seconds: i64,
                          rows: i64,
                          route: &str,
                          values: &[PyValue]| {
                store_outcome(
                    dlv::accept_window(
                        &ws,
                        &job,
                        &generation0,
                        checkpoint,
                        &text_of(purpose),
                        route,
                        values,
                        &pin,
                        &producer,
                        &supported,
                        seconds,
                        rows,
                        header.as_ref(),
                        &supported,
                    ),
                    |a| {
                        let v = Value::Array(vec![
                            str_value(&a.workspace),
                            str_value(&a.job),
                            str_value(&a.generation),
                            opt_str(&a.checkpoint),
                            str_value(&a.purpose),
                            str_value(&a.route),
                            str_value(&a.binding),
                            str_value(&a.contract),
                            str_value(&a.scheme),
                            str_value(&a.layout),
                            int_value(a.batch_rows),
                            int_value(a.seconds),
                        ]);
                        windows.borrow_mut().insert(name.to_owned(), a);
                        v
                    },
                )
            };
            let more: Vec<PyValue> = values.iter().cloned().chain([PyValue::None]).collect();
            let st_ = "stream test";
            for (name, value) in [
                (
                    "checkpoint",
                    window("w", Some("ckp-x"), st_, 600, 4, &route, &values),
                ),
                ("purpose", window("w", None, "", 600, 4, &route, &values)),
                ("seconds", window("w", None, st_, 0, 4, &route, &values)),
                ("rows", window("w", None, st_, 600, 0, &route, &values)),
                ("route", window("w", None, st_, 600, 4, other, &values)),
                ("values", window("w", None, st_, 600, 4, &route, &more)),
                ("ok", window("w ok", None, st_, 600, 4, &route, &values)),
                (
                    "K1",
                    window("w K1", Some(&k1), st_, 600, 4, &route, &values),
                ),
            ] {
                actual.push((format!("window {name}"), value));
            }
            let sinks_held: std::cell::RefCell<Option<Arc<dlv::SinkAcceptance>>> =
                Default::default();
            let sinked = |instance: &str, epoch: i64, purpose: &str, seconds: i64| {
                store_outcome(
                    dlv::accept_sink(
                        &sink,
                        instance,
                        "ns",
                        epoch,
                        &described.retention,
                        &text_of(purpose),
                        seconds,
                    ),
                    |a| {
                        let v = Value::Array(vec![
                            Value::Bool(a.sink == described.identity),
                            str_value(&a.namespace),
                            int_value(a.epoch),
                            str_value(&a.retention),
                            str_value(&a.purpose),
                            int_value(a.seconds),
                        ]);
                        *sinks_held.borrow_mut() = Some(a);
                        v
                    },
                )
            };
            let me = described.identity.clone();
            for (name, value) in [
                (
                    "instance",
                    sinked(&format!("snk-{ZERO}"), 1, "sink test", 600),
                ),
                ("epoch", sinked(&me, 2, "sink test", 600)),
                ("purpose", sinked(&me, 1, "", 600)),
                ("seconds", sinked(&me, 1, "sink test", 0)),
                ("ok", sinked(&me, 1, "sink test", 600)),
            ] {
                actual.push((format!("sink {name}"), value));
            }
            let (w_ok, s_ok) = (
                windows.borrow()["w ok"].clone(),
                sinks_held.borrow().clone().unwrap(),
            );
            let stream = |n: u32| {
                store_outcome(
                    dlv::register_stream(&publisher, &w_ok, &s_ok, &op_id(n)),
                    |r| opv(&r),
                )
            };
            actual.push(("stream".into(), stream(103)));
            actual.push(("stream replayed".into(), stream(103)));
            actual.push(("stream exists".into(), stream(104)));
            drop(s_ok);
            sink.close().unwrap();
            let _ = std::fs::remove_dir_all(&sink_root);
        }
        publisher.close().unwrap();
        let Value::Array(expected) = get(&facts, "steps") else {
            panic!()
        };
        assert_eq!(expected.len(), actual.len(), "{root}: step count");
        let (mut seen_oracle, mut seen_rust) = (Vec::new(), Vec::new());
        for (step, (name, got)) in expected.iter().zip(&actual) {
            let Value::Array(pair) = step else { panic!() };
            assert_eq!(&s(&pair[0]), name);
            // The sink's retention text names its wall-clock `retained_until`.
            let want = unretained(&normalize(&told(name, &pair[1]), &mut seen_oracle));
            let got = unretained(&normalize(got, &mut seen_rust));
            total += 1;
            if want == got {
                equal += 1;
            } else if total - equal <= 12 {
                eprintln!(
                    "DIFF {root} {name}\n  oracle: {}\n  rust:   {}",
                    dumped(&want),
                    dumped(&got)
                );
            }
        }
        ws.close().unwrap();
        let _ = std::fs::remove_dir_all(&root);
    }
    eprintln!("publication: {equal}/{total}");
    assert_eq!(equal, total);
}

/// `stream_dump.py`: on a copy of each staged `-stm-rs` workspace, one stream through every
/// session path (open, adopt, next, send, reconcile, confirm, bridge, acknowledge, retire,
/// close), identities normalized by order of appearance and the sink's wall-clock
/// `retained_until` masked.
#[test]
fn stream_matches_the_oracle() {
    use pietto_jobs::_project::project_job_sink as sk;
    use pietto_jobs::py::{DeliveryOrSavedScopeEnd, IssuedOrWaiting};
    use std::cell::RefCell;
    use std::collections::{BTreeSet, HashMap};
    let work = jobs_work();
    let text = std::fs::read_to_string(Path::new(&work).join("stream.jsonl"))
        .expect("stream.jsonl (tools/jobs/stream_dump.py)");
    let strs = |v: &Value| match v {
        Value::Array(items) => items.iter().map(s).collect::<Vec<_>>(),
        other => panic!("not a list: {other:?}"),
    };
    let text_of = |t: &str| pyvalue::PyStr::from(t);
    let opt = |v: Option<&str>| v.map_or(Value::Null, str_value);
    let missing = || str_value("missing");
    let ints = |items: &BTreeSet<i64>| Value::Array(items.iter().map(|i| int_value(*i)).collect());
    let window_value = |f: &Option<dlv::WindowFacts>| {
        f.as_ref().map_or(Value::Null, |f| {
            Value::Array(vec![
                int_value(f.ordinal),
                str_value(&f.checkpoint),
                str_value(&f.retention),
                int_value(f.start),
                int_value(f.stop),
            ])
        })
    };
    let session_value = |s: &dlv::StreamSession| {
        Value::Array(vec![
            str_value(&s.__repr__()),
            str_value(&s.identity),
            int_value(s.ordinal),
            int_value(s.position()),
            window_value(&s.window()),
            opt(s
                .window_acceptance()
                .as_ref()
                .and_then(|a| a.checkpoint.as_deref())),
            opt(s.pending().map(|p| p.__repr__()).as_deref()),
        ])
    };
    let issued_value = |s: &dlv::StreamSession, i: &Arc<dlv::Issued>| {
        Value::Array(vec![
            str_value(&i.__repr__()),
            Value::Bool(i.session == s.identity),
            str_value(&i.identity),
            window_value(&i.window),
            opt(i.delivery.as_deref()),
            int_value(i.start),
            int_value(i.stop),
            Value::Array(i.effects.iter().map(|e| str_value(&e.payload)).collect()),
            Value::Array(i.effects.iter().map(|e| int_value(e.position)).collect()),
            ints(&i.prior),
            ints(&i.confirmed()),
            Value::Bool(i.resolved()),
            Value::Bool(s.pending().is_some_and(|p| Arc::ptr_eq(&p, i))),
        ])
    };
    let detail = |i: &dlv::Issued| {
        Value::Array(
            (i.start..i.stop)
                .filter_map(|p| {
                    let (status, d) = i.outcome(p)?;
                    let d = match d {
                        dlv::Detail::Reply(r) => Value::Array(vec![
                            str_value(&r.kind),
                            str_value(&r.status),
                            str_value(&r.sink),
                            str_value(&r.namespace),
                            int_value(r.epoch),
                            str_value(&r.retention),
                            str_value(&r.workspace),
                            str_value(&r.generation),
                            int_value(r.position),
                            opt(r.digest.as_deref()),
                            opt(r.commit.as_deref()),
                            r.sequence.map_or(Value::Null, int_value),
                        ]),
                        dlv::Detail::Text(t) => str_value(&t),
                    };
                    Some(Value::Array(vec![int_value(p), str_value(&status), d]))
                })
                .collect(),
        )
    };
    let statuses = |m: indexmap::IndexMap<i64, String>| {
        Value::Array(
            m.into_iter()
                .map(|(p, o)| Value::Array(vec![int_value(p), str_value(&o)]))
                .collect(),
        )
    };
    let (mut total, mut equal) = (0, 0);
    for text in text.lines() {
        let line = parse(text);
        let reader = get(&line, "reader");
        let supported: Vec<schema::Value> = match get(&line, "supported") {
            Value::Array(items) => (items.iter())
                .map(|item| match item {
                    Value::Int(i) => schema::Value::Int(i.decimal_unlimited().parse().unwrap()),
                    other => schema::Value::Str(s(other)),
                })
                .collect(),
            other => panic!("supported {other:?}"),
        };
        let (pin, producer) = (s(get(&line, "pin")), s(get(&line, "producer")));
        let source = s(get(&line, "root"));
        let name = Path::new(&source)
            .file_name()
            .unwrap()
            .display()
            .to_string();
        let root = format!("{work}/stm-{name}");
        let _ = std::fs::remove_dir_all(&root);
        assert!(spawned(Command::new("cp").args(["-a", &source, &root])).success());
        let ws = Arc::new(
            open_profiled(&root, &s(get(reader, "identity")), w::Number::Float(5.0))
                .expect("the staged workspace copy opens"),
        );
        let job = s(get(reader, "job"));
        let generation0 = strs(get(reader, "generations"))[0].clone();
        let k1 = strs(get(reader, "checkpoints"))[0].clone();
        let (template, binding, route) = cap::stored_binding(
            &ws,
            &job,
            &generation0,
            &pin,
            &producer,
            &supported,
            &supported,
        )
        .expect("stored binding");
        let (values, header) = stated(&template, &binding);
        let publisher = st::claim_publisher(&ws, &job, &op_id(200)).expect("claim");
        let sinks = format!("{work}/sinks");
        std::fs::create_dir_all(&sinks).unwrap();
        std::fs::set_permissions(&sinks, std::fs::Permissions::from_mode(0o700)).unwrap();
        let sink_root = format!("{sinks}/stm-{name}");
        let _ = std::fs::remove_dir_all(&sink_root);
        let five = w::Number::Float(5.0);
        let sink = Arc::new(
            create_sink_profiled(&sink_root, "ns", 1, 86400, w::DEFAULT_BUDGET, five)
                .expect("sink"),
        );
        let described = sink.describe().unwrap();
        let second = Arc::new(open_sink_profiled(&sink_root, &described.identity, five).unwrap());
        let accepted = |handle: &Arc<sk::Sink>| {
            let (identity, retention) = (&described.identity, &described.retention);
            dlv::accept_sink(handle, identity, "ns", 1, retention, &text_of("sink"), 600)
                .expect("sink acceptance")
        };
        let (sa, sa2) = (accepted(&sink), accepted(&second));
        let window = |checkpoint: Option<&str>| {
            dlv::accept_window(
                &ws,
                &job,
                &generation0,
                checkpoint,
                &text_of("stream"),
                &route,
                &values,
                &pin,
                &producer,
                &supported,
                600,
                4,
                header.as_ref(),
                &supported,
            )
            .expect("window acceptance")
        };
        let (w0, wk) = (window(None), window(Some(&k1)));
        let registered = dlv::register_stream(&publisher, &w0, &sa, &op_id(201)).expect("stream");
        let stream = s(registered.get("stream").unwrap());
        let mut actual: Vec<(String, Value)> =
            vec![("stream".into(), ok_value(str_value(&stream)))];
        let sessions: RefCell<HashMap<&str, Arc<dlv::StreamSession>>> = Default::default();
        let issued: RefCell<HashMap<&str, Arc<dlv::Issued>>> = Default::default();
        let session = |name: &str| sessions.borrow().get(name).cloned();
        let opened = |name: &'static str,
                      n: u32,
                      acceptance: &Arc<dlv::SinkAcceptance>,
                      read: Option<&Arc<dlv::WindowAcceptance>>,
                      identity: &str| {
            let result = dlv::open_stream(&publisher, identity, acceptance, read, &op_id(n));
            store_outcome(result, |s| {
                let v = session_value(&s);
                sessions.borrow_mut().insert(name, s);
                v
            })
        };
        let nxt = |name: &'static str, s: &str, rows: i64, n: u32| {
            let Some(session) = session(s) else {
                return missing();
            };
            store_outcome(session.next(rows, &op_id(n)), |item| match item {
                IssuedOrWaiting::Waiting(w) => Value::Array(vec![
                    str_value("WAITING"),
                    str_value(&w.terminal),
                    w.window.map_or(Value::Null, int_value),
                    int_value(w.position),
                    opt(w.checkpoint.as_deref()),
                    w.observed_end.map_or(Value::Null, int_value),
                    ranges_value(&w.holes),
                    Value::Bool(w.complete_coverage),
                    Value::Bool(w.schema.is_none()),
                ]),
                IssuedOrWaiting::Issued(i) => {
                    let v = issued_value(&session, &i);
                    issued.borrow_mut().insert(name, i);
                    v
                }
            })
        };
        let with = |s: &str, i: &str, call: &dyn Fn(&dlv::StreamSession, &dlv::Issued) -> Value| {
            let i = issued.borrow().get(i).cloned();
            match (session(s), i) {
                (Some(s), Some(i)) => call(&s, &i),
                _ => missing(),
            }
        };
        let sent = |s: &str, i: &str| with(s, i, &|s, i| store_outcome(s.send(i), statuses));
        let reconciled =
            |s: &str, i: &str| with(s, i, &|s, i| store_outcome(s.reconcile(i), statuses));
        let confirmed = |s: &str, i: &str, n: u32| {
            with(s, i, &|s, i| {
                store_outcome(s.confirm(i, &op_id(n)), |r| opv(&r))
            })
        };
        let acknowledged = |s: &str, i: &str, n: u32| {
            with(s, i, &|s, i| {
                store_outcome(s.acknowledge(i, &op_id(n)), |r| opv(&r))
            })
        };
        let after = |s: &str, i: &str| {
            with(s, i, &|s, i| {
                ok_value(Value::Array(vec![
                    int_value(s.position()),
                    Value::Bool(s.pending().is_none()),
                    Value::Bool(i.resolved()),
                    ints(&i.confirmed()),
                    detail(i),
                ]))
            })
        };
        let adopted = |s: &str, a: &Arc<dlv::WindowAcceptance>, n: u32| match session(s) {
            Some(s) => store_outcome(s.adopt(a, &op_id(n)), |r| opv(&r)),
            None => missing(),
        };
        let state = || store_outcome(dlv::stream_state(&ws, &stream), |st| stream_value(&st));
        let shown = |s: &str| session(s).map_or_else(missing, |s| ok_value(session_value(&s)));
        let zero = format!("stm-{ZERO}");
        let mut push = |name: &str, value: Value| actual.push((name.to_owned(), value));
        push("open malformed", opened("x", 202, &sa, None, "stm-x"));
        push("open unknown", opened("x", 203, &sa, None, &zero));
        push("open", opened("s1", 204, &sa2, None, &stream));
        push("open replayed", opened("x", 204, &sa2, None, &stream));
        push("s1 next unread", nxt("x", "s1", 2, 205));
        push("s1 adopt none", adopted("s1", &w0, 206));
        push("s1 adopt", adopted("s1", &wk, 207));
        push("s1 session", shown("s1"));
        push("s1 adopt current", adopted("s1", &wk, 208));
        push("s1 adopt replayed", adopted("s1", &wk, 207));
        push("s1 rows 0", nxt("x", "s1", 0, 209));
        push("s1 rows 5", nxt("x", "s1", 5, 209));
        push("s1 next", nxt("i1", "s1", 2, 209));
        push("s1 next pending", nxt("x", "s1", 2, 210));
        push("s1 confirm nothing", confirmed("s1", "i1", 211));
        push("s1 send", sent("s1", "i1"));
        push("s1 send again", sent("s1", "i1"));
        push("s1 confirm", confirmed("s1", "i1", 212));
        push("s1 after", after("s1", "i1"));
        push("s1 confirm again", confirmed("s1", "i1", 213));
        push("s1 next 4", nxt("i2", "s1", 4, 214));
        second.retire();
        push("s1 send retired", sent("s1", "i2"));
        push("s1 reconcile retired", reconciled("s1", "i2"));
        push("s1 confirm unknown", confirmed("s1", "i2", 215));
        push("s1 after 2", after("s1", "i2"));
        push("state 1", state());
        push("open read wrong", opened("x", 216, &sa, Some(&w0), &stream));
        push("open s2", opened("s2", 217, &sa, Some(&wk), &stream));
        push("s1 send stale", sent("s1", "i2"));
        push("s2 next", nxt("i3", "s2", 4, 218));
        push("s2 send", sent("s2", "i3"));
        push("s2 after", after("s2", "i3"));
        push("open s3", opened("s3", 219, &sa, Some(&wk), &stream));
        push("s2 confirm stale", confirmed("s2", "i3", 220));
        push("s2 reconcile stale", reconciled("s2", "i3"));
        push("s3 next", nxt("i4", "s3", 4, 221));
        push("open s4", opened("s4", 222, &sa, Some(&wk), &stream));
        push("s3 send stale", sent("s3", "i4"));
        push("s3 reconcile stale", reconciled("s3", "i4"));
        push("s3 after", after("s3", "i4"));
        push("s4 send foreign", sent("s4", "i4"));
        push("s4 next", nxt("i5", "s4", 4, 223));
        push("s4 send", sent("s4", "i5"));
        push("s4 confirm", confirmed("s4", "i5", 224));
        push("s4 after", after("s4", "i5"));
        push("s4 waiting", nxt("x", "s4", 4, 225));
        push("s4 acknowledge unbridged", acknowledged("s4", "i5", 226));
        push("s4 adopt current", adopted("s4", &wk, 227));
        let a = rep::accept_saved_read(
            &ws,
            &job,
            &generation0,
            &k1,
            &format!("csm-{:032x}", 7),
            "complete_capture",
            5,
            &text_of("bridge"),
            &route,
            &values,
            &pin,
            &producer,
            &supported,
            600,
            5,
            header.as_ref(),
            &supported,
        )
        .expect("saved read");
        let register = rep::register_consumer(&publisher, &a, &op_id(230), None);
        push("register", store_outcome(register, |r| opv(&r)));
        let replay = Arc::new(rep::open_replay(&publisher, &a, &op_id(231)).expect("replay"));
        let deliveries: RefCell<HashMap<&str, Arc<rep::Delivery>>> = Default::default();
        let delivered = |name: &'static str, n: u32| {
            store_outcome(replay.next(3, &op_id(n)), |d| match d {
                DeliveryOrSavedScopeEnd::Delivery(d) => {
                    let v = Value::Array(vec![int_value(d.start), int_value(d.stop)]);
                    deliveries.borrow_mut().insert(name, d);
                    v
                }
                DeliveryOrSavedScopeEnd::SavedScopeEnd(_) => str_value("END"),
            })
        };
        let bridged = |name: &'static str, d: &str, n: u32| {
            let d = deliveries.borrow().get(d).cloned();
            match (session("s4"), d) {
                (Some(s4), Some(d)) => store_outcome(s4.bridge(&replay, &d, &op_id(n)), |i| {
                    let v = issued_value(&s4, &i);
                    issued.borrow_mut().insert(name, i);
                    v
                }),
                _ => missing(),
            }
        };
        push("deliver 1", delivered("d1", 232));
        push("bridge 1", bridged("b1", "d1", 233));
        push("bridge send", sent("s4", "b1"));
        push("bridge acknowledge", acknowledged("s4", "b1", 234));
        push("bridge again", bridged("x", "d1", 235));
        push("deliver 2", delivered("d2", 236));
        push("bridge 2", bridged("b2", "d2", 237));
        push("bridge acknowledge 2", acknowledged("s4", "b2", 238));
        push("replay position", ok_value(int_value(replay.position())));
        replay.close();
        push("state 2", state());
        let retire = || {
            store_outcome(dlv::retire_stream(&publisher, &stream, &op_id(240)), |r| {
                opv(&r)
            })
        };
        push("retire", retire());
        push("retire replayed", retire());
        push("s4 adopt retired", adopted("s4", &wk, 241));
        push("s4 next retired", nxt("x", "s4", 4, 242));
        push("open retired", opened("x", 243, &sa, Some(&wk), &stream));
        push("state 3", state());
        if let Some(s4) = session("s4") {
            s4.close();
        }
        push("s4 next closed", nxt("x", "s4", 1, 244));
        push("s4 closed", shown("s4"));
        for s in ["s1", "s2", "s3"] {
            if let Some(s) = session(s) {
                s.close();
            }
        }
        sink.close().unwrap();
        second.close().unwrap();
        publisher.close().unwrap();
        let Value::Array(expected) = get(&line, "steps") else {
            panic!()
        };
        assert_eq!(expected.len(), actual.len(), "{root}: step count");
        let (mut seen_oracle, mut seen_rust) = (Vec::new(), Vec::new());
        for (step, (name, got)) in expected.iter().zip(&actual) {
            let Value::Array(pair) = step else { panic!() };
            assert_eq!(&s(&pair[0]), name);
            let want = unretained(&normalize(&pair[1], &mut seen_oracle));
            let got = unretained(&normalize(got, &mut seen_rust));
            total += 1;
            if want == got {
                equal += 1;
            } else if total - equal <= 12 {
                eprintln!(
                    "DIFF {root} {name}\n  oracle: {}\n  rust:   {}",
                    dumped(&want),
                    dumped(&got)
                );
            }
        }
        ws.close().unwrap();
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&sink_root);
    }
    eprintln!("stream: {equal}/{total}");
    assert_eq!(equal, total);
}

/// A route owner with fixed attributes, as `attempt_dump.py`'s (the owner class made without
/// `__init__`): ATTEMPTED/OBSERVED/COMMIT_ACK/COMPLETE/CLEAN, 3 rows, a primary and a cleanup
/// failure, cancel requested only.
struct FakeOwner {
    route: &'static str,
    request: Arc<pietto_exec::_project::project_execution::ExecutionRequest>,
    captured: pietto_exec::_project::project_execution_binding_verification::State,
    closed: bool,
}
impl pietto_exec::_project::project_execution::CompiledOwner for FakeOwner {
    fn owner_route(&self) -> &'static str {
        self.route
    }
    fn request(&self) -> Arc<pietto_exec::_project::project_execution::ExecutionRequest> {
        self.request.clone()
    }
    fn captured(&self) -> pietto_exec::_project::project_execution_binding_verification::State {
        self.captured.clone()
    }
    fn outcome(&self) -> pietto_exec::_project::project_execution::ExecutionOutcome {
        use pietto_exec::_project::project_execution::{ExecutionFailure, ExecutionFailureBase};
        let failure = |phase: &str, kind: &str| {
            ExecutionFailure::ExecutionFailureBase(Arc::new(ExecutionFailureBase {
                phase: phase.to_owned(),
                kind: kind.to_owned(),
                sqlstate: None,
                detail: None,
            }))
        };
        pietto_exec::_project::project_execution::ExecutionOutcome {
            attempt: "ATTEMPTED".to_owned(),
            source: "OBSERVED".to_owned(),
            transaction: "COMMIT_ACK".to_owned(),
            delivery: "COMPLETE".to_owned(),
            cleanup: "CLEAN".to_owned(),
            rows: 3,
            batches: 1,
            bytes: 10,
            primary: Some(failure("execute", "server")),
            cleanup_failures: vec![failure("close", "transport")],
            cancel_requested: true,
            cancel_sent: false,
            cancel_observed: false,
            notes: Vec::new(),
        }
    }
    fn qualified(&self) -> bool {
        true
    }
    fn context_open(&self) -> bool {
        false
    }
    fn guard_states(&self) -> Option<Vec<String>> {
        None
    }
    fn closed(&self) -> bool {
        self.closed
    }
    fn transaction(&self) -> String {
        "COMMIT_ACK".to_owned()
    }
    fn guarded_request(
        &self,
    ) -> Option<Arc<pietto_exec::_project::project_guard_runtime::GuardedExecutionRequest>> {
        None
    }
    fn refined_request(
        &self,
    ) -> Option<Arc<pietto_exec::_project::project_refinement_enumeration::RefinedExecutionRequest>>
    {
        None
    }
    fn source_admissions(
        &self,
    ) -> Option<Arc<pietto_exec::_project::project_execution_source::SourceAdmissions>> {
        None
    }
}

/// `attempt_dump.py`: on a copy of each staged `-att-rs` workspace, a new attempt of the first
/// generation and `record_attempt` with fake route owners (another binding, another isolation,
/// the other owner class, a changed request, an open owner, the checked owner new, replayed and
/// again) and the stored terminal and closing observation; identities (binding references
/// included) normalized by order of appearance.
#[test]
fn attempt_matches_the_oracle() {
    use pietto_exec::_project::project_execution::{
        ExecutionLimits, ExecutionRequest, MySQLAccess, PostgresAccess, compiled_output,
        request_state,
    };
    use pietto_exec::py::PostgresAccessOrMySQLAccess as Access;
    let work = jobs_work();
    let text = std::fs::read_to_string(Path::new(&work).join("attempt.jsonl"))
        .expect("attempt.jsonl (tools/jobs/attempt_dump.py)");
    let strs = |v: &Value| match v {
        Value::Array(items) => items.iter().map(s).collect::<Vec<_>>(),
        other => panic!("not a list: {other:?}"),
    };
    // `pietto-binding-v1:<hex>` is a binding identity: rename it so `normalize` numbers it.
    fn rebound(value: &Value) -> Value {
        match value {
            Value::Str(text) => str_value(
                &text
                    .as_str()
                    .unwrap()
                    .replace("pietto-binding-v1:", "bind-"),
            ),
            Value::Array(items) => Value::Array(items.iter().map(rebound).collect()),
            Value::Object(pairs) => Value::Object(
                (pairs.iter())
                    .map(|(k, v)| (k.clone(), rebound(v)))
                    .collect(),
            ),
            other => other.clone(),
        }
    }
    let (mut total, mut equal) = (0, 0);
    for text in text.lines() {
        let line = parse(text);
        let reader = get(&line, "reader");
        let supported: Vec<schema::Value> = match get(&line, "supported") {
            Value::Array(items) => (items.iter())
                .map(|item| match item {
                    Value::Int(i) => schema::Value::Int(i.decimal_unlimited().parse().unwrap()),
                    other => schema::Value::Str(s(other)),
                })
                .collect(),
            other => panic!("supported {other:?}"),
        };
        let (pin, producer) = (s(get(&line, "pin")), s(get(&line, "producer")));
        let source = s(get(&line, "root"));
        let name = Path::new(&source)
            .file_name()
            .unwrap()
            .display()
            .to_string();
        let root = format!("{work}/att-{name}");
        let _ = std::fs::remove_dir_all(&root);
        assert!(spawned(Command::new("cp").args(["-a", &source, &root])).success());
        let ws = Arc::new(
            open_profiled(&root, &s(get(reader, "identity")), w::Number::Float(5.0))
                .expect("the staged workspace copy opens"),
        );
        let job = s(get(reader, "job"));
        let generation0 = strs(get(reader, "generations"))[0].clone();
        let bound = || {
            cap::stored_binding(
                &ws,
                &job,
                &generation0,
                &pin,
                &producer,
                &supported,
                &supported,
            )
            .expect("stored binding")
        };
        let (_, binding, route) = bound();
        let publisher = st::claim_publisher(&ws, &job, &op_id(300)).expect("claim");
        let mut actual: Vec<(String, Value)> = Vec::new();
        let attempt = st::open_attempt(&publisher, &generation0, &binding, &op_id(301))
            .expect("open attempt");
        actual.push((
            "attempt".into(),
            ok_value(Value::Array(vec![
                int_value(attempt.ordinal),
                str_value(&attempt.route),
                str_value(&attempt.isolation),
            ])),
        ));
        let request = |binding: &Arc<ExecutionBinding>, isolation: &str| {
            let (output, _, _) = compiled_output(binding, &supported).expect("output");
            let access = if route.starts_with("postgres") {
                Access::PostgresAccess(Arc::new(PostgresAccess {
                    host: "127.0.0.1".to_owned(),
                    port: 5432,
                    database: "d".to_owned(),
                    user: "u".to_owned(),
                    password: "p".to_owned(),
                    sslmode: "disable".to_owned(),
                    ca_file: None,
                }))
            } else {
                Access::MySQLAccess(Arc::new(MySQLAccess {
                    host: "127.0.0.1".to_owned(),
                    port: 3306,
                    database: "d".to_owned(),
                    user: "u".to_owned(),
                    password: "p".to_owned(),
                    ca_file: "/ca.pem".to_owned(),
                    account: "u@%".to_owned(),
                    roles: "NONE".to_owned(),
                    verify_identity: true,
                    loopback_tls_exception: false,
                    transaction_observation: "performance_schema_own_transaction".to_owned(),
                }))
            };
            Arc::new(ExecutionRequest {
                artifact: binding.artifact.clone(),
                contract: Some(output.contract.clone()),
                access,
                limits: Arc::new(ExecutionLimits::default()),
                isolation: isolation.to_owned(),
                source_requirement: None,
                binding: Some(binding.clone()),
                projection: None,
                output: Some(output),
                mysql_deployment: None,
                route: route.clone(),
                postgres_adbc_deployment: None,
                postgres_deployment: None,
                proven: Default::default(),
            })
        };
        let kind: &'static str = match route.as_str() {
            "postgres_rows" => "postgres_rows",
            "postgres_adbc" => "postgres_adbc",
            _ => "mysql_rows",
        };
        let other = if kind == "postgres_rows" {
            "postgres_adbc"
        } else {
            "postgres_rows"
        };
        let owner = |route: &'static str, request: Arc<ExecutionRequest>, closed: bool| FakeOwner {
            route,
            captured: request_state(&request),
            request,
            closed,
        };
        let record = |o: &FakeOwner, n: u32| {
            store_outcome(
                st::record_attempt(&publisher, &attempt, o, &op_id(n)),
                |r| opv(&r),
            )
        };
        let changed = FakeOwner {
            captured: Default::default(),
            ..owner(kind, request(&binding, "stable"), true)
        };
        let checked = owner(kind, request(&binding, "stable"), true);
        for (name, value) in [
            (
                "other binding",
                record(&owner(kind, request(&bound().1, "stable"), true), 302),
            ),
            (
                "isolation",
                record(&owner(kind, request(&binding, "serializable"), true), 303),
            ),
            (
                "other owner",
                record(&owner(other, request(&binding, "stable"), true), 304),
            ),
            ("changed", record(&changed, 305)),
            (
                "open",
                record(&owner(kind, request(&binding, "stable"), false), 306),
            ),
            ("record", record(&checked, 307)),
            ("record replayed", record(&checked, 307)),
            ("record again", record(&checked, 308)),
        ] {
            actual.push((name.into(), value));
        }
        let stored = w::read(&ws, |c| {
            let terminal: (String, String) = c.query_row(
                "SELECT kind, outcome FROM attempt_terminal WHERE attempt = ?",
                [&attempt.identity],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            let closing: (i64, i64, Option<String>, String) = c.query_row(
                "SELECT closed, rows, failure, cleanup FROM closing_observation WHERE attempt = ?",
                [&attempt.identity],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )?;
            Ok(Value::Array(vec![
                Value::Array(vec![str_value(&terminal.0), str_value(&terminal.1)]),
                Value::Array(vec![
                    int_value(closing.0),
                    int_value(closing.1),
                    closing.2.as_deref().map_or(Value::Null, str_value),
                    str_value(&closing.3),
                ]),
            ]))
        });
        actual.push(("stored".into(), store_outcome(stored, |v| v)));
        publisher.close().unwrap();
        let Value::Array(expected) = get(&line, "steps") else {
            panic!()
        };
        assert_eq!(expected.len(), actual.len(), "{root}: step count");
        let (mut seen_oracle, mut seen_rust) = (Vec::new(), Vec::new());
        for (step, (name, got)) in expected.iter().zip(&actual) {
            let Value::Array(pair) = step else { panic!() };
            assert_eq!(&s(&pair[0]), name);
            let want = normalize(&rebound(&pair[1]), &mut seen_oracle);
            let got = normalize(&rebound(got), &mut seen_rust);
            total += 1;
            if want == got {
                equal += 1;
            } else if total - equal <= 12 {
                eprintln!(
                    "DIFF {root} {name}\n  oracle: {}\n  rust:   {}",
                    dumped(&want),
                    dumped(&got)
                );
            }
        }
        ws.close().unwrap();
        let _ = std::fs::remove_dir_all(&root);
    }
    eprintln!("attempt: {equal}/{total}");
    assert_eq!(equal, total);
}

/// `tools/jobs/extraction_dump.py`: recorded R2 specifications (`_recorded_refinement`,
/// `verified_stored_output`, `specification`) and the recovery family without a live owner.
#[test]
fn extraction_matches_the_oracle() {
    use pietto_exec::_project::project_execution::compiled_output;
    let work = jobs_work();
    let text = std::fs::read_to_string(Path::new(&work).join("extraction.jsonl"))
        .expect("extraction.jsonl (tools/jobs/extraction_dump.py)");
    const CLOCK: &str = "2024-02-29 12:30:00.000007";
    let (mut total, mut equal, mut skipped) = (0, 0, 0);
    let mut pending = Vec::new();
    for text in text.lines() {
        let line = parse(text);
        let steps = match &line {
            Value::Object(items) => (items.iter())
                .find(|(k, _)| matches!(k, Key::Str(k) if k.as_str() == Some("steps")))
                .map(|(_, v)| v),
            _ => None,
        };
        let Some(Value::Array(expected)) = steps else {
            skipped += 1;
            continue;
        };
        let supported: Vec<schema::Value> = match get(&line, "supported") {
            Value::Array(items) => (items.iter())
                .map(|item| match item {
                    Value::Int(i) => schema::Value::Int(i.decimal_unlimited().parse().unwrap()),
                    other => schema::Value::Str(s(other)),
                })
                .collect(),
            other => panic!("supported {other:?}"),
        };
        let (pin, producer) = (s(get(&line, "pin")), s(get(&line, "producer")));
        let (job, generation) = (s(get(&line, "job")), s(get(&line, "generation")));
        let (route, spec) = (s(get(&line, "route")), s(get(&line, "spec")));
        let (identity, now) = (
            s(get(&line, "identity")),
            get(&line, "now") == &Value::Bool(true),
        );
        let refined = s(get(&line, "kind")) == "refined";
        let source = s(get(&line, "root"));
        let name = Path::new(&source)
            .file_name()
            .unwrap()
            .display()
            .to_string();
        let root = format!("{work}/ext-{name}");
        let _ = std::fs::remove_dir_all(&root);
        assert!(spawned(Command::new("cp").args(["-a", &source, &root])).success());
        // A template another lane's todo!() or expect() stops is pending: a failure.
        let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let ws = Arc::new(
                open_profiled(&root, &identity, w::Number::Float(5.0))
                    .expect("the extraction workspace copy opens"),
            );
            let mut actual: Vec<(String, Value)> = Vec::new();
            let stored = || {
                store_outcome(
                    cap::stored_output(
                        &ws,
                        &job,
                        &generation,
                        &pin,
                        &producer,
                        &supported,
                        &supported,
                    ),
                    |o| {
                        strings(&[
                            o.job.clone(),
                            o.generation.clone(),
                            o.contract.clone(),
                            o.scheme.clone(),
                        ])
                    },
                )
            };
            let put = |text: &str| {
                w::write(&ws, |c| {
                    c.execute(
                        "UPDATE extraction SET specification = ? WHERE generation = ?",
                        [text, &generation],
                    )?;
                    Ok(())
                })
                .unwrap()
            };
            let Value::Array(texts) = get(&line, "texts") else {
                panic!()
            };
            for item in texts {
                let Value::Array(pair) = item else { panic!() };
                put(&s(&pair[1]));
                actual.push((format!("stored {}", s(&pair[0])), stored()));
            }
            put(&spec);
            actual.push((
                "state".into(),
                store_outcome(ext::extraction_state(&ws, &job, &generation), |v| {
                    extraction_value(&v)
                }),
            ));
            let (template, binding, _) = cap::stored_binding(
                &ws,
                &job,
                &generation,
                &pin,
                &producer,
                &supported,
                &supported,
            )
            .expect("stored binding");
            let (output, refinement, _) = compiled_output(&binding, &supported).expect("output");
            let refinement = refinement.unwrap_or_else(|| {
                cap::_recorded_refinement(&binding, &output, &route, "stable", &spec)
                    .expect("the recorded refinement")
            });
            let other_route = *st::ROUTES.iter().find(|r| **r != route).unwrap();
            let clock = if now { str_value(CLOCK) } else { Value::Null };
            for (name, isolation, at) in [
                ("spec", "stable", clock.clone()),
                ("spec serializable", "serializable", clock.clone()),
                ("spec route", "stable", clock.clone()),
                (
                    "spec clock swapped",
                    "stable",
                    if now { Value::Null } else { str_value(CLOCK) },
                ),
                ("spec clock bad", "stable", str_value("x")),
                ("spec clock int", "stable", int_value(5)),
                (
                    "spec clock iso",
                    "stable",
                    str_value("2024-02-29T12:30:00.000007"),
                ),
                (
                    "spec clock other",
                    "stable",
                    str_value("2000-01-01 00:00:00.000000"),
                ),
            ] {
                let r = if name == "spec route" {
                    other_route
                } else {
                    route.as_str()
                };
                let got = ext::specification(&refinement, &output, r, isolation, &at);
                actual.push((name.into(), store_outcome(got, |t| str_value(&t))));
            }
            let (values, header) = stated(&template, &binding);
            #[derive(Clone)]
            struct Accept {
                job: String,
                checkpoint: Option<String>,
                purpose: String,
                pin: String,
                seconds: i64,
            }
            let base = Accept {
                job: job.clone(),
                checkpoint: None,
                purpose: "recovery test".into(),
                pin: pin.clone(),
                seconds: 3600,
            };
            let accept = |a: &Accept| {
                ext::accept_recovery(
                    &ws,
                    &a.job,
                    &generation,
                    a.checkpoint.as_deref(),
                    &pyvalue::PyStr::from(a.purpose.as_str()),
                    &values,
                    &a.pin,
                    &producer,
                    &supported,
                    a.seconds,
                    None,
                    None,
                    header.as_ref(),
                    &supported,
                )
            };
            let facts_of = |a: &ext::RecoveryAcceptance| {
                Value::Array(vec![
                    Value::Bool(a.workspace == identity),
                    str_value(&a.job),
                    str_value(&a.generation),
                    opt_str(&a.checkpoint),
                    str_value(&a.purpose),
                    str_value(&a.route),
                    str_value(&a.isolation),
                    int_value(a.frontier),
                    int_value(a.reach),
                    int_value(a.rows),
                    a.known.map_or(Value::Null, int_value),
                    int_value(a.seconds),
                    opt_str(&a.clock),
                ])
            };
            let replay = |checkpoint: Option<&str>| {
                store_outcome(
                    ext::continuation_replay_request(
                        &ws,
                        &job,
                        &generation,
                        checkpoint,
                        &values,
                        &pin,
                        &producer,
                        &supported,
                        None,
                        None,
                        header.as_ref(),
                        &supported,
                    ),
                    |v| v,
                )
            };
            if !refined {
                actual.push((
                    "accept unrefined".into(),
                    store_outcome(accept(&base), |a| facts_of(&a)),
                ));
            } else {
                actual.push(("replay request".into(), replay(None)));
                actual.push(("replay request checkpoint".into(), replay(Some("x"))));
                let with = |f: &dyn Fn(&mut Accept)| {
                    let mut a = base.clone();
                    f(&mut a);
                    a
                };
                for (name, a) in [
                    ("purpose empty", with(&|a| a.purpose = String::new())),
                    ("purpose newline", with(&|a| a.purpose = "a\nb".into())),
                    ("purpose long", with(&|a| a.purpose = "é".repeat(129))),
                    ("seconds 0", with(&|a| a.seconds = 0)),
                    ("seconds long", with(&|a| a.seconds = 86401)),
                    ("checkpoint bad", with(&|a| a.checkpoint = Some("x".into()))),
                    (
                        "checkpoint absent",
                        with(&|a| a.checkpoint = Some(format!("ckp-{}", "0".repeat(32)))),
                    ),
                    ("pin", with(&|a| a.pin = "0".repeat(64))),
                    (
                        "job",
                        with(&|a| {
                            a.job = format!("job-{}", "0".repeat(32));
                            a.purpose = "p".into();
                            a.seconds = 60;
                        }),
                    ),
                ] {
                    actual.push((
                        format!("accept {name}"),
                        store_outcome(accept(&a), |a| facts_of(&a)),
                    ));
                }
                let held = accept(&base);
                let ok = held.as_ref().ok().cloned();
                actual.push(("accept".into(), store_outcome(held, |a| facts_of(&a))));
                if let Some(a) = ok {
                    actual.push((
                        "continuation request".into(),
                        store_outcome(ext::continuation_request(&a), |v| v),
                    ));
                    actual.push((
                        "copy".into(),
                        store_outcome(a.__reduce_ex__(2), |()| Value::Null),
                    ));
                    actual.extend(continuation_steps(
                        &ws,
                        &root,
                        &identity,
                        (&job, &generation, &route),
                        &a,
                        &supported,
                    ));
                }
                let damaged = (texts.iter())
                    .find_map(|item| match item {
                        Value::Array(pair) if s(&pair[0]) == "contract other" => Some(s(&pair[1])),
                        _ => None,
                    })
                    .unwrap();
                put(&damaged);
                actual.push((
                    "accept damaged".into(),
                    store_outcome(accept(&base), |a| facts_of(&a)),
                ));
                actual.push(("replay request damaged".into(), replay(None)));
                put(&spec);
            }
            ws.close().unwrap();
            actual
        }));
        let Ok(actual) = run else {
            pending.push(s(get(&line, "id")));
            let _ = std::fs::remove_dir_all(&root);
            continue;
        };
        assert_eq!(expected.len(), actual.len(), "{root}: step count");
        // The continuation's attempt, chunk, checkpoint and claim identities are fresh.
        let (mut seen_expected, mut seen_actual) = (Vec::new(), Vec::new());
        for (step, (name, got)) in expected.iter().zip(&actual) {
            let Value::Array(pair) = step else { panic!() };
            assert_eq!(&s(&pair[0]), name, "{root}");
            total += 1;
            let (want, got) = (
                normalize(&pair[1], &mut seen_expected),
                normalize(got, &mut seen_actual),
            );
            if dumped(&want) == dumped(&got) {
                equal += 1;
            } else if total - equal <= 12 {
                eprintln!(
                    "DIFF {root} {name}\n  oracle: {}\n  rust:   {}",
                    dumped(&want),
                    dumped(&got)
                );
            }
        }
        let _ = std::fs::remove_dir_all(&root);
    }
    eprintln!(
        "extraction: {equal}/{total} ({skipped} templates without a refinement, {} pending: {pending:?})",
        pending.len()
    );
    assert!(pending.is_empty(), "templates Rust cannot run: {pending:?}");
    assert!(total > 0, "no extraction step ran");
    assert_eq!(equal, total);
}

/// `extraction_dump.py`'s `continuation_steps`: a `ContinuationSession` over the accepted empty
/// checkpoint on the session test's fake owner; `begin_continuation` needs a live owner's
/// qualification, so the new attempt's continuation row is written as its effect writes it.
fn continuation_steps(
    ws: &Arc<w::Workspace>,
    root: &str,
    identity: &str,
    (job, generation, route): (&str, &str, &str),
    a: &Arc<ext::RecoveryAcceptance>,
    supported: &[schema::Value],
) -> Vec<(String, Value)> {
    use pietto_exec::_project::project_execution::{compiled_output, request_state};
    use pietto_exec::_project::project_execution_reader::bind_stored_output;
    use pietto_results::_project::project_arrow_result::bind_arrow;
    use std::cell::RefCell;
    use std::rc::Rc;
    let steps: RefCell<Vec<(String, Value)>> = RefCell::new(Vec::new());
    let step = |name: &str, value: Value| steps.borrow_mut().push((name.to_owned(), value));
    let runtime = rt::_open_runtime(
        root,
        identity,
        &rt::Policy::default(),
        w::Number::Float(5.0),
        runtime_opener,
    )
    .expect("the runtime opens");
    let publisher = st::claim_publisher(ws, job, &op_id(600)).expect("claim");
    for (n, item) in (st::job_record(ws, job).unwrap().attempts.iter()).enumerate() {
        if item.terminal.is_none() {
            st::interrupt_attempt(&publisher, &item.identity, &op_id(610 + n as u32)).unwrap();
        }
    }
    let attempt = Arc::new(
        st::open_attempt(&publisher, generation, &a.binding, &op_id(620)).expect("open attempt"),
    );
    let (output, _, _) = compiled_output(&a.binding, supported).expect("output");
    let arrow = bind_arrow(
        &bind_stored_output(&output, route).expect("stored producer"),
        None,
        None,
        None,
        None,
        None,
    )
    .expect("arrow binding");
    let request = fake_request(&a.binding, route, "stable", supported);
    let o = Rc::new(RefCell::new(LiveOwner {
        route: match route {
            "postgres_rows" => "postgres_rows",
            "postgres_adbc" => "postgres_adbc",
            _ => "mysql_rows",
        },
        captured: request_state(&request),
        request,
        closed: false,
        source: "OBSERVED".to_owned(),
        payloads: None,
        arrow: arrow.clone(),
        sample: arrow_array::RecordBatch::new_empty(arrow.schema.clone()),
        script: vec![Scripted::Eof].into(),
        cancel: false,
    }));
    let dynamic: Rc<RefCell<dyn cap::CaptureOwner>> = o.clone();
    let s = ext::ContinuationSession::new(publisher.clone(), attempt.clone(), dynamic, a.clone());
    w::write(ws, |c| {
        c.execute(
            "INSERT INTO continuation(attempt, job, generation, predecessor, frontier, reach, members, rows, publisher_epoch, publisher_instance) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            rusqlite::params![
                attempt.identity,
                job,
                generation,
                a.checkpoint,
                a.frontier,
                a.reach,
                s.snapshot().members.len() as i64,
                a.rows,
                publisher.epoch,
                publisher.instance
            ],
        )?;
        Ok(())
    })
    .unwrap();
    let native = Arc::new(rt::NativeSource {
        route: route.to_owned(),
        access: no_access(),
        verify: pietto_exec::_project::project_execution::Verify::Trust,
        schemas: Vec::new(),
        limits: ExecutionLimits::default(),
        isolation: "stable".to_owned(),
        refinement: None,
        live_r2: None,
        witness: None,
        clock: None,
        supported: Vec::new(),
    });
    let admission = runtime
        .grant(
            job,
            Arc::new(rt::Unit {
                source: Some(native),
                durable: 64 << 20,
                ..rt::Unit::new("CAPTURE", root, identity, job, generation, None)
            }),
        )
        .expect("a CAPTURE admission");
    *s.admission.borrow_mut() = Some(admission);
    let sv = || {
        ok_value(Value::Array(vec![
            str_value(&s.__repr__()),
            Value::Bool(s.ready()),
            Value::Bool(s.reconciled()),
            int_value(s.matched()),
            int_value(s.observed()),
            s.terminal().as_deref().map_or(Value::Null, str_value),
            int_value(s.staged().len() as i64),
            Value::Array(
                (s.materialized.borrow().iter())
                    .map(|&(x, y)| Value::Array(vec![int_value(x), int_value(y)]))
                    .collect(),
            ),
        ]))
    };
    let held: RefCell<Option<Vec<Arc<cap::StagedChunk>>>> = RefCell::new(None);
    let stage = || {
        let got = s.stage();
        if let Ok(items) = &got {
            *held.borrow_mut() = items.clone();
        }
        store_outcome(got, |items| {
            items.map_or(Value::Null, |items| {
                Value::Array(
                    (items.iter())
                        .map(|x| {
                            Value::Array(vec![
                                str_value(&format!("{x:?}")),
                                str_value(&x.identity),
                                int_value(x.start),
                                int_value(x.stop),
                                int_value(x.batches),
                                int_value(x.size),
                                str_value(&x.descriptor),
                            ])
                        })
                        .collect(),
                )
            })
        })
    };
    let end = |n: u32| store_outcome(s.end(&op_id(n)), |r| opv(&r));
    let reconcile = |n: u32| store_outcome(s.reconcile(&op_id(n)), |r| opv(&r));
    step("cont session", sv());
    step("cont stage pending", stage());
    step("cont end open", end(630));
    o.borrow_mut().cancel = true;
    step("cont stage canceled", stage());
    step("cont reconcile canceled", reconcile(631));
    o.borrow_mut().cancel = false;
    step("cont reconcile", reconcile(640));
    step("cont reconcile again", reconcile(641));
    o.borrow_mut().payloads = Some((0, 0, 0));
    step("cont stage eof", stage());
    step("cont session eof", sv());
    let first = held
        .borrow()
        .as_ref()
        .and_then(|items| items.first().cloned());
    if let Some(first) = first {
        step(
            "cont publish",
            store_outcome(s.publish(&first, &op_id(650)), |r| opv(&r)),
        );
    }
    step("cont stage after", stage());
    step("cont end", end(660));
    step("cont end again", end(661));
    s.close();
    step(
        "cont state",
        store_outcome(ext::extraction_state(ws, job, generation), |v| {
            extraction_value(&v)
        }),
    );
    for (table, sql) in [
        (
            "continuation",
            "SELECT attempt, job, generation, predecessor, frontier, reach, members, rows, publisher_epoch FROM continuation",
        ),
        (
            "reconciliation",
            "SELECT attempt, position, matched, publisher_epoch FROM reconciliation",
        ),
        (
            "continuation_end",
            "SELECT attempt, generation, observed, source, staged, checkpoint, publisher_epoch FROM continuation_end",
        ),
        (
            "chunk",
            "SELECT identity, attempt, start, stop, batches, bytes, descriptor FROM chunk",
        ),
        (
            "checkpoint",
            "SELECT identity, ordinal, frontier, members, rows FROM checkpoint",
        ),
        (
            "operation",
            // publish_chunk's request holds the file digest, over fresh identities.
            "SELECT kind, request, result FROM operation WHERE kind IN ('claim_chunk', 'reconcile_extraction', 'end_continuation') ORDER BY sequence",
        ),
    ] {
        step(
            &format!("cont rows {table}"),
            store_outcome(rows_value(ws, sql), |v| v),
        );
    }
    publisher.close().unwrap();
    let _ = runtime.close(60.0);
    steps.into_inner()
}

/// `tools/jobs/runtime_dump.py units`: on a copy of each staged `-run-rs` workspace, one Runtime
/// runs REPLAY and PUBLISH units through `_binding` (stored bundle or live template), `_replay`
/// and `_publish`: refusals, deliveries taken and acknowledged, a publication, a replay stopped by
/// `close`, and every table's row count; identities normalized by order of appearance.
#[test]
fn runtime_units_match_the_oracle() {
    let work = jobs_work();
    let text = std::fs::read_to_string(Path::new(&work).join("units.jsonl"))
        .expect("units.jsonl (tools/jobs/runtime_dump.py units)");
    let strs = |v: &Value| match v {
        Value::Array(items) => items.iter().map(s).collect::<Vec<_>>(),
        other => panic!("not a list: {other:?}"),
    };
    let delivered = |d: &rep::Delivery| {
        Value::Array(vec![
            int_value(d.start),
            int_value(d.stop),
            int_value(d.held_bytes),
        ])
    };
    // The oracle waits 20 s (take), 30 s (wait) and 10 s (close); a debug build on a shared host
    // can take longer to verify a stored binding, and the timeouts reach no observed value.
    const SLOW: f64 = 300.0;
    let (mut total, mut equal) = (0, 0);
    for text in text.lines() {
        let line = parse(text);
        let reader = get(&line, "reader");
        let supported: Vec<schema::Value> = match get(&line, "supported") {
            Value::Array(items) => (items.iter())
                .map(|item| match item {
                    Value::Int(i) => schema::Value::Int(i.decimal_unlimited().parse().unwrap()),
                    other => schema::Value::Str(s(other)),
                })
                .collect(),
            other => panic!("supported {other:?}"),
        };
        let (pin, producer) = (s(get(&line, "pin")), s(get(&line, "producer")));
        let source = s(get(&line, "root"));
        let name = Path::new(&source)
            .file_name()
            .unwrap()
            .display()
            .to_string();
        let root = format!("{work}/run-{name}");
        let _ = std::fs::remove_dir_all(&root);
        assert!(spawned(Command::new("cp").args(["-a", &source, &root])).success());
        let identity = s(get(reader, "identity"));
        let job = s(get(reader, "job"));
        let generation0 = strs(get(reader, "generations"))[0].clone();
        let k1 = strs(get(reader, "checkpoints"))[0].clone();
        let (template, binding, closing) = {
            let ws = open_profiled(&root, &identity, w::Number::Float(5.0))
                .expect("the staged workspace copy opens");
            let (template, binding, _) = cap::stored_binding(
                &ws,
                &job,
                &generation0,
                &pin,
                &producer,
                &supported,
                &supported,
            )
            .expect("stored binding");
            let closing: String = w::read(&ws, |c| {
                Ok(c.query_row(
                    "SELECT attempt FROM capture WHERE generation = ?",
                    [&generation0],
                    |r| r.get(0),
                )?)
            })
            .unwrap();
            ws.close().unwrap();
            (template, binding, closing)
        };
        let (values, header) = stated(&template, &binding);
        let trust = rt::Trust {
            pin: pin.clone(),
            producer: producer.clone(),
            compatibility: supported.clone(),
            supported: supported.clone(),
        };
        let runtime = rt::_open_runtime(
            &root,
            &identity,
            &rt::Policy::default(),
            w::Number::Float(5.0),
            runtime_opener,
        )
        .expect("the runtime opens");
        let with = |mode: &str, set: &dyn Fn(&mut rt::Unit)| {
            let mut unit = rt::Unit {
                trust: Some(trust.clone()),
                values: values.clone(),
                parameters: header.clone(),
                checkpoint: Some(k1.clone()),
                extent: 5,
                ..rt::Unit::new(mode, &root, &identity, &job, &generation0, None)
            };
            set(&mut unit);
            unit
        };
        let mut last: Option<Arc<rep::Delivery>> = None;
        let mut run = |unit: rt::Unit| -> w::JobResult<Value> {
            let replay = unit.mode == "REPLAY";
            let handle = runtime.submit(Arc::new(unit))?;
            let (mut got, mut prev) = (Vec::new(), None::<Arc<rep::Delivery>>);
            while let Some(d) = replay
                .then(|| runtime.take(&handle, SLOW))
                .transpose()?
                .flatten()
            {
                if prev.as_ref().is_some_and(|p| Arc::ptr_eq(p, &d)) {
                    // the worker has not taken the acknowledgement yet
                    std::thread::sleep(std::time::Duration::from_millis(2));
                    continue;
                }
                got.push(delivered(&d));
                runtime.ack(&handle, &d)?;
                last = Some(Arc::clone(&d));
                prev = Some(d);
            }
            Ok(Value::Array(vec![
                unit_value(&runtime.wait(&handle, SLOW)?),
                Value::Array(got),
            ]))
        };
        let blank = format!("gen-{}", "0".repeat(32));
        let csm = |n: u32| format!("csm-{n:032x}");
        let short = values[..values.len().saturating_sub(1)].to_vec();
        let long: Vec<PyValue> = values.iter().cloned().chain([PyValue::None]).collect();
        let live = || Some(Arc::clone(&template));
        let cases: Vec<(&str, rt::Unit)> = vec![
            ("replay no trust", with("REPLAY", &|u| u.trust = None)),
            (
                "replay no checkpoint",
                with("REPLAY", &|u| u.checkpoint = None),
            ),
            ("replay", with("REPLAY", &|u| u.rows = 2)),
            (
                "replay consumer",
                with("REPLAY", &|u| {
                    u.consumer = Some(csm(7));
                    u.rows = 3;
                    u.batch_rows = 2;
                }),
            ),
            (
                "replay registered",
                with("REPLAY", &|u| {
                    u.consumer = Some(csm(7));
                    u.register = false;
                }),
            ),
            (
                "replay unregistered",
                with("REPLAY", &|u| {
                    u.consumer = Some(csm(8));
                    u.register = false;
                }),
            ),
            (
                "replay empty consumer",
                with("REPLAY", &|u| {
                    u.consumer = Some(String::new());
                    u.rows = 4;
                }),
            ),
            (
                "replay template",
                with("REPLAY", &|u| {
                    u.template = live();
                    u.rows = 1;
                }),
            ),
            (
                "replay template short",
                with("REPLAY", &|u| {
                    u.template = live();
                    u.values = short.clone();
                }),
            ),
            (
                "replay template long",
                with("REPLAY", &|u| {
                    u.template = live();
                    u.values = long.clone();
                }),
            ),
            (
                "replay template generation",
                with("REPLAY", &|u| {
                    u.template = live();
                    u.generation = blank.clone();
                }),
            ),
            (
                "replay stored generation",
                with("REPLAY", &|u| u.generation = blank.clone()),
            ),
            ("replay scope", with("REPLAY", &|u| u.scope = "nope".into())),
            (
                "replay purpose",
                with("REPLAY", &|u| u.purpose = String::new()),
            ),
            ("replay extent", with("REPLAY", &|u| u.extent = 4)),
            (
                "replay pin",
                with("REPLAY", &|u| {
                    u.trust = Some(rt::Trust {
                        pin: "x".into(),
                        ..trust.clone()
                    })
                }),
            ),
            (
                "publish no trust",
                with("PUBLISH", &|u| {
                    u.trust = None;
                    u.closing = Some(closing.clone());
                }),
            ),
            (
                "publish closing",
                with("PUBLISH", &|u| u.closing = Some("att-x".into())),
            ),
            (
                "publish unknown closing",
                with("PUBLISH", &|u| {
                    u.closing = Some(format!("att-{}", "0".repeat(32)))
                }),
            ),
            (
                "publish no checkpoint",
                with("PUBLISH", &|u| {
                    u.checkpoint = None;
                    u.closing = Some(closing.clone());
                }),
            ),
            (
                "publish template long",
                with("PUBLISH", &|u| {
                    u.template = live();
                    u.values = long.clone();
                    u.closing = Some(closing.clone());
                }),
            ),
            (
                "publish",
                with("PUBLISH", &|u| {
                    u.template = live();
                    u.closing = Some(closing.clone());
                }),
            ),
            (
                "publish again",
                with("PUBLISH", &|u| u.closing = Some(closing.clone())),
            ),
            ("replay published", with("REPLAY", &|u| u.rows = 5)),
        ];
        let mut actual: Vec<(String, Value)> = Vec::new();
        for (name, unit) in cases {
            actual.push((name.into(), store_outcome(run(unit), |v| v)));
        }
        let handle = (runtime.submit(Arc::new(with("REPLAY", &|u| u.rows = 1))))
            .expect("the stopped unit is submitted");
        let error = |text: &str| {
            Value::Object(vec![(
                Key::Str(pyvalue::PyStr::from("error")),
                str_value(text),
            )])
        };
        actual.push((
            "stopped take".into(),
            match runtime.take(&handle, SLOW) {
                Ok(None) => error("AttributeError: 'NoneType' object has no attribute 'start'"),
                taken => store_outcome(taken, |d| delivered(&d.expect("some"))),
            },
        ));
        actual.push((
            "ack foreign".into(),
            match &last {
                None => error("IndexError: list index out of range"),
                Some(last) => store_outcome(runtime.ack(&handle, last), |()| Value::Null),
            },
        ));
        actual.push(("close".into(), ok_value(close_value(&runtime.close(SLOW)))));
        let probe = open_profiled(&root, &identity, w::Number::Float(5.0)).unwrap();
        let tables = w::read(&probe, |c| {
            let names: Vec<String> = c
                .prepare("SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name")?
                .query_map([], |r| r.get(0))?
                .collect::<Result<_, _>>()?;
            let counts = (names.iter())
                .map(|name| {
                    let n: i64 =
                        c.query_row(&format!("SELECT COUNT(*) FROM \"{name}\""), [], |r| {
                            r.get(0)
                        })?;
                    Ok(Value::Array(vec![str_value(name), int_value(n)]))
                })
                .collect::<w::JobResult<Vec<_>>>()?;
            Ok(Value::Array(counts))
        });
        actual.push(("tables".into(), store_outcome(tables, |v| v)));
        probe.close().unwrap();
        let Value::Array(expected) = get(&line, "steps") else {
            panic!()
        };
        assert_eq!(expected.len(), actual.len(), "{root}: step count");
        let (mut seen_oracle, mut seen_rust) = (Vec::new(), Vec::new());
        for (step, (name, got)) in expected.iter().zip(&actual) {
            let Value::Array(pair) = step else { panic!() };
            assert_eq!(&s(&pair[0]), name);
            let want = normalize(&pair[1], &mut seen_oracle);
            let got = normalize(got, &mut seen_rust);
            total += 1;
            if want == got {
                equal += 1;
            } else if total - equal <= 12 {
                eprintln!(
                    "DIFF {root} {name}\n  oracle: {}\n  rust:   {}",
                    dumped(&want),
                    dumped(&got)
                );
            }
        }
        let _ = std::fs::remove_dir_all(&root);
    }
    eprintln!("runtime units: {equal}/{total}");
    assert_eq!(equal, total);
}

/// One item of `session_dump.py`'s scripted stream.
enum Scripted {
    /// A slice `[lo, hi)` of the sample batch; `skew` extra rows counted by the payloads.
    Rows(usize, usize, i64),
    Eof,
    Raise(&'static str),
}

/// `session_dump.py`'s owner: `attempt_dump.py`'s route owner facts with an open owner, its
/// `_payloads` bound on the first batch and `__next__` replaced by a scripted stream of slices
/// of one sample batch over the stored output's Arrow binding.
struct LiveOwner {
    route: &'static str,
    request: Arc<pietto_exec::_project::project_execution::ExecutionRequest>,
    captured: pietto_exec::_project::project_execution_binding_verification::State,
    closed: bool,
    source: String,
    /// `(rows, batches, bytes)` of `_payloads`.
    payloads: Option<(i64, i64, i64)>,
    arrow: Arc<pietto_results::_project::project_arrow_result::ArrowResultBinding>,
    sample: arrow_array::RecordBatch,
    script: std::collections::VecDeque<Scripted>,
    /// `_cancel.is_set()`.
    cancel: bool,
}
impl pietto_exec::_project::project_execution::CompiledOwner for LiveOwner {
    fn owner_route(&self) -> &'static str {
        self.route
    }
    fn request(&self) -> Arc<pietto_exec::_project::project_execution::ExecutionRequest> {
        self.request.clone()
    }
    fn captured(&self) -> pietto_exec::_project::project_execution_binding_verification::State {
        self.captured.clone()
    }
    fn outcome(&self) -> pietto_exec::_project::project_execution::ExecutionOutcome {
        let (rows, batches, bytes) = self.payloads.unwrap_or_default();
        pietto_exec::_project::project_execution::ExecutionOutcome {
            attempt: "ATTEMPTED".to_owned(),
            source: self.source.clone(),
            transaction: "COMMIT_ACK".to_owned(),
            delivery: "COMPLETE".to_owned(),
            cleanup: "CLEAN".to_owned(),
            rows,
            batches,
            bytes,
            primary: None,
            cleanup_failures: Vec::new(),
            cancel_requested: self.cancel,
            cancel_sent: false,
            cancel_observed: false,
            notes: Vec::new(),
        }
    }
    fn qualified(&self) -> bool {
        true
    }
    fn context_open(&self) -> bool {
        false
    }
    fn guard_states(&self) -> Option<Vec<String>> {
        None
    }
    fn closed(&self) -> bool {
        self.closed
    }
    fn transaction(&self) -> String {
        "COMMIT_ACK".to_owned()
    }
    fn guarded_request(
        &self,
    ) -> Option<Arc<pietto_exec::_project::project_guard_runtime::GuardedExecutionRequest>> {
        None
    }
    fn refined_request(
        &self,
    ) -> Option<Arc<pietto_exec::_project::project_refinement_enumeration::RefinedExecutionRequest>>
    {
        None
    }
    fn source_admissions(
        &self,
    ) -> Option<Arc<pietto_exec::_project::project_execution_source::SourceAdmissions>> {
        None
    }
}
impl cap::CaptureOwner for LiveOwner {
    fn open(&mut self) -> w::JobResult<()> {
        Ok(())
    }
    fn close(&mut self) {
        self.closed = true;
    }
    fn payloads(
        &self,
    ) -> Option<(
        i64,
        i64,
        Arc<pietto_results::_project::project_arrow_result::ArrowResultBinding>,
    )> {
        (self.payloads).map(|(rows, batches, _)| (rows, batches, self.arrow.clone()))
    }
    fn next_batch(
        &mut self,
    ) -> w::JobResult<Option<pietto_results::_project::project_arrow_interop::ManagedBatch>> {
        match self.script.pop_front().expect("a scripted item") {
            Scripted::Eof => {
                self.source = "EOF".to_owned();
                self.closed = true;
                Ok(None)
            }
            Scripted::Raise(category) => Err(w::JobError::Raised(
                pietto_plan::_project::project_sql_plan::Raised::new("ExecutionError", category),
            )),
            Scripted::Rows(lo, hi, skew) => {
                let payloads = self.payloads.get_or_insert((0, 0, 0));
                let managed = pietto_results::_project::project_arrow_interop::manage_batch(
                    &self.arrow,
                    &pietto_results::_project::project_arrow_result::Carrier::from(&self.sample)
                        .slice(lo, hi - lo),
                    None,
                    &Default::default(),
                )
                .expect("a managed sample slice");
                payloads.0 += (hi - lo) as i64 + skew;
                payloads.1 += 1;
                Ok(Some(managed))
            }
        }
    }
    fn enumeration(
        &self,
    ) -> Option<Arc<pietto_exec::_project::project_refinement_enumeration::Enumeration>> {
        None
    }
}

/// `session_dump.py`'s `request`: the attempt binding's compiled request on a fake access.
fn fake_request(
    binding: &Arc<pietto_exec::_project::project_execution_template::ExecutionBinding>,
    route: &str,
    isolation: &str,
    supported: &[schema::Value],
) -> Arc<pietto_exec::_project::project_execution::ExecutionRequest> {
    use pietto_exec::_project::project_execution::{
        ExecutionLimits, ExecutionRequest, MySQLAccess, PostgresAccess, compiled_output,
    };
    use pietto_exec::py::PostgresAccessOrMySQLAccess as Access;
    let (output, _, _) = compiled_output(binding, supported).expect("output");
    let access = if route.starts_with("postgres") {
        Access::PostgresAccess(Arc::new(PostgresAccess {
            host: "127.0.0.1".to_owned(),
            port: 5432,
            database: "d".to_owned(),
            user: "u".to_owned(),
            password: "p".to_owned(),
            sslmode: "disable".to_owned(),
            ca_file: None,
        }))
    } else {
        Access::MySQLAccess(Arc::new(MySQLAccess {
            host: "127.0.0.1".to_owned(),
            port: 3306,
            database: "d".to_owned(),
            user: "u".to_owned(),
            password: "p".to_owned(),
            ca_file: "/ca.pem".to_owned(),
            account: "u@%".to_owned(),
            roles: "NONE".to_owned(),
            verify_identity: true,
            loopback_tls_exception: false,
            transaction_observation: "performance_schema_own_transaction".to_owned(),
        }))
    };
    Arc::new(ExecutionRequest {
        artifact: binding.artifact.clone(),
        contract: Some(output.contract.clone()),
        access,
        limits: Arc::new(ExecutionLimits::default()),
        isolation: isolation.to_owned(),
        source_requirement: None,
        binding: Some(binding.clone()),
        projection: None,
        output: Some(output),
        mysql_deployment: None,
        route: route.to_owned(),
        postgres_adbc_deployment: None,
        postgres_deployment: None,
        proven: Default::default(),
    })
}

/// `tools/jobs/session_dump.py`: `begin_capture` and the live `CaptureSession` (stage, claim,
/// publish, end) over scripted fake owners on a copy of each reader workspace; identities
/// (chunks and checkpoints included) normalized by order of appearance.
#[test]
fn session_matches_the_oracle() {
    use pietto_exec::_project::project_execution::{compiled_output, request_state};
    use pietto_exec::_project::project_execution_reader::bind_stored_output;
    use pietto_results::_project::project_arrow_result::bind_arrow;
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::rc::Rc;
    let work = jobs_work();
    let text = std::fs::read_to_string(Path::new(&work).join("session.jsonl"))
        .expect("session.jsonl (tools/jobs/session_dump.py)");
    let strs = |v: &Value| match v {
        Value::Array(items) => items.iter().map(s).collect::<Vec<_>>(),
        other => panic!("not a list: {other:?}"),
    };
    let (mut total, mut equal) = (0, 0);
    for text in text.lines() {
        let line = parse(text);
        let reader = get(&line, "reader");
        let supported: Vec<schema::Value> = match get(&line, "supported") {
            Value::Array(items) => (items.iter())
                .map(|item| match item {
                    Value::Int(i) => schema::Value::Int(i.decimal_unlimited().parse().unwrap()),
                    other => schema::Value::Str(s(other)),
                })
                .collect(),
            other => panic!("supported {other:?}"),
        };
        let (pin, producer) = (s(get(&line, "pin")), s(get(&line, "producer")));
        let source = s(get(&line, "root"));
        let name = Path::new(&source)
            .file_name()
            .unwrap()
            .display()
            .to_string();
        let root = format!("{work}/ses-{name}");
        let _ = std::fs::remove_dir_all(&root);
        assert!(spawned(Command::new("cp").args(["-a", &source, &root])).success());
        let identity = s(get(reader, "identity"));
        let ws = Arc::new(
            open_profiled(&root, &identity, w::Number::Float(5.0))
                .expect("the reader workspace copy opens"),
        );
        let runtime = rt::_open_runtime(
            &root,
            &identity,
            &rt::Policy::default(),
            w::Number::Float(5.0),
            runtime_opener,
        )
        .expect("the runtime opens");
        let job = s(get(reader, "job"));
        let generation0 = strs(get(reader, "generations"))[0].clone();
        let bound = || {
            cap::stored_binding(
                &ws,
                &job,
                &generation0,
                &pin,
                &producer,
                &supported,
                &supported,
            )
            .expect("stored binding")
        };
        let (_, binding, route) = bound();
        let record: String = w::read(&ws, |c| {
            Ok(c.query_row(
                "SELECT binding FROM generation WHERE identity = ?",
                [&generation0],
                |r| r.get(0),
            )?)
        })
        .unwrap();
        let (output, _, _) = compiled_output(&binding, &supported).expect("output");
        let arrow = bind_arrow(
            &bind_stored_output(&output, &route).expect("stored producer"),
            None,
            None,
            None,
            None,
            None,
        )
        .expect("arrow binding");
        let sample = arrow_ipc::reader::StreamReader::try_new(
            std::io::Cursor::new(hex(&s(get(&line, "sample")))),
            None,
        )
        .unwrap()
        .next()
        .unwrap()
        .unwrap();
        let kind: &'static str = match route.as_str() {
            "postgres_rows" => "postgres_rows",
            "postgres_adbc" => "postgres_adbc",
            _ => "mysql_rows",
        };
        let other = if kind == "postgres_rows" {
            "postgres_adbc"
        } else {
            "postgres_rows"
        };
        let publisher = st::claim_publisher(&ws, &job, &op_id(300)).expect("claim");
        let gens: RefCell<Vec<String>> = RefCell::new(
            (0..7)
                .map(|n| {
                    first_field(&st::register_generation(
                        &publisher,
                        &record,
                        &binding,
                        &route,
                        "stable",
                        &op_id(310 + n),
                    ))
                })
                .collect(),
        );
        for (n, item) in (st::job_record(&ws, &job).unwrap().attempts.iter()).enumerate() {
            if item.terminal.is_none() {
                st::interrupt_attempt(&publisher, &item.identity, &op_id(390 + n as u32)).unwrap();
            }
        }
        let steps: RefCell<Vec<(String, Value)>> = RefCell::new(Vec::new());
        let step = |name: &str, value: Value| steps.borrow_mut().push((name.to_owned(), value));
        let native = Arc::new(rt::NativeSource {
            route: route.clone(),
            access: no_access(),
            verify: pietto_exec::_project::project_execution::Verify::Trust,
            schemas: Vec::new(),
            limits: ExecutionLimits::default(),
            isolation: "stable".to_owned(),
            refinement: None,
            live_r2: None,
            witness: None,
            clock: None,
            supported: Vec::new(),
        });
        let admission = runtime
            .grant(
                &job,
                Arc::new(rt::Unit {
                    source: Some(native),
                    durable: 64 << 20,
                    ..rt::Unit::new("CAPTURE", &root, &identity, &job, &gens.borrow()[0], None)
                }),
            )
            .expect("a CAPTURE admission");
        step(
            "admission",
            ok_value(Value::Array(vec![
                str_value(&admission.mode),
                int_value(admission.durable),
            ])),
        );
        let opened = |k: usize| {
            let a = Arc::new(
                st::open_attempt(
                    &publisher,
                    &gens.borrow()[k],
                    &binding,
                    &op_id(320 + k as u32),
                )
                .expect("open attempt"),
            );
            step(
                &format!("attempt {k}"),
                ok_value(Value::Array(vec![
                    int_value(a.ordinal),
                    str_value(&a.route),
                    str_value(&a.isolation),
                ])),
            );
            a
        };
        let done = |a: &st::AttemptHandle, n: u32| {
            step(
                &format!("not executed {n}"),
                store_outcome(st::record_not_executed(&publisher, a, &op_id(n)), |r| {
                    opv(&r)
                }),
            );
        };
        let fake = |script: Vec<Scripted>| {
            let request = fake_request(&binding, &route, "stable", &supported);
            LiveOwner {
                route: kind,
                captured: request_state(&request),
                request,
                closed: false,
                source: "OBSERVED".to_owned(),
                payloads: None,
                arrow: arrow.clone(),
                sample: sample.clone(),
                script: script.into(),
                cancel: false,
            }
        };
        let shared = |o: LiveOwner| Rc::new(RefCell::new(o));
        let begin = |a: &Arc<st::AttemptHandle>, o: &Rc<RefCell<LiveOwner>>, n: u32| {
            let dynamic: Rc<RefCell<dyn cap::CaptureOwner>> = o.clone();
            cap::begin_capture(&publisher, a, &dynamic, &op_id(n))
        };
        let sv = |x: &cap::CaptureSession| {
            Value::Array(vec![
                str_value(&x.__repr__()),
                int_value(x.observed()),
                x.terminal().as_deref().map_or(Value::Null, str_value),
                int_value(x.staged().len() as i64),
            ])
        };
        let held: RefCell<HashMap<String, Option<Arc<cap::StagedChunk>>>> =
            RefCell::new(HashMap::new());
        let stage = |x: &cap::CaptureSession, name: &str| {
            let got = x.stage();
            if let Ok(chunk) = &got {
                held.borrow_mut().insert(name.to_owned(), chunk.clone());
            }
            store_outcome(got, |chunk| match chunk {
                None => Value::Null,
                Some(c) => {
                    let data = std::fs::read(Path::new(&root).join(w::CHUNKS).join(&c.name))
                        .expect("the staged file");
                    Value::Array(vec![
                        str_value(&format!("{c:?}")),
                        str_value(&c.identity),
                        int_value(c.start),
                        int_value(c.stop),
                        int_value(c.batches),
                        str_value(&c.name),
                        int_value(c.size),
                        str_value(&c.descriptor),
                        Value::Bool(c.digest == pyvalue::hashlib::sha256_hexdigest(&data)),
                        int_value(data.len() as i64),
                    ])
                }
            })
        };
        let publish = |x: &cap::CaptureSession, name: &str, n: u32| {
            let chunk = held.borrow()[name].clone().expect("a staged chunk");
            store_outcome(x.publish(&chunk, &op_id(n)), |r| opv(&r))
        };
        let begun = |a: &Arc<st::AttemptHandle>, o: &Rc<RefCell<LiveOwner>>, n: u32| {
            store_outcome(begin(a, o, n), |x| sv(&x))
        };

        let a0 = opened(0);
        let mut rows = fake(Vec::new());
        rows.payloads = Some((1, 1, 1));
        let mut closed = fake(Vec::new());
        closed.closed = true;
        let mut other_owner = fake(Vec::new());
        other_owner.route = other;
        let mut changed = fake(Vec::new());
        changed.captured = Default::default();
        let mut other_binding = fake(Vec::new());
        other_binding.request = fake_request(&bound().1, &route, "stable", &supported);
        other_binding.captured = request_state(&other_binding.request);
        let mut isolation = fake(Vec::new());
        isolation.request = fake_request(&binding, &route, "serializable", &supported);
        isolation.captured = request_state(&isolation.request);
        step("begin closed", begun(&a0, &shared(closed), 400));
        step("begin rows", begun(&a0, &shared(rows), 401));
        step(
            "begin other binding",
            begun(&a0, &shared(other_binding), 402),
        );
        step("begin isolation", begun(&a0, &shared(isolation), 403));
        step("begin other owner", begun(&a0, &shared(other_owner), 404));
        step("begin changed", begun(&a0, &shared(changed), 405));
        let o1 = shared(fake(vec![
            Scripted::Rows(0, 2, 0),
            Scripted::Rows(2, 3, 0),
            Scripted::Rows(3, 5, 0),
            Scripted::Eof,
        ]));
        let s1 = begin(&a0, &o1, 411).expect("the capture begins");
        step("begin", ok_value(sv(&s1)));
        step("begin again", begun(&a0, &o1, 412));
        step("begin replayed", begun(&a0, &o1, 411));
        *s1.admission.borrow_mut() = Some(admission.clone());
        step("stage 1", stage(&s1, "c1"));
        step("stage 2", stage(&s1, "c2"));
        step(
            "session",
            ok_value(Value::Array(vec![
                sv(&s1),
                Value::Array(s1.staged().iter().map(|c| str_value(&c.identity)).collect()),
            ])),
        );
        step("publish 2", publish(&s1, "c2", 420));
        step("publish 2 again", publish(&s1, "c2", 421));
        step("publish 1", publish(&s1, "c1", 422));
        step("stage 3", stage(&s1, "c3"));
        step("stage eof", stage(&s1, "eof"));
        step("stage after eof", stage(&s1, "after"));
        step("publish 3", publish(&s1, "c3", 423));
        step("end", store_outcome(s1.end(&op_id(424)), |r| opv(&r)));
        step("end again", store_outcome(s1.end(&op_id(425)), |r| opv(&r)));
        step("stage ended", stage(&s1, "ended"));
        step("session end", ok_value(sv(&s1)));
        done(&a0, 426);
        step("begin terminal", begun(&a0, &shared(fake(Vec::new())), 427));

        let a1 = opened(1);
        let o2 = shared(fake(vec![Scripted::Rows(0, 5, 0)]));
        let s2 = begin(&a1, &o2, 430).expect("begin 2");
        step("stage no admission", stage(&s2, "n1"));
        step("stage failed", stage(&s2, "n2"));
        step(
            "end owner open",
            store_outcome(s2.end(&op_id(431)), |r| opv(&r)),
        );
        step("publish foreign", publish(&s2, "c1", 432));
        o2.borrow_mut().closed = true;
        step(
            "end failed",
            store_outcome(s2.end(&op_id(433)), |r| opv(&r)),
        );
        step("session failed", ok_value(sv(&s2)));
        done(&a1, 434);

        let a2 = opened(2);
        let s3 = begin(
            &a2,
            &shared(fake(vec![Scripted::Raise("EXECUTION_CANCELED")])),
            440,
        )
        .expect("begin 3");
        *s3.admission.borrow_mut() = Some(admission.clone());
        step("stage raise", stage(&s3, "r1"));
        step("stage after raise", stage(&s3, "r2"));
        step("session raise", ok_value(sv(&s3)));
        done(&a2, 441);

        let a3 = opened(3);
        let o4 = shared(fake(vec![Scripted::Eof]));
        let s4 = begin(&a3, &o4, 450).expect("begin 4");
        *s4.admission.borrow_mut() = Some(admission.clone());
        o4.borrow_mut().payloads = Some((0, 0, 0));
        step("stage empty", stage(&s4, "e1"));
        step("publish empty", publish(&s4, "e1", 451));
        step("end empty", store_outcome(s4.end(&op_id(452)), |r| opv(&r)));
        done(&a3, 453);

        let a4 = opened(4);
        let s5 = begin(&a4, &shared(fake(vec![Scripted::Eof])), 460).expect("begin 5");
        *s5.admission.borrow_mut() = Some(admission.clone());
        step("stage no schema", stage(&s5, "u1"));
        step("session no schema", ok_value(sv(&s5)));
        done(&a4, 461);

        let a5 = opened(5);
        let s6 = begin(
            &a5,
            &shared(fake(vec![Scripted::Rows(0, 2, 1), Scripted::Rows(2, 4, 0)])),
            470,
        )
        .expect("begin 6");
        *s6.admission.borrow_mut() = Some(admission.clone());
        step("stage skew", stage(&s6, "k1"));
        step("stage skew again", stage(&s6, "k2"));
        step("session skew", ok_value(sv(&s6)));
        done(&a5, 471);

        let a6 = opened(6);
        let s7 = begin(
            &a6,
            &shared(fake((0..9).map(|k| Scripted::Rows(k, k + 1, 0)).collect())),
            482,
        )
        .expect("begin 7");
        *s7.admission.borrow_mut() = Some(admission.clone());
        for k in 0..9 {
            step(&format!("stage limit {k}"), stage(&s7, &format!("l{k}")));
        }
        for k in (0..8u32).rev() {
            step(
                &format!("publish limit {k}"),
                publish(&s7, &format!("l{k}"), 490 + k),
            );
        }
        step(
            "end limit open",
            store_outcome(s7.end(&op_id(499)), |r| opv(&r)),
        );
        done(&a6, 500);

        // `relay`: one stream over the live capture of an eighth generation.
        let eighth = first_field(&st::register_generation(
            &publisher,
            &record,
            &binding,
            &route,
            "stable",
            &op_id(510),
        ));
        gens.borrow_mut().push(eighth.clone());
        let a7 = opened(7);
        let s8 = begin(
            &a7,
            &shared(fake(vec![
                Scripted::Rows(0, 2, 0),
                Scripted::Rows(2, 3, 0),
                Scripted::Rows(3, 5, 0),
                Scripted::Eof,
            ])),
            512,
        )
        .expect("begin 8");
        *s8.admission.borrow_mut() = Some(admission.clone());
        let (values, header) = stated(&bound().0, &binding);
        let sinks = format!("{work}/sinks");
        std::fs::create_dir_all(&sinks).unwrap();
        std::fs::set_permissions(&sinks, std::fs::Permissions::from_mode(0o700)).unwrap();
        let sink_root = format!("{sinks}/ses-{name}");
        let _ = std::fs::remove_dir_all(&sink_root);
        let sink = Arc::new(
            create_sink_profiled(
                &sink_root,
                "ns",
                1,
                86400,
                w::DEFAULT_BUDGET,
                w::Number::Float(5.0),
            )
            .expect("sink"),
        );
        let described = sink.describe().unwrap();
        let sa = dlv::accept_sink(
            &sink,
            &described.identity,
            "ns",
            1,
            &described.retention,
            &pyvalue::PyStr::from("sink"),
            600,
        )
        .expect("sink acceptance");
        let purpose = pyvalue::PyStr::from("relay");
        let window = dlv::Window {
            purpose: &purpose,
            route: &route,
            values: &values,
            expected_pin: &pin,
            accepted_producer: &producer,
            accepted_compatibility: &supported,
            seconds: 600,
            batch_rows: 4,
            parameters: header.as_ref(),
            supported: &supported,
        };
        let w0 = dlv::accept_window(
            &ws,
            &job,
            &eighth,
            None,
            &purpose,
            &route,
            &values,
            &pin,
            &producer,
            &supported,
            600,
            4,
            header.as_ref(),
            &supported,
        )
        .expect("window acceptance");
        let registered = dlv::register_stream(&publisher, &w0, &sa, &op_id(513)).expect("stream");
        let sid = s(registered.get("stream").unwrap());
        let rs =
            dlv::open_stream(&publisher, &sid, &sa, None, &op_id(514)).expect("stream session");
        step(
            "relay foreign",
            store_outcome(dlv::relay(&rs, &s1, 2, &window), str_value),
        );
        for k in 0..12 {
            let got = dlv::relay(&rs, &s8, 2, &window);
            let stop = !matches!(&got, Ok(r) if *r != "SOURCE_TERMINAL");
            step(
                &format!("relay {k}"),
                store_outcome(got, |r| {
                    Value::Array(vec![
                        str_value(r),
                        int_value(rs.position()),
                        int_value(s8.observed()),
                        int_value(s8.staged().len() as i64),
                        s8.terminal().as_deref().map_or(Value::Null, str_value),
                    ])
                }),
            );
            if stop {
                break;
            }
        }
        rs.close();
        step("relay end", store_outcome(s8.end(&op_id(530)), |r| opv(&r)));
        done(&a7, 531);

        let tables = w::read(&ws, |c| {
            let rows = |sql: &str, generation: &str| -> w::JobResult<Value> {
                let mut statement = c.prepare(sql)?;
                let width = statement.column_count();
                let got = statement
                    .query_map([generation], |r| {
                        (0..width)
                            .map(|i| r.get::<_, rusqlite::types::Value>(i))
                            .collect::<rusqlite::Result<Vec<_>>>()
                    })?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                Ok(Value::Array(
                    got.iter()
                        .map(|row| Value::Array(row.iter().map(sql_value).collect()))
                        .collect(),
                ))
            };
            let mut out = Vec::new();
            for g in gens.borrow().iter() {
                out.push(Value::Array(vec![
                    rows("SELECT attempt, kind, contract, scheme, publisher_epoch FROM capture WHERE generation = ?", g)?,
                    rows("SELECT observed, source, staged, publisher_epoch FROM capture_end WHERE generation = ?", g)?,
                    rows("SELECT identity, attempt, start, stop, batches, file, bytes, descriptor, publisher_epoch FROM chunk WHERE generation = ? ORDER BY start, stop", g)?,
                    rows("SELECT identity, ordinal, frontier, members, rows, publisher_epoch FROM checkpoint WHERE generation = ? ORDER BY ordinal", g)?,
                    rows("SELECT p.ordinal, k.start, k.stop FROM checkpoint_member m JOIN checkpoint p ON p.identity = m.checkpoint JOIN chunk k ON k.identity = m.chunk WHERE m.generation = ? ORDER BY p.ordinal, k.start", g)?,
                    rows("SELECT c.chunk, c.attempt, c.admission, c.bytes, c.publisher_epoch FROM chunk_claim c LEFT JOIN chunk k ON k.identity = c.chunk WHERE c.generation = ? ORDER BY k.start, k.stop", g)?,
                ]));
            }
            Ok(Value::Array(out))
        });
        step("tables", store_outcome(tables, |v| v));
        let files = std::fs::read_dir(Path::new(&root).join(w::CHUNKS))
            .unwrap()
            .filter(|e| (e.as_ref().unwrap().file_name().to_string_lossy()).ends_with(".chunk"))
            .count();
        step("files", ok_value(int_value(files as i64)));
        runtime.release(&admission).unwrap();
        publisher.close().unwrap();
        let _ = runtime.close(10.0);
        let Value::Array(expected) = get(&line, "steps") else {
            panic!()
        };
        let actual = steps.into_inner();
        assert_eq!(expected.len(), actual.len(), "{root}: step count");
        let (mut seen_oracle, mut seen_rust) = (Vec::new(), Vec::new());
        for (step, (name, got)) in expected.iter().zip(&actual) {
            let Value::Array(pair) = step else { panic!() };
            assert_eq!(&s(&pair[0]), name);
            let want = normalize(&pair[1], &mut seen_oracle);
            let got = normalize(got, &mut seen_rust);
            total += 1;
            if want == got {
                equal += 1;
            } else if total - equal <= 12 {
                eprintln!(
                    "DIFF {root} {name}\n  oracle: {}\n  rust:   {}",
                    dumped(&want),
                    dumped(&got)
                );
            }
        }
        ws.close().unwrap();
        let _ = std::fs::remove_dir_all(&root);
    }
    eprintln!("session: {equal}/{total}");
    assert_eq!(equal, total);
}
