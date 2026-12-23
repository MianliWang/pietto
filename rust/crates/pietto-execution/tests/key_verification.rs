//! Phase87 S1's cross-route cell: one project written for SQLite and for PostgreSQL, with only its
//! source spellings and contracts changed, gives the same (relation, key) pairs and the same
//! trigger on `sqlite_file` (its live plan's facts) and on `postgres_rows` (pietto-exec's
//! `keys_to_verify` over the verified compiled request); no I/O.
#![allow(clippy::arc_with_non_send_sync)] // the plan and emission types are not Send/Sync

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use pietto_exec::_project::project_execution::{ExecutionLimits, PIN_CHECK, PostgresAccess};
use pietto_exec::_project::project_key_verification::keys_to_verify;
use pietto_exec::_project::project_public_execution::{emit_live, live_template, prepare_attempt};
use pietto_execution::execution::_query::Template;
use pietto_execution::execution::_sqlite::{execution_facts, prepare_sqlite_live_template};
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
";

/// (source, shape, fields (name, type, nullable)); the relation is the source's name.
type Source = (
    &'static str,
    &'static str,
    &'static [(&'static str, &'static str, bool)],
);

const SOURCES: &[Source] = &[
    (
        "orders",
        "Order",
        &[
            ("id", "Int", false),
            ("region", "Text", false),
            ("code", "Text", true),
            ("cid", "Int", false),
            ("amount", "Int", false),
        ],
    ),
    (
        "customers",
        "Customer",
        &[
            ("cid", "Int", false),
            ("name", "Text", false),
            ("tier", "Int", true),
        ],
    ),
    (
        "notes",
        "Note",
        &[("cid", "Int", false), ("body", "Text", false)],
    ),
];

fn supported() -> Vec<CompiledValue> {
    let mut values: Vec<CompiledValue> = VERSIONS.iter().map(|v| CompiledValue::Int(*v)).collect();
    values.push(CompiledValue::str(&"5c".repeat(32)));
    values
}

fn representation(dialect: &str, ty: &str, nullable: bool) -> String {
    let int =
        r#""domain":{"kind":"int_range","min":"-9223372036854775808","max":"9223372036854775807"}"#;
    let body = match (dialect, ty) {
        ("postgres", "Int") => format!(r#""storage":{{"kind":"pg_int8"}},{int}"#),
        ("sqlite", "Int") => format!(r#""storage":{{"kind":"sqlite_integer"}},{int}"#),
        ("postgres", _) => r#""storage":{"kind":"pg_text"},"domain":{"kind":"text","max_characters":64,"encoding":"UTF8","collation":"C","padding":"NO PAD"}"#.to_owned(),
        _ => r#""storage":{"kind":"sqlite_text"},"domain":{"kind":"text","max_characters":64,"encoding":"UTF-8","collation":"BINARY","padding":"NO PAD"}"#.to_owned(),
    };
    format!(r#"{{{body},"nullable":{nullable}}}"#)
}

/// The project in `dialect` whose `result` query is `query`, in its own directory.
fn project(case: &str, dialect: &str, query: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("key_verification_cross_route")
        .join(case)
        .join(dialect);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("dir");
    let toml = "schema_version = 2\n[sources]\ninclude = [\"*.pietto\"]\n";
    std::fs::write(dir.join("pietto.toml"), toml).expect("toml");
    let mut main = SHAPES.to_owned();
    for (source, shape, _) in SOURCES {
        let _ = writeln!(
            main,
            "source {source}: {shape} = {dialect}.table(\"{source}\")"
        );
    }
    let _ = write!(main, "query result:\n{query}");
    std::fs::write(dir.join("main.pietto"), main).expect("main");
    let (environment, target, namespace) = if dialect == "postgres" {
        (
            r#"[{"key":"client_encoding","scope":"statement","value":"UTF8"},{"key":"operator_environment","scope":"statement","value":"builtin_only"},{"key":"identifier_case","scope":"statement","value":"quoted_exact"}]"#,
            r#"{"family":"postgres","release":"18.6"}"#,
            "p87",
        )
    } else {
        (
            r#"[{"key":"client_encoding","scope":"statement","value":"UTF-8"},{"key":"operator_environment","scope":"statement","value":"builtin_only"},{"key":"parameter_protocol","scope":"statement","value":"sqlite_prepared"}]"#,
            r#"{"family":"sqlite","release":"3.53.1"}"#,
            "main",
        )
    };
    let sources: Vec<String> = (SOURCES.iter())
        .map(|(source, _, fields)| {
            let fields: Vec<String> = (fields.iter().enumerate())
                .map(|(i, (name, ty, nullable))| {
                    format!(
                        r#"{{"ordinal":{i},"name":"{name}","column":"{name}","representation":{}}}"#,
                        representation(dialect, ty, *nullable)
                    )
                })
                .collect();
            format!(
                r#"{{"selector":{{"module":"main.pietto","kind":"source","name":"{source}"}},"relation":{{"namespace":"{namespace}","name":"{source}"}},"scan":"relation_rows","fields":[{}],"premises":[{{"key":"row_domain_matches","scope":"source","value":true}},{{"key":"read_only_object","scope":"source","value":true}}]}}"#,
                fields.join(",")
            )
        })
        .collect();
    let contract = format!(
        r#"{{"format":"pietto.emission-contract.v1","target":{target},"sources":[{}],"environment":{environment}}}"#,
        sources.join(",")
    );
    std::fs::write(dir.join("contract.json"), contract).expect("contract");
    dir
}

fn emit(
    dir: &Path,
    dialect: &str,
) -> pietto_emit::py::EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission {
    let s = |v: &str| PyStr::from(v);
    let (outcome, _, _, _) = emit_live(
        &s(&dir.display().to_string()),
        &s("main.pietto"),
        "query",
        &s("result"),
        dialect,
        &s("contract.json"),
        &[],
        "preserve",
    )
    .expect("emitted");
    outcome
}

/// (relation, key columns) as a set, in check order.
type Pairs = Vec<(String, BTreeSet<String>)>;

/// `postgres_rows`: the keys an attempt with `verify_keys` on checks.
fn postgres(case: &str, query: &str) -> Pairs {
    let _ = PIN_CHECK.set(|_, _, _| Ok(()));
    let outcome = emit(&project(case, "postgres", query), "postgres");
    let template = (live_template(&outcome, &supported()).expect("a template"))
        .unwrap_or_else(|| panic!("{case}: not VERIFIED on postgres"));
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
        true,
        Arc::new(ExecutionLimits::default()),
        "stable",
        None,
        None,
        &supported(),
    )
    .unwrap_or_else(|_| panic!("{case}: no owner"));
    (keys_to_verify(&owner.request).expect("keys").into_iter())
        .map(|key| (key.name, key.fields.into_iter().map(|f| f.column).collect()))
        .collect()
}

/// `sqlite_file`: its trigger (joined and aggregated) and its live plan's keys.
fn sqlite(case: &str, query: &str) -> (bool, Pairs) {
    let outcome = emit(&project(case, "sqlite", query), "sqlite");
    let template = (prepare_sqlite_live_template(&outcome, &supported()).expect("a template"))
        .unwrap_or_else(|| panic!("{case}: not VERIFIED on sqlite"));
    let facts = execution_facts(&Template::SQLite(template)).expect("facts");
    let mut pairs = Vec::new();
    for source in &facts.sources {
        for (positions, _) in &source.keys {
            let columns = (positions.iter())
                .map(|p| {
                    source.fields[usize::try_from(*p).expect("a position")]
                        .column
                        .clone()
                })
                .collect();
            pairs.push((source.name.clone(), columns));
        }
    }
    (facts.joined && facts.aggregated, pairs)
}

#[test]
fn postgres_rows_checks_the_pairs_and_trigger_sqlite_file_checks() {
    let join = "    from orders\n    let c = customers\n    inner join c on orders.cid == c.cid\n";
    let group = "    group by:\n        orders.region\n    select:\n        r = orders.region\n        n = count()\n";
    let cases = [
        ("join_aggregate", format!("{join}{group}"), true),
        (
            "join_only",
            format!("{join}    select:\n        i = orders.id\n        nm = c.name\n"),
            false,
        ),
        ("aggregate_only", format!("    from orders\n{group}"), false),
        (
            "self_join",
            format!("    from orders\n    let o2 = orders\n    inner join o2 on orders.id == o2.cid\n{group}"),
            true,
        ),
        (
            "keyless_source",
            "    from notes\n    let c = customers\n    inner join c on notes.cid == c.cid\n    group by:\n        c.name\n    select:\n        nm = c.name\n        n = count()\n".to_owned(),
            true,
        ),
    ];
    for (case, query, trigger) in cases {
        let (sqlite_trigger, sqlite_pairs) = sqlite(case, &query);
        assert_eq!(sqlite_trigger, trigger, "{case}: sqlite_file's trigger");
        let pairs = postgres(case, &query);
        // postgres_rows checks nothing unless its trigger holds, and then every pair sqlite_file does.
        let want = if trigger { sqlite_pairs } else { Vec::new() };
        assert_eq!(pairs, want, "{case}");
        assert_eq!(
            pairs.is_empty(),
            !trigger,
            "{case}: every case reads a keyed source"
        );
    }
}
