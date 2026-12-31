//! `tests/test_execution_api_live_relay.py` (base `c32efdd`): a live relay needs its sink
//! before the workspace opens; a query that reads `now()` is one statement to a relay as to a
//! save.

use std::sync::Arc;

use pietto_execution::execution::_access::PostgresAccess;
use pietto_execution::execution::_relay::relay_live;
use pietto_execution::execution::_saved::save;
use pietto_execution::py::{Instance, Value};
use pietto_jobs::_project::project_job_workspace::DEFAULT_BUDGET;

use super::{example, example_edited, int, limits, not_opened, op, premise, refusal, s, supported};

/// `_access()`: `PostgresAccess("127.0.0.1", 9, "phase66", "pietto_query", "pw")`.
fn access() -> Value {
    Value::Object(Instance::PostgresAccess(Arc::new(PostgresAccess {
        host: s("127.0.0.1"),
        port: int(9),
        database: s("phase66"),
        user: s("pietto_query"),
        password: s("pw"),
        sslmode: s("require"),
        ca_file: Value::None,
    })))
}

/// tests/test_execution_api_live_relay.py::test_relay_requires_a_sink_before_opening_the_workspace
#[test]
fn test_relay_requires_a_sink_before_opening_the_workspace() {
    let query = example("table", "active_items", "");
    let relay = |sink_root: &Value| {
        relay_live(
            &not_opened('0'),
            &query,
            &op(),
            &s("postgres_rows"),
            &access(),
            &premise(),
            sink_root,
            &s(&format!("snk-{}", "0".repeat(32))),
            &s("relay"),
            &int(1),
            &s("retention"),
            &int(DEFAULT_BUDGET),
            &Value::Float(5.0),
            &Value::None,
            &s("stable"),
            &Value::None,
            &Value::None,
            supported(),
        )
        .map(|_| ())
    };
    // Ruling Q2 (a): with a sink root the same request goes on past this check.
    assert_ne!(refusal(relay(&s("/not-opened"))).1, "sink_root_missing");
    assert_eq!(
        refusal(relay(&Value::None)),
        ("PIE-R1001".to_owned(), "sink_root_missing".to_owned())
    );
}

/// `api.write_temporal_example`'s `items` fields `stamp: Timestamp` and `opt: Timestamp | None`
/// (microsecond columns), as `example_with`'s contract edit.
fn temporal(contract: &str) -> String {
    let field = |ordinal: i64, name: &str, nullable: bool| {
        format!(
            "{{\"ordinal\": {ordinal}, \"name\": \"{name}\", \"column\": \"item_{name}\", \"representation\": {{\"storage\": {{\"kind\": \"pg_timestamp\", \"fractional_seconds\": 6}}, \"nullable\": {nullable}, \"domain\": {{\"kind\": \"timestamp\"}}}}}}"
        )
    };
    let last = "\"padding\": \"NO PAD\"}}}";
    assert_eq!(
        contract.matches(last).count(),
        1,
        "the label field closes the fields"
    );
    let added = format!(
        "{last},\n      {},\n      {}",
        field(2, "stamp", false),
        field(3, "opt", true)
    );
    contract.replace(last, &added)
}

/// `execution.compile_query(now_project(directory, extra), ...)`: `api.write_temporal_example`
/// (the `items` shape and contract gain `stamp` and `opt`) plus `extra`.
pub(super) fn temporal_example(kind: &str, name: &str, extra: &str) -> Value {
    let shape = "    id: Int\n    label: Text\n";
    let fields = "    stamp: Timestamp\n    opt: Timestamp | None\n";
    let main_text = |text: &str| {
        assert_eq!(text.matches(shape).count(), 1);
        text.replace(shape, &format!("{shape}{fields}"))
    };
    example_edited(kind, name, extra, temporal, main_text)
}

/// tests/test_execution_api_live_relay.py::test_relay_runs_a_now_read_as_one_statement
#[test]
fn test_relay_runs_a_now_read_as_one_statement() {
    let snap = |item: &str| {
        format!(
            "start: Timestamp = \"2024-01-01 00:00:00\"\n\
             table snap:\n    from items\n    select:\n        id\n        {item}\n"
        )
    };
    let r1001 = ("PIE-R1001", "sink_root_missing");
    let cases = [
        ("read", false, "day = date_of(now())", r1001, "PIE-R1009"),
        ("output", false, "seen = now()", r1001, "PIE-R1009"),
        (
            "computed",
            false,
            "c = coalesce(now(), start)",
            r1001,
            "PIE-R1009",
        ),
        (
            "constant",
            false,
            "c = start",
            ("PIE-R1004", "parameter_output_not_admitted"),
            "PIE-R1004",
        ),
        (
            "output-beside-source",
            true,
            "stamp\n        seen = now()",
            r1001,
            "PIE-R1009",
        ),
    ];
    for (id, temporal_items, item, expected, save_code) in cases {
        let query = if temporal_items {
            temporal_example("table", "snap", &snap(item))
        } else {
            example("table", "snap", &snap(item))
        };
        // `slot.original.site.position.literal.value` of each slot: `snap` has none.
        let values = Value::Tuple(Vec::new());
        let relayed = relay_live(
            &not_opened('0'),
            &query,
            &op(),
            &s("postgres_rows"),
            &access(),
            &premise(),
            &Value::None,
            &s(&format!("snk-{}", "0".repeat(32))),
            &s("relay"),
            &int(1),
            &s("retention"),
            &int(DEFAULT_BUDGET),
            &Value::Float(5.0),
            &Value::None,
            &s("stable"),
            &values,
            &Value::None,
            supported(),
        )
        .map(|_| ());
        let (code, detail) = refusal(relayed);
        assert_eq!((code.as_str(), detail.as_str()), expected, "{id}");
        let saved = save(
            &not_opened('0'),
            &query,
            &op(),
            &s("postgres_rows"),
            &access(),
            &premise(),
            &limits(),
            &s("stable"),
            &values,
            &Value::None,
            &Value::None,
            supported(),
        )
        .map(|_| ());
        assert_eq!(refusal(saved).0, save_code, "{id}");
    }
}

/// `relay_live(..., route=route, access=access, premise=premise, sink=...)`'s
/// `RequestRejected` (a `Raised` fails the test).
#[allow(clippy::too_many_arguments)]
pub(super) fn relay(
    workspace: &Value,
    query: &Value,
    route: &str,
    access: &Value,
    premise: &Value,
    sink: [&Value; 7],
    limits: &Value,
) -> Result<Arc<pietto_execution::execution::_relay::RelayReply>, super::RequestRejected> {
    relay_as(
        &op(),
        workspace,
        query,
        route,
        access,
        premise,
        sink,
        limits,
    )
}

#[allow(clippy::too_many_arguments)]
fn relay_as(
    operation: &Value,
    workspace: &Value,
    query: &Value,
    route: &str,
    access: &Value,
    premise: &Value,
    sink: [&Value; 7],
    limits: &Value,
) -> Result<Arc<pietto_execution::execution::_relay::RelayReply>, super::RequestRejected> {
    let [root, identity, namespace, epoch, retention, budget, busy] = sink;
    relay_live(
        workspace,
        query,
        operation,
        &s(route),
        access,
        premise,
        root,
        identity,
        namespace,
        epoch,
        retention,
        budget,
        busy,
        limits,
        &s("stable"),
        &Value::None,
        &Value::None,
        supported(),
    )
}

/// A fresh public workspace (`DEFAULT_BUDGET`) and reference sink (`namespace="relay"`,
/// `epoch=1`, `retention_seconds=60`) under one scratch dir, or None where the host's storage
/// is not qualified.
pub(super) fn workspace_and_sink(
    tag: &str,
) -> Option<(
    Value,
    Arc<pietto_execution::execution::_reference_sink::ReferenceSinkDescriptor>,
)> {
    workspace_and_sink_of(tag, DEFAULT_BUDGET)
}

/// `workspace_and_sink` with a sink of `budget` bytes.
fn workspace_and_sink_of(
    tag: &str,
    budget: i64,
) -> Option<(
    Value,
    Arc<pietto_execution::execution::_reference_sink::ReferenceSinkDescriptor>,
)> {
    use pietto_execution::execution::_reference_sink::create_reference_sink;
    use pietto_execution::execution::_workspace::create_workspace;
    let directory = super::forge::scratch(tag);
    if !super::forge::qualified(&directory) {
        return None;
    }
    let path = |name: &str| s(directory.join(name).to_str().expect("UTF-8"));
    let workspace =
        create_workspace(&path("workspace"), &int(DEFAULT_BUDGET)).expect("create_workspace");
    let sink = create_reference_sink(
        &path("sink"),
        &s("relay"),
        &int(1),
        &int(60),
        &int(budget),
        &Value::Float(5.0),
    )
    .expect("create_reference_sink");
    Some((Value::Object(Instance::WorkspaceRef(workspace)), sink))
}

/// The descriptor's seven sink arguments, in `relay_live`'s order.
pub(super) fn sink_arguments(
    sink: &pietto_execution::execution::_reference_sink::ReferenceSinkDescriptor,
) -> [Value; 7] {
    [
        s(&sink.root),
        s(&sink.identity),
        s(&sink.namespace),
        int(sink.epoch),
        s(&sink.retention),
        int(sink.budget_bytes),
        Value::Float(sink.busy_seconds),
    ]
}

/// `_access()` over a database of its own (the forge seam controls or forbids owners by it).
pub(super) fn access_to(database: &str) -> Value {
    Value::Object(Instance::PostgresAccess(Arc::new(PostgresAccess {
        host: s("127.0.0.1"),
        port: int(9),
        database: s(database),
        user: s("pietto_query"),
        password: s("pw"),
        sslmode: s("require"),
        ca_file: Value::None,
    })))
}

/// `execution.ExecutionLimits(batch_rows=batch_rows, seconds=60)`.
fn limits_of(batch_rows: i64) -> Value {
    use pietto_execution::execution::_access::ExecutionLimits;
    Value::Object(Instance::ExecutionLimits(Arc::new(ExecutionLimits {
        batch_rows: int(batch_rows),
        seconds: int(60),
        ..ExecutionLimits::default()
    })))
}

/// `_controlled_postgres_source(monkeypatch, batches)` over `database`: each batch one fetch
/// of `(id, label)` rows (pinned extras answered by the shell).
pub(super) fn control(database: &str, batches: &[&[(i64, &str)]]) {
    use pietto_results::_project::project_arrow_result::Value as Row;
    let _ = pietto_exec::_project::project_execution::PIN_CHECK.set(|_, _, _| Ok(()));
    let row = |(id, label): &(i64, &str)| {
        Row::Tuple(vec![Row::Int((*id).into()), Row::Str((*label).into())])
    };
    pietto_jobs::_project::forge_seam::control(
        database,
        batches
            .iter()
            .map(|b| b.iter().map(row).collect())
            .collect(),
    );
}

/// tests/test_execution_api_live_relay.py::test_sink_mismatches_fail_before_live_source_work
///
/// Python patches `runtime._owner` to raise; here the forge seam forbids the access's
/// database and counts each call. Ruling Q2 (a): the matching sink does reach the source.
#[test]
fn test_sink_mismatches_fail_before_live_source_work() {
    use pietto_jobs::_project::forge_seam;
    let query = example("table", "active_items", "");
    let object = Value::Other {
        type_name: "object".to_owned(),
        repr: "<object object>".to_owned(),
    };
    let past_every_float = pyvalue::PyStr::from(format!("1{}", "0".repeat(400)).as_str());
    let past_every_float = pyvalue::PyInt::parse(&past_every_float).expect("an int");
    let cases = [
        (1, s(&format!("snk-{}", "0".repeat(32)))),
        (2, s("other")),
        (3, int(2)),
        (4, s("wrong")),
        (5, int(DEFAULT_BUDGET + 1)),
        (6, int(0)),
        (6, Value::Int(past_every_float)),
        (6, object),
    ];
    for (n, (field, value)) in cases.into_iter().enumerate() {
        let Some((workspace, sink)) = workspace_and_sink(&format!("relay-mismatch-{n}")) else {
            return;
        };
        let database = format!("l5fp_jobs2_relay_mismatch_{}_{n}", std::process::id());
        forge_seam::forbid(&database);
        let mut arguments = sink_arguments(&sink);
        arguments[field] = value.clone();
        let [a, b, c, d, e, f, g] = &arguments;
        let refused = relay(
            &workspace,
            &query,
            "postgres_rows",
            &access_to(&database),
            &premise(),
            [a, b, c, d, e, f, g],
            &limits_of(2),
        );
        assert_eq!(refusal(refused).0, "PIE-R1002", "{field} {value:?}");
        assert_eq!(forge_seam::forbidden_calls(&database), 0, "{value:?}");
    }
    // Ruling Q2 (a): the sink's own arguments reach the (forbidden) source owner.
    let Some((workspace, sink)) = workspace_and_sink("relay-mismatch-control") else {
        return;
    };
    let database = format!("l5fp_jobs2_relay_mismatch_{}_control", std::process::id());
    forge_seam::forbid(&database);
    let arguments = sink_arguments(&sink);
    let [a, b, c, d, e, f, g] = &arguments;
    let _ = relay(
        &workspace,
        &query,
        "postgres_rows",
        &access_to(&database),
        &premise(),
        [a, b, c, d, e, f, g],
        &limits_of(2),
    );
    assert_eq!(forge_seam::forbidden_calls(&database), 1);
}

/// tests/test_execution_api_live_relay.py::test_live_relay_captures_and_delivers_real_checked_arrow_rows
#[test]
fn test_live_relay_captures_and_delivers_real_checked_arrow_rows() {
    use pietto_jobs::_project::project_job_sink::open_sink;
    use pietto_jobs::_project::project_job_workspace::Number;
    let query = example("table", "active_items", "");
    let Some((workspace, sink)) = workspace_and_sink("relay-delivers") else {
        return;
    };
    let database = format!("l5fp_jobs2_relay_delivers_{}", std::process::id());
    control(&database, &[&[(2, "two"), (2, "two")], &[(3, "three")]]);
    let arguments = sink_arguments(&sink);
    let [a, b, c, d, e, f, g] = &arguments;
    let reply = relay(
        &workspace,
        &query,
        "postgres_rows",
        &access_to(&database),
        &premise(),
        [a, b, c, d, e, f, g],
        &limits_of(2),
    )
    .expect("relay_live");
    assert_eq!(
        (
            reply.terminal.as_deref(),
            reply.settlement.as_deref(),
            reply.cleanup.is_none()
        ),
        (Some("COMPLETED"), Some("RELEASED"), true)
    );
    assert_eq!(reply.failure, None);
    let opened = open_sink(&sink.root, &sink.identity, Number::Float(5.0)).expect("open_sink");
    let rows: Vec<i64> = {
        let connection = opened.r#use().expect("use");
        let mut statement = connection
            .prepare("SELECT position FROM effect ORDER BY position")
            .expect("prepare");
        let rows = statement.query_map([], |r| r.get(0)).expect("query");
        rows.collect::<Result<_, _>>().expect("rows")
    };
    opened.close().expect("close");
    assert_eq!(rows, [0, 1, 2]);
}

/// tests/test_execution_api_live_relay.py::test_pending_relay_keeps_its_runtime_until_explicit_cleanup
///
/// Python holds `BEGIN IMMEDIATE` from another `sqlite3` connection; in one process the holder
/// first takes the same-process admission (R-W9-39), as the sink's own opener does.
#[test]
fn test_pending_relay_keeps_its_runtime_until_explicit_cleanup() {
    let query = example("table", "active_items", "");
    let Some((workspace, sink)) = workspace_and_sink("relay-pending") else {
        return;
    };
    let database = format!("l5fp_jobs2_relay_pending_{}", std::process::id());
    control(&database, &[&[(2, "two"), (3, "three"), (4, "four")]]);
    let path = format!("{}/sink.sqlite", sink.root);
    let held = pietto_drivers::in_process::admit(std::path::Path::new(&path)).expect("admit");
    let lock = rusqlite::Connection::open(&path).expect("connect");
    lock.busy_timeout(std::time::Duration::from_secs(5))
        .expect("timeout");
    lock.execute_batch("BEGIN IMMEDIATE")
        .expect("BEGIN IMMEDIATE");
    let mut arguments = sink_arguments(&sink);
    arguments[6] = Value::Float(0.01);
    let [a, b, c, d, e, f, g] = &arguments;
    let reply = relay(
        &workspace,
        &query,
        "postgres_rows",
        &access_to(&database),
        &premise(),
        [a, b, c, d, e, f, g],
        &limits_of(3),
    );
    lock.execute_batch("ROLLBACK").expect("ROLLBACK");
    drop(lock);
    drop(held);
    let reply = reply.expect("relay_live");
    let cleanup = reply.cleanup.clone().expect("a pending cleanup");
    assert!(reply.terminal.is_none() && !cleanup.closed());
    // It waits for the sink, and says for what.
    let failure = reply.failure.clone().expect("a failure");
    assert_eq!(
        (failure.code.as_str(), failure.detail.as_deref()),
        ("PIE-R1002", Some("sink_in_use_conflict"))
    );
    cleanup.close().expect("cleanup.close");
    assert!(cleanup.closed());
}

/// A relay keeps its reply, with the handle of its cleanup, where the workspace cannot be read again
/// after it.
#[test]
fn a_relay_outlives_a_workspace_that_cannot_be_read_after_it() {
    use pietto_jobs::_project::project_job_workspace::{Number, open_workspace, read};
    let query = example("table", "active_items", "");
    let Some((workspace, sink)) = workspace_and_sink("relay-unread") else {
        return;
    };
    let Value::Object(Instance::WorkspaceRef(held)) = &workspace else {
        unreachable!("create_workspace gives a WorkspaceRef")
    };
    let away = format!("{}-away", held.root);
    let database = format!("l5fp_jobs2_relay_unread_{}", std::process::id());
    control(&database, &[&[(2, "two")]]);
    let path = format!("{}/sink.sqlite", sink.root);
    let admitted = pietto_drivers::in_process::admit(std::path::Path::new(&path)).expect("admit");
    let lock = rusqlite::Connection::open(&path).expect("connect");
    lock.execute_batch("BEGIN IMMEDIATE")
        .expect("BEGIN IMMEDIATE");
    let arguments = sink_arguments(&sink);
    let reply = std::thread::scope(|scope| {
        // The workspace goes while the relay waits its `busy_seconds` for the sink.
        scope.spawn(|| {
            let opened = open_workspace(&held.root, &held.identity, Number::Float(5.0));
            let opened = opened.expect("open_workspace");
            let sql = "SELECT count(*) FROM stream_issuance";
            let issued = || {
                read(&opened, |c| {
                    Ok(c.query_row(sql, [], |r| r.get::<_, i64>(0))?)
                })
            };
            let mut tries = 0..4000;
            while tries.next().is_some() && issued().expect("read") == 0 {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            opened.close().expect("close");
            std::fs::rename(&held.root, &away).expect("rename");
        });
        relay(
            &workspace,
            &query,
            "postgres_rows",
            &access_to(&database),
            &premise(),
            arguments.each_ref(),
            &limits_of(1),
        )
    });
    std::fs::rename(&away, &held.root).expect("rename back");
    lock.execute_batch("ROLLBACK").expect("ROLLBACK");
    drop((lock, admitted));
    let reply = reply.expect("a reply");
    assert!(reply.terminal.is_none() && reply.operation.is_none());
    let cleanup = reply.cleanup.clone().expect("a pending cleanup");
    cleanup.close().expect("cleanup.close");
}

/// A relay into a sink without room for a row ends with that, and says so again from the workspace.
#[test]
fn a_relay_into_a_full_sink_says_so() {
    use pietto_jobs::_project::project_job_workspace::{CONTROL_RESERVE, MIN_BUDGET};
    let query = example("table", "active_items", "");
    let Some((workspace, sink)) = workspace_and_sink_of("relay-full", MIN_BUDGET) else {
        return;
    };
    let path = format!("{}/sink.sqlite", sink.root);
    let held = pietto_drivers::in_process::admit(std::path::Path::new(&path)).expect("admit");
    let other = rusqlite::Connection::open(&path).expect("connect");
    let filler = "x".repeat(usize::try_from(MIN_BUDGET - CONTROL_RESERVE).expect("size"));
    let insert = "INSERT INTO effect VALUES ('filler', '', 0, '', ?, '', 'filler', 1, 0)";
    other.execute(insert, [filler]).expect("filler");
    drop((other, held));
    let database = format!("l5fp_jobs2_relay_full_{}", std::process::id());
    control(&database, &[&[(1, "one")]]);
    let (operation, arguments) = (op(), sink_arguments(&sink));
    let call = || {
        relay_as(
            &operation,
            &workspace,
            &query,
            "postgres_rows",
            &access_to(&database),
            &premise(),
            arguments.each_ref(),
            &limits_of(1),
        )
        .expect("relay_live")
    };
    for terminal in ["FAILED", "REPLY_LOST_OR_PARTIAL"] {
        let reply = call();
        assert_eq!(reply.terminal.as_deref(), Some(terminal));
        assert!(reply.cleanup.is_none());
        let failure = reply.failure.as_ref().expect("a failure");
        assert_eq!(
            (failure.code.as_str(), failure.detail.as_deref()),
            ("PIE-R1002", Some("sink_budget_limit_exceeded"))
        );
    }
}

/// tests/test_execution_api_live_relay.py::test_live_relay_pairs_each_public_route_with_its_private_profile_before_source
///
/// Python stubs `prepare_compiled_execution` to record its deployment keyword. Here the real
/// preparation runs and pietto-exec's `fault-seam` recorder (`prepared::DEPLOYMENTS`, this
/// thread's calls) gives the keywords it received (ruling Q2 (b): a PostgreSQL premise on the
/// ADBC route also verifies, so only the recorded call shows the pairing). Python's MySQL case
/// relabels the PostgreSQL query `mysql` (a forged `CompiledQuery`); here it is a real MySQL
/// query (`mysql_values_join`, the oracle's witness project).
#[test]
fn test_live_relay_pairs_each_public_route_with_its_private_profile_before_source() {
    use pietto_exec::_project::project_execution::prepared;
    use pietto_execution::execution::_access::{MySQLAccess, MySQLDeploymentPremise};
    let postgres = example("table", "active_items", "");
    let mysql = super::test_execution_api_save::mysql_values_join();
    let mysql_access = Value::Object(Instance::MySQLAccess(Arc::new(MySQLAccess {
        host: s("mysql.example.test"),
        port: int(3306),
        database: s("phase66"),
        user: s("reader"),
        password: s("pw"),
        ca_file: s("/ca.pem"),
        account: s("reader"),
        roles: s("NONE"),
    })));
    let mysql_premise = Value::Object(Instance::MySQLDeploymentPremise(Arc::new(
        MySQLDeploymentPremise {
            schemas: Value::Tuple(vec![s("phase66")]),
            verify: pietto_execution::py::Value::Str("trust".into()),
        },
    )));
    let database = format!("l5fp_jobs2_relay_pairs_{}", std::process::id());
    pietto_jobs::_project::forge_seam::forbid(&database);
    let cases = [
        (
            "postgres_rows",
            &postgres,
            access_to(&database),
            premise(),
            "postgres_deployment",
        ),
        (
            "postgres_adbc",
            &postgres,
            access_to(&database),
            premise(),
            "postgres_adbc_deployment",
        ),
        (
            "mysql_rows",
            &mysql,
            mysql_access,
            mysql_premise,
            "mysql_deployment",
        ),
    ];
    for (route, query, access, premise, deployment) in &cases {
        prepared::DEPLOYMENTS.with(|seen| seen.borrow_mut().clear());
        let identity = s(&format!("snk-{}", "0".repeat(32)));
        let budget = int(DEFAULT_BUDGET);
        let busy = Value::Float(5.0);
        let sink = [
            &Value::None,
            &identity,
            &s("relay"),
            &int(1),
            &s("retention"),
            &budget,
            &busy,
        ];
        let workspace = Value::Object(Instance::WorkspaceRef(Arc::new(
            pietto_execution::execution::_workspace::WorkspaceRef {
                root: "/not-opened".to_owned(),
                identity: format!("ws-{}", "1".repeat(32)),
            },
        )));
        let refused = relay(
            &workspace,
            query,
            route,
            access,
            premise,
            sink,
            &Value::None,
        );
        assert_eq!(
            refusal(refused),
            ("PIE-R1001".to_owned(), "sink_root_missing".to_owned()),
            "{route}"
        );
        let recorded = prepared::DEPLOYMENTS.with(|seen| seen.borrow().clone());
        assert_eq!(recorded, [vec![*deployment]], "{route}");
    }
    assert_eq!(
        pietto_jobs::_project::forge_seam::forbidden_calls(&database),
        0,
        "sink refusal opened a source owner"
    );
}

/// A relay that fails says in its reply what `execute()` raises for the same cause, and the same
/// call says it again from the workspace.
#[test]
fn a_failed_relay_says_what_execute_raises() {
    use super::test_execution_api_save::{raised_by_execute, unreachable_access};
    let query = example("table", "active_items", "");
    let Some((workspace, sink)) = workspace_and_sink("relay-reason") else {
        return;
    };
    let access = unreachable_access();
    let expected = raised_by_execute(&query, &access);
    let arguments = sink_arguments(&sink);
    let operation = op();
    for terminal in ["FAILED", "REPLY_LOST_OR_PARTIAL"] {
        let reply = relay_as(
            &operation,
            &workspace,
            &query,
            "postgres_rows",
            &access,
            &premise(),
            arguments.each_ref(),
            &limits_of(1),
        )
        .expect("relay_live");
        assert_eq!(reply.terminal.as_deref(), Some(terminal));
        assert_eq!(reply.failure.as_ref(), Some(&expected));
    }
}
