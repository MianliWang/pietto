//! `tests/test_execution_nested_relations_matrix.py` (base `c32efdd`): every public query entry
//! on every route, from a live query and from its loaded bundle, against its cell before any
//! effect. The Python cells replaced the collection predicate with each closure (INDEX §4,
//! inject stub); here the closures are real PostgreSQL programs (`{"collect"}`: the
//! `write_nested_collect` program; `{"collect", "unnest"}`: the `U1_cross` program). A Collect or
//! Unnest program is PostgreSQL only, so the stub's MySQL cells and its unnest-only closure have no
//! real input: the MySQL dialect runs its flat controls. The effect witnesses are a loopback
//! listener (no connection may reach it) and a workspace root that must stay absent.

use std::net::TcpListener;
use std::path::Path;
use std::sync::Arc;

use pietto_execution::execution::_access::{
    ExecutionLimits, MySQLAccess, MySQLDeploymentPremise, PostgresAccess, PostgresDeploymentPremise,
};
use pietto_execution::execution::_errors::RequestRejected;
use pietto_execution::execution::_handle::execute;
use pietto_execution::execution::_query::{CompiledQuery, Template, export_bundle, load_bundle};
use pietto_execution::execution::_r2::{recover, save_recoverable};
use pietto_execution::execution::_relay::{RelayError, relay_live};
use pietto_execution::execution::_saved::save;
use pietto_execution::execution::_workspace::{WorkspaceRef, new_operation};
use pietto_execution::py::{Instance, Value};

use super::test_execution_api_postgres_adbc::supported;
use super::test_execution_api_queries::{compiled_as, write_join_witness};
use super::test_execution_nested_relations_admission::{
    flat, inputs, int, nested, query_value, rejected, s, tmp_dir, untouched,
};

const ENTRIES: [&str; 5] = [
    "execute",
    "save",
    "save_recoverable",
    "recover",
    "relay_live",
];
const ROUTES: [&str; 3] = ["postgres_rows", "postgres_adbc", "mysql_rows"];
const SENTINEL: &str = "MATRIXSENTINELPW";
const MYSQL_BODY: &str = "query result:\n    from lhs\n    select:\n        id\n";

type Word = (String, Option<String>);

fn word(code: &str, detail: &str) -> Word {
    (code.to_owned(), Some(detail.to_owned()))
}

/// The database stand-in: a loopback listener no refused or unopened cell may connect to.
struct Listener(TcpListener);

impl Listener {
    fn new() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("listener");
        listener.set_nonblocking(true).expect("non-blocking");
        Self(listener)
    }

    fn port(&self) -> i64 {
        i64::from(self.0.local_addr().expect("address").port())
    }

    /// Connections accepted since the last call.
    fn accepted(&self) -> usize {
        std::iter::from_fn(|| self.0.accept().ok()).count()
    }
}

/// `_bundle(query)`: the query's bundle, loaded back.
fn bundle(query: &Arc<CompiledQuery>) -> Arc<CompiledQuery> {
    let b = export_bundle(&query_value(query)).unwrap_or_else(|_| panic!("export_bundle"));
    load_bundle(
        &Value::Bytes(b.payload.clone()),
        &s(&b.pin),
        &s(&b.producer),
        &s(&b.compatibility),
        &supported(),
    )
    .unwrap_or_else(|_| panic!("load_bundle"))
}

/// `m.public_call(query, entry, route, root=root, port=port, premise=premise)()`'s word.
fn public_call(
    query: &Arc<CompiledQuery>,
    entry: &str,
    route: &str,
    root: &Path,
    port: i64,
    premise: bool,
) -> Word {
    let Template::Live(template) = &query._template else {
        panic!("a live template")
    };
    let mut schemas: Vec<String> = Vec::new();
    for source in template.artifact.fields().sources() {
        if !schemas.contains(&source.namespace) {
            schemas.push(source.namespace.clone());
        }
    }
    let names = |extra: &[&str]| {
        Value::Tuple(
            (schemas.iter().map(String::as_str))
                .chain(extra.iter().copied())
                .map(s)
                .collect(),
        )
    };
    let (access, deployment) = if route == "mysql_rows" {
        (
            Value::Object(Instance::MySQLAccess(Arc::new(MySQLAccess {
                host: s("127.0.0.1"),
                port: int(port),
                database: s("matrix"),
                user: s("u"),
                password: s(SENTINEL),
                ca_file: s("/dev/null"),
                account: s("u@%"),
                roles: s("NONE"),
            }))),
            Value::Object(Instance::MySQLDeploymentPremise(Arc::new(
                MySQLDeploymentPremise {
                    schemas: names(&[]),
                    verify: pietto_execution::py::Value::Str("trust".into()),
                },
            ))),
        )
    } else {
        (
            Value::Object(Instance::PostgresAccess(Arc::new(PostgresAccess {
                host: s("127.0.0.1"),
                port: int(port),
                database: s("matrix"),
                user: s("u"),
                password: s(SENTINEL),
                sslmode: s("require"),
                ca_file: Value::None,
            }))),
            Value::Object(Instance::PostgresDeploymentPremise(Arc::new(
                PostgresDeploymentPremise {
                    schemas: names(&["pg_catalog"]),
                    verify: pietto_execution::py::Value::Str("trust".into()),
                },
            ))),
        )
    };
    let premise = if premise { deployment } else { Value::None };
    let workspace = Value::Object(Instance::WorkspaceRef(Arc::new(WorkspaceRef {
        root: root.to_str().expect("UTF-8").to_owned(),
        identity: format!("ws-{}", "4".repeat(32)),
    })));
    let limits = Value::Object(Instance::ExecutionLimits(Arc::new(
        ExecutionLimits::default(),
    )));
    let (q, route, op) = (query_value(query), s(route), s(&new_operation()));
    let stable = s("stable");
    let none = Value::None;
    let result: Result<(), RequestRejected> = match entry {
        "execute" => execute(
            &q,
            &route,
            &access,
            &premise,
            &limits,
            &stable,
            &none,
            &none,
            &Value::None,
            &supported(),
        )
        .map(|handle| handle.close()),
        "save" => save(
            &workspace,
            &q,
            &op,
            &route,
            &access,
            &premise,
            &limits,
            &stable,
            &none,
            &none,
            &none,
            &supported(),
        )
        .map(|_| ()),
        "relay_live" => relay_live(
            &workspace,
            &q,
            &op,
            &route,
            &access,
            &premise,
            &none,
            &s(&format!("snk-{}", "0".repeat(32))),
            &s("relay"),
            &int(1),
            &s("retention"),
            &int(pietto_jobs::_project::project_job_workspace::DEFAULT_BUDGET),
            &Value::Float(5.0),
            &none,
            &stable,
            &none,
            &none,
            &supported(),
        )
        .map(|_| ())
        .map_err(|error| match error {
            RelayError::RequestRejected(rejected) => rejected,
            RelayError::Raised(raised) => panic!("not a RequestRejected: {raised:?}"),
        }),
        "save_recoverable" => save_recoverable(
            &workspace,
            &q,
            &inputs(query),
            &op,
            &route,
            &access,
            &premise,
            &limits,
            &stable,
            &none,
            &none,
            &none,
            &supported(),
        )
        .map(|_| ()),
        "recover" => {
            let b = export_bundle(&q).unwrap_or_else(|_| panic!("export_bundle"));
            recover(
                &workspace,
                &s(&format!("job-{}", "5".repeat(32))),
                &s(&format!("gen-{}", "6".repeat(32))),
                &none,
                &q,
                &inputs(query),
                &op,
                &route,
                &access,
                &premise,
                &limits,
                &s(&b.pin),
                &s(&b.producer),
                &s(&b.compatibility),
                &s("matrix recovery"),
                &int(1),
                &stable,
                &none,
                &none,
                &supported(),
            )
            .map(|_| ())
        }
        other => panic!("no entry {other}"),
    };
    match result {
        Ok(()) => word("ADMIT", "ResultHandle"),
        Err(_) => rejected(result),
    }
}

/// `_control(dialect, entry, route, origin)`'s word.
fn control(dialect: &str, entry: &str, route: &str, origin: &str) -> Word {
    if (dialect == "mysql") != (route == "mysql_rows") {
        word("PIE-R1003", "route_dialect_mismatch")
    } else if entry == "execute" {
        word("ADMIT", "ResultHandle")
    } else if entry == "relay_live" {
        word("PIE-R1001", "sink_root_missing")
    } else if entry != "save" && origin == "bundle" {
        word("PIE-R1004", "internal_recovery_live_query")
    } else {
        word("PIE-R1009", "internal_workspace_object")
    }
}

/// `m.EXPECTED[("postgres", entry, route, origin)]`: `None` for a cell whose word follows the
/// control's (`T`).
fn expected(entry: &str, route: &str, origin: &str) -> Option<Word> {
    Some(match (route, entry) {
        ("postgres_adbc", _) => word("PIE-R1003", "collection_route_not_admitted"),
        ("mysql_rows", _) => word("PIE-R1003", "route_dialect_mismatch"),
        (_, "execute") => word("ADMIT", "ResultHandle"),
        (_, "save") => return None,
        (_, "relay_live") => word("PIE-R1004", "relay_collection_not_admitted"),
        _ if origin == "live" => word("PIE-R1004", "recovery_collection_not_admitted"),
        _ => word("PIE-R1004", "internal_recovery_live_query"),
    })
}

/// tests/test_execution_nested_relations_matrix.py::test_every_public_query_entry_meets_its_cell_before_any_effect
#[test]
fn test_every_public_query_entry_meets_its_cell_before_any_effect() {
    if crate::clean::rerun_clean() {
        return;
    }
    let listener = Listener::new();
    let tmp = tmp_dir("matrix-cells");
    let root = tmp.join("never-opened");
    let mysql = compiled_as(
        &write_join_witness("matrix-mysql", "mysql", MYSQL_BODY),
        "query",
        "result",
        "mysql",
        "preserve",
    );
    let postgres = flat("matrix-postgres", "");
    let closures = [nested("collected"), nested("unnest/U1_cross")];
    let mut wrong = Vec::new();
    for (dialect, query) in [("postgres", &postgres), ("mysql", &mysql)] {
        for (origin, query) in [("live", query.clone()), ("bundle", bundle(query))] {
            for route in ROUTES {
                for entry in ENTRIES {
                    let cell = (dialect, entry, route, origin);
                    let flat = public_call(&query, entry, route, &root, listener.port(), true);
                    assert_eq!(flat, control(dialect, entry, route, origin), "{cell:?}");
                    if dialect == "mysql" {
                        continue;
                    }
                    for closure in &closures {
                        let closure = match origin {
                            "live" => closure.clone(),
                            _ => bundle(closure),
                        };
                        let seamed =
                            public_call(&closure, entry, route, &root, listener.port(), true);
                        let words = expected(entry, route, origin).unwrap_or_else(|| flat.clone());
                        if seamed != words {
                            wrong.push((cell, seamed));
                        }
                    }
                }
            }
        }
    }
    assert_eq!(wrong, []);
    assert_eq!(listener.accepted(), 0, "a cell connected");
    untouched(&tmp);
}

/// tests/test_execution_nested_relations_matrix.py::test_precedence_of_a_missing_premise_and_collection_words
///
/// The cells without a premise; the law half (`m.laws(swapped)` reporting `L7`) checks the
/// harness's own law table and follows its helper (`_pietto_execution_nested_matrix`).
#[test]
fn test_precedence_of_a_missing_premise_and_collection_words() {
    let listener = Listener::new();
    let tmp = tmp_dir("matrix-premise");
    let root = tmp.join("never-opened");
    for query in [flat("matrix-premise", ""), nested("collected")] {
        for (entry, route) in [
            ("execute", "postgres_adbc"),
            ("save", "postgres_adbc"),
            ("save", "postgres_rows"),
        ] {
            assert_eq!(
                public_call(&query, entry, route, &root, listener.port(), false),
                word("PIE-R1001", "premise_missing"),
                "{entry} {route}"
            );
        }
    }
    assert_eq!(listener.accepted(), 0);
    untouched(&tmp);
}
