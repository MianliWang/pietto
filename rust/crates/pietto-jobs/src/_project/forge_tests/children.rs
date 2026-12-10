//! Process histories (`probe.child`, `until`, `kill`, `finish`): a forge child is this unit-test
//! binary run again with only `forge_child`, which runs the named program on the config the
//! parent passes; no live handle crosses the process boundary (the child opens its own
//! workspace and claims its own publisher, as Python's registered spawned interpreters do).
//! Barriers are stdout lines; SIGKILL cuts are real process deaths at the steps the test-only
//! `cut` hooks name.

use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, BufReader};
use std::os::unix::process::ExitStatusExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, PoisonError, mpsc};
use std::time::{Duration, Instant};

use pietto_plan::_project::project_sql_emission_parameters::PyValue;

use super::forge;
use crate::_project::project_job_capture::CaptureSession;
use crate::_project::project_job_chunks as k;
use crate::_project::project_job_store as s;
use crate::_project::project_job_workspace as w;

/// A child's config (`key=value` lines in `PIETTO_FORGE_CHILD_CONFIG`).
pub(crate) type Config = HashMap<String, String>;

/// A spawned forge child; dropping it kills and reaps it.
pub(crate) struct Child {
    process: std::process::Child,
    lines: mpsc::Receiver<String>,
}

impl Drop for Child {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

/// `probe.child(program, config)`: stdout is the barrier channel, stderr goes to
/// `<dir>/<program>.stderr`.
pub(crate) fn child(program: &str, config: &[(&str, &str)], dir: &Path) -> Child {
    let text: String = config.iter().map(|(k, v)| format!("{k}={v}\n")).collect();
    let stderr = std::fs::File::create(dir.join(format!("{program}.stderr"))).expect("stderr");
    let (process, lines) = spawned(
        Command::new(std::env::current_exe().expect("test binary"))
            .args([
                "--exact",
                "_project::forge_tests::children::forge_child",
                "--ignored",
                "--nocapture",
                "--quiet",
                "--test-threads=1",
            ])
            .env("PIETTO_FORGE_CHILD", program)
            .env("PIETTO_FORGE_CHILD_CONFIG", text)
            .stdin(Stdio::null())
            .stderr(stderr)
            .current_dir("/"),
    );
    Child { process, lines }
}

/// Every child process of this binary starts here: `command` runs with its stdout lines on a
/// channel, and the spawn holds `fault::HOLDERS` until the child's first line or EOF, when it is
/// past `exec` and holds none of this process's descriptors (a forge child's first line is
/// libtest's).
pub(crate) fn spawned(command: &mut Command) -> (std::process::Child, mpsc::Receiver<String>) {
    let _spawning = (w::fault::HOLDERS.write()).unwrap_or_else(PoisonError::into_inner);
    let mut process = command
        .stdout(Stdio::piped())
        .spawn()
        .expect("spawn a child");
    let stdout = process.stdout.take().expect("stdout");
    let (sender, lines) = mpsc::channel();
    let (running, started) = mpsc::channel::<()>();
    std::thread::spawn(move || {
        let mut running = Some(running);
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            drop(running.take());
            if sender.send(line).is_err() {
                break;
            }
        }
    });
    // Disconnected at the first line or EOF; a child that never prints fails its `until`.
    let _ = started.recv_timeout(Duration::from_secs(120));
    (process, lines)
}

/// `until(process, label)`: wait for the child's barrier line.
#[track_caller]
pub(crate) fn until(child: &Child, label: &str) {
    loop {
        match child.lines.recv_timeout(Duration::from_secs(120)) {
            Ok(line) if line == label => return,
            Ok(_) => {}
            Err(error) => panic!("the child never reached {label:?}: {error}"),
        }
    }
}

/// `emitted(process)`: the child's next JSON line (`emit(value)`).
#[track_caller]
pub(crate) fn emitted(child: &Child) -> pyvalue::json::Value {
    loop {
        match child.lines.recv_timeout(Duration::from_secs(120)) {
            Ok(line) if line.is_empty() => {}
            Ok(line) => {
                return pyvalue::json_read::loads(
                    &pyvalue::PyStr::from(line.as_str()),
                    &mut Default::default(),
                )
                .expect("an emitted JSON line");
            }
            Err(error) => panic!("the child emitted nothing: {error}"),
        }
    }
}

/// `kill(process)`: SIGKILL, reap, and the killing signal (Python's `-9`).
pub(crate) fn kill(mut child: Child) -> Option<i32> {
    let _ = child.process.kill();
    child.process.wait().expect("wait").signal()
}

/// `finish(process)`: normal completion within 120 s (a timeout kills and reaps first).
#[track_caller]
pub(crate) fn finish(mut child: Child) {
    let deadline = std::time::Instant::now() + Duration::from_secs(120);
    while std::time::Instant::now() < deadline {
        if let Some(status) = child.process.try_wait().expect("wait") {
            assert!(status.success(), "the child failed: {status}");
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("the child never finished");
}

/// `hold()`: block until the parent kills this process.
pub(crate) fn hold() -> ! {
    loop {
        std::thread::sleep(Duration::from_secs(60));
    }
}

/// `barrier(name)`: on a line of its own (libtest may have started a line on stdout).
pub(crate) fn barrier(name: &str) {
    use std::io::Write;
    let mut out = std::io::stdout();
    write!(out, "\n{name}\n").expect("stdout");
    out.flush().expect("stdout");
}

/// The parent's registration for a child (`probe.child_config`): a store whose publisher and
/// workspace the parent has closed.
pub(crate) fn registered(store: &forge::Store) -> Vec<(&'static str, String)> {
    let built = &forge::small().built;
    vec![
        ("workspace", store.workspace.root.clone()),
        ("identity", store.workspace.identity.clone()),
        ("job", store.job.clone()),
        ("record", store.record.clone()),
        ("generation", store.generation.clone()),
        ("pin", built.pin.clone()),
        ("producer", built.producer.clone()),
    ]
}

/// The child's `attach()`: open, load the job through its trust, bind the record, claim a
/// publisher, open an attempt and make a never-connected owner.
pub(crate) fn attach(config: &Config) -> (Arc<w::Workspace>, Arc<s::Publisher>, CaptureSession) {
    let workspace = forge::open_workspace(&config["workspace"], &config["identity"]).expect("open");
    let supported = forge::supported();
    let template = s::load_job(
        &workspace,
        &config["job"],
        &config["pin"],
        &config["producer"],
        supported,
        supported,
    )
    .expect("load_job");
    let binding =
        s::bind_record(&workspace, &config["job"], &template, &config["record"]).expect("bind");
    let publisher = s::claim_publisher(&workspace, &config["job"], &forge::op()).expect("claim");
    let session = forge::capture(&publisher, &config["generation"], &binding);
    (workspace, publisher, session)
}

/// The child entry point: runs only in a process `child` spawned.
#[test]
#[ignore = "a forge child process, spawned by a parent test"]
fn forge_child() {
    let Ok(program) = std::env::var("PIETTO_FORGE_CHILD") else {
        return;
    };
    let text = std::env::var("PIETTO_FORGE_CHILD_CONFIG").expect("config");
    let config: Config = (text.lines())
        .filter_map(|line| line.split_once('='))
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .collect();
    match program.as_str() {
        "capture_cut" => super::test_jobs_capture_histories::cut_child(&config),
        "runtime_hold" => super::test_jobs_runtime_histories::hold_child(&config),
        "store_claim_hold" => super::l5fp_jobs2::test_jobs_store_histories::claim_and_hold(&config),
        "store_cut" => super::l5fp_jobs2::test_jobs_store_histories::cut_child(&config),
        "runtime_reader" => super::test_jobs_runtime_histories::reader_child(&config),
        "runtime_cut" => super::test_jobs_runtime_histories::cut_child(&config),
        "runtime_coordinator" => super::test_jobs_runtime_histories::coordinator_child(&config),
        "runtime_inherited" => super::test_jobs_runtime_histories::inherited_child(&config),
        "publication_publish" => super::test_jobs_publication_histories::publish_child(&config),
        "publication_claim" => super::test_jobs_publication_histories::claim_child(&config),
        "publication_reader" => super::test_jobs_publication_histories::reader_child(&config),
        "recovery_initial" => super::test_jobs_recovery_histories::initial_child(&config),
        "recovery_recover" => super::test_jobs_recovery_histories::recovery_child(&config),
        other => panic!("unknown forge child {other}"),
    }
}

/// Exclusive leases taken without waiting and released for one second while another thread runs
/// `background` in a loop: none is refused (a failure counts each refusal's error).
#[track_caller]
fn takes_are_free(background: impl Fn() + Sync) {
    let st = forge::store(
        &forge::scratch("lease-takes").join("workspace"),
        &forge::small().template,
        &[PyValue::Int(1.into())],
        w::FORMAT_V3,
    );
    let done = AtomicBool::new(false);
    let (rounds, refused) = std::thread::scope(|scope| {
        scope.spawn(|| {
            while !done.load(Ordering::Relaxed) {
                background();
                std::thread::yield_now();
            }
        });
        let until = Instant::now() + Duration::from_secs(1);
        let (mut rounds, mut refused) = (0, BTreeMap::new());
        while Instant::now() < until {
            match k::Lease::new(&st.workspace, &st.generation, true, 0.0) {
                Ok(lease) => lease.close(),
                Err(error) => *refused.entry(format!("{error:?}")).or_default() += 1,
            }
            rounds += 1;
        }
        done.store(true, Ordering::Relaxed);
        (rounds, refused)
    });
    let n: u64 = refused.values().sum();
    assert!(
        rounds > 0 && n == 0,
        "{n} of {rounds} takes refused: {refused:?}"
    );
}

/// The spawn guard's witness: a lock released while another thread spawns children is free
/// again at once. Without `locks_fd`'s wait, a child between its spawn and `exec` still holds it.
#[test]
fn test_a_released_lock_is_free_while_children_spawn() {
    takes_are_free(|| {
        spawned(&mut Command::new("true")).0.wait().expect("wait");
    });
}

/// The scan guard's witness: a lock released while another thread opens a job database is free
/// again at once. Without `admit_database`'s guard, the admission's `/proc/self/fd` scan holds a
/// reference to the released description and its last close (the unlock) runs in that thread.
#[test]
fn test_a_released_lock_is_free_while_databases_open() {
    // No connection of this copy holds this (empty) database, so every `_connect` scans.
    let dir = forge::scratch("scan-guard");
    std::fs::File::create(dir.join(w::DATABASE)).expect("database");
    let root = dir.to_str().expect("a UTF-8 scratch dir");
    takes_are_free(|| drop(w::_connect(root, 0, 0.0).expect("connect")));
}
