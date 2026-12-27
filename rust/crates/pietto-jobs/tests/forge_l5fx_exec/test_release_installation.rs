//! `tests/test_release_installation.py` (base `c32efdd`): the runtime loads only the selected
//! route's pinned drivers, at submission, and never for a saved unit. This binary never sets
//! the shell's `PIN_CHECK`, so no pinned distribution is installed: Python's patched `drivers`
//! raising `EXECUTION_DEPENDENCY_MISSING` is this binary's real condition.

use std::path::PathBuf;
use std::sync::{Arc, PoisonError};

use pietto_exec::_project::project_execution::{ExecutionLimits, PostgresAccess};
use pietto_exec::py::PostgresAccessOrMySQLAccess as Access;
use pietto_jobs::_project::project_job_runtime as rt;
use pietto_jobs::_project::project_job_workspace::{self as w, JobError, Workspace};
use pietto_plan::_project::project_sql_emission_parameters::PyValue;

use crate::forge;

const CHILD: &str = "PIETTO_FORGE_L5FX_EXEC_CHILD";

/// Reruns this binary's test `name` alone in a child with an empty environment (no `PG*`, TLS
/// or shell variable; its own threads only) but `TMPDIR` and `CI`, which `forge::scratch` and
/// `forge::qualified` read: under CI the store's file system is the job's own, never a skip.
/// The child works on its own scratch store, and the run holds `w::HOLDERS` throughout, so no
/// job lock claim of this binary meets the child's copies of its descriptors.
fn in_child(name: &str) -> bool {
    if std::env::var_os(CHILD).is_some() {
        return true;
    }
    let kept = ["TMPDIR", "CI"].map(|k| (k, std::env::var_os(k)));
    let _spawning = w::HOLDERS.write().unwrap_or_else(PoisonError::into_inner);
    let output = std::process::Command::new(std::env::current_exe().expect("test binary"))
        .args([name, "--exact", "--nocapture", "--test-threads=1"])
        .env_clear()
        .envs(kept.into_iter().filter_map(|(k, v)| Some((k, v?))))
        .env(CHILD, "1")
        .output()
        .expect("child");
    assert!(
        output.status.success(),
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    false
}

/// The `setup` fixture: a v8 workspace of the small bundle template, its publisher closed;
/// `None` where the file system is not qualified (Python returned early too).
struct Setup {
    store: forge::Store,
    trust: rt::Trust,
}

fn setup(tag: &str) -> Option<Setup> {
    let root: PathBuf = forge::scratch(tag);
    if !forge::qualified(&root) {
        return None;
    }
    let built = forge::small();
    let store = forge::store(
        &root.join("workspace"),
        &built.template,
        &[PyValue::Int(1.into())],
        w::FORMAT_V8,
    );
    store.publisher.close().expect("publisher closes");
    let trust = rt::Trust {
        pin: built.built.pin.clone(),
        producer: built.built.producer.clone(),
        compatibility: built.built.compatibility.clone(),
        supported: forge::supported().clone(),
    };
    Some(Setup { store, trust })
}

/// `s17.open_runtime(x)`.
fn open_runtime(x: &Setup) -> Arc<rt::Runtime> {
    let ws = &x.store.workspace;
    rt::open_runtime(
        &ws.root,
        &ws.identity,
        &rt::Policy::default(),
        w::Number::Float(5.0),
    )
    .expect("the runtime opens")
}

/// `_source(route)`.
fn source(route: &str) -> Arc<rt::NativeSource> {
    Arc::new(rt::NativeSource {
        route: route.to_owned(),
        access: Access::PostgresAccess(Arc::new(PostgresAccess {
            host: "127.0.0.1".to_owned(),
            port: 9,
            database: "phase66".to_owned(),
            user: "pietto_query".to_owned(),
            password: "pw".to_owned(),
            sslmode: "disable".to_owned(),
            ca_file: None,
        })),
        verify: pietto_exec::_project::project_execution::Verify::Trust,
        schemas: vec!["public".to_owned(), "pg_catalog".to_owned()],
        limits: ExecutionLimits {
            batch_rows: 2,
            seconds: 600.0,
            ..ExecutionLimits::default()
        },
        isolation: "stable".to_owned(),
        refinement: None,
        live_r2: None,
        witness: None,
        clock: None,
        supported: forge::supported().clone(),
    })
}

/// `s17.unit(x, mode, **fields)` (`source` for the native modes, `checkpoint` for saved ones).
fn unit(
    x: &Setup,
    mode: &str,
    source: Option<Arc<rt::NativeSource>>,
    checkpoint: Option<&str>,
) -> Arc<rt::Unit> {
    let ws = &x.store.workspace;
    let native = matches!(mode, "CAPTURE" | "RELAY" | "RECOVER");
    let base = rt::Unit::new(
        mode,
        &ws.root,
        &ws.identity,
        &x.store.job,
        &x.store.generation,
        Some(x.trust.clone()),
    );
    Arc::new(rt::Unit {
        values: vec![PyValue::Int(1.into())],
        seconds: 600,
        source: if native { source } else { base.source.clone() },
        durable: if native {
            4 * 1024 * 1024
        } else {
            base.durable
        },
        checkpoint: checkpoint.map(str::to_owned),
        ..base
    })
}

/// `_application(workspace)`: every application row, per table, sorted.
fn application(ws: &Workspace) -> Vec<(String, Vec<String>)> {
    let c = ws.r#use().expect("use");
    let mut tables = c
        .prepare("SELECT name FROM sqlite_schema WHERE type = 'table' ORDER BY name")
        .expect("tables");
    let tables: Vec<String> = (tables.query_map([], |r| r.get(0)).expect("tables"))
        .map(|t| t.expect("table"))
        .collect();
    (tables.into_iter())
        .map(|t| {
            let mut rows = c.prepare(&format!("SELECT * FROM \"{t}\"")).expect("rows");
            let n = rows.column_count();
            let mut rows: Vec<String> = (rows.query_map([], |r| {
                Ok((0..n)
                    .map(|i| format!("{:?}", r.get_ref(i).expect("cell")))
                    .collect::<Vec<_>>()
                    .join("|"))
            }))
            .expect("rows")
            .map(|r| r.expect("row"))
            .collect();
            rows.sort();
            (t, rows)
        })
        .collect()
}

/// The process's threads (`threading.enumerate()`'s idents).
fn threads() -> Vec<String> {
    let mut ids: Vec<String> = (std::fs::read_dir("/proc/self/task").expect("tasks"))
        .map(|e| e.expect("task").file_name().to_string_lossy().into_owned())
        .collect();
    ids.sort();
    ids
}

fn refused<T: std::fmt::Debug>(result: w::JobResult<T>) -> (String, String) {
    match result {
        Err(JobError::Raised(r)) => (r.class.to_owned(), r.message.clone()),
        Err(JobError::Store(e)) => ("JobStoreError".to_owned(), e.0.clone()),
        other => panic!("not refused as expected: {other:?}"),
    }
}

/// tests/test_release_installation.py::test_runtime_refuses_an_unavailable_selected_route_before_admission
///
/// The selected `postgres_adbc` route's pinned drivers are absent: the submission is refused
/// with `EXECUTION_DEPENDENCY_MISSING` before any record, queue entry, thread or application
/// row exists. Python also recorded which `drivers` ran (only `postgres_adbc`); Rust's
/// `_drivers` matches on the route, so no other route's check can run.
#[test]
fn test_runtime_refuses_an_unavailable_selected_route_before_admission() {
    if !in_child(
        "forge_l5fx_exec::test_release_installation::test_runtime_refuses_an_unavailable_selected_route_before_admission",
    ) {
        return;
    }
    for mode in ["CAPTURE", "RELAY", "RECOVER"] {
        let Some(x) = setup("unavailable-route") else {
            return;
        };
        let runtime = open_runtime(&x);
        let before = application(&x.store.workspace);
        let running = threads();
        let submitted = runtime.submit(unit(&x, mode, Some(source("postgres_adbc")), None));
        assert_eq!(
            refused(submitted),
            (
                "ExecutionError".to_owned(),
                "EXECUTION_DEPENDENCY_MISSING".to_owned()
            ),
            "{mode}"
        );
        let after = threads();
        assert!(after.iter().all(|t| running.contains(t)), "{mode}");
        assert_eq!(application(&x.store.workspace), before, "{mode}");
        assert!(
            before
                .iter()
                .any(|(t, rows)| t == "admission" && rows.is_empty()),
            "{mode}"
        );
        runtime.close(30.0);
        x.store.workspace.close().expect("workspace closes");
    }
}

/// tests/test_release_installation.py::test_runtime_unknown_route_and_broken_library_are_distinct
///
/// An unknown route is `RUNTIME_ROUTE` (a store refusal), never a dependency refusal, and
/// admits nothing. Python's second half (a broken `libpq` raising its own `ImportError`) is
/// type-enforced: the `postgres_rows` client is compiled in (`pietto_drivers::postgres`), no
/// library is loaded at submission.
#[test]
fn test_runtime_unknown_route_and_broken_library_are_distinct() {
    let Some(x) = setup("unknown-route") else {
        return;
    };
    let runtime = open_runtime(&x);
    let before = application(&x.store.workspace);
    let submitted = runtime.submit(unit(&x, "CAPTURE", Some(source("postgres_native")), None));
    assert_eq!(
        refused(submitted),
        ("JobStoreError".to_owned(), "RUNTIME_ROUTE".to_owned())
    );
    assert_eq!(application(&x.store.workspace), before);
    runtime.close(30.0);
    x.store.workspace.close().expect("workspace closes");
}

/// tests/test_release_installation.py::test_saved_units_never_load_a_route_driver
///
/// REPLAY and PUBLISH units are admitted and end without any pinned driver installed: a
/// driver load at their submission would have refused them.
#[test]
fn test_saved_units_never_load_a_route_driver() {
    let Some(x) = setup("saved-units") else {
        return;
    };
    let runtime = open_runtime(&x);
    let checkpoint = format!("ckp-{}", "0".repeat(32));
    let handles: Vec<String> = ["REPLAY", "PUBLISH"]
        .iter()
        .map(|mode| {
            runtime
                .submit(unit(&x, mode, None, Some(&checkpoint)))
                .unwrap_or_else(|e| panic!("{mode}: {e:?}"))
        })
        .collect();
    for handle in &handles {
        let state = runtime.wait(handle, 60.0).expect("wait");
        assert!(state.terminal.is_some(), "{state:?}");
    }
    runtime.close(30.0);
    x.store.workspace.close().expect("workspace closes");
}
