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
use pietto_drivers::Value as Native;
use pietto_drivers::mysql::conn::{ConnectParams as MyParams, Connection as MyConnection};
use pietto_drivers::postgres::conn::{ConnectParams, Connection, Cursor, SslMode};
use pietto_exec::_project::project_execution::{
    ExecutionLimits, ExecutionRequest, MySQLAccess, PIN_CHECK, PostgresAccess,
    PostgresDeploymentPremise, request_state,
};
use pietto_exec::_project::project_execution_postgres_adbc_native::DRIVER_LIBRARY;
use pietto_exec::_project::project_execution_template::ExecutionTemplate;
use pietto_exec::_project::project_key_verification::{
    KeyField, RelationKey, keys_to_verify, mysql_key_scan, postgres_key_scan, verify_keys,
};
use pietto_exec::_project::project_public_execution::{
    emit_live, live_template, prepare_attempt, prepare_mysql_attempt, prepare_postgres_adbc_attempt,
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

fn representation(family: &str, ty: &str, nullable: bool) -> String {
    let body = match (family, ty) {
        ("postgres", "Float") => {
            r#""storage":{"kind":"pg_float8"},"domain":{"kind":"finite_float","format":"binary64"}"#
        }
        ("postgres", "Int") => {
            r#""storage":{"kind":"pg_int8"},"domain":{"kind":"int_range","min":"-9223372036854775808","max":"9223372036854775807"}"#
        }
        ("postgres", _) => {
            r#""storage":{"kind":"pg_text"},"domain":{"kind":"text","max_characters":64,"encoding":"UTF8","collation":"C","padding":"NO PAD"}"#
        }
        (_, "Float") => {
            r#""storage":{"kind":"my_double"},"domain":{"kind":"finite_float","format":"binary64"}"#
        }
        (_, "Int") => {
            r#""storage":{"kind":"my_bigint"},"domain":{"kind":"int_range","min":"-9007199254740993","max":"9007199254740993"}"#
        }
        (_, "Text1000") => {
            r#""storage":{"kind":"my_varchar","length":1000},"domain":{"kind":"text","max_characters":1000,"encoding":"utf8mb4","collation":"utf8mb4_0900_bin","padding":"NO PAD"}"#
        }
        _ => {
            r#""storage":{"kind":"my_varchar","length":64},"domain":{"kind":"text","max_characters":64,"encoding":"utf8mb4","collation":"utf8mb4_0900_bin","padding":"NO PAD"}"#
        }
    };
    format!(r#"{{{body},"nullable":{nullable}}}"#)
}

/// A PostgreSQL project whose `result` query is `query` (its body lines), in its own directory.
fn project(case: &str, query: &str) -> PathBuf {
    project_in("postgres", case, SHAPES, SOURCES, "p87", query)
}

/// [`project`] on `family` (`postgres` or `mysql`), of `shapes` and one `<family>.table` source
/// per entry of `sources` in `namespace`.
fn project_in(
    family: &str,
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
            "source {source}: {shape} = {family}.table(\"{relation}\")"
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
                        representation(family, ty, *nullable)
                    )
                })
                .collect();
            format!(
                r#"{{"selector":{{"module":"main.pietto","kind":"source","name":"{source}"}},"relation":{{"namespace":"{namespace}","name":"{relation}"}},"scan":"relation_rows","fields":[{}],"premises":[{{"key":"row_domain_matches","scope":"source","value":true}},{{"key":"read_only_object","scope":"source","value":true}}]}}"#,
                fields.join(",")
            )
        })
        .collect();
    let (release, encoding, identifiers) = if family == "postgres" {
        ("18.6", "UTF8", "quoted_exact")
    } else {
        ("8.4.12", "utf8mb4", "lower_case_table_names=0")
    };
    let contract = format!(
        r#"{{"format":"pietto.emission-contract.v1","target":{{"family":"{family}","release":"{release}"}},"sources":[{}],"environment":[{{"key":"client_encoding","scope":"statement","value":"{encoding}"}},{{"key":"operator_environment","scope":"statement","value":"builtin_only"}},{{"key":"identifier_case","scope":"statement","value":"{identifiers}"}}]}}"#,
        sources.join(",")
    );
    std::fs::write(dir.join("contract.json"), contract).expect("contract");
    dir
}

/// The live template `execute()` prepares for the PostgreSQL project in `dir`.
fn template(dir: &Path) -> Arc<ExecutionTemplate> {
    template_on("postgres", dir)
}

/// [`template`] of the `family` project in `dir`.
fn template_on(family: &str, dir: &Path) -> Arc<ExecutionTemplate> {
    let _ = PIN_CHECK.set(|_, _, _| Ok(()));
    let s = |v: &str| PyStr::from(v);
    let (outcome, ..) = emit_live(
        &s(&dir.display().to_string()),
        &s("main.pietto"),
        "query",
        &s("result"),
        family,
        &s("contract.json"),
        &[],
        "preserve",
    )
    .expect("emitted");
    (live_template(&outcome, &supported()).expect("a template"))
        .unwrap_or_else(|| panic!("{}: not VERIFIED", dir.display()))
}

/// The `postgres_rows` request `execute()` prepares for the compiled project.
fn request(template: &Arc<ExecutionTemplate>, verify_keys: bool) -> Arc<ExecutionRequest> {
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
        template,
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
    .expect("a request owner");
    owner.request.clone()
}

/// Each checked key as `relation(column, ...)`, in the order the scans run.
fn keys(case: &str, query: &str) -> Vec<String> {
    project_keys(&project(case, query))
}

fn project_keys(dir: &Path) -> Vec<String> {
    let request = request(&template(dir), true);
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
    // A self-join reuses one compiled source. Two independent source declarations
    // can also name the same physical relation.
    let shared = project_in(
        "postgres",
        "shared_relation",
        SHAPES,
        &[SOURCES[0], ("other", "Order", "orders", ORDER)],
        "p87",
        &twice.replace("let o2 = orders", "let o2 = other"),
    );
    assert_eq!(project_keys(&shared), ["orders(id)", "orders(code)"]);
    // A shorter key on another declaration does not cover the first declaration's key.
    // Equal physical column sets share one scan in the first key's order (Failure.key_fields).
    let fields = &[
        ("id", "Int", false),
        ("cid", "Int", false),
        ("region", "Int", false),
    ];
    let distinct = project_in(
        "postgres",
        "shared_relation_keys",
        "shape First:
    id: Int
    cid: Int
    region: Int
    wide = unique(region, id)
    pair = unique(region, cid)
shape Other:
    id: Int
    cid: Int
    region: Int
    narrow = unique(id)
    reversed_pair = unique(cid, region)
",
        &[
            ("orders", "First", "orders", fields),
            ("other", "Other", "orders", fields),
        ],
        "p87",
        &twice.replace("let o2 = orders", "let o2 = other"),
    );
    assert_eq!(
        project_keys(&distinct),
        ["orders(region, id)", "orders(region, cid)", "orders(id)"]
    );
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
    // The trigger is statement-wide, even when the aggregate precedes the join.
    let separate = "    let totals:
        from orders
        group by:
            orders.cid
        select:
            cid = orders.cid
            n = count()
    from totals
    let c = customers
    inner join c on totals.cid == c.cid
    select:
        n = totals.n
        nm = c.name
";
    assert_eq!(keys("separate_blocks", separate), both);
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
    let request = request(&template(&project("scans", &count)), true);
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
    let off = request(&template(&project("state", &count)), false);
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

/// The `mysql_rows` request `execute()` prepares for the compiled MySQL project.
fn mysql_request(template: &Arc<ExecutionTemplate>, verify_keys: bool) -> Arc<ExecutionRequest> {
    let access = Arc::new(MySQLAccess {
        host: "127.0.0.1".to_owned(),
        port: 3306,
        database: "p87".to_owned(),
        user: "reader".to_owned(),
        password: "unused".to_owned(),
        ca_file: "/ca.pem".to_owned(),
        account: "reader@%".to_owned(),
        roles: "NONE".to_owned(),
        verify_identity: true,
        loopback_tls_exception: false,
        transaction_observation: "performance_schema_own_transaction".to_owned(),
    });
    let owner = prepare_mysql_attempt(
        template,
        access,
        vec!["p87".to_owned()],
        verify_keys,
        Arc::new(ExecutionLimits::default()),
        "stable",
        None,
        None,
        &supported(),
    )
    .expect("a request owner");
    owner.request.clone()
}

/// Phase87 S2: the MySQL scan of a key. Backquotes, `COLLATE utf8mb4_0900_bin` on `Text`, the
/// `CASE` that groups `-0.0` with `0.0` on `Float`, the other fields as they are; the hint ends it
/// at the time left in whole milliseconds, rounded up, at least 1 (0 would set no limit) and at
/// most 10,000.
#[test]
fn the_mysql_scan_collates_text_normalizes_floats_and_ends_at_the_time_left() {
    let field = |column: &str, type_name: &str| KeyField {
        column: column.to_owned(),
        type_name: type_name.to_owned(),
    };
    let key = RelationKey {
        namespace: "sales `eu`".to_owned(),
        name: "orders".to_owned(),
        fields: vec![
            field("tier", "Int"),
            field("na`me", "Text"),
            field("x", "Float"),
        ],
    };
    assert_eq!(
        mysql_key_scan(&key, 20.0).expect("a scan"),
        "SELECT /*+ MAX_EXECUTION_TIME(10000) SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */ SQL_BIG_RESULT 1 FROM `sales ``eu```.`orders` WHERE (`tier` IS NOT NULL) AND (`na``me` IS NOT NULL) AND (`x` IS NOT NULL) GROUP BY `tier`, `na``me` COLLATE utf8mb4_0900_bin, CASE WHEN `x` = 0 THEN 0e0 ELSE `x` END HAVING (count(*) > 1) LIMIT 1"
    );
    for (remaining, n) in [
        (10.0, 10_000),
        (9.9991, 10_000),
        (2.5, 2_500),
        (0.0012, 2),
        (0.0004, 1),
        (1e-9, 1),
    ] {
        let scan = mysql_key_scan(&key, remaining).expect("a scan");
        let head = format!(
            "SELECT /*+ MAX_EXECUTION_TIME({n}) SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */ SQL_BIG_RESULT 1 FROM "
        );
        assert!(scan.starts_with(&head), "{remaining}: {scan}");
    }
    let bad = RelationKey {
        name: "o".repeat(65),
        ..key
    };
    let error = mysql_key_scan(&bad, 20.0).expect_err("refused");
    assert_eq!(
        (error.class, error.message.as_str()),
        ("SourceAdmissionError", "SOURCE_IDENTIFIER")
    );
}

/// Phase87 S2: the MySQL premise's switch turns the check on, and a MySQL request's records give
/// the keys a PostgreSQL one's give, scanned in the same order.
#[test]
fn the_mysql_switch_scans_the_keys_of_the_same_records() {
    let count =
        format!("{JOIN}{GROUP}    select:\n        r = orders.region\n        n = count()\n");
    let dir = project_in("mysql", "mysql_scans", SHAPES, SOURCES, "p87", &count);
    let count_template = template_on("mysql", &dir);
    assert!(!verify_keys(&mysql_request(&count_template, false)));
    let request = mysql_request(&count_template, true);
    assert!(verify_keys(&request));
    let head = "SELECT /*+ MAX_EXECUTION_TIME(10000) SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */ SQL_BIG_RESULT 1 FROM `p87`.";
    let scans: Vec<String> = (keys_to_verify(&request).expect("keys").iter())
        .map(|key| mysql_key_scan(key, 20.0).expect("a scan"))
        .collect();
    assert_eq!(
        scans,
        [
            "`orders` WHERE (`id` IS NOT NULL) GROUP BY `id` HAVING (count(*) > 1) LIMIT 1",
            "`orders` WHERE (`code` IS NOT NULL) GROUP BY `code` COLLATE utf8mb4_0900_bin HAVING (count(*) > 1) LIMIT 1",
            "`customers` WHERE (`cid` IS NOT NULL) GROUP BY `cid` HAVING (count(*) > 1) LIMIT 1",
            "`customers` WHERE (`tier` IS NOT NULL) AND (`name` IS NOT NULL) GROUP BY `tier`, `name` COLLATE utf8mb4_0900_bin HAVING (count(*) > 1) LIMIT 1",
        ]
        .map(|tail| format!("{head}{tail}"))
    );
    let readings = "    from readings\n    let c = customers\n    inner join c on readings.cid == c.cid\n    group by:\n        c.name\n    select:\n        nm = c.name\n        n = count()\n";
    let dir = project_in("mysql", "mysql_float", SHAPES, SOURCES, "p87", readings);
    let request = mysql_request(&template_on("mysql", &dir), true);
    let keys = keys_to_verify(&request).expect("keys");
    let float = (keys.iter().find(|k| k.name == "readings")).expect("the Float key");
    assert_eq!(
        mysql_key_scan(float, 20.0).expect("a scan"),
        format!(
            "{head}`readings` WHERE (`v` IS NOT NULL) GROUP BY CASE WHEN `v` = 0 THEN 0e0 ELSE `v` END HAVING (count(*) > 1) LIMIT 1"
        )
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

    /// [`Cell::sql`] for MySQL: a `Float` as an approximate-value literal (`-0e0`, `5e-324`).
    fn my_sql(self) -> String {
        match self {
            F(v) => format!("{v:e}"),
            other => other.sql(),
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
    let fields = (SOURCES.iter().chain([&WIDE]).find(|s| s.2 == key.name))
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
    ($owner:expr, $expected:expr) => {{
        let mut owner = $owner.map_err(|e| format!("prepare {e:?}"))?;
        let mut batches = Vec::new();
        let result = (owner.open().map_err(|e| format!("open {e:?}"))).and_then(|()| {
            while let Some(batch) = owner.__next__().map_err(|e| format!("next {e:?}"))? {
                batches.push(batch._batch.clone().expect("an open batch"));
            }
            Ok(())
        });
        owner.close();
        assert_eq!(owner.duplicate_key(), $expected);
        result.map(|()| rows(&batches))
    }};
}

/// One attempt of `template` on `route` as `execute()` makes it, with the switch `on`.
fn attempt(
    template: &Arc<ExecutionTemplate>,
    access: &Arc<PostgresAccess>,
    namespace: &str,
    (route, isolation): (&str, &str),
    on: bool,
    seconds: f64,
    expected: Option<&RelationKey>,
) -> Result<Vec<String>, String> {
    let schemas = vec![namespace.to_owned(), "pg_catalog".to_owned()];
    let limits = Arc::new(ExecutionLimits {
        seconds,
        ..ExecutionLimits::default()
    });
    let supported = supported();
    let access = access.clone();
    if route == "postgres_adbc" {
        drive!(
            prepare_postgres_adbc_attempt(
                template, access, schemas, on, limits, isolation, None, None, &supported
            ),
            expected
        )
    } else {
        drive!(
            prepare_attempt(
                template, access, route, schemas, on, limits, isolation, None, None, &supported
            ),
            expected
        )
    }
}

/// `pass`, `unique` (`POSTGRES_SOURCE_UNIQUE` as the attempt opens) or the failed step and error.
fn verdict(result: &Result<Vec<String>, String>) -> String {
    match result {
        Ok(_) => "pass".to_owned(),
        Err(e) if e.starts_with("open ") && e.contains("_SOURCE_UNIQUE\"") => "unique".to_owned(),
        Err(e) => e.clone(),
    }
}

/// (case, added rows, PostgreSQL DDL or MySQL settings, [(query, text, expected verdict)]).
type LiveCase<'a, Setup> = (&'a str, &'a [Row], Setup, Vec<(&'a str, &'a str, &'a str)>);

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
    let cases: Vec<LiveCase<&str>> = vec![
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
            let keys = keys_to_verify(&request(&template, true)).expect("keys");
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
                        let expected = first.filter(|_| on && *want != "refused").map(|i| &keys[i]);
                        let result = attempt(
                            &template,
                            &access,
                            "p87",
                            (route, isolation),
                            on,
                            20.0,
                            expected,
                        );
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
    let template = template(&project_in(
        "postgres",
        "live_deadline",
        SHAPES,
        sources,
        "p87",
        query,
    ));
    for route in ROUTES {
        let marker = format!("p87 deadline big {route} stable on");
        run(admin, &[format!("SELECT '{marker}'")]);
        let started = std::time::Instant::now();
        let got = verdict(&attempt(
            &template,
            access,
            "p87",
            (route, "stable"),
            true,
            1.0,
            None,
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
    let template = template(&project_in(
        "postgres",
        "live_closing",
        SHAPES,
        sources,
        "shop",
        query,
    ));
    let key = RelationKey {
        namespace: "shop".into(),
        name: "customers".into(),
        fields: vec![KeyField {
            column: "cid".into(),
            type_name: "Int".into(),
        }],
    };
    for route in ROUTES {
        let mut verdicts = Vec::new();
        for (on, scans) in [(false, 0), (true, 1)] {
            let marker = format!(
                "p87 closing_example revenue {route} stable {}",
                if on { "on" } else { "off" }
            );
            run(admin, &[format!("SELECT '{marker}'")]);
            let result = attempt(
                &template,
                access,
                "shop",
                (route, "stable"),
                on,
                20.0,
                on.then_some(&key),
            );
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

// ---- Phase87 S2: the MySQL premise on a live MySQL 8.4.12 ----

/// A `Float` key field beside a `VARCHAR(1000)`: the shape whose plain GROUP BY splits `-0.0`
/// from `0.0` on MySQL's default plan (S0 P1c).
const WIDE: Source = (
    "wide",
    "Wide",
    "wide",
    &[
        ("cid", "Int", false),
        ("w", "Text1000", false),
        ("d", "Float", false),
    ],
);
const WIDE_SHAPE: &str =
    "\nshape Wide:\n    cid: Int\n    w: Text\n    d: Float\n    w_d = unique(w, d)\n";

const MY_ORDER_COLUMNS: &str = "id BIGINT NOT NULL, region VARCHAR(64) COLLATE utf8mb4_0900_bin NOT NULL, code VARCHAR(64) COLLATE utf8mb4_bin, cid BIGINT NOT NULL, amount BIGINT NOT NULL";
/// The relations of `SOURCES` and [`WIDE`] in database `p87`. `code` is `utf8mb4_bin` (PAD
/// SPACE: `'a'` equals `'a '` there) and `name` is `utf8mb4_0900_ai_ci` (`'ann'` equals `'ANN'`).
const MY_TABLES: &[(&str, &str)] = &[
    ("orders", MY_ORDER_COLUMNS),
    (
        "customers",
        "cid BIGINT NOT NULL, name VARCHAR(64) COLLATE utf8mb4_0900_ai_ci NOT NULL, tier BIGINT",
    ),
    (
        "notes",
        "cid BIGINT NOT NULL, body VARCHAR(64) COLLATE utf8mb4_0900_bin NOT NULL",
    ),
    ("orders archive", MY_ORDER_COLUMNS),
    ("readings", "cid BIGINT NOT NULL, v DOUBLE NOT NULL"),
    (
        "wide",
        "cid BIGINT NOT NULL, w VARCHAR(1000) COLLATE utf8mb4_0900_bin NOT NULL, d DOUBLE NOT NULL",
    ),
];
const MY_VIEW: &str =
    "CREATE VIEW p87.orders_v AS SELECT id, region, code, cid, amount FROM p87.orders";
/// Beside `BASE`: keys that MySQL's own collation equals and `==` does not.
const MY_BASE: &[Row] = &[
    ("customers", &[I(40), T("ann"), I(2)]),
    ("customers", &[I(50), T("ANN"), I(2)]),
    ("wide", &[I(10), T("x"), F(0.0)]),
    ("wide", &[I(20), T("y"), F(1.0)]),
];
/// The server settings under which a plain GROUP BY split `-0.0` from `0.0` (S0 P1c), set for
/// every new session and for the admin's own.
const SETTINGS: [(&str, &str); 3] = [
    ("default", "OFF, TempTable"),
    ("big_tables", "ON, TempTable"),
    ("memory", "OFF, MEMORY"),
];

fn my_shapes() -> String {
    format!("{SHAPES}{WIDE_SHAPE}")
}

fn my_sources() -> Vec<Source> {
    SOURCES.iter().copied().chain([WIDE]).collect()
}

fn my_project(case: &str, query: &str) -> PathBuf {
    project_in("mysql", case, &my_shapes(), &my_sources(), "p87", query)
}

fn my_admin(port: u16, root: &str, ca: &str) -> MyConnection {
    let mut admin = MyConnection::new();
    admin
        .connect(&MyParams {
            host: "127.0.0.1",
            port,
            database: "",
            user: "root",
            password: root,
            connection_timeout: 10,
            read_timeout: 120,
            write_timeout: 10,
            ssl_ca: ca,
            verify_identity: false,
        })
        .expect("admin");
    admin
}

/// Each statement on `admin`: the last one's rows, or its error's number.
fn my_try(admin: &mut MyConnection, statements: &[&str]) -> Result<Vec<Vec<Native>>, Option<i32>> {
    let mut rows = Vec::new();
    for sql in statements {
        let mut cursor = admin.cursor(None, None).expect("a cursor");
        let result = cursor.execute(admin, sql, &[]).and_then(|()| {
            if cursor.description().is_some() {
                cursor.fetchall(admin)
            } else {
                Ok(Vec::new())
            }
        });
        let _ = cursor.close(admin);
        rows = result.map_err(|e| e.errno)?;
    }
    Ok(rows)
}

fn my_run(admin: &mut MyConnection, statements: &[&str]) -> Vec<Vec<Native>> {
    my_try(admin, statements).unwrap_or_else(|e| panic!("{statements:?}: {e:?}"))
}

/// Database `p87` anew: the relations, the view, then `rows`.
fn my_lay(admin: &mut MyConnection, rows: &[Row]) {
    let mut statements = vec![
        "DROP DATABASE IF EXISTS p87".to_owned(),
        "CREATE DATABASE p87".to_owned(),
    ];
    for (table, columns) in MY_TABLES {
        statements.push(format!(
            "CREATE TABLE p87.`{table}` ({columns}) ENGINE=InnoDB"
        ));
    }
    statements.push(MY_VIEW.to_owned());
    for (table, row) in rows {
        let values: Vec<String> = row.iter().map(|c| c.my_sql()).collect();
        statements.push(format!(
            "INSERT INTO p87.`{table}` VALUES ({})",
            values.join(", ")
        ));
    }
    my_run(
        admin,
        &statements.iter().map(String::as_str).collect::<Vec<_>>(),
    );
}

/// Every number equal to `id` written `N` (a run of digits that no letter, digit or `_` precedes).
fn masked(text: &str, id: &str) -> String {
    let (mut out, mut digits, mut word) = (String::new(), String::new(), false);
    for c in text.chars().chain(['\0']) {
        if c.is_ascii_digit() {
            digits.push(c);
            continue;
        }
        out.push_str(if digits == id && !word { "N" } else { &digits });
        word = c.is_alphanumeric() || c == '_';
        digits.clear();
        if c != '\0' {
            out.push(c);
        }
    }
    out
}

/// The session's statements in the server's general log (`log_output=TABLE`), its id as `N`.
fn my_log(admin: &mut MyConnection, session: Option<i64>) -> Vec<String> {
    let Some(session) = session else {
        return Vec::new();
    };
    let sql = format!(
        "SELECT argument FROM mysql.general_log WHERE thread_id = {session} AND command_type IN ('Query', 'Prepare', 'Execute')"
    );
    (my_run(admin, &[sql.as_str()]).iter())
        .map(|row| match &row[0] {
            Native::Bytes(b) => masked(&String::from_utf8_lossy(b), &session.to_string()),
            Native::Str(s) => masked(s.as_str().unwrap_or_default(), &session.to_string()),
            other => format!("{other:?}"),
        })
        .collect()
}

/// One `mysql_rows` attempt of `template` as `execute()` makes it, with the switch `on`: the rows
/// or the failed step and error (as `drive!`), the data session's id, `key_scan_bound` and
/// whether the attempt observed its deadline.
fn my_attempt(
    template: &Arc<ExecutionTemplate>,
    access: &Arc<MySQLAccess>,
    isolation: &str,
    on: bool,
    seconds: f64,
    expected: Option<&RelationKey>,
) -> (Result<Vec<String>, String>, Option<i64>, bool, bool) {
    let limits = Arc::new(ExecutionLimits {
        seconds,
        ..ExecutionLimits::default()
    });
    let mut owner = prepare_mysql_attempt(
        template,
        access.clone(),
        vec!["p87".to_owned()],
        on,
        limits,
        isolation,
        None,
        None,
        &supported(),
    )
    .expect("an owner");
    let mut batches = Vec::new();
    let result = (owner.open().map_err(|e| format!("open {e:?}"))).and_then(|()| {
        while let Some(batch) = owner.__next__().map_err(|e| format!("next {e:?}"))? {
            batches.push(batch._batch.clone().expect("an open batch"));
        }
        Ok(())
    });
    let facts = (
        owner.session_id,
        owner.key_scan_bound,
        owner.deadline_expired(),
    );
    owner.close();
    assert_eq!(owner.duplicate_key(), expected);
    (result.map(|()| rows(&batches)), facts.0, facts.1, facts.2)
}

const MY_SCAN: &str = "SELECT /*+ MAX_EXECUTION_TIME(";

/// Phase87 S2 J1 and J2 on a live MySQL 8.4.12 (`mysql_rows`), under both isolation levels, with
/// the switch off and on. The server comes from engine-slot: `PIETTO_MY_PORT`, `PIETTO_MY_ROOT`
/// (root's password), `PIETTO_MY_PASSWORD` (account `pietto_q@%` with `SELECT, SHOW VIEW ON
/// *.*`) and `PIETTO_MY_CA`, as `my_owner_oracle` takes them. Each case lays its rows anew and
/// Pietto's `==` in process gives the verdict every attempt with the switch on must reach; off,
/// every attempt passes with the rows it returns on. The server's general log (`log_output=TABLE`)
/// shows each attempt's data session: off, no scan (J1); on, one scan per checked key, each
/// relation once, and otherwise the statements it sends off. The `Float` cases run under each of
/// [`SETTINGS`], and each `Float` key's scan also runs without `SQL_BIG_RESULT` on the admin
/// connection, where the `CASE` alone must give the same verdict.
#[test]
#[ignore = "needs a MySQL server (engine-slot)"]
fn live_mysql_cells() {
    let _ = PIN_CHECK.set(|_, _, _| Ok(()));
    let var = |name: &str| std::env::var(name).unwrap_or_else(|_| panic!("{name} unset"));
    let port: u16 = var("PIETTO_MY_PORT").parse().expect("port");
    let (root, password, ca) = (
        var("PIETTO_MY_ROOT"),
        var("PIETTO_MY_PASSWORD"),
        var("PIETTO_MY_CA"),
    );
    let access = Arc::new(MySQLAccess {
        host: "127.0.0.1".to_owned(),
        port: i64::from(port),
        database: "pietto".to_owned(),
        user: "pietto_q".to_owned(),
        password,
        ca_file: ca.clone(),
        account: "pietto_q@%".to_owned(),
        roles: "NONE".to_owned(),
        verify_identity: false,
        loopback_tls_exception: true,
        transaction_observation: "performance_schema_own_transaction".to_owned(),
    });
    let mut admin = my_admin(port, &root, &ca);
    my_run(
        &mut admin,
        &[
            "SET GLOBAL log_output = 'TABLE'",
            "SET GLOBAL general_log = 'ON'",
        ],
    );
    let count =
        format!("{JOIN}{GROUP}    select:\n        r = orders.region\n        n = count()\n");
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
    let by_name = |source: &str| {
        format!(
            "    from {source}\n    let c = customers\n    inner join c on {source}.cid == c.cid\n    group by:\n        c.name\n    select:\n        nm = c.name\n        n = count()\n"
        )
    };
    let (readings, wide) = (by_name("readings"), by_name("wide"));
    let view = "    from orders_v\n    let c = customers\n    inner join c on orders_v.cid == c.cid\n    group by:\n        orders_v.region\n    select:\n        r = orders_v.region\n        n = count()\n";
    let near: &[Row] = &[
        ("readings", &[I(30), F(5e-324)]),
        ("readings", &[I(40), F(1.5000000000000002)]),
        ("wide", &[I(30), T("x"), F(5e-324)]),
        ("wide", &[I(40), T("y"), F(1.0000000000000002)]),
    ];
    let code_twice: &[Row] = &[("orders", &[I(6), T("east"), T("a"), I(10), I(4)])];
    let name_twice: &[Row] = &[("customers", &[I(60), T("ann"), I(2)])];
    let negative_zero: &[Row] = &[
        ("readings", &[I(30), F(-0.0)]),
        ("wide", &[I(30), T("x"), F(-0.0)]),
    ];
    let cases: Vec<LiveCase<&[(&str, &str)]>> = vec![
        (
            "distinct",
            &[],
            &SETTINGS[..1],
            vec![
                ("count", &count, "pass"),
                ("self_join", &self_join, "pass"),
                ("readings", &readings, "pass"),
                ("wide", &wide, "pass"),
                ("view", view, "pass"),
            ],
        ),
        (
            "code_twice",
            code_twice,
            &SETTINGS[..1],
            vec![
                ("count", &count, "unique"),
                ("self_join", &self_join, "unique"),
                ("view", view, "unique"),
                ("rank", &rank, "pass"),
                ("join_only", &join_only, "pass"),
                ("aggregate_only", &aggregate_only, "pass"),
            ],
        ),
        (
            "name_twice",
            name_twice,
            &SETTINGS[..1],
            vec![("count", &count, "unique")],
        ),
        (
            "negative_zero",
            negative_zero,
            &SETTINGS[..],
            vec![("readings", &readings, "unique"), ("wide", &wide, "unique")],
        ),
        (
            "near",
            near,
            &SETTINGS[..],
            vec![("readings", &readings, "pass"), ("wide", &wide, "pass")],
        ),
    ];
    let mut cells = 0;
    for (case, added, settings, queries) in &cases {
        let data: Vec<Row> = (BASE.iter().chain(MY_BASE).chain(added.iter()))
            .copied()
            .collect();
        my_lay(&mut admin, &data);
        // The server's temporary-table settings don't affect compilation. Use
        // each case's template for both the expected keys and every live open.
        let prepared: Vec<_> = queries
            .iter()
            .map(|(name, query, want)| {
                let dir = my_project(&format!("my_{case}_{name}"), query);
                let template = template_on("mysql", &dir);
                let keys = keys_to_verify(&mysql_request(&template, true)).expect("keys");
                (*name, template, keys, *want)
            })
            .collect();
        for (setting, values) in *settings {
            let (big, engine) = values.split_once(", ").expect("two values");
            let set = format!(
                "SET GLOBAL big_tables = {big}, GLOBAL internal_tmp_mem_storage_engine = {engine}, SESSION big_tables = {big}, SESSION internal_tmp_mem_storage_engine = {engine}"
            );
            my_run(&mut admin, &[set.as_str()]);
            for (name, template, keys, want) in &prepared {
                let first = keys.iter().position(|k| duplicate(&data, k));
                let reference = if first.is_some() { "unique" } else { "pass" };
                assert_eq!(reference, *want, "{case} {name}: the in-process ==");
                for key in keys
                    .iter()
                    .filter(|k| k.fields.iter().any(|f| f.type_name == "Float"))
                {
                    let plain = mysql_key_scan(key, 20.0)
                        .expect("a scan")
                        .replace(" SQL_BIG_RESULT", "");
                    let found = !my_run(&mut admin, &[plain.as_str()]).is_empty();
                    assert_eq!(found, duplicate(&data, key), "{case} {setting} {plain}");
                }
                let scans = first.map_or(keys.len(), |i| i + 1);
                for isolation in ISOLATIONS {
                    let marker = format!("p87 {case} {setting} {name} {isolation}");
                    if *setting == "memory" {
                        // The route refuses a session whose temporary tables are MEMORY tables.
                        let (refused, _, _, _) =
                            my_attempt(template, &access, isolation, true, 20.0, None);
                        let refused = verdict(&refused);
                        println!("CELL {marker} on {refused}");
                        assert!(refused.contains("MYSQL_NATIVE_CONTEXT"), "{marker}");
                        cells += 1;
                        continue;
                    }
                    my_run(&mut admin, &["TRUNCATE TABLE mysql.general_log"]);
                    let (off, session, _, _) =
                        my_attempt(template, &access, isolation, false, 20.0, None);
                    let off_log = my_log(&mut admin, session);
                    my_run(&mut admin, &["TRUNCATE TABLE mysql.general_log"]);
                    let (on, session, bound, _) = my_attempt(
                        template,
                        &access,
                        isolation,
                        true,
                        20.0,
                        first.map(|i| &keys[i]),
                    );
                    let on_log = my_log(&mut admin, session);
                    println!("CELL {marker} off {} on {}", verdict(&off), verdict(&on));
                    cells += 2;
                    assert_eq!(verdict(&off), "pass", "{marker} off");
                    assert_eq!(verdict(&on), *want, "{marker} on");
                    assert!(!bound, "{marker}");
                    if *want == "pass" {
                        assert_eq!(on, off, "{marker}: the rows off and on");
                    }
                    assert!(
                        !off_log.iter().any(|s| s.starts_with(MY_SCAN)),
                        "{marker}: {off_log:#?}"
                    );
                    let sent: Vec<&String> =
                        on_log.iter().filter(|s| s.starts_with(MY_SCAN)).collect();
                    assert_eq!(sent.len(), scans, "{marker}: {on_log:#?}");
                    if *want == "pass" {
                        let without: Vec<&String> =
                            on_log.iter().filter(|s| !s.starts_with(MY_SCAN)).collect();
                        assert_eq!(without, off_log.iter().collect::<Vec<_>>(), "{marker}");
                    }
                }
            }
        }
    }
    my_run(
        &mut admin,
        &["SET GLOBAL big_tables = OFF, GLOBAL internal_tmp_mem_storage_engine = TempTable"],
    );
    cells += my_bounds(&mut admin, &access, port, &root, &ca);
    println!("CELLS {cells}");
}

/// A scan that a writer's row lock holds (`serializable` reads take shared locks) ends at its own
/// 10 second bound before a 30 second deadline (`key_scan_bound`: PIE-R3002), and at a 2 second
/// deadline as the deadline (PIE-R3001); either way the server runs no statement of the attempt
/// after it. A `serializable` attempt that has checked its keys holds a shared lock on every row
/// it read until it ends, so a writer waits; `stable` takes none.
fn my_bounds(
    admin: &mut MyConnection,
    access: &Arc<MySQLAccess>,
    port: u16,
    root: &str,
    ca: &str,
) -> usize {
    let data: Vec<Row> = BASE.iter().chain(MY_BASE).copied().collect();
    my_lay(admin, &data);
    let readings = "    from readings\n    let c = customers\n    inner join c on readings.cid == c.cid\n    group by:\n        c.name\n    select:\n        nm = c.name\n        n = count()\n";
    let template = template_on("mysql", &my_project("my_bounds", readings));
    let mut writer = my_admin(port, root, ca);
    my_run(
        &mut writer,
        &[
            "START TRANSACTION",
            "UPDATE p87.readings SET v = v WHERE cid = 10",
        ],
    );
    let running = "SELECT ID FROM information_schema.PROCESSLIST WHERE USER = 'pietto_q' AND COMMAND NOT IN ('Sleep', 'Daemon')";
    for (seconds, bound) in [(30.0, true), (2.0, false)] {
        let started = std::time::Instant::now();
        let (result, _, key_scan_bound, deadline) =
            my_attempt(&template, access, "serializable", true, seconds, None);
        let elapsed = started.elapsed().as_secs_f64();
        let got = verdict(&result);
        println!(
            "CELL bound {seconds}s {got} bound={key_scan_bound} deadline={deadline} after {elapsed:.3}s"
        );
        assert!(got.starts_with("open "), "{got}");
        assert_eq!((key_scan_bound, deadline), (bound, !bound), "{got}");
        std::thread::sleep(std::time::Duration::from_millis(500));
        let left = my_run(admin, &[running]);
        assert!(left.is_empty(), "{seconds}: {left:?}");
    }
    my_run(&mut writer, &["ROLLBACK"]);
    for (isolation, waits) in [("serializable", true), ("stable", false)] {
        let mut owner = prepare_mysql_attempt(
            &template,
            access.clone(),
            vec!["p87".to_owned()],
            true,
            Arc::new(ExecutionLimits::default()),
            isolation,
            None,
            None,
            &supported(),
        )
        .expect("an owner");
        owner.open().expect("opened");
        assert!(owner.duplicate_key().is_none());
        let update = my_try(
            &mut writer,
            &[
                "SET SESSION innodb_lock_wait_timeout = 1",
                "UPDATE p87.readings SET v = v WHERE cid = 10",
            ],
        );
        owner.close();
        println!("CELL locks {isolation} {update:?}");
        assert_eq!(update.err(), waits.then_some(Some(1205)), "{isolation}");
    }
    4
}
