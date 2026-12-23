//! `pietto export-dbt` (Phase84 X03; `docs/spec/dbt-export-v1.md`): the exporter as the CLI
//! runs it (`_export_dbt_at`) over projects laid out here, its rules as plain functions, and
//! every PostgreSQL VERIFIED emission of the forge fixtures turned into a model file.

use crate::export_cases::{
    INT8, ITEMS, SHAPE, TEXT, fixture, module, project, rows, scratch, source,
};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use pietto_argparse::Version;
use pietto_emit::_project::project_dbt_export::{
    self as dbt, _export_dbt_at, ExportRequest, TREE_LIMIT,
};
use pietto_emit::_project::project_sql_emission::serialize_project_sql_emission;
use pietto_emit::_project::project_sql_emission_cli::MAX_BATCH_BYTES;
use pyvalue::PyStr;
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};

const PLATFORM: &str = "pietto.sql-emission.v1 INPUT_REJECTED\nerror batch_output_platform: Safe batch directory output requires Windows with CPython 3.12.4 or later or a supported Linux filesystem; use stdout instead.\n";

/// Whether this platform has the batch writer (macOS refuses every export before reading).
fn writable() -> bool {
    pietto_cli_text::_batch_output::supported(Version::ANCHOR)
}

struct Run {
    exit: i64,
    stdout: String,
    stderr: String,
    out: PathBuf,
}

/// `pietto export-dbt --project ROOT --emission-contract contract.json --prefix PREFIX
/// --output <new dir> [--name NAME]` with the tree limit given.
fn export(root: &Path, prefix: &str, name: Option<&str>, limit: usize) -> Run {
    export_with_checks(root, prefix, name, limit, false)
}

fn export_with_checks(
    root: &Path,
    prefix: &str,
    name: Option<&str>,
    limit: usize,
    model_checks: bool,
) -> Run {
    let out = scratch().join("out");
    let shown = PyStr::from(out.to_str().expect("UTF-8"));
    let name = name.map(PyStr::from);
    let result = _export_dbt_at(
        &ExportRequest {
            model_checks,
            project: &PyStr::from(root.to_str().expect("UTF-8")),
            contract: &PyStr::from("contract.json"),
            settings: &[],
            prefix: &PyStr::from(prefix),
            output: (&shown, &out),
            module: None,
            kind: None,
            name: name.as_ref(),
        },
        Version::ANCHOR,
        limit,
    );
    Run {
        exit: result.exit_code,
        stdout: String::from_utf8(result.stdout.clone()).expect("UTF-8"),
        stderr: result.stderr.as_str().expect("UTF-8").to_owned(),
        out,
    }
}

/// Every file under `dir`, by relative path with `/`.
fn tree(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut files = Vec::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(at) = pending.pop() {
        for entry in std::fs::read_dir(&at).expect("dir") {
            let path = entry.expect("entry").path();
            if path.is_dir() {
                pending.push(path);
            } else {
                let relative = path.strip_prefix(dir).expect("inside");
                let parts: Vec<_> = relative
                    .iter()
                    .map(|p| p.to_str().expect("UTF-8"))
                    .collect();
                files.push((parts.join("/"), std::fs::read(&path).expect("file")));
            }
        }
    }
    files.sort();
    files
}

#[test]
fn the_golden_project_writes_the_golden_tree_twice_alike() {
    let first = export(&fixture("project"), "shop", None, MAX_BATCH_BYTES);
    if !writable() {
        assert_eq!((first.exit, first.stderr.as_str()), (2, PLATFORM));
        assert!(!first.out.exists());
        return;
    }
    assert_eq!((first.exit, first.stderr.as_str()), (0, ""));
    let line = format!(
        "Wrote dbt package shop to {}: 4 models, 2 source tables.\n",
        first.out.display()
    );
    assert_eq!(first.stdout, line);
    let golden = tree(&fixture("golden"));
    let written = tree(&first.out);
    assert_eq!(
        written
            .iter()
            .map(|(path, _)| path.as_str())
            .collect::<Vec<_>>(),
        golden
            .iter()
            .map(|(path, _)| path.as_str())
            .collect::<Vec<_>>()
    );
    for ((path, data), (_, want)) in written.iter().zip(&golden) {
        assert_eq!(
            String::from_utf8_lossy(data),
            String::from_utf8_lossy(want),
            "{path}"
        );
    }
    let second = export(&fixture("project"), "shop", None, MAX_BATCH_BYTES);
    assert_eq!(second.exit, 0);
    assert_eq!(tree(&second.out), written, "two runs, one tree");
}

#[test]
fn the_tree_limit_is_measured_before_the_directory_exists() {
    if !writable() {
        return;
    }
    let size: usize = tree(&fixture("golden"))
        .iter()
        .map(|(_, data)| data.len())
        .sum();
    let refused = export(&fixture("project"), "shop", None, size - 1);
    let text = format!("pietto export-dbt: error: batch_output_limit: {TREE_LIMIT}\n");
    assert_eq!((refused.exit, refused.stdout.as_str()), (2, ""));
    assert_eq!(refused.stderr, text);
    assert!(!refused.out.exists());
    let written = export(&fixture("project"), "shop", None, size);
    assert_eq!(written.exit, 0, "{}", written.stderr);
}

fn case(modules: &[(&str, String)], sources: &[String], prefix: &str) -> Run {
    export(&project(modules, sources), prefix, None, MAX_BATCH_BYTES)
}

/// A refused export: its exit, its exact stderr, empty stdout and no DIR. Without the batch
/// writer the platform refusal comes first, after the prefix's own.
fn refused(run: &Run, exit: i64, lines: &[&str]) {
    assert_eq!(run.stdout, "");
    assert!(!run.out.exists(), "a refused export makes no DIR");
    if !writable() {
        assert_eq!(run.exit, 2);
        assert!(run.stderr.ends_with(PLATFORM), "{}", run.stderr);
        return;
    }
    let mut want = String::new();
    for line in lines {
        if line.starts_with("dbt_") || line.starts_with("batch_output_limit: ") {
            want.push_str("pietto export-dbt: error: ");
        }
        want.push_str(line);
        want.push('\n');
    }
    assert_eq!((run.exit, run.stderr.as_str()), (exit, want.as_str()));
}

#[test]
fn each_statement_rule_refuses_with_its_kind_exit_and_text() {
    let r1 = case(
        &module("query p(cutoff: Int):\n    from rows\n    where id > cutoff\n    select id\n"),
        &[rows("m.pietto", ITEMS)],
        "shop",
    );
    refused(
        &r1,
        1,
        &[
            "dbt_statement: query p in m.pietto reads query header parameters, which a dbt model cannot bind.",
        ],
    );
    let r2 = "dbt_statement: query q in m.pietto orders by a key that is not exactly one of its output columns, which a dbt model cannot name.";
    // Missing output, computed key on a visible input, or several matching outputs.
    for body in [
        "query q:\n    from rows\n    select id\n    order by name\n",
        "query q:\n    from rows\n    select id\n    order by -id\n",
        "query q:\n    from rows\n    select id\n    order by id * 0 desc\n",
        "query q:\n    from rows\n    select a = id, b = id\n    order by id\n",
    ] {
        refused(
            &case(&module(body), &[rows("m.pietto", ITEMS)], "shop"),
            1,
            &[r2],
        );
    }
    let r3 = case(
        &module(
            "query q:\n    let recent:\n        from rows\n        select:\n            id\n        order by id\n    from rows\n    select:\n        name\n        ids = collect recent\n",
        ),
        &[rows("m.pietto", ITEMS)],
        "shop",
    );
    refused(
        &r3,
        1,
        &[
            "dbt_statement: query q in m.pietto has collect column ids, whose carrier only Pietto reassembles.",
        ],
    );
    let uuid = r#"{"storage":{"kind":"pg_uuid"},"nullable":false,"domain":{"kind":"uuid","encoding":"standard_bytes"}}"#;
    let r4 = case(
        &[("m.pietto", "shape K:\n    id: UUID\n\nsource keys: K = postgres.table(\"app.keys\")\n\nquery q:\n    from keys\n    select id\n".to_owned())],
        &[source("m.pietto", "keys", ("app", "keys"), &[("id", "id", uuid)])],
        "shop",
    );
    refused(
        &r4,
        1,
        &[
            "dbt_statement: query q in m.pietto has column id of storage pg_uuid, which export-dbt does not qualify.",
        ],
    );
    let r7a = case(
        &module("query Upper:\n    from rows\n    select id\n"),
        &[rows("m.pietto", ITEMS)],
        "shop",
    );
    refused(
        &r7a,
        1,
        &[
            "dbt_statement: query Upper in m.pietto becomes model shop_Upper, which is not a lowercase snake-case name.",
        ],
    );
    let r8a = case(
        &module("query q:\n    from rows\n    select Id = id, ID = name\n"),
        &[rows("m.pietto", ITEMS)],
        "shop",
    );
    refused(
        &r8a,
        1,
        &["dbt_statement: query q in m.pietto has labels Id and ID, equal under case folding."],
    );
    let r9 = case(
        &[
            (
                "a.pietto",
                format!("{SHAPE}\nquery q:\n    from rows\n    select id\n"),
            ),
            (
                "b.pietto",
                format!("{SHAPE}\nquery q:\n    from rows\n    select name\n"),
            ),
        ],
        &[rows("a.pietto", ITEMS), rows("b.pietto", ITEMS)],
        "shop",
    );
    refused(
        &r9,
        1,
        &["dbt_statement: query q in a.pietto, query q in b.pietto all become model shop_q."],
    );
    // R10 over relations no model reads, under case folding and with dbt's temporary names.
    let unread = "source audit: Row = postgres.table(\"other.SHOP_LOG__dbt_backup\")\nsource audit2: Row = postgres.table(\"app.shop_log\")\n";
    let r10 = case(
        &module(&format!(
            "{unread}\nquery log:\n    from rows\n    select id\n"
        )),
        &[
            rows("m.pietto", ITEMS),
            source(
                "m.pietto",
                "audit",
                ("other", "SHOP_LOG__dbt_backup"),
                &[("id", "id", INT8), ("name", "name", TEXT)],
            ),
            source(
                "m.pietto",
                "audit2",
                ("app", "shop_log"),
                &[("id", "id", INT8), ("name", "name", TEXT)],
            ),
        ],
        "shop",
    );
    refused(
        &r10,
        1,
        &[
            "dbt_statement: query log in m.pietto becomes model shop_log, which dbt would build over relation other.SHOP_LOG__dbt_backup of the emission contract.",
            "dbt_statement: query log in m.pietto becomes model shop_log, which dbt would build over relation app.shop_log of the emission contract.",
        ],
    );
    let r11a = case(
        &[(
            "a{{b.pietto",
            format!("{SHAPE}\nquery q:\n    from rows\n    select id\n"),
        )],
        &[rows("a{{b.pietto", ITEMS)],
        "shop",
    );
    refused(
        &r11a,
        1,
        &[
            "dbt_statement: query q in a{{b.pietto: module path a{{b.pietto contains {{, which export-dbt does not write.",
        ],
    );
    let long = "a_name_that_is_long_enough_to_pass_the_dbt_limit";
    let r12 = case(
        &module(&format!("query {long}:\n    from rows\n    select id\n")),
        &[rows("m.pietto", ITEMS)],
        "shop",
    );
    refused(
        &r12,
        1,
        &[&format!(
            "dbt_statement: query {long} in m.pietto becomes model shop_{long}, which is longer than 51 bytes."
        )],
    );
}

#[test]
fn the_prefix_and_contract_rules_refuse_as_input_errors() {
    let query = "query q:\n    from rows\n    select id\n";
    let r7b = case(
        &module(query),
        &[rows("m.pietto", ("App", "items"))],
        "shop",
    );
    refused(
        &r7b,
        2,
        &["dbt_input: source name shop_App is not a lowercase snake-case name."],
    );
    let r8b = case(
        &module(query),
        &[source(
            "m.pietto",
            "rows",
            ("app", "my items"),
            &[("id", "X", INT8), ("name", "x", TEXT)],
        )],
        "shop",
    );
    refused(
        &r8b,
        2,
        &[
            "dbt_input: relation app.my items is not an ASCII identifier.",
            "dbt_input: column app.my items.x equals app.my items.X under case folding.",
        ],
    );
    // R11b; R5 sees the opener the namespace puts into the SQL.
    let r11b = case(
        &module(query),
        &[rows("m.pietto", ("a{%b", "items"))],
        "shop",
    );
    refused(
        &r11b,
        2,
        &[
            "dbt_input: source name shop_a{%b is not a lowercase snake-case name.",
            "dbt_input: namespace a{%b is not an ASCII identifier.",
            "dbt_input: namespace a{%b contains {%, which export-dbt does not write.",
            "dbt_statement: query q in m.pietto has a Jinja opener in its SQL.",
        ],
    );
}

#[test]
fn a_read_table_checks_all_its_contract_columns_in_contract_order() {
    if !writable() {
        return;
    }
    let modules = [
        (
            "a.pietto",
            format!("{SHAPE}\nquery q:\n    from rows\n    select id\n"),
        ),
        ("b.pietto", SHAPE.to_owned()),
    ];
    let read = rows("a.pietto", ITEMS);
    let alias = |relation| {
        source(
            "b.pietto",
            "rows",
            relation,
            &[("id", "ID", INT8), ("name", "n{%", TEXT)],
        )
    };
    let invalid = "dbt_input: column app.items.n{% is not an ASCII identifier.";
    let opener = "dbt_input: column app.items.n{% contains {%, which export-dbt does not write.";
    refused(
        &case(&modules, &[read.clone(), alias(ITEMS)], "shop"),
        2,
        &[
            "dbt_input: column app.items.ID equals app.items.id under case folding.",
            invalid,
            opener,
        ],
    );
    refused(
        &case(&modules, &[alias(ITEMS), read.clone()], "shop"),
        2,
        &[
            invalid,
            "dbt_input: column app.items.id equals app.items.ID under case folding.",
            opener,
        ],
    );
    // Repeating an exact column is harmless. An unread table is a separate scope.
    for other in [
        rows("b.pietto", ITEMS),
        alias(("app", "other")),
        alias(("other", "items")),
    ] {
        let run = case(&modules, &[other, read.clone()], "shop");
        assert_eq!((run.exit, run.stderr.as_str()), (0, ""));
        assert!(run.stdout.ends_with("1 model, 1 source table.\n"));
    }
}

#[test]
fn refusals_come_by_origin_then_authority_then_rule() {
    let run = case(
        &[
            (
                "a.pietto",
                format!(
                    "{SHAPE}\nquery q:\n    from rows\n    select id\n    order by name\n\nquery Bad:\n    from rows\n    select Id = id, ID = name\n"
                ),
            ),
            (
                "b.pietto",
                format!("{SHAPE}\nquery q:\n    from rows\n    select name\n"),
            ),
        ],
        &[
            rows("a.pietto", ("a{%b", "items")),
            rows("b.pietto", ("a{%b", "items")),
        ],
        "Shop",
    );
    let platform_first = ["dbt_input: prefix Shop is not a lowercase snake-case name."];
    if !writable() {
        refused(&run, 2, &platform_first);
        return;
    }
    refused(
        &run,
        2,
        &[
            platform_first[0],
            "dbt_input: source name Shop_a{%b is not a lowercase snake-case name.",
            "dbt_input: namespace a{%b is not an ASCII identifier.",
            "dbt_input: namespace a{%b contains {%, which export-dbt does not write.",
            "dbt_statement: query q in a.pietto orders by a key that is not exactly one of its output columns, which a dbt model cannot name.",
            "dbt_statement: query q in a.pietto has a Jinja opener in its SQL.",
            "dbt_statement: query q in a.pietto becomes model Shop_q, which is not a lowercase snake-case name.",
            "dbt_statement: query q in a.pietto, query q in b.pietto all become model Shop_q.",
            "dbt_statement: query Bad in a.pietto has a Jinja opener in its SQL.",
            "dbt_statement: query Bad in a.pietto becomes model Shop_Bad, which is not a lowercase snake-case name.",
            "dbt_statement: query Bad in a.pietto has labels Id and ID, equal under case folding.",
            "dbt_statement: query q in b.pietto has a Jinja opener in its SQL.",
            "dbt_statement: query q in b.pietto becomes model Shop_q, which is not a lowercase snake-case name.",
        ],
    );
}

#[test]
fn the_pipelines_own_failures_keep_their_presentation() {
    // A statement that is not VERIFIED prints the batch's text presentation, exit by status.
    let nullable = INT8.replace(r#""nullable":false"#, r#""nullable":true"#);
    let blocked = case(
        &module("query q:\n    from rows\n    select id\n"),
        &[source(
            "m.pietto",
            "rows",
            ITEMS,
            &[("id", "id", &nullable), ("name", "name", TEXT)],
        )],
        "shop",
    );
    refused(
        &blocked,
        1,
        &[
            "pietto.sql-emission.v1 BLOCKED",
            "blocker PIE-B1002 REPRESENTATION: contract_nullability_mismatch (m.pietto:2:5)\n  hint: Use an expression whose result fits its actual source carrier, logical type and nullability. Keep unsupported expressions in check/plan; changing the contract or forcing a cast does not establish that proof.",
        ],
    );
    let selector = export(
        &fixture("project"),
        "shop",
        Some("missing"),
        MAX_BATCH_BYTES,
    );
    refused(
        &selector,
        2,
        &[
            "pietto.sql-emission.v1 INPUT_REJECTED",
            "error emission_selector: No project owner matches the supplied selectors.",
        ],
    );
    if !writable() {
        return;
    }
    // An existing DIR is refused before the project is read, after the prefix's refusals.
    let existing = scratch();
    let shown = PyStr::from(existing.to_str().expect("UTF-8"));
    let result = _export_dbt_at(
        &ExportRequest {
            model_checks: false,
            project: &PyStr::from(fixture("project").to_str().expect("UTF-8")),
            contract: &PyStr::from("contract.json"),
            settings: &[],
            prefix: &PyStr::from("Shop"),
            output: (&shown, &existing),
            module: None,
            kind: None,
            name: None,
        },
        Version::ANCHOR,
        MAX_BATCH_BYTES,
    );
    assert_eq!(result.exit_code, 2);
    assert_eq!(
        result.stderr.as_str(),
        Some(
            "pietto export-dbt: error: dbt_input: prefix Shop is not a lowercase snake-case name.\npietto.sql-emission.v1 INPUT_REJECTED\nerror output_path: Output directory must not already exist.\n"
        )
    );
    assert!(std::fs::read_dir(&existing).expect("dir").next().is_none());
}

#[test]
fn an_ordered_or_limited_statement_records_its_keys() {
    if !writable() {
        return;
    }
    let models = |run: &Run| {
        std::fs::read_to_string(run.out.join("models/_pietto_models.yml")).expect("models")
    };
    let limited = case(
        &module("query l:\n    from rows\n    select id, name\n    limit 3\n"),
        &[rows("m.pietto", ITEMS)],
        "shop",
    );
    assert!(models(&limited).contains("  - name: \"shop_l\"\n    description: \"Rows of the Pietto-verified SQL. Which rows the LIMIT keeps is PostgreSQL's choice at each build.\"\n"));
    assert!(models(&limited).contains("          order_by: []\n"));
    // Keys through a renamed output, an aggregate, a let and a GROUP BY key.
    for (body, keys) in [
        (
            "select n = name, id\n    order by name, id desc",
            [("n", "asc", "last"), ("id", "desc", "first")],
        ),
        (
            "select opposite = -id, name\n    order by opposite desc, name",
            [("opposite", "desc", "first"), ("name", "asc", "last")],
        ),
        (
            "group by name\n    select name, total = count()\n    order by total desc, name",
            [("total", "desc", "first"), ("name", "asc", "last")],
        ),
        (
            "let t = id * 2\n    select t, name\n    order by t desc, name",
            [("t", "desc", "first"), ("name", "asc", "last")],
        ),
    ] {
        let run = case(
            &module(&format!("query q:\n    from rows\n    {body}\n")),
            &[rows("m.pietto", ITEMS)],
            "shop",
        );
        assert_eq!(run.exit, 0, "{body}: {}", run.stderr);
        let mut want = String::from("          order_by:\n");
        for (column, direction, nulls) in keys {
            want.push_str(&format!("            - column: \"{column}\"\n              direction: \"{direction}\"\n              nulls: \"{nulls}\"\n"));
        }
        assert!(models(&run).contains(&want), "{body}: {}", models(&run));
    }
}

#[test]
fn the_name_character_and_type_rules() {
    for name in ["a", "a1", "a_b", "shop_orders_by_day", "x9_y8"] {
        assert!(dbt::snake_case(name), "{name}");
    }
    for name in ["", "A", "1a", "_a", "a_", "a__b", "a-b", "aB", "é"] {
        assert!(!dbt::snake_case(name), "{name}");
    }
    for name in ["a", "_a", "Id", "a1_B"] {
        assert!(dbt::ascii_identifier(name), "{name}");
    }
    for name in ["", "1a", "a b", "é", "a-b", "a.b"] {
        assert!(!dbt::ascii_identifier(name), "{name}");
    }
    let class = |points: &[u32]| {
        dbt::refused_class(&PyStr::from_code_points(points.iter().copied()).expect("points"))
    };
    for point in [
        0x00, 0x09, 0x0a, 0x1f, 0x7f, 0x80, 0x85, 0x9f, 0x2028, 0x2029, 0xfeff, 0xfffe, 0xffff,
        0xd800, 0xdcff,
    ] {
        assert_eq!(
            class(&[0x61, point]),
            Some(format!("U+{point:04X}")),
            "{point:x}"
        );
    }
    for (opener, text) in [("{{", "{{"), ("{%", "{%"), ("{#", "{#")] {
        let points: Vec<u32> = format!("a{opener}b").chars().map(u32::from).collect();
        assert_eq!(class(&points), Some(text.to_owned()));
        assert!(dbt::jinja_opener(format!("x {opener} y").as_bytes()));
    }
    for fine in [
        "a{b",
        "{",
        "}}",
        "%}",
        "#{",
        "a b",
        "é",
        "\u{a0}",
        "\u{fffd}",
        "\u{10000}",
    ] {
        let points: Vec<u32> = fine.chars().map(u32::from).collect();
        assert_eq!(class(&points), None, "{fine:?}");
    }
    for sql in ["{ {", "}}", "{", "E'\\173\\173'", "#{%"] {
        assert_eq!(
            dbt::jinja_opener(sql.as_bytes()),
            sql.contains("{%"),
            "{sql:?}"
        );
    }
    let representation = |storage: &str| {
        loads(
            &PyStr::from(format!(r#"{{"storage":{storage}}}"#)),
            &mut Hooks::default(),
        )
        .expect("json")
    };
    for (storage, data_type) in [
        (r#"{"kind":"pg_int2"}"#, Ok("smallint")),
        (r#"{"kind":"pg_int4"}"#, Ok("integer")),
        (r#"{"kind":"pg_int8"}"#, Ok("bigint")),
        (r#"{"kind":"pg_bool"}"#, Ok("boolean")),
        (r#"{"kind":"pg_text"}"#, Ok("text")),
        (r#"{"kind":"pg_float8"}"#, Ok("double precision")),
        (
            r#"{"kind":"pg_numeric","precision":12,"scale":2}"#,
            Ok("numeric(12,2)"),
        ),
        (
            r#"{"kind":"pg_timestamp","fractional_seconds":6}"#,
            Ok("timestamp without time zone"),
        ),
        (r#"{"kind":"pg_date"}"#, Ok("date")),
        (r#"{"kind":"pg_uuid"}"#, Err("pg_uuid")),
    ] {
        let want = data_type.map(str::to_owned).map_err(str::to_owned);
        assert_eq!(dbt::data_type(&representation(storage)), want, "{storage}");
    }
    let keys = [
        ("a".to_owned(), "desc".to_owned()),
        ("b".to_owned(), "asc".to_owned()),
    ];
    assert_eq!(dbt::description(&[], false, false), None);
    assert_eq!(
        dbt::description(&keys, false, false).as_deref(),
        Some(
            "Rows of the Pietto-verified SQL. Order by a desc, then b asc to read them in its order; rows equal on every key have no promised order."
        )
    );
    assert_eq!(
        dbt::description(&keys[..1], true, true).as_deref(),
        Some(
            "Rows of the Pietto-verified SQL. Order by a desc to read them in its order, comparing text keys in the C collation; rows equal on every key have no promised order, and which tied rows the LIMIT keeps is PostgreSQL's choice."
        )
    );
}

fn get<'v>(value: &'v Value, name: &str) -> &'v Value {
    let Value::Object(pairs) = value else {
        panic!("not an object")
    };
    (pairs.iter())
        .find(|(key, _)| *key == Key::Str(PyStr::from(name)))
        .map(|(_, v)| v)
        .unwrap_or_else(|| panic!("no {name}"))
}

fn text(value: &Value) -> &str {
    let Value::Str(text) = value else {
        panic!("not a string")
    };
    text.as_str().expect("UTF-8")
}

fn int(value: &Value) -> usize {
    let Value::Int(number) = value else {
        panic!("not an int")
    };
    number.decimal_unlimited().parse().expect("offset")
}

/// The relation pairs the document's ranges name, as `""`-unquoted identifiers.
fn ranged_relations(document: &Value) -> BTreeSet<(String, String)> {
    let sql = text(get(document, "sql")).as_bytes();
    let Value::Array(ranges) = get(document, "ranges") else {
        panic!("ranges")
    };
    let name = |range: &Value| {
        let quoted = std::str::from_utf8(&sql[int(get(range, "start"))..int(get(range, "end"))])
            .expect("UTF-8");
        quoted[1..quoted.len() - 1].replace("\"\"", "\"")
    };
    let roles = ["", "join_", "set_", "in_", "scalar_", "exists_"];
    let mut found = BTreeSet::new();
    let mut namespace = None;
    for range in ranges
        .iter()
        .filter(|range| text(get(range, "kind")) == "identifier")
    {
        let role = text(get(range, "role"));
        if roles.iter().any(|r| role == format!("{r}namespace")) {
            namespace = Some(name(range));
        } else if roles.iter().any(|r| role == format!("{r}relation")) {
            found.insert((namespace.take().expect("a namespace first"), name(range)));
        }
    }
    found
}

#[test]
fn every_verified_postgres_fixture_becomes_its_model_file() {
    let mut checked = 0;
    for fixture in ["forge_l5fx_emit", "forge_l5fp_emit1"] {
        for record in crate::forge::records(fixture) {
            let contract = loads(
                &PyStr::from(record.contract.as_str()),
                &mut Hooks::default(),
            );
            let postgres = contract.ok().is_some_and(|c| {
                matches!(&c, Value::Object(pairs) if pairs.iter().any(|(k, v)| *k == Key::Str(PyStr::from("target")) && text(get(v, "family")) == "postgres"))
            });
            if !postgres {
                continue;
            }
            let case = crate::forge::build_case(&record);
            if case.outcome.status != "VERIFIED" {
                continue;
            }
            let id = format!("{} call {}", record.test, record.call);
            let model = dbt::model(&case.outcome);
            let document = serialize_project_sql_emission(&case.outcome).expect("document");
            let document = loads(
                &PyStr::from(std::str::from_utf8(&document).expect("UTF-8")),
                &mut Hooks::default(),
            )
            .expect("json");
            let reads: BTreeSet<_> = model
                .read_columns
                .iter()
                .map(|(relation, _)| relation.clone())
                .collect();
            let named: BTreeSet<_> = model
                .reads
                .clone()
                .unwrap_or_else(|| panic!("{id}: R6"))
                .into_iter()
                .collect();
            assert_eq!(named, reads, "{id}: the plan's reads");
            assert_eq!(reads, ranged_relations(&document), "{id}: the ranges");
            // The file: one line per read in SQL order, then the VERIFIED SQL byte for byte.
            let ordered = model.reads.as_deref().expect("R6 passed");
            let lines: String = (ordered.iter())
                .map(|(n, r)| format!("-- depends_on: {{{{ source('p_{n}', '{r}') }}}}\n"))
                .collect();
            let file = dbt::model_file("p", &model).expect("R6 passed");
            let sql = format!("{}\n", text(get(&document, "sql")));
            assert_eq!(file, [lines.as_bytes(), sql.as_bytes()].concat(), "{id}");
            checked += 1;
        }
    }
    assert!(
        checked >= 150,
        "only {checked} VERIFIED PostgreSQL fixtures"
    );
}

#[test]
fn selected_model_dependencies_and_data_tests_preserve_the_verified_body() {
    if !writable() {
        return;
    }
    let modules = module(
        "table items:\n    from rows\n    select id, name\n\nquery summary:\n    from items\n    select id, name\n\nquery counts:\n    from rows\n    group by id\n    select k = id, n = count()\n",
    );
    let root = project(&modules, &[rows("m.pietto", ITEMS)]);
    let plain = export(&root, "sales", None, MAX_BATCH_BYTES);
    let reviewed = export_with_checks(&root, "sales", None, MAX_BATCH_BYTES, true);
    for run in [&plain, &reviewed] {
        assert_eq!(run.exit, 0, "{}", run.stderr);
    }
    let read =
        |run: &Run, name: &str| std::fs::read_to_string(run.out.join("models").join(name)).unwrap();
    let base = read(&plain, "sales_summary.sql");
    assert_eq!(
        read(&reviewed, "sales_summary.sql"),
        format!("-- depends_on: {{{{ ref('sales_items') }}}}\n{base}")
    );
    assert_eq!(
        read(&plain, "sales_counts.sql"),
        read(&reviewed, "sales_counts.sql")
    );
    assert!(!read(&plain, "_pietto_models.yml").contains("data_tests"));
    let yaml = read(&reviewed, "_pietto_models.yml");
    assert_eq!(yaml.matches(" - not_null\n").count(), 6, "{yaml}");
    assert_eq!(yaml.matches(" - unique\n").count(), 1, "{yaml}");
    assert!(yaml.contains("name: \"k\"\n        quote: true\n        data_type: \"bigint\"\n        data_tests:\n          - not_null\n          - unique\n"));
    let alone = export_with_checks(&root, "sales", Some("summary"), MAX_BATCH_BYTES, true);
    assert_eq!(read(&alone, "sales_summary.sql"), base);
    let small = export_with_checks(&root, "sales", None, 1, true);
    assert_ne!(small.exit, 0);
    assert!(!small.out.exists());
}

#[test]
fn model_checks_follow_expression_reads_and_only_reachable_local_relations() {
    if !writable() {
        return;
    }
    let modules = module(
        "table items:
    from rows
    select id, name

query watched:
    from rows
    where exists items
    select id

query threshold:
    from rows
    select floor_id = min(id)

query other_report:
    let picked:
        from items
        select id
    from picked
    select id

query report:
    let picked:
        from watched
        select id
    let narrowed:
        from picked
        where id >= scalar threshold.floor_id
        select id
    from rows
    where id in narrowed and exists watched
    select id
",
    );
    let root = project(&modules, &[rows("m.pietto", ITEMS)]);
    let plain = export(&root, "sales", None, MAX_BATCH_BYTES);
    let checked = export_with_checks(&root, "sales", None, MAX_BATCH_BYTES, true);
    let alone = export_with_checks(&root, "sales", Some("report"), MAX_BATCH_BYTES, true);
    for run in [&plain, &checked, &alone] {
        assert_eq!(run.exit, 0, "{}", run.stderr);
    }
    let read = |run: &Run, name: &str| {
        std::fs::read_to_string(run.out.join(format!("models/sales_{name}.sql"))).unwrap()
    };
    for name in ["watched", "other_report"] {
        assert_eq!(
            read(&checked, name),
            "-- depends_on: {{ ref('sales_items') }}\n".to_owned() + &read(&plain, name)
        );
    }
    let body = read(&plain, "report");
    assert_eq!(
        read(&checked, "report"),
        "-- depends_on: {{ ref('sales_watched') }}\n-- depends_on: {{ ref('sales_threshold') }}\n"
            .to_owned()
            + &body
    );
    assert_eq!(read(&alone, "report"), body);
    assert!(!alone.out.join("models/sales_watched.sql").exists());
}

#[test]
fn model_checks_use_output_nullability_and_only_single_column_group_keys() {
    if !writable() {
        return;
    }
    let modules = module(
        "query joined:
    from rows
    let other = rows
    left join other on rows.id == other.id
    select kept = rows.id, optional_id = other.id

query composite:
    from rows
    group by:
        id
        name
    select id, name, n = count()

query repeated:
    from rows
    group by id
    select first_id = id, second_id = id, n = count()
",
    );
    let root = project(&modules, &[rows("m.pietto", ITEMS)]);
    let run = export_with_checks(&root, "sales", None, MAX_BATCH_BYTES, true);
    assert_eq!(run.exit, 0, "{}", run.stderr);
    let yaml = std::fs::read_to_string(run.out.join("models/_pietto_models.yml")).unwrap();
    let model = |name: &str| {
        yaml.split_once(&format!("  - name: \"sales_{name}\""))
            .unwrap()
            .1
            .split("\n  - name:")
            .next()
            .unwrap()
    };
    let joined = model("joined");
    let (kept, optional) = joined.split_once("name: \"optional_id\"").unwrap();
    assert!(kept.contains("- not_null"), "{joined}");
    assert!(!optional.contains("data_tests"), "{joined}");
    assert!(!model("composite").contains("- unique"), "{yaml}");
    assert_eq!(model("repeated").matches("- unique").count(), 2, "{yaml}");
}
