//! S09's four driver fault injections (`tests/_pietto_execution_adbc_probe.py` of 0.2.3:
//! `statement_close_loss`, `commit_loss`, `transaction_replace`, `role_replace`) on the
//! `postgres_adbc` route, through pietto-exec's test seam (lead ruling R-W9-59 (2)), against the
//! public outcome 0.2.3 gives for the same faults: `tools/l3drvwit/adbc_faults.py` patches the
//! Python driver as S09 did and writes one line per fault (`PIETTO_ADBC_FAULTS`). It needs the
//! server: `tools/l3drvwit/adbc_faults.sh` runs both sides on one container under engine-slot
//! (`PIETTO_PG_PORT`, `PIETTO_PG_PASSWORD`, `PIETTO_ADBC_LIBRARY`).
// The skeleton's template types are not Send/Sync yet (as execution_oracle).
#![allow(clippy::arc_with_non_send_sync)]

use std::sync::Arc;

use pietto_exec::_project::project_execution_postgres::OwnerError;
use pietto_exec::_project::project_execution_postgres_adbc::PostgresADBCExecution;
use pietto_exec::_project::project_execution_postgres_adbc::seam::HOOK;
use pietto_exec::_project::project_execution_postgres_adbc_native::read_control;
use pietto_execution::execution::_access::{
    ExecutionLimits, PostgresAccess, PostgresDeploymentPremise,
};
use pietto_execution::execution::_errors::{ExecutionError, Failure};
use pietto_execution::execution::_handle::execute;
use pietto_execution::execution::_query::compile_query;
use pietto_execution::py::{Instance, Value};
use pietto_plan::_project::project_sql_plan::Raised;
use pietto_project_base::_project::project_compiled_schema::{VERSIONS, Value as CompiledValue};
use pyvalue::json::Value as Json;
use pyvalue::{PyInt, PyStr};

const FAULTS: [&str; 4] = [
    "statement_close_loss",
    "commit_loss",
    "transaction_replace",
    "role_replace",
];

fn text(value: &str) -> Value {
    Value::Str(PyStr::from(value))
}

/// `read_control(owner, sql, maximum=0)`, as S09's hook ran it on the owner's connection.
fn control(owner: &PostgresADBCExecution, sql: &str) -> Result<(), OwnerError> {
    read_control(owner, sql, &[], &[], 0, false).map(|_| ())
}

/// S09's injection of `fault` (its `control`, `close` and `hook("opened")` patches).
fn inject(fault: &'static str) {
    let mut fired = false;
    let hook = move |point: &str, detail: &str, owner: &PostgresADBCExecution| {
        let lost = |message: &str| Err(OwnerError::Raised(Raised::new("OSError", message)));
        match (fault, point, detail) {
            ("statement_close_loss", "statement_close", "query") if !fired => {
                fired = true;
                lost("injected statement close return loss")
            }
            ("commit_loss", "control", "COMMIT") => lost("injected commit response loss"),
            ("transaction_replace", "opened", _) => {
                control(owner, "COMMIT")?;
                control(owner, "BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY")
            }
            ("role_replace", "opened", _) => control(owner, "SET ROLE pietto_subset"),
            _ => Ok(()),
        }
    };
    HOOK.with(|slot| *slot.borrow_mut() = Some(Box::new(hook)));
}

fn shown(failure: Option<&Failure>) -> String {
    failure.map_or_else(|| "None".to_owned(), |f| f.__str__().expect("a known code"))
}

/// The line `adbc_faults.py` writes for one fault.
fn run(fault: &'static str, query: &Value, access: &Value, premise: &Value) -> Vec<String> {
    let supported = supported();
    let handle = execute(
        query,
        &text("postgres_adbc"),
        access,
        premise,
        &Value::Object(Instance::ExecutionLimits(Arc::new(
            ExecutionLimits::default(),
        ))),
        &text("stable"),
        &Value::None,
        &Value::None,
        &Value::None,
        &supported,
    )
    .unwrap_or_else(|e| panic!("{fault}: refused {:?}", e.failure));
    inject(fault);
    let mut delivered = 0;
    let caught = (|| {
        handle.__enter__()?;
        while let Some(batch) = handle.__next__()? {
            delivered += batch._rows;
            batch.close();
        }
        Ok::<_, ExecutionError>(())
    })()
    .err();
    HOOK.with(|slot| slot.borrow_mut().take());
    handle.close();
    let o = handle.outcome();
    let class = match &caught {
        None => "None",
        Some(ExecutionError::AttemptFailed(_)) => "AttemptFailed",
        Some(ExecutionError::RequestRejected(_)) => "RequestRejected",
        Some(ExecutionError::HandleMisuse(_)) => "HandleMisuse",
        Some(ExecutionError::ExecutionErrorBase(_)) => "ExecutionError",
    };
    let flag = |b: bool| if b { "True" } else { "False" }.to_owned();
    let mut line = vec![
        fault.to_owned(),
        class.to_owned(),
        shown(caught.as_ref().map(ExecutionError::failure)),
        delivered.to_string(),
        o.end.clone(),
        o.source.clone(),
        o.transaction.clone(),
        o.delivery.clone(),
        o.cleanup.clone(),
        o.remote_source_use_end.clone(),
        o.rows.to_string(),
        o.batches.to_string(),
        o.bytes.to_string(),
        flag(o.deadline_expired),
        flag(o.cancel_requested),
        flag(o.cancel_sent),
        flag(o.cancel_observed),
        shown(o.primary.as_ref()),
    ];
    line.extend(o.cleanup_failures.iter().map(|f| shown(Some(f))));
    line
}

/// `supported_compatibility()`: the schema versions and a code identity of the right shape.
fn supported() -> Vec<CompiledValue> {
    (VERSIONS.iter())
        .map(|v| CompiledValue::Int(*v))
        .chain([CompiledValue::Str("0".repeat(64))])
        .collect()
}

#[test]
#[ignore = "needs a PostgreSQL server (engine-slot) and the oracle's lines"]
fn adbc_faults_match_the_oracle() {
    // The oracle venv had every pinned extra installed: the shell's answer is "met".
    let _ = pietto_exec::_project::project_execution::PIN_CHECK.set(|_, _, _| Ok(()));
    let _ =
        pietto_exec::_project::project_execution_postgres_adbc_native::DRIVER_LIBRARY.set(|| {
            Ok(std::env::var_os("PIETTO_ADBC_LIBRARY")
                .expect("PIETTO_ADBC_LIBRARY")
                .into())
        });
    let path = std::env::var("PIETTO_ADBC_FAULTS").expect("PIETTO_ADBC_FAULTS (adbc_faults.sh)");
    let port: i64 = (std::env::var("PIETTO_PG_PORT")
        .expect("PIETTO_PG_PORT")
        .parse())
    .expect("port");
    let password = std::env::var("PIETTO_PG_PASSWORD").expect("PIETTO_PG_PASSWORD");
    let root = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/postgres-project"
    );
    let query = compile_query(
        &text(root),
        &text("main.pietto"),
        &text("table"),
        &text("active_items"),
        &text("postgres"),
        &text("contract.json"),
        &text("preserve"),
        &supported(),
    )
    .unwrap_or_else(|_| panic!("the example compiles"));
    let query = Value::Object(Instance::CompiledQuery(query));
    let access = Value::Object(Instance::PostgresAccess(Arc::new(PostgresAccess {
        host: text("127.0.0.1"),
        port: Value::Int(PyInt::from(port)),
        database: text("pietto"),
        user: text("postgres"),
        password: text(&password),
        sslmode: text("disable"),
        ca_file: Value::None,
    })));
    let premise = Value::Object(Instance::PostgresDeploymentPremise(Arc::new(
        PostgresDeploymentPremise {
            schemas: Value::Tuple(vec![text("fixture"), text("pg_catalog")]),
            verify: pietto_execution::py::Value::Str("trust".into()),
        },
    )));
    let oracle = std::fs::read_to_string(path).expect("the oracle's lines");
    let lines: Vec<Vec<String>> = (oracle.lines())
        .map(|line| {
            let Json::Array(items) =
                pyvalue::json_read::loads(&PyStr::from(line), &mut Default::default())
                    .expect("a JSON line")
            else {
                panic!("not a list: {line}")
            };
            (items.iter())
                .map(|item| match item {
                    Json::Str(s) => s.as_str().expect("UTF-8").to_owned(),
                    _ => panic!("not a string: {line}"),
                })
                .collect()
        })
        .collect();
    assert_eq!(lines.len(), FAULTS.len(), "one oracle line per fault");
    let mut differ = Vec::new();
    for (fault, want) in FAULTS.into_iter().zip(&lines) {
        let got = run(fault, &query, &access, &premise);
        eprintln!("{fault}: {got:?}");
        if &got != want {
            differ.push(format!("{fault}:\n  want {want:?}\n  got  {got:?}"));
        }
    }
    assert!(differ.is_empty(), "{}", differ.join("\n"));
}
