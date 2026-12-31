//! The premises of a statement on `postgres_rows`, `postgres_adbc` and `mysql_rows`: which facts of
//! its sources it relies on, the statements that test them and the premise's place in
//! `request_state`, over projects compiled as `execute()` compiles them (`emit_live`,
//! `live_template`, `prepare_attempt`; no I/O); with a server, `live_postgres_cells` and
//! `live_mysql_cells` verify them in each mode.
#![recursion_limit = "1024"]
#![allow(clippy::arc_with_non_send_sync)] // the plan and emission types are not Send/Sync

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use arrow_array::{Array, Int64Array, RecordBatch, StringArray};
use pietto_drivers::Value as Native;
use pietto_drivers::mysql::conn::{ConnectParams as MyParams, Connection as MyConnection};
use pietto_drivers::postgres::conn::{ConnectParams, Connection, Cursor, SslMode};
use pietto_emit::_project::project_premise_proof::{KeyField, RelationFacts, RelationPremises};
use pietto_emit::_project::project_sql_emission_contract::BoundSource;
use pietto_emit::py::EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome;
use pietto_exec::_project::project_execution::{
    ExecutionLimits, ExecutionRequest, MySQLAccess, PIN_CHECK, PostgresAccess,
    PostgresDeploymentPremise, Verify, request_state,
};
use pietto_exec::_project::project_execution_postgres_adbc_native::DRIVER_LIBRARY;
use pietto_exec::_project::project_execution_template::ExecutionTemplate;
use pietto_exec::_project::project_postgres_source_assurance::{
    NOT_NULL_SQL, SQL, UNIQUE_INDEXES_SQL,
};
use pietto_exec::_project::project_premise_verification::{
    FailedPremise, Ledger, PremiseOwner, PremiseSubject, UNIQUE_SQL, key_count, key_scan,
    null_counts, read_columns, relied_premises, verify_premises, verify_relations,
};
use pietto_exec::_project::project_public_execution::{
    accept_bundle, bundle_of, bundle_template, bundled_template, emit_live, is_changed,
    live_template, load_template, prepare_attempt, prepare_mysql_attempt,
    prepare_postgres_adbc_attempt,
};
use pietto_exec::_project::project_refinement::check_live_r2_refinement;
use pietto_plan::_project::project_sql_plan::Raised;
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
        .join("premise_verification")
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
        "v2",
        None,
    )
    .expect("emitted");
    (live_template(&outcome, &supported()).expect("a template"))
        .unwrap_or_else(|| panic!("{}: not VERIFIED", dir.display()))
}

/// The `postgres_rows` request `execute()` prepares for the compiled project.
fn request(template: &Arc<ExecutionTemplate>, verify: Verify) -> Arc<ExecutionRequest> {
    request_in(
        template,
        verify,
        vec!["p87".to_owned(), "pg_catalog".to_owned()],
    )
    .expect("a request owner")
}

fn request_in(
    template: &Arc<ExecutionTemplate>,
    verify: Verify,
    schemas: Vec<String>,
) -> Result<Arc<ExecutionRequest>, impl std::fmt::Debug> {
    let access = Arc::new(PostgresAccess {
        host: "127.0.0.1".to_owned(),
        port: 5432,
        database: "p87".to_owned(),
        user: "reader".to_owned(),
        password: "unused".to_owned(),
        sslmode: "disable".to_owned(),
        ca_file: None,
    });
    let owner = prepare_attempt(
        template,
        access,
        "postgres_rows",
        schemas,
        verify,
        Arc::new(ExecutionLimits::default()),
        "stable",
        None,
        None,
        &supported(),
    );
    owner.map(|owner| owner.request.clone())
}

/// Each relation's premises as `relation: column, ... | (key column, ...) ...`, in the order the
/// attempt verifies them.
fn premises(request: &ExecutionRequest) -> Vec<String> {
    (relied_premises(&request.artifact).expect("premises").iter())
        .map(|relation| {
            let keys: Vec<String> = (relation.keys.iter())
                .map(|key| {
                    let columns: Vec<&str> = key.iter().map(|f| f.column.as_str()).collect();
                    format!(" ({})", columns.join(", "))
                })
                .collect();
            let columns = relation.non_null.join(", ");
            format!("{}: {columns} |{}", relation.name, keys.concat())
        })
        .collect()
}

fn project_premises(dir: &Path) -> Vec<String> {
    premises(&request(&template(dir), Verify::Catalog))
}

const JOIN: &str =
    "    from orders\n    let c = customers\n    inner join c on orders.cid == c.cid\n";
const GROUP: &str = "    group by:\n        orders.region\n";
const SUM: &str = "    select:\n        r = orders.region\n        t = sum(orders.amount)\n";

#[test]
fn a_statement_relies_on_the_columns_it_reads_and_the_keys_that_its_proofs_use() {
    let relied = |case: &str, query: &str| project_premises(&project(case, query));
    // The sum counts each order once because `cid` finds at most one customer. No proof uses
    // `unique(id)`, and `code` may be None.
    assert_eq!(
        relied("join_sum", &format!("{JOIN}{GROUP}{SUM}")),
        ["orders: region, cid, amount |", "customers: cid | (cid)"]
    );
    // One relation has one entry, whichever of its declarations the statement reads.
    let twice = "    from orders\n    let o2 = orders\n    inner join o2 on orders.cid == o2.id\n";
    let twice = format!("{twice}{GROUP}{SUM}");
    let one = ["orders: id, region, cid, amount | (id)"];
    assert_eq!(relied("self_join", &twice), one);
    let shared = project_in(
        "postgres",
        "shared_relation",
        SHAPES,
        &[SOURCES[0], ("other", "Order", "orders", ORDER)],
        "p87",
        &twice.replace("let o2 = orders", "let o2 = other"),
    );
    assert_eq!(
        project_premises(&shared),
        ["orders: region, cid, amount, id | (id)"]
    );
    // Without an aggregate no proof needs the key.
    assert_eq!(
        relied(
            "join_only",
            &format!("{JOIN}    select:\n        i = orders.id\n        k = orders.code\n")
        ),
        ["orders: id, cid |", "customers: cid |"]
    );
    // Two lists are compared by their rows in order, which `unique(id)` makes one order.
    let lists = "    from lists\n    select distinct:\n        amounts\nquery lists:\n    let recent:\n        \
                 capture customers\n        from orders\n        where orders.cid == customers.cid\n        \
                 select:\n            amount\n        order by id\n    from customers\n    select:\n        \
                 cid\n        amounts = collect recent\n";
    assert_eq!(
        relied("list_key", lists),
        ["orders: id, cid, amount | (id)", "customers: cid |"]
    );
}

/// The columns of `source` that `sql` names, by each alias of its relation.
fn named(sql: &str, quote: char, source: &BoundSource) -> BTreeSet<String> {
    let quoted = |name: &str| {
        let doubled = name.replace(quote, &format!("{quote}{quote}"));
        format!("{quote}{doubled}{quote}")
    };
    let relation = format!("{}.{}", quoted(&source.namespace), quoted(&source.name));
    let aliases: BTreeSet<&str> = (sql.split(&relation).skip(1))
        .filter_map(|rest| rest.trim_start().strip_prefix("AS "))
        .filter_map(|rest| rest.split(quote).nth(1))
        .collect();
    (source.fields.iter())
        .filter(|field| {
            (aliases.iter()).any(|alias| {
                let column = format!("{}.{}", quoted(alias), quoted(&field.column));
                // A quote after it is a part of a longer name.
                (sql.split(&column).skip(1)).any(|rest| !rest.starts_with(quote))
            })
        })
        .map(|field| field.column.clone())
        .collect()
}

/// The columns that an attempt of `template` compares with the catalog and those that its SQL
/// names, for each source; None where no server route runs it.
fn compared_and_named(
    family: &str,
    template: &Arc<ExecutionTemplate>,
) -> Option<Vec<(String, [BTreeSet<String>; 2])>> {
    let fields = template.artifact.fields();
    let sources = fields.sources();
    let sql = String::from_utf8(fields.rendered().sql.clone()).expect("UTF-8");
    let mut schemas: Vec<String> = sources.iter().map(|s| s.namespace.clone()).collect();
    schemas.dedup();
    let (quote, prepared) = if family == "mysql" {
        (
            '`',
            mysql_request_in(template, Verify::Catalog, schemas).ok(),
        )
    } else {
        schemas.push("pg_catalog".to_owned());
        ('"', request_in(template, Verify::Catalog, schemas).ok())
    };
    let request = prepared?;
    let read = read_columns(&request).expect("the columns read");
    let named = |source: &BoundSource| named(&sql, quote, source);
    // A premise is of a compared column, so no statement that tests one meets a missing column.
    for relation in relied_premises(&request.artifact).expect("premises") {
        let keys = relation.keys.iter().flatten().map(|field| &field.column);
        for column in relation.non_null.iter().chain(keys) {
            let mut compared = sources.iter().zip(&read);
            assert!(
                compared
                    .any(|(source, read)| source.name == relation.name && read.contains(column)),
                "{}.{column}: {sql}",
                relation.name
            );
        }
    }
    // Two sources of one relation read its columns between them.
    let read = |of: &BoundSource| {
        (sources.iter().zip(&read))
            .filter(|(source, _)| source.namespace == of.namespace && source.name == of.name)
            .flat_map(|(_, read)| read.iter().cloned())
            .collect()
    };
    let sources = sources.iter();
    Some(
        sources
            .map(|source| (source.name.clone(), [read(source), named(source)]))
            .collect(),
    )
}

/// Over the corpus, an attempt compares with the catalog the columns that its SQL names: a stale
/// one never reaches the server, and one that no query names never stops a query.
#[test]
fn an_attempt_compares_the_columns_that_its_sql_names() {
    let corpus = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/corpus/project");
    let entries = |dir: &Path| {
        let mut entries: Vec<PathBuf> = (std::fs::read_dir(dir).expect("a directory"))
            .map(|entry| entry.expect("an entry").path())
            .collect();
        entries.sort();
        entries
    };
    let _ = PIN_CHECK.set(|_, _, _| Ok(()));
    let s = |v: &str| PyStr::from(v);
    let (mut compared, mut wrong) = (0, Vec::new());
    for dir in (entries(&corpus).iter().flat_map(|group| entries(group))).flat_map(|c| entries(&c))
    {
        let family = dir
            .file_name()
            .and_then(|n| n.to_str())
            .expect("a family")
            .to_owned();
        let shown = dir.display().to_string();
        let Ok((outcome, ..)) = emit_live(
            &s(&shown),
            &s("main.pietto"),
            "query",
            &s("result"),
            &family,
            &s("contract.json"),
            &[],
            "preserve",
            "v2",
            None,
        ) else {
            continue;
        };
        let Some(template) = live_template(&outcome, &supported()).expect("a template") else {
            continue;
        };
        if template.artifact.fields().sources().is_empty() || !template.parameters.is_empty() {
            continue;
        }
        // No server route runs every project.
        for (source, [read, named]) in compared_and_named(&family, &template).unwrap_or_default() {
            if read != named {
                wrong.push(format!("{shown} {source}: {read:?} against {named:?}"));
            }
            compared += 1;
        }
    }
    assert!(compared > 400, "{compared}");
    assert!(
        wrong.is_empty(),
        "{compared} compared, {} wrong: {:#?}",
        wrong.len(),
        &wrong[..wrong.len().min(25)]
    );
}

/// A column that only a captured let reads is compared too, however the query reads the let.
#[test]
fn an_attempt_compares_the_columns_that_a_let_captures() {
    let page = "        order by id\n        limit 1\n";
    for (case, let_select, select, families) in [
        (
            "exists",
            "id\n",
            "        known = exists same\n",
            &["postgres", "mysql"][..],
        ),
        (
            "scalar",
            &format!("amount\n{page}"),
            "        first = scalar same.amount\n",
            &["postgres", "mysql"],
        ),
        (
            "collect",
            "amount\n        order by id\n",
            "        amounts = collect same\n",
            &["postgres"],
        ),
    ] {
        for family in families {
            let query = format!(
                "    let same:\n        capture customers\n        from orders\n        where orders.region == customers.name\n        select {let_select}    from customers\n    select:\n        cid\n{select}"
            );
            let dir = format!("captured_{case}_{family}");
            let dir = project_in(family, &dir, SHAPES, SOURCES, "p87", &query);
            let template = template_on(family, &dir);
            let sources = compared_and_named(family, &template).expect("a server route");
            let (_, [read, named]) = (sources.iter())
                .find(|(source, ..)| source == "customers")
                .expect("the captured source");
            assert_eq!(read, named, "{case} {family}");
            assert_eq!(
                read.iter().collect::<Vec<_>>(),
                ["cid", "name"],
                "{case} {family}"
            );
        }
    }
}

/// A key under `Text`, `Float` and a name with each family's quote in it.
fn quoted(namespace: &str, name: &str) -> (RelationPremises, Vec<KeyField>) {
    let field = |column: &str, type_name: &str| KeyField {
        column: column.to_owned(),
        type_name: type_name.to_owned(),
    };
    let key = vec![
        field("tier", "Int"),
        field(name, "Text"),
        field("x", "Float"),
    ];
    let relation = RelationPremises {
        namespace: namespace.to_owned(),
        name: "orders".to_owned(),
        non_null: vec!["tier".to_owned(), name.to_owned()],
        keys: vec![key.clone()],
        collations: Vec::new(),
    };
    (relation, key)
}

const PINS: &str = "SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */";

#[test]
fn the_postgres_statements_quote_names_compare_bytes_and_leave_null_keys_out() {
    let (mut relation, key) = quoted("sales \"eu\"", "na\"me");
    assert_eq!(
        null_counts("postgres", &relation, 20.0).expect("a statement"),
        r#"SELECT count(*) FILTER (WHERE "tier" IS NULL), count(*) FILTER (WHERE "na""me" IS NULL) FROM "sales ""eu"""."orders""#
    );
    let groups = r#"FROM "sales ""eu"""."orders" WHERE ("tier" IS NOT NULL) AND ("na""me" IS NOT NULL) AND ("x" IS NOT NULL) GROUP BY "tier", "na""me" COLLATE "C", "x" HAVING (count(*) > 1)"#;
    assert_eq!(
        key_scan("postgres", &relation, &key, 20.0).expect("a statement"),
        format!("SELECT 1 {groups} LIMIT 1")
    );
    assert_eq!(
        key_count("postgres", &relation, &key, 20.0).expect("a statement"),
        format!("SELECT count(*) FROM (SELECT 1 {groups}) AS \"d\"")
    );
    relation.name = "o\0".to_owned();
    for error in [
        null_counts("postgres", &relation, 20.0),
        key_scan("postgres", &relation, &key, 20.0),
        key_count("postgres", &relation, &key, 20.0),
    ] {
        let error = error.expect_err("refused");
        assert_eq!(
            (error.class, error.message.as_str()),
            ("SourceAdmissionError", "SOURCE_IDENTIFIER")
        );
    }
}

/// The hint ends each MySQL statement at the time left in whole milliseconds, rounded up, at least
/// 1 (0 would set no limit) and at most 10,000. Where a key column has the name of an output, MySQL
/// warns, which ends the attempt: no column has the empty name that the scans give theirs.
#[test]
fn the_mysql_statements_compare_bytes_join_the_zeros_and_end_at_the_time_left() {
    let (mut relation, key) = quoted("sales `eu`", "na`me");
    let head = |n: u32| format!("SELECT /*+ MAX_EXECUTION_TIME({n}) {PINS}");
    assert_eq!(
        null_counts("mysql", &relation, 20.0).expect("a statement"),
        head(10_000)
            + " COUNT(CASE WHEN `tier` IS NULL THEN 1 END), COUNT(CASE WHEN `na``me` IS NULL THEN 1 END) FROM `sales ``eu```.`orders`"
    );
    let groups = "FROM `sales ``eu```.`orders` WHERE (`tier` IS NOT NULL) AND (`na``me` IS NOT NULL) AND (`x` IS NOT NULL) GROUP BY `tier`, `na``me` COLLATE utf8mb4_0900_bin, CASE WHEN `x` = 0 THEN 0e0 ELSE `x` END HAVING (count(*) > 1)";
    assert_eq!(
        key_scan("mysql", &relation, &key, 20.0).expect("a statement"),
        head(10_000) + " SQL_BIG_RESULT 1 AS `` " + groups + " LIMIT 1"
    );
    assert_eq!(
        key_count("mysql", &relation, &key, 20.0).expect("a statement"),
        head(10_000) + " COUNT(*) FROM (SELECT SQL_BIG_RESULT 1 AS `` " + groups + ") AS `d`"
    );
    for (remaining, n) in [
        (10.0, 10_000),
        (9.9991, 10_000),
        (2.5, 2_500),
        (0.0012, 2),
        (0.0004, 1),
        (1e-9, 1),
    ] {
        for sql in [
            null_counts("mysql", &relation, remaining),
            key_scan("mysql", &relation, &key, remaining),
            key_count("mysql", &relation, &key, remaining),
        ] {
            let sql = sql.expect("a statement");
            assert!(sql.starts_with(&head(n)), "{remaining}: {sql}");
        }
    }
    relation.name = "o".repeat(65);
    let error = key_scan("mysql", &relation, &key, 20.0).expect_err("refused");
    assert_eq!(
        (error.class, error.message.as_str()),
        ("SourceAdmissionError", "SOURCE_IDENTIFIER")
    );
}

/// The catalog reads list no constraint or index that a row of the table may escape: not one that
/// is `NOT VALID`, invalid, partial, over an expression or not unique, nor an `INCLUDE` column. The
/// live cells show on a server what each condition leaves out.
#[test]
fn the_catalog_reads_ask_for_valid_whole_constraints_and_indexes() {
    let reads: [(&str, &[&str]); 3] = [
        (NOT_NULL_SQL, &["a.attnotnull"]),
        (
            UNIQUE_INDEXES_SQL,
            &[
                "i.indisunique",
                "i.indisvalid",
                "i.indpred IS NULL",
                "i.indexprs IS NULL",
                "k.ord<=i.indnkeyatts",
            ],
        ),
        (UNIQUE_SQL, &["NON_UNIQUE=0"]),
    ];
    for (sql, conditions) in reads {
        for condition in conditions {
            assert!(
                sql.contains(&format!(" AND {condition} ")),
                "{condition}: {sql}"
            );
        }
    }
}

/// The constraints are read of the one table, by the index on `conrelid`: a subquery that names the
/// outer row cannot become a join beside the OR, and PostgreSQL 18 then reads all of `pg_constraint`
/// for each partition.
#[test]
fn the_not_null_read_asks_for_the_constraints_of_its_own_table() {
    let own = "a.attnum IN (SELECT n.conkey[1] FROM pg_catalog.pg_constraint n WHERE n.conrelid=$1::oid AND n.contype='n' AND n.convalidated)";
    assert!(NOT_NULL_SQL.contains(own), "{NOT_NULL_SQL}");
}

/// One text of each catalog read serves PostgreSQL 15 to 18: a column that 15 has not is read by its
/// quoted name out of `to_jsonb`, or by a bare name that is the NULL of `absent` where the server has
/// none. So is `datlocprovider`, which 14 has not: there `d.datlocprovider` calls a function.
#[test]
fn the_catalog_reads_name_no_column_that_a_server_may_lack() {
    let locales = [
        "datlocprovider",
        "datlocale",
        "daticurules",
        "colllocale",
        "collicurules",
    ];
    for (kind, sql) in SQL {
        for column in locales {
            assert!(!sql.contains(&format!(".{column}")), "{kind}: {sql}");
            let absent = sql.contains(&format!("NULL::pg_catalog.text AS {column}"));
            assert_eq!(absent, *kind == "collations", "{kind}: {sql}");
        }
        for column in ["inherit_option", "set_option"] {
            let quoted = sql.replace(&format!("->>'{column}'"), "");
            assert!(!quoted.contains(column), "{kind}: {sql}");
        }
    }
}

/// A database whose catalog names one collation of `region`, with constraints for the rest.
struct Catalog {
    region: &'static str,
    scans: usize,
    failed: Option<FailedPremise>,
}

impl PremiseOwner for Catalog {
    type Error = Raised;
    const FAMILY: &'static str = "postgres";

    fn facts(&mut self, premises: &RelationPremises) -> Result<RelationFacts, Raised> {
        Ok(RelationFacts {
            not_null: premises.non_null.iter().cloned().collect(),
            collations: [("region".to_owned(), self.region.to_owned())].into(),
            ..RelationFacts::default()
        })
    }

    fn scan(
        &mut self,
        _: &dyn Fn(f64) -> Result<String, Raised>,
    ) -> Result<Vec<Vec<Native>>, Raised> {
        self.scans += 1;
        Ok(Vec::new())
    }

    fn fail(&mut self, premise: FailedPremise) {
        self.failed = Some(premise);
    }
}

/// A database that proves nothing by its catalog: each statement and the cells of its rows.
struct Measured {
    answers: Vec<(String, Vec<Vec<Native>>)>,
    scans: Vec<String>,
    again: usize,
}

impl PremiseOwner for Measured {
    type Error = Raised;
    const FAMILY: &'static str = "postgres";

    fn facts(&mut self, _: &RelationPremises) -> Result<RelationFacts, Raised> {
        Ok(RelationFacts::default())
    }

    fn scan(
        &mut self,
        write: &dyn Fn(f64) -> Result<String, Raised>,
    ) -> Result<Vec<Vec<Native>>, Raised> {
        let sql = write(1.0)?;
        self.scans.push(sql.clone());
        let found = self.answers.iter().find(|(asked, _)| *asked == sql);
        let rows = found.map(|(_, rows)| rows.clone());
        rows.ok_or_else(|| Raised::new("TimeoutError", "ended by the server"))
    }

    fn fail(&mut self, _: FailedPremise) {}

    fn again(&mut self, _: &Raised) {
        self.again += 1;
    }
}

/// The rules of one attempt measure a fact once, whether it holds, is broken or its scan failed: a
/// later rule that relies on a fact known not to hold fails without a statement.
#[test]
fn a_fact_is_measured_once_in_an_attempt() {
    let (relation, _) = quoted("public", "region");
    let field = |column: &str| KeyField {
        column: column.to_owned(),
        type_name: "Int".to_owned(),
    };
    let relies = |non_null: &[&str], keys: &[&str]| RelationPremises {
        non_null: non_null.iter().map(|&column| column.to_owned()).collect(),
        keys: keys.iter().map(|key| vec![field(key)]).collect(),
        ..relation.clone()
    };
    let nulls =
        |columns: &[&str]| null_counts("postgres", &relies(columns, &[]), 1.0).expect("SQL");
    let scan = |key: &str| key_scan("postgres", &relation, &[field(key)], 1.0).expect("SQL");
    let count = |key: &str| key_count("postgres", &relation, &[field(key)], 1.0).expect("SQL");
    let number = |n: i64| vec![Native::Int(n.into())];
    let mut database = Measured {
        answers: vec![
            (nulls(&["a", "b"]), vec![[number(0), number(2)].concat()]),
            (nulls(&["c"]), vec![number(0)]),
            (scan("twice"), vec![number(1)]),
            (count("twice"), vec![number(3)]),
            (scan("once"), Vec::new()),
        ],
        scans: Vec::new(),
        again: 0,
    };
    let mut ledger = Ledger::default();
    let mut rule = |non_null: &[&str], keys: &[&str]| {
        let relied = [relies(non_null, keys)];
        database.scans.clear();
        let ended = verify_relations(&mut database, &relied, Verify::Data, &mut ledger);
        let failed = ended.err().map(|error| error.message);
        (failed, database.scans.clone(), database.again)
    };
    let failed = |label: &str| Some(format!("POSTGRES_SOURCE_{label}"));
    let late = Some("ended by the server".to_owned());
    for (non_null, keys, expected) in [
        // A key beside a NULL is not measured until a rule needs it alone.
        (
            &["a", "b"][..],
            &["once"][..],
            (failed("NULL_FOUND"), vec![nulls(&["a", "b"])], 0),
        ),
        (&["a", "b"], &["once"], (failed("NULL_FOUND"), vec![], 0)),
        (&["a"], &["once"], (None, vec![scan("once")], 0)),
        (&["a"], &["once"], (None, vec![], 0)),
        (
            &["a", "c"],
            &["twice"],
            (
                failed("UNIQUE"),
                vec![nulls(&["c"]), scan("twice"), count("twice")],
                0,
            ),
        ),
        (&["c"], &["once", "twice"], (failed("UNIQUE"), vec![], 0)),
        (&["d"], &[], (late.clone(), vec![nulls(&["d"])], 0)),
        (&["d"], &["once"], (late, vec![], 1)),
    ] {
        assert_eq!(rule(non_null, keys), expected, "{non_null:?} {keys:?}");
    }
}

/// The catalog alone proves a collation, in each mode that checks, before a row is read; no other
/// name than the declared one does, and a field that the statement only shows has no such premise.
#[test]
fn a_text_that_a_statement_compares_has_the_collation_that_the_contract_declares() {
    let sum = format!("    from orders\n{GROUP}{SUM}");
    let grouped = template(&project("collation_grouped", &sum));
    let shown = "    from orders\n    select:\n        r = orders.region\n";
    let shown = template(&project("collation_shown", shown));
    let run = |template: &Arc<ExecutionTemplate>, verify: Verify, region: &'static str| {
        let mut catalog = Catalog {
            region,
            scans: 0,
            failed: None,
        };
        let request = request(template, verify);
        let label = verify_premises(&mut catalog, &request, verify).err();
        assert_eq!(catalog.scans, 0);
        (label.map(|error| error.message), catalog.failed)
    };
    for verify in [Verify::Catalog, Verify::Data] {
        assert_eq!(run(&grouped, verify, "C"), (None, None));
        let (label, failed) = run(&grouped, verify, "en_US.utf8");
        assert_eq!(label.as_deref(), Some("POSTGRES_SOURCE_COLLATION_MISMATCH"));
        let failed = failed.expect("a premise");
        assert_eq!(
            (failed.name.as_str(), &failed.subject, failed.count),
            ("orders", &PremiseSubject::Field("region".to_owned()), None)
        );
        assert_eq!(run(&shown, verify, "en_US.utf8"), (None, None));
    }
    assert_eq!(run(&grouped, Verify::Trust, "en_US.utf8"), (None, None));
}

/// A server is asked for the rules of each zone that the statement names, before its relations are
/// looked at and once for each, by the name that the statement gives PostgreSQL.
#[test]
fn a_server_without_the_rules_of_a_time_zone_is_refused_before_the_statement() {
    /// A server that knows no `missing` zone.
    struct Zones {
        missing: &'static str,
        asked: Vec<String>,
        failed: Option<FailedPremise>,
    }
    impl PremiseOwner for Zones {
        type Error = Raised;
        const FAMILY: &'static str = "postgres";
        fn facts(&mut self, _: &RelationPremises) -> Result<RelationFacts, Raised> {
            Err(Raised::new("AssertionError", "a relation"))
        }
        fn scan(
            &mut self,
            write: &dyn Fn(f64) -> Result<String, Raised>,
        ) -> Result<Vec<Vec<Native>>, Raised> {
            let sql = write(1.0)?;
            self.asked.push(sql.clone());
            if sql.contains(self.missing) {
                return Err(Raised::new("InvalidParameterValue", "time zone"));
            }
            Ok(vec![vec![Native::Bool(true)]])
        }
        fn fail(&mut self, premise: FailedPremise) {
            self.failed = Some(premise);
        }
        fn lacks_zone(&self, error: &Raised) -> bool {
            error.class == "InvalidParameterValue"
        }
    }
    let query = "    from orders
    let noon = instant(\"2024-07-01 12:00:00\", \"Asia/Tokyo\")
    select a = local(noon, \"CET\"), b = local(noon, \"Asia/Tokyo\"), c = local(noon, \"UTC\")
";
    let zoned = template(&project("time_zones", query));
    let run = |missing: &'static str, verify: Verify| {
        let (asked, failed) = (Vec::new(), None);
        let mut server = Zones {
            missing,
            asked,
            failed,
        };
        let ended = verify_premises(&mut server, &request(&zoned, verify), verify);
        let failed = server.failed.map(|premise| premise.subject);
        (ended.err().map(|e| e.message), failed, server.asked)
    };
    let asked = |zone: &str| {
        let time = "TIMESTAMP '2000-01-01 00:00:00' AT TIME ZONE 'UTC'";
        format!("SELECT ({time} AT TIME ZONE '{zone}') IS NOT NULL")
    };
    let both = vec![asked("Asia/Tokyo"), asked("Europe/Brussels")];
    for verify in [Verify::Catalog, Verify::Data] {
        assert_eq!(run("Mars", verify), (None, None, both.clone()));
        let (label, failed, statements) = run("Brussels", verify);
        assert_eq!(label.as_deref(), Some("EXECUTION_TIME_ZONE"));
        // As the query names it, not as the SQL does.
        assert_eq!(failed, Some(PremiseSubject::Field("CET".to_owned())));
        assert_eq!(statements, both);
        let (label, _, statements) = run("Tokyo", verify);
        assert_eq!((label.is_some(), statements.len()), (true, 1));
    }
    assert_eq!(run("Tokyo", Verify::Trust), (None, None, vec![]));

    // Trust skips the probes, so the statement error classifier needs the authored names.
    let trust = request(&zoned, Verify::Trust);
    let evidence = trust.artifact.fields().evidence();
    assert!(evidence.contains(&("time_zone", "Asia/Tokyo")));
    assert!(evidence.contains(&("time_zone", "CET")));
    assert!(!evidence.contains(&("time_zone", "UTC")));
}

/// `verify` lives in the premise the request holds, so `request_state` (the owner's
/// `EXECUTION_REQUEST_CHANGED` check) tells the modes of one request apart.
#[test]
fn the_mode_is_part_of_the_request_state() {
    let trust = request(
        &template(&project("state", &format!("{JOIN}{GROUP}{SUM}"))),
        Verify::Trust,
    );
    let premise = trust.postgres_deployment.as_ref().expect("a premise");
    assert_eq!(premise.verify, Verify::Trust);
    for verify in [Verify::Catalog, Verify::Data] {
        let other = ExecutionRequest {
            artifact: trust.artifact.clone(),
            contract: trust.contract.clone(),
            access: trust.access.clone(),
            limits: trust.limits.clone(),
            isolation: trust.isolation.clone(),
            source_requirement: trust.source_requirement.clone(),
            binding: trust.binding.clone(),
            projection: trust.projection.clone(),
            output: trust.output.clone(),
            mysql_deployment: trust.mysql_deployment.clone(),
            route: trust.route.clone(),
            postgres_adbc_deployment: trust.postgres_adbc_deployment.clone(),
            postgres_deployment: Some(Arc::new(PostgresDeploymentPremise {
                access: premise.access.clone(),
                sources: premise.sources.clone(),
                schemas: premise.schemas.clone(),
                route: premise.route.clone(),
                profile: premise.profile.clone(),
                basis: premise.basis.clone(),
                verify,
            })),
            proven: Default::default(),
        };
        assert!(request_state(&other) != request_state(&trust));
        assert_eq!(premises(&other), premises(&trust));
    }
}

/// The `mysql_rows` request `execute()` prepares for the compiled MySQL project.
fn mysql_request(template: &Arc<ExecutionTemplate>, verify: Verify) -> Arc<ExecutionRequest> {
    mysql_request_in(template, verify, vec!["p87".to_owned()]).expect("a request owner")
}

/// The same request over `schemas`, the first of which the connection selects.
fn mysql_request_in(
    template: &Arc<ExecutionTemplate>,
    verify: Verify,
    schemas: Vec<String>,
) -> Result<Arc<ExecutionRequest>, impl std::fmt::Debug> {
    let access = Arc::new(MySQLAccess {
        host: "127.0.0.1".to_owned(),
        port: 3306,
        database: schemas[0].clone(),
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
        schemas,
        verify,
        Arc::new(ExecutionLimits::default()),
        "stable",
        None,
        None,
        &supported(),
    );
    owner.map(|owner| owner.request.clone())
}

/// A MySQL request's records give the premises that a PostgreSQL one's give, in the same order.
#[test]
fn a_mysql_statement_relies_on_what_the_same_postgres_one_does() {
    let query = format!("{JOIN}{GROUP}{SUM}");
    let dir = project_in("mysql", "mysql_premises", SHAPES, SOURCES, "p87", &query);
    let relied = premises(&mysql_request(&template_on("mysql", &dir), Verify::Catalog));
    assert!(!relied.is_empty());
    assert_eq!(relied, project_premises(&project("as_mysql", &query)));
}

const MODELS: &str = "
model orders:
    customer = customers on orders.cid == customer.cid
    order_count = count()
    total = sum(amount)

model customers:
    placed = orders on placed.cid == customers.cid
    customer_count = count()
    best_tier = max(tier)
";

/// A path reaches one row, and a measure reads each row of its relation once, by a declared key,
/// also where no aggregate of the query's own would ask for it.
#[test]
fn a_statement_relies_on_the_keys_of_its_paths_and_measures() {
    let customers = "customers: cid, name | (cid)";
    let cases: [(&str, &str, &[&str]); 6] = [
        // The path alone: a second customer with the key would repeat the order.
        (
            "path",
            "    select:\n        id\n        customer.name\n",
            &["orders: id, cid |", customers],
        ),
        // `max` needs no proof, and its group key is read through the path.
        (
            "path_key",
            "    group by customer.name\n    select:\n        customer.name\n        m = max(amount)\n",
            &["orders: cid, amount |", customers],
        ),
        // No fan-out rule asks a plain `count()`; a measure's counts each order once.
        (
            "count",
            "    group by customer.name\n    select:\n        customer.name\n        order_count\n",
            &["orders: cid |", customers],
        ),
        // The plan finds each customer of a group again by its key.
        (
            "several",
            "    group by region\n    select:\n        region\n        order_count\n        customer.customer_count\n",
            &["orders: region, cid |", "customers: cid | (cid)"],
        ),
        (
            "subtotals",
            "    group by rollup(region)\n    select:\n        region\n        order_count\n        customer.customer_count\n",
            &["orders: region, cid |", "customers: cid | (cid)"],
        ),
        // The query's own rows and aggregate need no key.
        (
            "own",
            "    group by region\n    select:\n        region\n        total\n",
            &["orders: region, amount |"],
        ),
    ];
    for (case, body, want) in cases {
        let query = format!("    from orders\n{body}{MODELS}");
        let dir = project_in(
            "mysql",
            &format!("my_model_{case}"),
            SHAPES,
            SOURCES,
            "p87",
            &query,
        );
        assert_eq!(
            project_premises(&project(&format!("model_{case}"), &query)),
            want,
            "{case}"
        );
        let mysql = mysql_request(&template_on("mysql", &dir), Verify::Catalog);
        assert_eq!(premises(&mysql), want, "{case} on mysql");
    }
}

/// R2 has no recovery token over the joined parts of a measure plan, whichever relation of the
/// statement has it, and says so before any other reason.
#[test]
fn recovery_takes_no_statement_with_a_plan_of_several_selects() {
    let several = "    from orders\n    let label = lower(region)\n    group by label\n    select:\n        label\n        \
                   order_count\n        customer.customer_count\n";
    let above = format!(
        "    from parts\n    select:\n        label\n        order_count\n\nquery parts:\n{several}"
    );
    let direct =
        "    from orders\n    group by region\n    select:\n        region\n        order_count\n";
    for family in ["postgres", "mysql"] {
        let refused = |case: &str, query: &str| {
            let query = format!("{query}{MODELS}");
            let dir = project_in(
                family,
                &format!("r2_{family}_{case}"),
                SHAPES,
                SOURCES,
                "p87",
                &query,
            );
            let checked = check_live_r2_refinement(&template_on(family, &dir), &[]);
            checked.expect_err("no source requirement is given").message
        };
        assert_eq!(
            refused("several", several),
            "PUBLIC_R2_MEASURE_PLAN",
            "{family}"
        );
        assert_eq!(
            refused("above", &above),
            "PUBLIC_R2_MEASURE_PLAN",
            "{family}"
        );
        // One SELECT comes as far as the requirements, as the query without a model does.
        let plain = direct.replace("order_count", "order_count = count()");
        assert_ne!(
            refused("direct", direct),
            "PUBLIC_R2_MEASURE_PLAN",
            "{family}"
        );
        assert_eq!(
            refused("direct", direct),
            refused("plain", &plain),
            "{family}"
        );
    }
}

/// The live cells' queries compile, and rely on the keys whose verdicts the cells expect.
#[test]
fn the_live_queries_rely_on_the_keys_of_their_cells() {
    let sum = format!("{JOIN}{GROUP}{SUM}");
    for (name, query, relied) in [
        (
            "sum",
            &sum[..],
            &["orders: region, cid, amount |", "customers: cid | (cid)"][..],
        ),
        (
            "view",
            VIEW_SUM,
            &["customers: cid | (cid)", "orders_v: region, cid, amount |"],
        ),
        ("floats", FLOATS, &["readings: cid, v | (v)"]),
        ("wide", WIDE_SUM, &["wide: cid, w, d | (w, d)"]),
    ] {
        if name != "wide" {
            assert_eq!(
                project_premises(&project(&format!("cell_{name}"), query)),
                relied
            );
        }
        let template = template_on("mysql", &my_project(&format!("cell_my_{name}"), query));
        assert_eq!(
            premises(&mysql_request(&template, Verify::Catalog)),
            relied,
            "{name}"
        );
    }
    assert_eq!(
        premises(&mysql_request(&my_named("1"), Verify::Catalog)),
        ["orders: region, cid, amount |", "customers: 1 | (1)"]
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

/// Rows that break no premise, beside the near misses of a key under `==`: NULL in a key field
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

/// Schema `p87` anew: the relations, the view and [`BASE`], then `changes`.
fn lay(admin: &mut Connection, changes: &[&str]) {
    let mut statements = vec![
        "DROP SCHEMA IF EXISTS p87 CASCADE".to_owned(),
        "CREATE SCHEMA p87".to_owned(),
    ];
    for (table, columns) in TABLES {
        statements.push(format!("CREATE TABLE p87.\"{table}\" ({columns})"));
    }
    statements.push(VIEW.to_owned());
    for (table, row) in BASE {
        let values: Vec<String> = row.iter().map(|c| c.sql()).collect();
        statements.push(format!(
            "INSERT INTO p87.\"{table}\" VALUES ({})",
            values.join(", ")
        ));
    }
    statements.extend(changes.iter().map(|sql| (*sql).to_owned()));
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

/// Open an owner, read every batch and close it: the rows, or the step that failed (`open` or
/// `next`) and its error's `Debug`, with the premise that failed.
macro_rules! drive {
    ($owner:expr) => {{
        let mut owner = $owner.expect("an owner");
        let mut batches = Vec::new();
        let result = (owner.open().map_err(|e| format!("open {e:?}"))).and_then(|()| {
            while let Some(batch) = owner.__next__().map_err(|e| format!("next {e:?}"))? {
                batches.push(batch._batch.clone().expect("an open batch"));
            }
            Ok(())
        });
        owner.close();
        let premise = owner.failed_premise().cloned();
        (result.map(|()| rows(&batches)), premise)
    }};
}

type End = (Result<Vec<String>, String>, Option<FailedPremise>);

/// One attempt of `template` on `route` as `execute()` makes it.
fn attempt(
    template: &Arc<ExecutionTemplate>,
    access: &Arc<PostgresAccess>,
    namespace: &str,
    (route, isolation): (&str, &str),
    verify: Verify,
    seconds: f64,
) -> End {
    let schemas = vec![namespace.to_owned(), "pg_catalog".to_owned()];
    let limits = Arc::new(ExecutionLimits {
        seconds,
        ..ExecutionLimits::default()
    });
    let supported = supported();
    let access = access.clone();
    if route == "postgres_adbc" {
        drive!(prepare_postgres_adbc_attempt(
            template, access, schemas, verify, limits, isolation, None, None, &supported
        ))
    } else {
        drive!(prepare_attempt(
            template, access, route, schemas, verify, limits, isolation, None, None, &supported
        ))
    }
}

/// `pass`, the premise that failed as the attempt opened (`UNIQUE customers(cid) 1`: the label's
/// word, the relation, its columns and the count), or the failed step and error.
fn verdict((result, premise): &End) -> String {
    let error = match result {
        Ok(_) => return "pass".to_owned(),
        Err(error) => error,
    };
    let Some(premise) = premise else {
        return error.clone();
    };
    let word =
        "NULL_UNPROVEN NULL_FOUND KEY_UNPROVEN UNIQUE RELATION_MISSING COLUMN_MISSING COLUMN_TYPE"
            .split(' ')
            .find(|word| error.starts_with("open ") && error.contains(&format!("_SOURCE_{word}\"")))
            .unwrap_or_else(|| panic!("{error}: {premise:?}"));
    let columns = match &premise.subject {
        PremiseSubject::Relation => String::new(),
        PremiseSubject::Field(column) => column.clone(),
        PremiseSubject::Key(columns) => columns.join(", "),
    };
    let count = premise.count.map_or(String::new(), |n| format!(" {n}"));
    format!("{word} {}({columns}){count}", premise.name)
}

/// (case, changes to the base tables, [(query, text, verdict of `catalog`, verdict of `data`)]);
/// `refused` is a refusal that every mode shares.
type LiveCase<'a> = (
    &'a str,
    Vec<&'a str>,
    Vec<(&'a str, &'a str, &'a str, &'a str)>,
);

/// Check one query's ends: `trust` verifies nothing, and each other mode's verdict is the expected
/// one, with the rows of `trust` when it passes.
fn judge(marker: &str, trust: &End, ends: [(&End, &str); 2]) {
    let trusted = verdict(trust);
    for (end, want) in ends {
        let got = verdict(end);
        println!("CELL {marker} {got} (trust {trusted})");
        if want == "refused" {
            assert!(
                got.starts_with("open ") && end.1.is_none()
                    || got == "RELATION_MISSING customers()",
                "{marker}: {got}"
            );
            assert_eq!(got, trusted, "{marker}");
            continue;
        }
        assert!(!trusted.starts_with("open "), "{marker}: {trusted}");
        assert_eq!(got, want, "{marker}");
        if want == "pass" {
            assert_eq!(end.0, trust.0, "{marker}");
        }
    }
}

const ROUTES: [&str; 2] = ["postgres_rows", "postgres_adbc"];
const ISOLATIONS: [&str; 2] = ["stable", "serializable"];
/// Relies on `unique(v)` of `readings`, a `Float` key.
const FLOATS: &str = "    from readings\n    let r = readings\n    inner join r on readings.cid == r.cid\n    group by:\n        readings.v\n    select:\n        v = readings.v\n        t = sum(r.cid * 2)\n";
/// Relies on `unique(w, d)` of `wide`.
const WIDE_SUM: &str = "    from wide\n    let r = wide\n    inner join r on wide.cid == r.cid\n    group by:\n        wide.w\n        wide.d\n    select:\n        w = wide.w\n        t = sum(r.cid * 2)\n";
/// [`JOIN`]'s sum over the view.
const VIEW_SUM: &str = "    from orders_v\n    let c = customers\n    inner join c on orders_v.cid == c.cid\n    group by:\n        orders_v.region\n    select:\n        r = orders_v.region\n        t = sum(orders_v.amount)\n";

/// The premise matrix of `execute()` on a live PostgreSQL 18.6, on `postgres_rows` and
/// `postgres_adbc`, under both isolation levels, in each mode. The server comes from engine-slot
/// (`PIETTO_PG_PORT`, `PIETTO_PG_PASSWORD` of its `postgres` role, database `pietto`) and the ADBC
/// driver from `PIETTO_ADBC_LIBRARY`, as `pg_owner_oracle` takes them.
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
    let sum = format!("{JOIN}{GROUP}{SUM}");
    let rows = format!("{JOIN}    select:\n        i = orders.id\n        nm = c.name\n");
    let (no_key, no_region) = (
        "KEY_UNPROVEN customers(cid)",
        "NULL_UNPROVEN orders(region)",
    );
    let (no_float, no_view) = ("KEY_UNPROVEN readings(v)", "NULL_UNPROVEN orders_v(region)");
    let key = "ALTER TABLE p87.customers ADD PRIMARY KEY (cid)";
    let nullable = "ALTER TABLE p87.orders ALTER region DROP NOT NULL";
    let nulls = "INSERT INTO p87.orders VALUES (6, NULL, 'x', 10, 4), (7, NULL, 'y', 20, 4)";
    let not_valid = "ALTER TABLE p87.orders ADD CONSTRAINT region_set NOT NULL region NOT VALID";
    let drop_view = "DROP VIEW p87.orders_v";
    let cases: Vec<LiveCase> = vec![
        (
            "bare",
            vec![],
            vec![
                ("sum", &sum, no_key, "pass"),
                ("view", VIEW_SUM, no_key, "pass"),
                ("floats", FLOATS, no_float, "pass"),
                ("rows", &rows, "pass", "pass"),
            ],
        ),
        (
            "proven",
            vec![key, "ALTER TABLE p87.readings ADD UNIQUE (v)"],
            vec![
                ("sum", &sum, "pass", "pass"),
                ("view", VIEW_SUM, "pass", "pass"),
                ("floats", FLOATS, "pass", "pass"),
            ],
        ),
        (
            "include",
            vec!["CREATE UNIQUE INDEX c ON p87.customers (cid) INCLUDE (name)"],
            vec![("sum", &sum, "pass", "pass")],
        ),
        (
            "wider",
            vec!["CREATE UNIQUE INDEX c ON p87.customers (cid, name)"],
            vec![("sum", &sum, no_key, "pass")],
        ),
        (
            "partial",
            vec!["CREATE UNIQUE INDEX c ON p87.customers (cid) WHERE cid > 0"],
            vec![("sum", &sum, no_key, "pass")],
        ),
        (
            "expression",
            vec!["CREATE UNIQUE INDEX c ON p87.customers ((cid + 0))"],
            vec![("sum", &sum, no_key, "pass")],
        ),
        (
            "invalid",
            vec![
                "CREATE UNIQUE INDEX c ON p87.customers (cid)",
                "UPDATE pg_catalog.pg_index SET indisvalid = false WHERE indexrelid = 'p87.c'::regclass",
            ],
            vec![("sum", &sum, no_key, "pass")],
        ),
        (
            "child",
            vec![
                key,
                "CREATE TABLE p87.more () INHERITS (p87.customers)",
                "INSERT INTO p87.more VALUES (10, 'zoe', 9)",
            ],
            vec![("sum", &sum, no_key, "UNIQUE customers(cid) 1")],
        ),
        (
            "twice",
            vec!["INSERT INTO p87.customers VALUES (10, 'zoe', 9), (10, 'kim', 9), (20, 'lee', 9)"],
            vec![
                ("sum", &sum, no_key, "UNIQUE customers(cid) 2"),
                ("rows", &rows, "pass", "pass"),
            ],
        ),
        (
            "zeros",
            vec!["INSERT INTO p87.readings VALUES (30, '-0')"],
            vec![("floats", FLOATS, no_float, "UNIQUE readings(v) 1")],
        ),
        (
            "nulls",
            vec![key, nullable, nulls],
            vec![
                ("sum", &sum, no_region, "NULL_FOUND orders(region) 2"),
                ("view", VIEW_SUM, no_view, "NULL_FOUND orders_v(region) 2"),
            ],
        ),
        (
            "not_valid",
            vec![key, nullable, nulls, not_valid],
            vec![("sum", &sum, no_region, "NULL_FOUND orders(region) 2")],
        ),
        (
            "validated",
            vec![
                key,
                nullable,
                not_valid,
                "ALTER TABLE p87.orders VALIDATE CONSTRAINT region_set",
            ],
            vec![
                ("sum", &sum, "pass", "pass"),
                ("view", VIEW_SUM, "pass", "pass"),
            ],
        ),
        (
            "union_view",
            vec![
                key,
                drop_view,
                "CREATE VIEW p87.orders_v AS SELECT id, region, code, cid, amount FROM p87.orders UNION ALL SELECT id, region, code, cid, amount FROM p87.\"orders archive\"",
            ],
            vec![("view", VIEW_SUM, no_view, "pass")],
        ),
        // The catalog proves no column of a view that joins; `orders archive` has no rows.
        (
            "left_view",
            vec![
                key,
                drop_view,
                "CREATE VIEW p87.orders_v AS SELECT o.id, a.region, o.code, o.cid, o.amount FROM p87.orders o LEFT JOIN p87.\"orders archive\" a ON a.id = o.id",
            ],
            vec![("view", VIEW_SUM, no_view, "NULL_FOUND orders_v(region) 5")],
        ),
        (
            "qualification_first",
            vec!["ALTER TABLE p87.customers RENAME TO clients"],
            vec![("sum", &sum, "refused", "refused")],
        ),
    ];
    let mut cells = 0;
    for (case, changes, queries) in &cases {
        lay(&mut admin, changes);
        for (name, query, catalog, data) in queries {
            let template = template(&project(&format!("live_{case}_{name}"), query));
            for route in ROUTES {
                for isolation in ISOLATIONS {
                    let end = |verify| {
                        attempt(&template, &access, "p87", (route, isolation), verify, 20.0)
                    };
                    let marker = format!("p87 {case} {name} {route} {isolation}");
                    judge(
                        &marker,
                        &end(Verify::Trust),
                        [(&end(Verify::Catalog), catalog), (&end(Verify::Data), data)],
                    );
                    cells += 3;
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
    lay(
        admin,
        &[
            r#"CREATE TABLE p87.big (k text COLLATE "C" NOT NULL)"#,
            "INSERT INTO p87.big SELECT lpad(g::text, 40, 'x') FROM generate_series(1, 4000000) g",
        ],
    );
    let query = "    from orders\n    let b = big\n    inner join b on orders.region == b.k\n    group by:\n        orders.region\n    select:\n        r = orders.region\n        t = sum(orders.amount)\n";
    let template = template(&project_in(
        "postgres",
        "live_deadline",
        &format!("{SHAPES}\nshape Big:\n    k: Text\n    b_k = unique(k)\n"),
        &[SOURCES[0], ("big", "Big", "big", &[("k", "Text", false)])],
        "p87",
        query,
    ));
    for route in ROUTES {
        let started = std::time::Instant::now();
        let end = attempt(
            &template,
            access,
            "p87",
            (route, "stable"),
            Verify::Data,
            1.0,
        );
        let got = verdict(&end);
        println!(
            "CELL p87 deadline big {route} {got} after {:.3}s",
            started.elapsed().as_secs_f64()
        );
        assert!(
            got.contains("57014") || got.contains("EXECUTION_DEADLINE"),
            "{route}: {got}"
        );
    }
    run(admin, &["DROP TABLE p87.big".to_owned()]);
    ROUTES.len()
}

/// `docs/execution.md`'s closing example: under `trust`, customer 1's order counts twice.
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
    for route in ROUTES {
        let end = |verify| attempt(&template, access, "shop", (route, "stable"), verify, 20.0);
        let trust = end(Verify::Trust);
        let rows = vec!["north|10".to_owned(), "south|7".to_owned()];
        assert_eq!(trust, (Ok(rows), None), "{route}");
        judge(
            &format!("closing_example {route}"),
            &trust,
            [
                (&end(Verify::Catalog), "KEY_UNPROVEN customers(cid)"),
                (&end(Verify::Data), "UNIQUE customers(cid) 1"),
            ],
        );
    }
    run(admin, &["DROP SCHEMA shop CASCADE".to_owned()]);
    ROUTES.len() * 3
}

// ---- a live MySQL 8.4.12 ----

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
/// Beside `BASE`: near misses of the `Float` key.
const MY_BASE: &[Row] = &[
    ("readings", &[I(30), F(5e-324)]),
    ("readings", &[I(40), F(1.5000000000000002)]),
    ("wide", &[I(10), T("x"), F(0.0)]),
    ("wide", &[I(20), T("y"), F(1.0)]),
    ("wide", &[I(30), T("x"), F(5e-324)]),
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

/// [`JOIN`]'s sum, where the key column of `customers` is named `name`.
fn my_named(name: &str) -> Arc<ExecutionTemplate> {
    let dir = my_project("my_named", &format!("{JOIN}{GROUP}{SUM}"));
    let path = dir.join("contract.json");
    let contract = std::fs::read_to_string(&path).expect("the contract");
    let customers = contract.find(r#""name":"customers""#).expect("customers");
    let (before, customers) = contract.split_at(customers);
    let column = format!(r#""column":"{name}""#);
    let customers = customers.replacen(r#""column":"cid""#, &column, 1);
    std::fs::write(&path, format!("{before}{customers}")).expect("a contract");
    template_on("mysql", &dir)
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

/// Database `p87` anew: the relations, the view, [`BASE`] and [`MY_BASE`], then `changes`.
fn my_lay(admin: &mut MyConnection, changes: &[&str]) {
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
    for (table, row) in BASE.iter().chain(MY_BASE) {
        let values: Vec<String> = row.iter().map(|c| c.my_sql()).collect();
        statements.push(format!(
            "INSERT INTO p87.`{table}` VALUES ({})",
            values.join(", ")
        ));
    }
    statements.extend(changes.iter().map(|sql| (*sql).to_owned()));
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

/// One `mysql_rows` attempt of `template` as `execute()` makes it: its end, the data session's id,
/// `premise_scan_bound` and whether the attempt observed its deadline.
fn my_attempt(
    template: &Arc<ExecutionTemplate>,
    access: &Arc<MySQLAccess>,
    isolation: &str,
    verify: Verify,
    seconds: f64,
) -> (End, Option<i64>, bool, bool) {
    let limits = Arc::new(ExecutionLimits {
        seconds,
        ..ExecutionLimits::default()
    });
    let mut owner = prepare_mysql_attempt(
        template,
        access.clone(),
        vec!["p87".to_owned()],
        verify,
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
        owner.premise_scan_bound,
        owner.deadline_expired(),
    );
    owner.close();
    let end = (
        result.map(|()| rows(&batches)),
        owner.failed_premise().cloned(),
    );
    (end, facts.0, facts.1, facts.2)
}

/// Whether the statement `sql` of an attempt verifies premises.
fn verifies(sql: &str) -> bool {
    (sql.starts_with(MY_SCAN) || sql.starts_with("SELECT COLUMN_NAME,COLLATION_NAME FROM "))
        || (sql.contains("IS_NULLABLE") || sql.contains("NON_UNIQUE=0"))
}

const MY_SCAN: &str = "SELECT /*+ MAX_EXECUTION_TIME(";

/// The premise matrix of `execute()` on a live MySQL 8.4.12 (`mysql_rows`), under both isolation
/// levels, in each mode. The server comes from engine-slot: `PIETTO_MY_PORT`, `PIETTO_MY_ROOT`
/// (root's password), `PIETTO_MY_PASSWORD` (account `pietto_q@%` with `SELECT, SHOW VIEW ON
/// *.*`) and `PIETTO_MY_CA`, as `my_owner_oracle` takes them. The server's general log
/// (`log_output=TABLE`) shows that an attempt under `trust` sends no premise statement and the
/// others otherwise send what it sends. The `Float` cases run under each of [`SETTINGS`].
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
    let sum = format!("{JOIN}{GROUP}{SUM}");
    let (no_key, no_float) = ("KEY_UNPROVEN customers(cid)", "KEY_UNPROVEN readings(v)");
    let no_wide = "KEY_UNPROVEN wide(w, d)";
    let key = "ALTER TABLE p87.customers ADD PRIMARY KEY (cid)";
    let nullable = "ALTER TABLE p87.orders MODIFY region VARCHAR(64) COLLATE utf8mb4_0900_bin NULL";
    let nulls = "INSERT INTO p87.orders VALUES (6, NULL, 'x', 10, 4), (7, NULL, 'y', 20, 4)";
    let cases: Vec<LiveCase> = vec![
        (
            "bare",
            vec![],
            vec![
                ("sum", &sum, no_key, "pass"),
                ("view", VIEW_SUM, no_key, "pass"),
                ("floats", FLOATS, no_float, "pass"),
                ("wide", WIDE_SUM, no_wide, "pass"),
            ],
        ),
        // A `Float` key is never proven by the catalog.
        (
            "proven",
            vec![key, "ALTER TABLE p87.readings ADD UNIQUE (v)"],
            vec![
                ("sum", &sum, "pass", "pass"),
                ("view", VIEW_SUM, "pass", "pass"),
                ("floats", FLOATS, no_float, "pass"),
            ],
        ),
        (
            "invisible",
            // The first unique index over NOT NULL columns is the table's primary key, never invisible.
            vec![
                "ALTER TABLE p87.customers ADD PRIMARY KEY (name, cid)",
                "CREATE UNIQUE INDEX c ON p87.customers (cid) INVISIBLE",
            ],
            vec![("sum", &sum, "pass", "pass")],
        ),
        (
            "wider",
            vec!["CREATE UNIQUE INDEX c ON p87.customers (cid, name)"],
            vec![("sum", &sum, no_key, "pass")],
        ),
        (
            "expression",
            vec!["CREATE UNIQUE INDEX c ON p87.customers ((cid + 0))"],
            vec![("sum", &sum, no_key, "pass")],
        ),
        (
            "twice",
            vec!["INSERT INTO p87.customers VALUES (10, 'zoe', 9), (10, 'kim', 9), (20, 'lee', 9)"],
            vec![("sum", &sum, no_key, "UNIQUE customers(cid) 2")],
        ),
        (
            "zeros",
            vec![
                "INSERT INTO p87.readings VALUES (50, -0e0)",
                "INSERT INTO p87.wide VALUES (50, 'x', -0e0)",
            ],
            vec![
                ("floats", FLOATS, no_float, "UNIQUE readings(v) 1"),
                ("wide", WIDE_SUM, no_wide, "UNIQUE wide(w, d) 1"),
            ],
        ),
        (
            "nulls",
            vec![key, nullable, nulls],
            vec![
                (
                    "sum",
                    &sum,
                    "NULL_UNPROVEN orders(region)",
                    "NULL_FOUND orders(region) 2",
                ),
                (
                    "view",
                    VIEW_SUM,
                    "NULL_UNPROVEN orders_v(region)",
                    "NULL_FOUND orders_v(region) 2",
                ),
            ],
        ),
    ];
    let mut cells = 0;
    for (case, changes, queries) in &cases {
        my_lay(&mut admin, changes);
        let settings = if queries.iter().any(|q| q.1 == FLOATS) {
            &SETTINGS[..]
        } else {
            &SETTINGS[..1]
        };
        for (setting, values) in settings {
            let (big, engine) = values.split_once(", ").expect("two values");
            let set = format!(
                "SET GLOBAL big_tables = {big}, GLOBAL internal_tmp_mem_storage_engine = {engine}"
            );
            my_run(&mut admin, &[set.as_str()]);
            for (name, query, catalog, data) in queries {
                let dir = my_project(&format!("my_{case}_{name}"), query);
                let template = template_on("mysql", &dir);
                for isolation in ISOLATIONS {
                    let marker = format!("p87 {case} {setting} {name} {isolation}");
                    let mut attempt = |verify| {
                        my_run(&mut admin, &["TRUNCATE TABLE mysql.general_log"]);
                        let (end, session, bound, _) =
                            my_attempt(&template, &access, isolation, verify, 20.0);
                        assert!(!bound, "{marker}");
                        (end, my_log(&mut admin, session))
                    };
                    let (trust, sent) = attempt(Verify::Trust);
                    cells += 1;
                    if *setting == "memory" {
                        // The route refuses a session whose temporary tables are MEMORY tables.
                        let refused = verdict(&trust);
                        assert!(
                            refused.contains("MYSQL_NATIVE_CONTEXT"),
                            "{marker}: {refused}"
                        );
                        continue;
                    }
                    assert!(!sent.iter().any(|s| verifies(s)), "{marker}: {sent:#?}");
                    let (by_catalog, by_data) = (attempt(Verify::Catalog), attempt(Verify::Data));
                    cells += 2;
                    judge(
                        &marker,
                        &trust,
                        [(&by_catalog.0, catalog), (&by_data.0, data)],
                    );
                    assert!(
                        !by_catalog.1.iter().any(|s| s.starts_with(MY_SCAN)),
                        "{marker}"
                    );
                    for (want, log) in [(catalog, &by_catalog.1), (data, &by_data.1)] {
                        assert!(log.iter().any(|s| verifies(s)), "{marker}: {log:#?}");
                        if *want == "pass" {
                            let rest: Vec<&String> = log.iter().filter(|s| !verifies(s)).collect();
                            assert_eq!(rest, sent.iter().collect::<Vec<_>>(), "{marker}");
                        }
                    }
                }
            }
        }
    }
    my_run(
        &mut admin,
        &["SET GLOBAL big_tables = OFF, GLOBAL internal_tmp_mem_storage_engine = TempTable"],
    );
    cells += my_names(&mut admin, &access);
    cells += my_bounds(&mut admin, &access, port, &root, &ca);
    println!("CELLS {cells}");
}

/// MySQL warns where a key column has the name of an output of the scan, which ends the attempt or
/// leaves out the count: `1` is the name of an output `1` that has no other.
fn my_names(admin: &mut MyConnection, access: &Arc<MySQLAccess>) -> usize {
    let twice = "INSERT INTO p87.customers VALUES (10, 'zoe', 9)";
    for name in ["1", "one"] {
        let template = my_named(name);
        let rename = format!("ALTER TABLE p87.customers RENAME COLUMN cid TO `{name}`");
        let repeated = format!("UNIQUE customers({name}) 1");
        let (rename, repeated) = (rename.as_str(), repeated.as_str());
        for (changes, want) in [(vec![rename], "pass"), (vec![rename, twice], repeated)] {
            my_lay(admin, &changes);
            let (end, ..) = my_attempt(&template, access, "stable", Verify::Data, 20.0);
            assert_eq!(verdict(&end), want, "{name}");
        }
    }
    4
}

/// A scan that a writer's row lock holds (`serializable` reads take shared locks) ends at its own
/// 10 second bound before a 30 second deadline (`premise_scan_bound`: PIE-R3002), and at a 2 second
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
    my_lay(admin, &[]);
    let template = template_on("mysql", &my_project("my_bounds", FLOATS));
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
        let (end, _, premise_scan_bound, deadline) =
            my_attempt(&template, access, "serializable", Verify::Data, seconds);
        let elapsed = started.elapsed().as_secs_f64();
        let got = verdict(&end);
        println!(
            "CELL bound {seconds}s {got} bound={premise_scan_bound} deadline={deadline} after {elapsed:.3}s"
        );
        assert!(got.starts_with("open "), "{got}");
        assert_eq!((premise_scan_bound, deadline), (bound, !bound), "{got}");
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
            Verify::Data,
            Arc::new(ExecutionLimits::default()),
            isolation,
            None,
            None,
            &supported(),
        )
        .expect("an owner");
        owner.open().expect("opened");
        assert!(owner.failed_premise().is_none());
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

/// `execute()` runs the statement that computes only what the result reads, and so does
/// a bundle; a saved job, whose pages are other readers, holds the authored one with that bundle.
#[test]
fn a_job_holds_the_authored_statement_of_its_bundle() {
    let groups = "    let per_c:
        from orders
        group by cid
        select cid, total = max(amount)
    from customers
    inner join per_c on per_c.cid == customers.cid
    where customers.tier == 1
    select cid = customers.cid, total = per_c.total
";
    let joined = "    from customers
    left join orders on orders.cid == customers.cid
    group by customers.cid
    select cid = customers.cid, total = sum(orders.amount if orders.id > 5 else None)
";
    holds_the_authored_statement("job-statement-groups", groups, " AS MATERIALIZED (");
    holds_the_authored_statement("job-statement-join", joined, ") AND (");
}

/// `written` stands in the statement of `query` as it is changed, and not in the authored one.
fn holds_the_authored_statement(name: &str, query: &str, written: &str) {
    let dir = project(name, query);
    let _ = PIN_CHECK.set(|_, _, _| Ok(()));
    let compiled = |rules: &str| {
        let s = |v: &str| PyStr::from(v);
        let (outcome, _, _, inputs) = emit_live(
            &s(&dir.display().to_string()),
            &s("main.pietto"),
            "query",
            &s("result"),
            "postgres",
            &s("contract.json"),
            &[],
            "preserve",
            rules,
            None,
        )
        .expect("emitted");
        let template = live_template(&outcome, &supported()).expect("a template");
        let template = template.expect("VERIFIED");
        // `execute()` writes the statement again, from the compiled query, as `emit-sql` shows it.
        let Outcome::EmissionOutcome(emitted) = &outcome else {
            panic!("another route");
        };
        let emitted = emitted
            .artifact
            .as_ref()
            .and_then(|artifact| artifact.fields());
        let emitted = &emitted.expect("an artifact").rendered.sql;
        assert_eq!(emitted, &template.artifact.fields().rendered().sql);
        (template, inputs.expect("the inputs"))
    };
    let sql = |template: &ExecutionTemplate| {
        let written = template.artifact.fields().rendered().sql.clone();
        String::from_utf8(written).expect("UTF-8")
    };
    let (live, inputs) = compiled("v2");
    let (authored, _) = compiled("off");
    assert!(sql(&live).contains(written), "{}", sql(&live));
    assert!(!sql(&authored).contains(written));
    let job = bundled_template(&live, &inputs).expect("the job's template");
    assert_eq!(sql(&job), sql(&authored));
    let bundle = bundle_of(&job).expect("the query's bundle").clone();
    assert!(is_changed(&live) && !is_changed(&job));
    let again = load_template(bundle.clone(), &supported()).expect("accepted");
    assert_eq!(sql(&again.expect("a template")), sql(&authored));
    let outcome = accept_bundle(&bundle, &supported(), false).expect("accepted");
    let loaded = bundle_template(bundle, &outcome, &supported()).expect("a template");
    assert_eq!(sql(&loaded.expect("VERIFIED")), sql(&live));
}
