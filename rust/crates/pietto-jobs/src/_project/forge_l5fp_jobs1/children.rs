//! This lane's process histories (`probe.child`, `until`, `kill`, `finish`), as the jobs
//! group's `forge_tests::children` does them: a child is this unit-test binary run again with
//! only `forge_child`, which runs the named program on the config the parent passes. No live
//! handle crosses the process boundary; barriers are stdout lines; SIGKILL cuts are real
//! process deaths.

use std::collections::BTreeMap;
use std::os::unix::process::ExitStatusExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

use crate::_project::forge_tests::children::spawned;

/// A child's config (`key=value` lines in `PIETTO_FORGE_CHILD_CONFIG`).
pub(super) type Config = BTreeMap<String, String>;

/// A spawned child; dropping it kills and reaps it.
pub(super) struct Child {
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
pub(super) fn child(program: &str, config: &Config, dir: &Path) -> Child {
    let text: String = config.iter().map(|(k, v)| format!("{k}={v}\n")).collect();
    let stderr = std::fs::File::create(dir.join(format!("{program}.stderr"))).expect("stderr");
    let (process, lines) = spawned(
        Command::new(std::env::current_exe().expect("test binary"))
            .args([
                "--exact",
                "_project::forge_l5fp_jobs1::children::forge_child",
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

/// `until(process, label)`: wait for the child's barrier line.
#[track_caller]
pub(super) fn until(child: &Child, label: &str) {
    loop {
        match child.lines.recv_timeout(Duration::from_secs(120)) {
            Ok(line) if line == label => return,
            Ok(_) => {}
            Err(error) => panic!("the child never reached {label:?}: {error}"),
        }
    }
}

/// `kill(process)`: SIGKILL, reap, and the killing signal (Python's `-9`).
pub(super) fn kill(mut child: Child) -> Option<i32> {
    let _ = child.process.kill();
    child.process.wait().expect("wait").signal()
}

/// `finish(process)`: the child's exit, which must succeed, and its last `emit` line.
#[track_caller]
pub(super) fn finish(mut child: Child) -> String {
    let status = child.process.wait().expect("wait");
    let mut last = None;
    while let Ok(line) = child.lines.recv_timeout(Duration::from_secs(5)) {
        if let Some(value) = line.strip_prefix("emit ") {
            last = Some(value.to_owned());
        }
    }
    assert!(status.success(), "the child failed: {status:?}");
    last.expect("the child emitted nothing")
}

/// `barrier(name)`: on a line of its own (libtest may have started a line on stdout).
pub(super) fn barrier(name: &str) {
    use std::io::Write;
    let mut out = std::io::stdout();
    write!(out, "\n{name}\n").expect("stdout");
    out.flush().expect("stdout");
}

/// `emit(value)`: one result line for the parent.
pub(super) fn emit(value: &str) {
    use std::io::Write;
    let mut out = std::io::stdout();
    write!(out, "\nemit {value}\n").expect("stdout");
    out.flush().expect("stdout");
}

/// `hold()`: block until the parent kills this process.
pub(super) fn hold() -> ! {
    loop {
        std::thread::sleep(Duration::from_secs(60));
    }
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
    super::test_jobs_saved_replay_histories::program(&program, &config);
}
