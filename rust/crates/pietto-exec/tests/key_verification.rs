//! Phase87 S1: `verify_keys` on the PostgreSQL premise. The reader of keys and trigger over the
//! verified compiled request's records (`keys_to_verify`), the PostgreSQL scan
//! (`postgres_key_scan`) and the switch's place in `request_state`, over projects compiled as
//! `execute()` compiles them (`emit_live`, `live_template`, `prepare_attempt`; no I/O); with a
//! server, `live_postgres_cells` runs the scans on both PostgreSQL routes.
#![allow(clippy::arc_with_non_send_sync)] // the plan and emission types are not Send/Sync

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use arrow_array::{Array, Int64Array, RecordBatch, StringArray};
use pietto_drivers::postgres::conn::{ConnectParams, Connection, Cursor, SslMode};
use pietto_exec::_project::project_execution::{
    ExecutionLimits, ExecutionRequest, PIN_CHECK, PostgresAccess, PostgresDeploymentPremise,
    request_state,
};
use pietto_exec::_project::project_execution_postgres_adbc_native::DRIVER_LIBRARY;
use pietto_exec::_project::project_execution_template::ExecutionTemplate;
use pietto_exec::_project::project_key_verification::{
    KeyField, RelationKey, keys_to_verify, postgres_key_scan,
};
use pietto_exec::_project::project_public_execution::{
    emit_live, live_template, prepare_attempt, prepare_postgres_adbc_attempt,
};
use pietto_project_base::_project::project_compiled_schema::{VERSIONS, Value as CompiledValue};
use pyvalue::PyStr;

const SHAPES: &str = "shape Order:
    id: Int
    region: Text
    code: Text | None
    cid: Int
    amount: Int
    o_id = unique(id)
    o_id_region = unique(id, region)
    o_code = unique(code)

shape Customer:
    cid: Int
    name: Text
    tier: Int | None
    c_cid = unique(cid)
    c_tier_name = unique(tier, name)

shape Note:
    cid: Int
    body: Text

shape Reading:
    cid: Int
    v: Float
    r_v = unique(v)
";

/// (source, shape, relation, fields (name, type, nullable)).
type Source = (
    &'static str,
    &'static str,
    &'static str,
    &'static [(&'static str, &'static str, bool)],
);

const ORDER: &[(&str, &str, bool)] = &[
    ("id", "Int", false),
    ("region", "Text", false),
    ("code", "Text", true),
    ("cid", "Int", false),
    ("amount", "Int", false),
];
const SOURCES: &[Source] = &[
    ("orders", "Order", "orders", ORDER),
    (
        "customers",
        "Customer",
        "customers",
        &[
            ("cid", "Int", false),
            ("name", "Text", false),
            ("tier", "Int", true),
        ],
    ),
    (
        "notes",
        "Note",
        "notes",
        &[("cid", "Int", false), ("body", "Text", false)],
    ),
    // A second relation of the same shape as `orders`.
    ("archive", "Order", "orders archive", ORDER),
    (
        "readings",
        "Reading",
        "readings",
        &[("cid", "Int", false), ("v", "Float", false)],
    ),
    // A view of `orders` (`live_postgres_cells`).
    ("orders_v", "Order", "orders_v", ORDER),
];

fn supported() -> Vec<CompiledValue> {
    let mut values: Vec<CompiledValue> = VERSIONS.iter().map(|v| CompiledValue::Int(*v)).collect();
    values.push(CompiledValue::str(&"5c".repeat(32)));
    values
}

fn representation(ty: &str, nullable: bool) -> String {
    let body = match ty {
        "Float" => {
            r#""storage":{"kind":"pg_float8"},"domain":{"kind":"finite_float","format":"binary64"}"#
        }
        "Int" => {
            r#""storage":{"kind":"pg_int8"},"domain":{"kind":"int_range","min":"-9223372036854775808","max":"9223372036854775807"}"#
        }
        _ => {
            r#""storage":{"kind":"pg_text"},"domain":{"kind":"text","max_characters":64,"encoding":"UTF8","collation":"C","padding":"NO PAD"}"#
        }
    };
    format!(r#"{{{body},"nullable":{nullable}}}"#)
}

/// A PostgreSQL project whose `result` query is `query` (its body lines), in its own directory.
fn project(case: &str, query: &str) -> PathBuf {
    project_in(case, SHAPES, SOURCES, "p87", query)
}

/// [`project`] of `shapes` and one `postgres.table` source per entry of `sources` in `namespace`.
fn project_in(
    case: &str,
    shapes: &str,
    sources: &[Source],
    namespace: &str,
    query: &str,
) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("key_verification")
        .join(case);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("dir");
    let toml = "schema_version = 2\n[sources]\ninclude = [\"*.pietto\"]\n";
    std::fs::write(dir.join("pietto.toml"), toml).expect("toml");
    let mut main = shapes.to_owned();
    for (source, shape, relation, _) in sources {
        let _ = writeln!(
            main,
            "source {source}: {shape} = postgres.table(\"{relation}\")"
        );
    }
    let _ = write!(main, "query result:\n{query}");
    std::fs::write(dir.join("main.pietto"), main).expect("main");
    let sources: Vec<String> = (sources.iter())
        .map(|(source, _, relation, fields)| {
            let fields: Vec<String> = (fields.iter().enumerate())
                .map(|(i, (name, ty, nullable))| {
                    format!(
                        r#"{{"ordinal":{i},"name":"{name}","column":"{name}","representation":{}}}"#,
                        representation(ty, *nullable)
                    )
                })
                .collect();
            format!(
                r#"{{"selector":{{"module":"main.pietto","kind":"source","name":"{source}"}},"relation":{{"namespace":"{namespace}","name":"{relation}"}},"scan":"relation_rows","fields":[{}],"premises":[{{"key":"row_domain_matches","scope":"source","value":true}},{{"key":"read_only_object","scope":"source","value":true}}]}}"#,
                fields.join(",")
            )
        })
        .collect();
    let contract = format!(
        r#"{{"format":"pietto.emission-contract.v1","target":{{"family":"postgres","release":"18.6"}},"sources":[{}],"environment":[{{"key":"client_encoding","scope":"statement","value":"UTF8"}},{{"key":"operator_environment","scope":"statement","value":"builtin_only"}},{{"key":"identifier_case","scope":"statement","value":"quoted_exact"}}]}}"#,
        sources.join(",")
    );
    std::fs::write(dir.join("contract.json"), contract).expect("contract");
    dir
}

/// The live template `execute()` prepares for the project in `dir`.
fn template(dir: &Path) -> Arc<ExecutionTemplate> {
    let _ = PIN_CHECK.set(|_, _, _| Ok(()));
    let s = |v: &str| PyStr::from(v);
    let (outcome, _, _) = emit_live(
        &s(&dir.display().to_string()),
        &s("main.pietto"),
        "query",
        &s("result"),
        "postgres",
        &s("contract.json"),
        "preserve",
    )
    .expect("emitted");
    (live_template(&outcome, &supported()).expect("a template"))
        .unwrap_or_else(|| panic!("{}: not VERIFIED", dir.display()))
}

/// The `postgres_rows` request `execute()` prepares for the project in `dir`.
fn request(dir: &Path, verify_keys: bool) -> Arc<ExecutionRequest> {
    let template = template(dir);
    let access = Arc::new(PostgresAccess {
        host: "127.0.0.1".to_owned(),
        port: 5432,
        database: "p87".to_owned(),
        user: "reader".to_owned(),
        password: "unused".to_owned(),
        sslmode: "disable".to_owned(),
        ca_file: None,
    });
    let schemas = vec!["p87".to_owned(), "pg_catalog".to_owned()];
    let owner = prepare_attempt(
        &template,
        access,
        "postgres_rows",
        schemas,
        verify_keys,
        Arc::new(ExecutionLimits::default()),
        "stable",
        None,
        None,
        &supported(),
    )
    .unwrap_or_else(|_| panic!("{}: no owner", dir.display()));
    owner.request.clone()
}

/// Each checked key as `relation(column, ...)`, in the order the scans run.
fn keys(case: &str, query: &str) -> Vec<String> {
    let request = request(&project(case, query), true);
    (keys_to_verify(&request).expect("keys").iter())
        .map(|key| {
            let columns: Vec<&str> = key.fields.iter().map(|f| f.column.as_str()).collect();
            format!("{}({})", key.name, columns.join(", "))
        })
        .collect()
}

const JOIN: &str =
    "    from orders\n    let c = customers\n    inner join c on orders.cid == c.cid\n";
const GROUP: &str = "    group by:\n        orders.region\n";

#[test]
fn a_joined_aggregation_checks_each_sources_declared_keys_through_their_frontier() {
    // (id) covers (id, region); (code) is its own key although the statement never reads it.
    let both = [
        "orders(id)",
        "orders(code)",
        "customers(cid)",
        "customers(tier, name)",
    ];
    let count =
        format!("{JOIN}{GROUP}    select:\n        r = orders.region\n        n = count()\n");
    assert_eq!(keys("join_count", &count), both);
    let left = JOIN.replace("inner join", "left join");
    let sum = format!(
        "{left}{GROUP}    select:\n        r = orders.region\n        t = sum(orders.amount)\n"
    );
    assert_eq!(keys("left_join_sum", &sum), both);
    // A relation read twice is checked once.
    let twice = "    from orders\n    let o2 = orders\n    inner join o2 on orders.id == o2.cid\n";
    let twice =
        format!("{twice}{GROUP}    select:\n        r = orders.region\n        n = count()\n");
    assert_eq!(keys("self_join", &twice), ["orders(id)", "orders(code)"]);
    // A keyless source adds no scan.
    let notes = "    from notes\n    let c = customers\n    inner join c on notes.cid == c.cid\n    group by:\n        c.name\n    select:\n        nm = c.name\n        n = count()\n";
    assert_eq!(
        keys("keyless", notes),
        ["customers(cid)", "customers(tier, name)"]
    );
    // Two relations of one shape each keep their keys.
    let archive = "    from orders\n    let a = archive\n    inner join a on orders.id == a.id\n";
    let archive =
        format!("{archive}{GROUP}    select:\n        r = orders.region\n        n = count()\n");
    assert_eq!(
        keys("same_shape", &archive),
        [
            "orders(id)",
            "orders(code)",
            "orders archive(id)",
            "orders archive(code)"
        ]
    );
}

#[test]
fn only_a_join_with_an_aggregate_or_an_aggregate_window_triggers_the_check() {
    let both = [
        "orders(id)",
        "orders(code)",
        "customers(cid)",
        "customers(tier, name)",
    ];
    let window = format!(
        "{JOIN}    select:\n        i = orders.id\n        t = sum(orders.amount) window(partition by orders.region)\n"
    );
    assert_eq!(keys("sum_window", &window), both);
    let rank = format!(
        "{JOIN}    select:\n        i = orders.id\n        k = row_number() window(order by orders.id)\n"
    );
    assert!(keys("row_number", &rank).is_empty());
    let rows = format!("{JOIN}    select:\n        i = orders.id\n        nm = c.name\n");
    assert!(keys("join_only", &rows).is_empty());
    let grouped = format!(
        "    from orders\n{GROUP}    select:\n        r = orders.region\n        n = count()\n"
    );
    assert!(keys("aggregate_only", &grouped).is_empty());
}

#[test]
fn the_scan_quotes_the_request_names_collates_text_and_leaves_null_keys_out() {
    let field = |column: &str, type_name: &str| KeyField {
        column: column.to_owned(),
        type_name: type_name.to_owned(),
    };
    let key = RelationKey {
        namespace: "sales \"eu\"".to_owned(),
        name: "orders".to_owned(),
        fields: vec![
            field("tier", "Int"),
            field("na\"me", "Text"),
            field("x", "Float"),
        ],
    };
    assert_eq!(
        postgres_key_scan(&key).expect("a scan"),
        "SELECT 1 FROM \"sales \"\"eu\"\"\".\"orders\" WHERE (\"tier\" IS NOT NULL) AND (\"na\"\"me\" IS NOT NULL) AND (\"x\" IS NOT NULL) GROUP BY \"tier\", \"na\"\"me\" COLLATE \"C\", \"x\" HAVING (count(*) > 1) LIMIT 1"
    );
    let bad = RelationKey {
        name: "o\0".to_owned(),
        ..key
    };
    let error = postgres_key_scan(&bad).expect_err("refused");
    assert_eq!(
        (error.class, error.message.as_str()),
        ("SourceAdmissionError", "SOURCE_IDENTIFIER")
    );
    // The compiled request's scans, in its source order and then its key order.
    let count =
        format!("{JOIN}{GROUP}    select:\n        r = orders.region\n        n = count()\n");
    let request = request(&project("scans", &count), true);
    let scans: Vec<String> = (keys_to_verify(&request).expect("keys").iter())
        .map(|key| postgres_key_scan(key).expect("a scan"))
        .collect();
    assert_eq!(
        scans,
        [
            "SELECT 1 FROM \"p87\".\"orders\" WHERE (\"id\" IS NOT NULL) GROUP BY \"id\" HAVING (count(*) > 1) LIMIT 1",
            "SELECT 1 FROM \"p87\".\"orders\" WHERE (\"code\" IS NOT NULL) GROUP BY \"code\" COLLATE \"C\" HAVING (count(*) > 1) LIMIT 1",
            "SELECT 1 FROM \"p87\".\"customers\" WHERE (\"cid\" IS NOT NULL) GROUP BY \"cid\" HAVING (count(*) > 1) LIMIT 1",
            "SELECT 1 FROM \"p87\".\"customers\" WHERE (\"tier\" IS NOT NULL) AND (\"name\" IS NOT NULL) GROUP BY \"tier\", \"name\" COLLATE \"C\" HAVING (count(*) > 1) LIMIT 1",
        ]
    );
}

/// The switch lives in the premise the request holds, so `request_state` (the owner's
/// `EXECUTION_REQUEST_CHANGED` check) tells a request with it on from the same request off.
#[test]
fn the_switch_is_part_of_the_request_state() {
    let count =
        format!("{JOIN}{GROUP}    select:\n        r = orders.region\n        n = count()\n");
    let off = request(&project("state", &count), false);
    let premise = off.postgres_deployment.as_ref().expect("a premise");
    assert!(!premise.verify_keys);
    let on = ExecutionRequest {
        artifact: off.artifact.clone(),
        contract: off.contract.clone(),
        access: off.access.clone(),
        limits: off.limits.clone(),
        isolation: off.isolation.clone(),
        source_requirement: off.source_requirement.clone(),
        binding: off.binding.clone(),
        projection: off.projection.clone(),
        output: off.output.clone(),
        mysql_deployment: off.mysql_deployment.clone(),
        route: off.route.clone(),
        postgres_adbc_deployment: off.postgres_adbc_deployment.clone(),
        postgres_deployment: Some(Arc::new(PostgresDeploymentPremise {
            access: premise.access.clone(),
            sources: premise.sources.clone(),
            schemas: premise.schemas.clone(),
            route: premise.route.clone(),
            profile: premise.profile.clone(),
            basis: premise.basis.clone(),
            verify_keys: true,
        })),
    };
    assert!(request_state(&on) != request_state(&off));
    // With the switch off the reader is never asked; asked, it reads the same records.
    assert_eq!(
        keys_to_verify(&on).expect("keys"),
        keys_to_verify(&off).expect("keys")
    );
}

/// A typed cell of the live rows: what the server holds and what the in-process `==` compares.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Cell {
    I(i64),
    T(&'static str),
    F(f64),
    N,
}
use Cell::{F, I, N, T};

impl Cell {
    fn sql(self) -> String {
        match self {
            I(v) => v.to_string(),
            T(v) => format!("'{}'", v.replace('\'', "''")),
            F(v) => format!("'{v:?}'::float8"),
            N => "NULL".to_owned(),
        }
    }
}

/// (relation, row) in the relation's column order.
type Row = (&'static str, &'static [Cell]);

const ORDER_COLUMNS: &str = r#"id int8 NOT NULL, region text COLLATE "C" NOT NULL, code text COLLATE "C", cid int8 NOT NULL, amount int8 NOT NULL"#;
/// The relations of `SOURCES` in schema `p87`; `orders_v` is a view of `orders`.
const TABLES: &[(&str, &str)] = &[
    ("orders", ORDER_COLUMNS),
    (
        "customers",
        r#"cid int8 NOT NULL, name text COLLATE "C" NOT NULL, tier int8"#,
    ),
    (
        "notes",
        r#"cid int8 NOT NULL, body text COLLATE "C" NOT NULL"#,
    ),
    ("orders archive", ORDER_COLUMNS),
    ("readings", "cid int8 NOT NULL, v float8 NOT NULL"),
];
const VIEW: &str =
    "CREATE VIEW p87.orders_v AS SELECT id, region, code, cid, amount FROM p87.orders";

/// Rows that repeat no declared key under `==`, beside its near misses: NULL in a key field
/// (`code`; `tier` of (tier, name)), `'a'`, `'A'` and `'a '`.
const BASE: &[Row] = &[
    ("orders", &[I(1), T("east"), T("a"), I(10), I(5)]),
    ("orders", &[I(2), T("west"), T("A"), I(20), I(7)]),
    ("orders", &[I(3), T("east"), T("a "), I(10), I(1)]),
    ("orders", &[I(4), T("west"), N, I(20), I(2)]),
    ("orders", &[I(5), T("west"), N, I(20), I(3)]),
    ("customers", &[I(10), T("ann"), I(1)]),
    ("customers", &[I(20), T("bob"), N]),
    ("customers", &[I(30), T("bob"), N]),
    ("notes", &[I(10), T("n1")]),
    ("notes", &[I(10), T("n2")]),
    ("readings", &[I(10), F(0.0)]),
    ("readings", &[I(20), F(1.5)]),
];

/// Pietto's `==` in process: two rows of the key's relation agree on every field of the key and
/// none of them is NULL (`f64`'s `==` takes `-0.0` for `0.0`; `Text` compares by its bytes).
fn duplicate(rows: &[Row], key: &RelationKey) -> bool {
    let table = if key.name == "orders_v" {
        "orders"
    } else {
        key.name.as_str()
    };
    let fields = (SOURCES.iter().find(|s| s.2 == key.name))
        .expect("a source")
        .3;
    let positions: Vec<usize> = (key.fields.iter())
        .map(|f| {
            fields
                .iter()
                .position(|c| c.0 == f.column)
                .expect("a field")
        })
        .collect();
    let keyed: Vec<Vec<Cell>> = (rows.iter().filter(|(t, _)| *t == table))
        .map(|(_, row)| positions.iter().map(|p| row[*p]).collect::<Vec<_>>())
        .filter(|values| !values.contains(&N))
        .collect();
    (keyed.iter().enumerate()).any(|(i, values)| keyed[..i].contains(values))
}

fn admin(port: i64, password: &str) -> Connection {
    Connection::connect(&ConnectParams {
        host: "127.0.0.1".to_owned(),
        port: u16::try_from(port).expect("port"),
        dbname: "pietto".to_owned(),
        user: "postgres".to_owned(),
        password: password.to_owned(),
        sslmode: SslMode::Disable,
        ca_file: None,
        channel_binding_required: false,
        require_scram: true,
        connect_timeout: 10,
        options: String::new(),
        application_name: "p87_admin".to_owned(),
    })
    .expect("connect")
}

fn run(admin: &mut Connection, statements: &[String]) {
    for sql in statements {
        (Cursor::new().execute(admin, sql, None, Some(false)))
            .unwrap_or_else(|e| panic!("{sql}: {e:?}"));
    }
}

/// Schema `p87` anew: the relations, the view, `rows`, then `ddl`.
fn lay(admin: &mut Connection, ddl: &str, rows: &[Row]) {
    let mut statements = vec![
        "DROP SCHEMA IF EXISTS p87 CASCADE".to_owned(),
        "CREATE SCHEMA p87".to_owned(),
    ];
    for (table, columns) in TABLES {
        statements.push(format!("CREATE TABLE p87.\"{table}\" ({columns})"));
    }
    statements.push(VIEW.to_owned());
    for (table, row) in rows {
        let values: Vec<String> = row.iter().map(|c| c.sql()).collect();
        statements.push(format!(
            "INSERT INTO p87.\"{table}\" VALUES ({})",
            values.join(", ")
        ));
    }
    statements.extend((!ddl.is_empty()).then(|| ddl.to_owned()));
    run(admin, &statements);
}

/// Each row of `batches` as `value|value`, sorted.
fn rows(batches: &[RecordBatch]) -> Vec<String> {
    let mut rows = Vec::new();
    for batch in batches {
        for i in 0..batch.num_rows() {
            let cells: Vec<String> = (batch.columns().iter())
                .map(|column| {
                    let any = column.as_any();
                    if column.is_null(i) {
                        "None".to_owned()
                    } else if let Some(a) = any.downcast_ref::<StringArray>() {
                        a.value(i).to_owned()
                    } else if let Some(a) = any.downcast_ref::<Int64Array>() {
                        a.value(i).to_string()
                    } else {
                        format!("{:?}", column.slice(i, 1))
                    }
                })
                .collect();
            rows.push(cells.join("|"));
        }
    }
    rows.sort();
    rows
}

/// Open an owner, read every batch and close it: the rows, or the step that failed (`prepare`,
/// `open` or `next`) and its error's `Debug`.
macro_rules! drive {
    ($owner:expr) => {{
        let mut owner = $owner.map_err(|e| format!("prepare {e:?}"))?;
        let mut batches = Vec::new();
        let result = (owner.open().map_err(|e| format!("open {e:?}"))).and_then(|()| {
            while let Some(batch) = owner.__next__().map_err(|e| format!("next {e:?}"))? {
                batches.push(batch._batch.clone().expect("an open batch"));
            }
            Ok(())
        });
        owner.close();
        result.map(|()| rows(&batches))
    }};
}

/// One attempt of `template` on `route` as `execute()` makes it, with the switch `on`.
fn attempt(
    template: &Arc<ExecutionTemplate>,
    access: &Arc<PostgresAccess>,
    namespace: &str,
    route: &str,
    isolation: &str,
    on: bool,
    seconds: f64,
) -> Result<Vec<String>, String> {
    let schemas = vec![namespace.to_owned(), "pg_catalog".to_owned()];
    let limits = Arc::new(ExecutionLimits {
        seconds,
        ..ExecutionLimits::default()
    });
    let supported = supported();
    let access = access.clone();
    if route == "postgres_adbc" {
        drive!(prepare_postgres_adbc_attempt(
            template, access, schemas, on, limits, isolation, None, None, &supported
        ))
    } else {
        drive!(prepare_attempt(
            template, access, route, schemas, on, limits, isolation, None, None, &supported
        ))
    }
}

/// `pass`, `unique` (`POSTGRES_SOURCE_UNIQUE` as the attempt opens) or the failed step and error.
fn verdict(result: &Result<Vec<String>, String>) -> String {
    match result {
        Ok(_) => "pass".to_owned(),
        Err(e) if e.starts_with("open ") && e.contains("\"POSTGRES_SOURCE_UNIQUE\"") => {
            "unique".to_owned()
        }
        Err(e) => e.clone(),
    }
}

/// (case, added rows, DDL, [(query, its text, the verdict on)]).
type LiveCase<'a> = (
    &'a str,
    &'a [Row],
    &'a str,
    Vec<(&'a str, &'a str, &'a str)>,
);

const ROUTES: [&str; 2] = ["postgres_rows", "postgres_adbc"];
const ISOLATIONS: [&str; 2] = ["stable", "serializable"];

/// Phase87 J1, J2 and J4 on a live PostgreSQL 18.6, on `postgres_rows` and `postgres_adbc`, each
/// under both isolation levels and with the switch off and on. The server comes from engine-slot
/// (`PIETTO_PG_PORT`, `PIETTO_PG_PASSWORD` of its `postgres` role, database `pietto`) and the ADBC
/// driver from `PIETTO_ADBC_LIBRARY`, as `pg_owner_oracle` takes them. Each case lays its rows
/// anew, and Pietto's `==` in process over the same rows gives the verdict every attempt with the
/// switch on must reach; off, every attempt passes with the rows it returns on. Before each attempt
/// the admin connection sends `SELECT 'p87 <case> <query> <route> <isolation> <on|off>'` and the
/// test prints `SCANS <that text> <n>`, the scans the attempt sends, so a run with the server's
/// `log_statement=all` checks the statements (J1: none off; on, the same statements plus the scans).
#[test]
#[ignore = "needs a PostgreSQL server (engine-slot) and the ADBC driver"]
fn live_postgres_cells() {
    let _ = PIN_CHECK.set(|_, _, _| Ok(()));
    let _ = DRIVER_LIBRARY.set(|| {
        Ok(std::env::var_os("PIETTO_ADBC_LIBRARY")
            .expect("PIETTO_ADBC_LIBRARY")
            .into())
    });
    let port: i64 = (std::env::var("PIETTO_PG_PORT").expect("PIETTO_PG_PORT"))
        .parse()
        .expect("port");
    let password = std::env::var("PIETTO_PG_PASSWORD").expect("PIETTO_PG_PASSWORD");
    let access = Arc::new(PostgresAccess {
        host: "127.0.0.1".to_owned(),
        port,
        database: "pietto".to_owned(),
        user: "postgres".to_owned(),
        password: password.clone(),
        sslmode: "disable".to_owned(),
        ca_file: None,
    });
    let mut admin = admin(port, &password);
    let count =
        format!("{JOIN}{GROUP}    select:\n        r = orders.region\n        n = count()\n");
    let window = format!(
        "{JOIN}    select:\n        i = orders.id\n        t = sum(orders.amount) window(partition by orders.region)\n"
    );
    let rank = format!(
        "{JOIN}    select:\n        i = orders.id\n        k = row_number() window(order by orders.id)\n"
    );
    let join_only = format!("{JOIN}    select:\n        i = orders.id\n        nm = c.name\n");
    let aggregate_only = format!(
        "    from orders\n{GROUP}    select:\n        r = orders.region\n        n = count()\n"
    );
    let self_join = format!(
        "    from orders\n    let o2 = orders\n    inner join o2 on orders.cid == o2.cid\n{GROUP}    select:\n        r = orders.region\n        n = count()\n"
    );
    let readings = "    from readings\n    let c = customers\n    inner join c on readings.cid == c.cid\n    group by:\n        c.name\n    select:\n        nm = c.name\n        n = count()\n";
    let view = "    from orders_v\n    let c = customers\n    inner join c on orders_v.cid == c.cid\n    group by:\n        orders_v.region\n    select:\n        r = orders_v.region\n        n = count()\n";
    // A second `code` 'a': a duplicate under unique(code), a key no statement here reads.
    let code_twice: &[Row] = &[("orders", &[I(6), T("east"), T("a"), I(10), I(4)])];
    let negative_zero: &[Row] = &[("readings", &[I(30), F(-0.0)])];
    // `refused` is the attempt's own refusal as it opens (a relation qualification cannot find),
    // equal off and on.
    let cases: Vec<LiveCase> = vec![
        (
            "distinct",
            &[],
            "",
            vec![
                ("count", &count, "pass"),
                ("self_join", &self_join, "pass"),
                ("window", &window, "pass"),
                ("readings", readings, "pass"),
                ("view", view, "pass"),
            ],
        ),
        (
            "code_twice",
            code_twice,
            "",
            vec![
                ("count", &count, "unique"),
                ("self_join", &self_join, "unique"),
                ("window", &window, "unique"),
                ("view", view, "unique"),
                ("rank", &rank, "pass"),
                ("join_only", &join_only, "pass"),
                ("aggregate_only", &aggregate_only, "pass"),
            ],
        ),
        (
            "negative_zero",
            negative_zero,
            "",
            vec![("readings", readings, "unique")],
        ),
        (
            "qualification_first",
            code_twice,
            "ALTER TABLE p87.customers RENAME TO clients",
            vec![("count", &count, "refused")],
        ),
    ];
    let mut cells = 0;
    for (case, added, ddl, queries) in &cases {
        let data: Vec<Row> = BASE.iter().chain(added.iter()).copied().collect();
        lay(&mut admin, ddl, &data);
        for (name, query, want) in queries {
            let template = template(&project(&format!("live_{case}_{name}"), query));
            let keys = keys_to_verify(&request(
                &project(&format!("keys_{case}_{name}"), query),
                true,
            ))
            .expect("keys");
            let first = keys.iter().position(|k| duplicate(&data, k));
            let reference = if first.is_some() { "unique" } else { "pass" };
            if *want != "refused" {
                assert_eq!(reference, *want, "{case} {name}: the in-process ==");
            }
            for route in ROUTES {
                for isolation in ISOLATIONS {
                    let mut off_result = None;
                    for on in [false, true] {
                        let marker = format!(
                            "p87 {case} {name} {route} {isolation} {}",
                            if on { "on" } else { "off" }
                        );
                        run(&mut admin, &[format!("SELECT '{marker}'")]);
                        let result = attempt(&template, &access, "p87", route, isolation, on, 20.0);
                        let got = verdict(&result);
                        let scans = match (on, *want, first) {
                            (false, _, _) | (true, "refused", _) => 0,
                            (true, _, Some(i)) => i + 1,
                            (true, _, None) => keys.len(),
                        };
                        println!("SCANS {marker} {scans}");
                        println!("CELL {marker} {got}");
                        cells += 1;
                        if !on {
                            if *want == "refused" {
                                assert!(got.starts_with("open "), "{marker}: {got}");
                                assert!(!got.contains("_UNIQUE"), "{marker}: {got}");
                            } else {
                                assert_eq!(got, "pass", "{marker}");
                            }
                            off_result = Some(result);
                            continue;
                        }
                        let off = off_result.take().expect("the attempt off");
                        if *want == "refused" {
                            assert_eq!(
                                got,
                                verdict(&off),
                                "{marker}: the refusal before the scans"
                            );
                        } else {
                            assert_eq!(got, *want, "{marker}");
                            if got == "pass" {
                                assert_eq!(result, off, "{marker}: the rows off and on");
                            }
                        }
                    }
                }
            }
        }
    }
    cells += deadline(&mut admin, &access);
    cells += closing_example(&mut admin, &access);
    println!("CELLS {cells}");
}

/// A scan the deadline ends fails the attempt with the bound's error, and the key is never
/// skipped: 4,000,000 distinct `Text` keys, a 1 second attempt.
fn deadline(admin: &mut Connection, access: &Arc<PostgresAccess>) -> usize {
    const SHAPES: &str = "shape Big:\n    k: Text\n    cid: Int\n    b_k = unique(k)\n\nshape Customer:\n    cid: Int\n    name: Text\n    tier: Int | None\n";
    let sources: &[Source] = &[
        (
            "big",
            "Big",
            "big",
            &[("k", "Text", false), ("cid", "Int", false)],
        ),
        (
            "customers",
            "Customer",
            "customers",
            &[
                ("cid", "Int", false),
                ("name", "Text", false),
                ("tier", "Int", true),
            ],
        ),
    ];
    lay(
        admin,
        r#"CREATE TABLE p87.big (k text COLLATE "C" NOT NULL, cid int8 NOT NULL)"#,
        &BASE[5..8],
    );
    run(
        admin,
        &["INSERT INTO p87.big SELECT lpad(g::text, 40, 'x'), 10 FROM generate_series(1, 4000000) g"
            .to_owned()],
    );
    let query = "    from big\n    let c = customers\n    inner join c on big.cid == c.cid\n    group by:\n        c.name\n    select:\n        nm = c.name\n        n = count()\n";
    let template = template(&project_in("live_deadline", SHAPES, sources, "p87", query));
    for route in ROUTES {
        let marker = format!("p87 deadline big {route} stable on");
        run(admin, &[format!("SELECT '{marker}'")]);
        let started = std::time::Instant::now();
        let got = verdict(&attempt(
            &template, access, "p87", route, "stable", true, 1.0,
        ));
        println!("SCANS {marker} 1");
        println!(
            "CELL {marker} {got} after {:.3}s",
            started.elapsed().as_secs_f64()
        );
        assert!(
            got.contains("57014") || got.contains("EXECUTION_DEADLINE"),
            "{marker}: {got}"
        );
    }
    run(admin, &["DROP TABLE p87.big".to_owned()]);
    ROUTES.len()
}

/// J4: `docs/execution.md`'s closing example: off, customer 1's order counts twice; on, refused.
fn closing_example(admin: &mut Connection, access: &Arc<PostgresAccess>) -> usize {
    const SHAPES: &str = "shape Customer:\n    cid: Int\n    region: Text\n    c_cid = unique(cid)\n\nshape Order:\n    id: Int\n    cid: Int\n    amount: Int\n";
    let sources: &[Source] = &[
        (
            "customers",
            "Customer",
            "customers",
            &[("cid", "Int", false), ("region", "Text", false)],
        ),
        (
            "orders",
            "Order",
            "orders",
            &[
                ("id", "Int", false),
                ("cid", "Int", false),
                ("amount", "Int", false),
            ],
        ),
    ];
    run(
        admin,
        &[
            "DROP SCHEMA IF EXISTS shop CASCADE",
            "CREATE SCHEMA shop",
            r#"CREATE TABLE shop.customers (cid int8 NOT NULL, region text COLLATE "C" NOT NULL)"#,
            "CREATE TABLE shop.orders (id int8 NOT NULL, cid int8 NOT NULL, amount int8 NOT NULL)",
            "INSERT INTO shop.customers VALUES (1, 'north'), (1, 'north'), (2, 'south')",
            "INSERT INTO shop.orders VALUES (10, 1, 5), (11, 2, 7)",
        ]
        .map(str::to_owned),
    );
    let query = "    from orders\n    let c = customers\n    inner join c on orders.cid == c.cid\n    group by:\n        c.region\n    select:\n        region = c.region\n        total = sum(orders.amount)\n";
    let template = template(&project_in("live_closing", SHAPES, sources, "shop", query));
    for route in ROUTES {
        let mut verdicts = Vec::new();
        for (on, scans) in [(false, 0), (true, 1)] {
            let marker = format!(
                "p87 closing_example revenue {route} stable {}",
                if on { "on" } else { "off" }
            );
            run(admin, &[format!("SELECT '{marker}'")]);
            let result = attempt(&template, access, "shop", route, "stable", on, 20.0);
            println!("SCANS {marker} {scans}");
            let got = verdict(&result);
            println!("CELL {marker} {got}");
            verdicts.push(result.map_err(|_| got));
        }
        let rows = vec!["north|10".to_owned(), "south|7".to_owned()];
        assert_eq!(verdicts, [Ok(rows), Err("unique".to_owned())], "{route}");
    }
    run(admin, &["DROP SCHEMA shop CASCADE".to_owned()]);
    ROUTES.len() * 2
}
