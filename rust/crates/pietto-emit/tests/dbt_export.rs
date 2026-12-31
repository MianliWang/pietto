//! `pietto export-dbt` (Phase84 X03; `docs/spec/dbt-export-v1.md`): the exporter as the CLI
//! runs it (`_export_dbt_at`) over projects laid out here, its rules as plain functions, and
//! every PostgreSQL VERIFIED emission of the forge fixtures turned into a model file.

use crate::export_cases::{
    INT8, ITEMS, SHAPE, TEXT, covered_modules, fixture, module, project, rows, scratch, source,
    two_modules,
};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use pietto_argparse::Version;
use pietto_emit::_project::project_dbt_export::{
    self as dbt, _export_dbt_at, ExportRequest, TREE_LIMIT,
};
use pietto_emit::_project::project_sql_emission::serialize_project_sql_emission;
use pietto_emit::_project::project_sql_emission_cli::{MAX_BATCH_BYTES, run_project_emit_sql};
use pietto_plan::_project::project_sql_plan::ANALYSIS_BUNDLE_CHECK;
use pietto_project_base::_project::project_verification_scope::audit::audited;
use pyvalue::PyStr;
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};

const PLATFORM: &str = "pietto.sql-emission.v1 INPUT_REJECTED\nerror batch_output_platform: Safe directory output requires Windows with CPython 3.12.4 or later or a supported Linux filesystem; name a directory there.\n";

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
    export_with(root, prefix, name, limit, &[])
}

fn export_with_checks(
    root: &Path,
    prefix: &str,
    name: Option<&str>,
    limit: usize,
    model_checks: bool,
) -> Run {
    let options: &[&str] = if model_checks {
        &["--model-checks"]
    } else {
        &[]
    };
    export_with(root, prefix, name, limit, options)
}

fn data_tests(root: &Path, prefix: &str, name: Option<&str>) -> Run {
    export_with(root, prefix, name, MAX_BATCH_BYTES, &["--data-tests"])
}

fn export_with(
    root: &Path,
    prefix: &str,
    name: Option<&str>,
    limit: usize,
    options: &[&str],
) -> Run {
    let parent = scratch();
    // A legal 255-byte data test name takes the whole path beyond MAX_PATH.
    // Use the verbatim prefix for that export on Windows.
    let parent = if cfg!(windows) && options.contains(&"--data-tests") {
        parent.canonicalize().expect("scratch directory")
    } else {
        parent
    };
    let out = parent.join("out");
    let shown = PyStr::from(out.to_str().expect("UTF-8"));
    let name = name.map(PyStr::from);
    let value = |option: &str| {
        let at = options.iter().position(|found| *found == option)?;
        Some(options[at + 1])
    };
    let module = value("--module").map(PyStr::from);
    let result = _export_dbt_at(
        &ExportRequest {
            report: None,
            model_checks: options.contains(&"--model-checks"),
            data_tests: options.contains(&"--data-tests"),
            lineage: options.contains(&"--lineage"),
            project: &PyStr::from(root.to_str().expect("UTF-8")),
            contract: &PyStr::from("contract.json"),
            settings: &[],
            prefix: &PyStr::from(prefix),
            output: (&shown, &out),
            module: module.as_ref(),
            kind: value("--kind"),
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
    let root = project(&module(query), &[rows("m.pietto", ITEMS)]);
    for prefix in ["env_var", "dbt", "dbt_postgres"] {
        refused(
            &export(&root, prefix, None, MAX_BATCH_BYTES),
            2,
            &[&format!("dbt_input: prefix {prefix} is reserved by dbt.")],
        );
    }
    if writable() {
        for prefix in ["source_report", "dbt_postgres_2"] {
            let run = export(&root, prefix, None, MAX_BATCH_BYTES);
            assert_eq!(run.exit, 0, "{}", run.stderr);
            assert!(run.out.join(format!("models/{prefix}_q.sql")).is_file());
        }
    }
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
            "blocker PIE-B1002 REPRESENTATION: contract_nullability_mismatch (m.pietto:2:5)\n  hint: Set \"nullable\" of this field in the emission contract to true where its shape says `| None`, and to false where it does not. If the column can hold None and the shape does not say so, add `| None` to the field of the shape. `pietto contract draft --replace NAME` writes the entry of a source again.",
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
            report: None,
            model_checks: false,
            data_tests: false,
            lineage: false,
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
        &module("query l:\n    from rows\n    select id, name\n    limit 0\n"),
        &[rows("m.pietto", ITEMS)],
        "shop",
    );
    assert!(models(&limited).contains("  - name: \"shop_l\"\n    config:"));
    assert!(models(&limited).contains("          order_by: []\n"));
    // Keys through a renamed output, an aggregate, a let and a GROUP BY key.
    for (body, keys) in [
        (
            "select n = name, id\n    order by name, id desc",
            [("n", "asc", "last"), ("id", "desc", "last")],
        ),
        (
            "select opposite = -id, name\n    order by opposite desc, name",
            [("opposite", "desc", "last"), ("name", "asc", "last")],
        ),
        (
            "group by name\n    select name, total = count()\n    order by total desc, name",
            [("total", "desc", "last"), ("name", "asc", "last")],
        ),
        (
            "let t = id * 2\n    select t, name\n    order by t desc nulls first, name",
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
            &PyStr::from(format!(
                r#"{{"storage":{storage},"domain":{{"precision":20,"scale":4}}}}"#
            )),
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
            r#"{"kind":"pg_numeric","precision":null,"scale":null}"#,
            Ok("numeric(20,4)"),
        ),
        (
            r#"{"kind":"pg_timestamp","fractional_seconds":6}"#,
            Ok("timestamp without time zone"),
        ),
        (
            r#"{"kind":"pg_timestamptz","fractional_seconds":3}"#,
            Ok("timestamp with time zone"),
        ),
        (r#"{"kind":"pg_date"}"#, Ok("date")),
        (r#"{"kind":"pg_uuid"}"#, Err("pg_uuid")),
    ] {
        let want = data_type.map(str::to_owned).map_err(str::to_owned);
        assert_eq!(dbt::data_type(&representation(storage)), want, "{storage}");
    }
    let keys = ["a desc nulls last".to_owned(), "b asc".to_owned()];
    assert_eq!(dbt::description(&[], false), None);
    assert_eq!(
        dbt::description(&keys, false).as_deref(),
        Some(
            "Rows of the Pietto-verified SQL. Order by a desc nulls last, then b asc to read them in its order; rows equal on every key have no promised order."
        )
    );
    assert_eq!(
        dbt::description(&keys[..1], true).as_deref(),
        Some(
            "Rows of the Pietto-verified SQL. Order by a desc nulls last to read them in its order, comparing text keys in the C collation; rows equal on every key have no promised order."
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
fn lineage_adds_only_what_each_model_column_reads() {
    if !writable() {
        return;
    }
    let run = export_with(
        &fixture("project"),
        "shop",
        None,
        MAX_BATCH_BYTES,
        &["--lineage"],
    );
    assert_eq!((run.exit, run.stderr.as_str()), (0, ""));
    let mut golden = tree(&fixture("golden"));
    for (path, data) in &mut golden {
        if path == "models/_pietto_models.yml" {
            *data = std::fs::read(fixture("golden_lineage_models.yml")).expect("golden");
        }
    }
    let written = tree(&run.out);
    assert_eq!(written.len(), golden.len());
    for ((path, data), (golden_path, want)) in written.iter().zip(&golden) {
        assert_eq!(path, golden_path);
        assert_eq!(
            String::from_utf8_lossy(data),
            String::from_utf8_lossy(want),
            "{path}"
        );
    }
}

#[test]
fn lineage_reaches_the_source_fields_of_other_modules() {
    if !writable() {
        return;
    }
    let (modules, sources) = two_modules("base.pietto");
    let root = project(&modules, &sources);
    let run = export_with(
        &root,
        "shop",
        None,
        MAX_BATCH_BYTES,
        &["--model-checks", "--lineage"],
    );
    assert_eq!((run.exit, run.stderr.as_str()), (0, ""));
    let yaml = std::fs::read_to_string(run.out.join("models/_pietto_models.yml")).unwrap();
    let column = |name: &str| {
        let (_, column) = yaml
            .split_once(&format!("      - name: \"{name}\"\n"))
            .unwrap();
        let end = column.find("\n  - name: ").unwrap_or(column.len());
        let column = &column[..end];
        let (_, column) = column.split_once("        config:\n").expect(name);
        // The model checks' tests come after it.
        let column = column.split("      - name: ").next().unwrap();
        let column = column.split("\n        data_tests:").next().unwrap();
        column.trim_end().to_owned()
    };
    let read = |field: &str, how: &str| {
        format!(
            "\n                  - module: \"base.pietto\"\n                    source: \"rows\"\n                    field: \"{field}\"\n                    {how}"
        )
    };
    let lineage = |values: &str, rows: &str| {
        format!(
            "          meta:\n            pietto:\n              lineage:\n                values:{values}\n                rows:{rows}"
        )
    };
    // The WHERE is the statement's row role, not a column's: `explain --lineage` names it.
    for (name, values, rows) in [
        (
            "shown",
            read("name", "transform: \"rename\""),
            " []".to_owned(),
        ),
        // Two reads of one leaf with one transform are one entry.
        (
            "both",
            read("id", "transform: \"computed\""),
            " []".to_owned(),
        ),
        (
            "place",
            "\n                  - transform: \"window\"\n                    function: \"row_number\"".to_owned(),
            read("name", "role: \"window_partition\"")
                + &read("id", "role: \"window_order\"")
                + &read("name", "role: \"window_order\""),
        ),
        (
            "fixed",
            "\n                  - transform: \"literal\"".to_owned(),
            " []".to_owned(),
        ),
        (
            "label",
            read("name", "transform: \"rename\""),
            " []".to_owned(),
        ),
        (
            "total",
            read(
                "id",
                "transform: \"aggregate\"\n                    function: \"sum\"",
            ),
            " []".to_owned(),
        ),
    ] {
        assert_eq!(column(name), lineage(&values, &rows), "{name}");
    }
}

#[test]
fn a_lineage_module_path_that_dbt_would_render_is_refused() {
    let (modules, sources) = two_modules("a{{b.pietto");
    let root = project(&modules, &sources);
    let run =
        |options: &[&str]| export_with(&root, "shop", Some("report"), MAX_BATCH_BYTES, options);
    if writable() {
        assert_eq!(run(&[]).exit, 0);
    }
    refused(
        &run(&["--lineage"]),
        1,
        &[
            "dbt_statement: query report in m.pietto: module path a{{b.pietto contains {{, which export-dbt does not write.",
        ],
    );
}

#[test]
fn a_model_names_the_keys_and_the_checks_that_it_relies_on() {
    if !writable() {
        return;
    }
    let run = |checks, options: &[&str]| {
        let (modules, sources) = covered_modules(checks);
        export_with(
            &project(&modules, &sources),
            "shop",
            Some("joined"),
            MAX_BATCH_BYTES,
            options,
        )
    };
    let written = run("checks.pietto", &["--lineage"]);
    assert_eq!((written.exit, written.stderr.as_str()), (0, ""));
    let yaml = std::fs::read_to_string(written.out.join("models/_pietto_models.yml")).unwrap();
    let premise = |kind: &str, rule: &str, module: &str, proof: &str| {
        format!(
            "            - kind: \"{kind}\"\n              rule: \"{rule}\"\n              module: \"{module}\"\n              subject: \"rows\"\n              fields: [\"id\"]\n              proofs: [\"{proof}\"]\n"
        )
    };
    let premises = [
        "          order_by: []\n          premises:\n".to_owned(),
        premise("not_null", "rows.id.not_null", "base.pietto", "read"),
        premise("unique", "rows.row_key", "base.pietto", "fan_out"),
        premise("check", "matched", "checks.pietto", "row_preservation"),
        "    columns:\n".to_owned(),
    ];
    assert!(yaml.contains(&premises.concat()), "{yaml}");
    // A module that a premise alone names is judged as those of the columns are.
    assert_eq!(run("a{{b.pietto", &[]).exit, 0);
    refused(
        &run("a{{b.pietto", &["--lineage"]),
        1,
        &[
            "dbt_statement: query joined in m.pietto: module path a{{b.pietto contains {{, which export-dbt does not write.",
        ],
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

/// A model names no table that only a column without a reader reads: a scalar or an `any` of the
/// table that it selects from.
#[test]
fn a_model_leaves_out_the_source_of_a_column_that_nothing_reads() {
    if !writable() {
        return;
    }
    let modules = module(
        "source lines: Row = postgres.table(\"app.lines\")

table facts:
    let newest:
        capture rows
        from lines
        where lines.id >= rows.id
        select name, id
        order by id
        limit 1
    from rows
    select:
        id = rows.id
        name = rows.name
        last = scalar newest.name

table flagged:
    from rows
    select id, name, hit = any(l.name == rows.name for l in lines)

query names:
    from facts
    inner join flagged on facts.id == flagged.id
    select id = facts.id, name = flagged.name

query hits:
    from flagged
    select id, hit
",
    );
    let fields = [("id", "id", INT8), ("name", "name", TEXT)];
    let sources = [
        rows("m.pietto", ITEMS),
        source("m.pietto", "lines", ("app", "lines"), &fields),
    ];
    let run = export(&project(&modules, &sources), "sales", None, MAX_BATCH_BYTES);
    assert_eq!(run.exit, 0, "{}", run.stderr);
    for (name, lines) in [("names", false), ("hits", true)] {
        let path = run.out.join(format!("models/sales_{name}.sql"));
        let sql = std::fs::read_to_string(path).expect("model");
        let named = [
            sql.contains("source('sales_app', 'lines')"),
            sql.contains("\"lines\""),
        ];
        assert_eq!(named, [lines; 2], "{sql}");
    }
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
fn model_checks_follow_the_selected_input_of_generated_rows() {
    if !writable() {
        return;
    }
    let mut modules = module(
        "table kept:
    from rows
    select id

model kept:
    doubled = id * 2

query filtered:
    from kept
    where id > 1
    select id

export query filtered
",
    );
    modules.push((
        "report.pietto",
        "from \"m.pietto\" import query filtered as chosen

model chosen:
    tripled = sum(id * 3)

query report:
    from chosen
    select id
"
        .to_owned(),
    ));
    let sources = [rows("m.pietto", ITEMS)];
    let root = project(&modules, &sources);
    let plain = export(&root, "shop", None, MAX_BATCH_BYTES);
    let checked = export_with(
        &root,
        "shop",
        None,
        MAX_BATCH_BYTES,
        &["--model-checks", "--lineage"],
    );
    let read = |run: &Run, name: &str| {
        assert_eq!(run.exit, 0, "{}", run.stderr);
        std::fs::read_to_string(run.out.join(format!("models/{name}.sql"))).expect("model")
    };
    for (name, parent) in [
        ("shop__kept", "shop_kept"),
        ("shop_filtered", "shop_kept"),
        ("shop__chosen", "shop_filtered"),
        ("shop_report", "shop_filtered"),
    ] {
        let body = read(&plain, name);
        assert!(body.starts_with("-- depends_on: {{ source("), "{body}");
        assert_eq!(
            read(&checked, name),
            format!("-- depends_on: {{{{ ref('{parent}') }}}}\n{body}"),
            "{name}"
        );
    }
    // A selected declaration with the same name as the unselected input is unrelated.
    modules[1]
        .1
        .push_str("\nquery filtered:\n    from chosen\n    select id\n");
    let alone = export_with(
        &project(&modules, &sources),
        "shop",
        None,
        MAX_BATCH_BYTES,
        &["--model-checks", "--module", "report.pietto"],
    );
    assert_eq!(read(&alone, "shop_report"), read(&plain, "shop_report"));
    assert!(!alone.out.join("models/shop__chosen.sql").exists());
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

/// The files of an export as text.
fn texts(run: &Run) -> Vec<(String, String)> {
    assert_eq!((run.exit, run.stderr.as_str()), (0, ""));
    (tree(&run.out).into_iter())
        .map(|(path, data)| (path, String::from_utf8(data).expect("UTF-8")))
        .collect()
}

const SOURCES: &str = "models/_pietto_sources.yml";

#[test]
fn data_tests_add_the_rules_of_the_sources_and_the_declared_checks() {
    let root = fixture("data_tests/project");
    let run = data_tests(&root, "shop", None);
    if !writable() {
        assert_eq!((run.exit, run.stderr.as_str()), (2, PLATFORM));
        return;
    }
    let written = texts(&run);
    let golden = (tree(&fixture("data_tests/golden")).into_iter())
        .map(|(path, data)| (path, String::from_utf8(data).expect("UTF-8")))
        .collect::<Vec<_>>();
    assert_eq!(written, golden);
    let again = texts(&data_tests(&root, "shop", None));
    assert_eq!(again, written, "two runs, one tree");
    // The option adds the files of `tests/`, and nothing else: dbt's own tests would follow a source
    // of the user's project to another table.
    let plain = texts(&export(&root, "shop", None, MAX_BATCH_BYTES));
    let kept = (written.iter()).filter(|(path, _)| !path.starts_with("tests/"));
    assert!(kept.eq(&plain));

    // Each rule that `emit-sql --all --kind check` writes has one file, with its rows statement.
    let checks = |select: &[&str]| {
        let mut arguments = vec!["--project", root.to_str().expect("UTF-8"), "--all"];
        arguments.extend(["--kind", "check", "--dialect", "postgres"]);
        arguments.extend(["--emission-contract", "contract.json"]);
        arguments.extend(select);
        let arguments: Vec<_> = arguments.into_iter().map(PyStr::from).collect();
        let batch = run_project_emit_sql(&arguments).expect("no UnicodeEncodeError");
        let batch = String::from_utf8(batch.stdout.clone()).expect("UTF-8");
        loads(&PyStr::from(batch), &mut Hooks::default()).expect("JSON")
    };
    let batch = checks(&[]);
    let Value::Array(items) = get(&batch, "items") else {
        panic!("items")
    };
    let mut files = BTreeSet::new();
    let mut kinds = BTreeSet::new();
    for item in items {
        let Value::Array(checks) = get(get(item, "document"), "checks") else {
            panic!("checks")
        };
        let (kind, name) = (text(get(&checks[0], "kind")), text(get(&checks[0], "name")));
        let path = format!("tests/shop__{name}.sql");
        let (_, file) = (written.iter().find(|(found, _)| *found == path)).expect("a file");
        let (first, rows) = file.split_once('\n').expect("a line for the source");
        assert!(first.starts_with("-- depends_on: {{ source('shop_sales', "));
        assert_eq!(rows, format!("{}\n", text(get(&checks[0], "rows_sql"))));
        files.insert(format!("\"{name}\""));
        kinds.insert(kind.to_owned());
    }
    assert!(["check", "not_null", "unique"].map(|kind| kinds.contains(kind)) == [true; 3]);
    let tests = written
        .iter()
        .filter(|(path, _)| path.starts_with("tests/"));
    // One file is of the collation that `spend` groups by, as the checks of that table have it.
    assert_eq!(tests.count(), files.len() + 1);
    let spend = checks(&["--name", "spend"]);
    let Value::Array(items) = get(&spend, "items") else {
        panic!("items")
    };
    let Value::Array(relied) = get(get(&items[0], "document"), "checks") else {
        panic!("checks")
    };
    let collation = relied.last().expect("a collation");
    assert_eq!(text(get(collation, "name")), "customers.region.collation");
    let path = "tests/shop__customers.region.collation.sql";
    let (_, file) = (written.iter().find(|(found, _)| found == path)).expect("a file");
    let rows = text(get(collation, "rows_sql"));
    let line = "-- depends_on: {{ source('shop_sales', 'customers') }}";
    assert_eq!(*file, format!("{line}\n{rows}\n"));

    // The rules that `--lineage` gives the models are among them.
    let both = export_with(
        &root,
        "shop",
        None,
        MAX_BATCH_BYTES,
        &["--data-tests", "--lineage"],
    );
    let both = texts(&both);
    let models = "models/_pietto_models.yml";
    for ((path, data), (_, tested)) in both.iter().zip(&written) {
        assert_eq!(data == tested, path != models, "{path}");
    }
    let (_, models) = both
        .iter()
        .find(|(path, _)| path == models)
        .expect("models");
    let rules: BTreeSet<&str> = (models.lines())
        .filter_map(|line| line.trim().strip_prefix("rule: "))
        .collect();
    assert_eq!(
        rules,
        BTreeSet::from([
            "\"customers.customer_key\"",
            "\"customers.id.not_null\"",
            "\"lines.customer_id.not_null\"",
            "\"lines.line_key\"",
            "\"lines.line_no.not_null\"",
            "\"lines.order_id.not_null\"",
            "\"lines.placed_on.not_null\"",
            "\"rates.customer_id.not_null\"",
            "\"rates.rate.not_null\"",
            "\"rates.rate_key\"",
            "\"rates.since.not_null\"",
        ])
    );
    assert!(rules.iter().all(|rule| files.contains(*rule)), "{rules:?}");
}

/// The package's owners share one check of their analysis, and the tests one for each analysis that
/// holds their queries: the declared checks' and the implied rules'.
#[test]
fn the_tests_of_a_package_check_each_analysis_once() {
    if !writable() {
        return;
    }
    let (run, audit) = audited(|| data_tests(&fixture("data_tests/project"), "shop", None));
    assert_eq!((run.exit, run.stderr.as_str()), (0, ""));
    assert!(audit.divergences.is_empty(), "{audit:?}");
    let checks = (audit.calls.iter()).filter(|&&call| call == (ANALYSIS_BUNDLE_CHECK, false));
    assert_eq!(checks.count(), 3);
}

/// Neither the order of the declarations nor that of the SQL chooses the table whose models wait
/// for a check over a query: it is the one that the query's rows come from.
#[test]
fn a_check_over_a_query_belongs_to_the_table_of_its_from() {
    if !writable() {
        return;
    }
    let (int, shape) = (whole(INT8), "shape Row:\n    id: Int\n    qty: Int\n");
    let bodies = [
        (
            "joined",
            "    from items\n    inner join orders on items.id == orders.id\n    select qty = items.qty\n",
        ),
        // The SQL writes a `let` before the relation that reads it.
        (
            "known",
            "    let some:\n        from orders\n        select id\n    from items\n    where id in some\n    select qty\n",
        ),
        (
            "deeper",
            "    let some:\n        from orders\n        select id\n    from known\n    inner join some on known.qty == some.id\n    select qty\n",
        ),
        // A relation without a table has no models that wait.
        (
            "constant",
            "    let some:\n        values(id: Int):\n            1\n    from some\n    inner join items on some.id == items.id\n    inner join orders on some.id == orders.id\n    select qty = items.qty\n",
        ),
    ];
    for declared in [["items", "orders"], ["orders", "items"]] {
        let mut module = shape.to_owned();
        for name in declared {
            module.push_str(&format!(
                "\nsource {name}: Row = postgres.table(\"app.{name}\")\n"
            ));
        }
        for (name, body) in bodies {
            module.push_str(&format!(
                "\nquery {name}:\n{body}\ncheck {name}_positive:\n    from {name}\n    ensure qty > 0\n"
            ));
        }
        let fields = [("id", "id", int.as_str()), ("qty", "qty", &int)];
        let sources = declared.map(|name| source("m.pietto", name, ("app", name), &fields));
        let written = texts(&data_tests(
            &project(&[("m.pietto", module)], &sources),
            "shop",
            None,
        ));
        for (name, _) in bodies {
            let path = format!("tests/shop__{name}_positive.sql");
            let (_, file) = (written.iter().find(|(found, _)| *found == path)).expect("a file");
            assert!(
                file.starts_with("-- depends_on: {{ source('shop_app', 'items') }}\nWITH "),
                "{declared:?} {name}\n{file}"
            );
        }
    }
}

/// An `INT8` or `TEXT` with every value of its storage, which implies no `domain` rule.
fn whole(representation: &str) -> String {
    let (min, max) = (i64::MIN.to_string(), i64::MAX.to_string());
    (representation.replace(r#""min":"1""#, &format!(r#""min":"{min}""#)))
        .replace(r#""max":"1000""#, &format!(r#""max":"{max}""#))
        .replace("64", "1073741823")
}

/// A model relies on the collation of a Text that it compares, sorts or groups, and of no other.
#[test]
fn a_collation_that_a_model_relies_on_becomes_one_file() {
    if !writable() {
        return;
    }
    let shape = "shape Row:\n    code: Text\n    note: Text\n    memo: Text\n\n";
    let module = format!(
        "{shape}source rows: Row = postgres.table(\"app.items\")\n\nquery sorted:\n    from rows\n    select code, note\n    order by code\n\nquery grouped:\n    from rows\n    group by code\n    select code, n = count()\n\nquery found:\n    from rows\n    where memo == \"it's\"\n    select code\n"
    );
    let german = whole(TEXT).replace("\"C\"", "\"de_DE.utf8\"");
    let fields = [
        ("code", "Code", german.as_str()),
        ("note", "note", &german),
        ("memo", "memo", &whole(TEXT)),
    ];
    let root = project(
        &[("m.pietto", module)],
        &[source("m.pietto", "rows", ITEMS, &fields)],
    );
    let files = |name| {
        let written = texts(&data_tests(&root, "shop", name)).into_iter();
        written
            .filter(|(path, _)| path.ends_with(".collation.sql"))
            .collect::<Vec<_>>()
    };
    let paths = |names: &[&str]| -> Vec<String> {
        (names.iter())
            .map(|name| format!("tests/shop__rows.{name}.collation.sql"))
            .collect()
    };
    let all = files(None);
    let found: Vec<_> = all.iter().map(|(path, _)| path.clone()).collect();
    assert_eq!(found, paths(&["code", "memo"]));
    let (first, rows) = all[0].1.split_once('\n').expect("a line for the source");
    assert_eq!(first, "-- depends_on: {{ source('shop_app', 'items') }}");
    assert!(
        rows.starts_with("SELECT 'Code' AS \"column\", 'de_DE.utf8' AS \"collation\" FROM "),
        "{rows}"
    );
    assert!(rows.contains("'\"app\".\"items\"'::pg_catalog.regclass"));
    let of = |name| {
        files(Some(name))
            .into_iter()
            .map(|(path, _)| path)
            .collect::<Vec<_>>()
    };
    assert_eq!(of("sorted"), paths(&["code"]));
    assert_eq!(of("found"), paths(&["memo"]));
}

/// dbt runs the Jinja of a test's file, a string constant included.
#[test]
fn a_jinja_opener_in_a_collation_refuses_its_data_test() {
    let run = |collation: &str, options: &[&str]| {
        let text = TEXT.replace("\"C\"", &format!("\"{collation}\""));
        let fields = [("id", "id", INT8), ("name", "name", &*text)];
        let root = project(
            &module("query q:\n    from rows\n    select id, name\n    order by name, id\n"),
            &[source("m.pietto", "rows", ITEMS, &fields)],
        );
        export_with(&root, "shop", None, MAX_BATCH_BYTES, options)
    };
    for opener in ["{{ env_var('HOME') }}", "{% raw %}", "{# note"] {
        refused(
            &run(opener, &["--data-tests"]),
            1,
            &[
                "dbt_statement: collation rows.name.collation in m.pietto has a Jinja opener in its SQL.",
            ],
        );
    }
    if !writable() {
        return;
    }
    // Without its test no file holds the name, and a brace alone opens nothing.
    assert_eq!(run("{{ x }}", &[]).exit, 0);
    let written = texts(&run("a{b}", &["--data-tests"]));
    let path = "tests/shop__rows.name.collation.sql";
    let (_, file) = (written.iter().find(|(found, _)| found == path)).expect("a file");
    assert!(file.contains("'a{b}' AS \"collation\""), "{file}");
}

/// The type of an enum is a name of the contract too, which each comparison of the field writes.
#[test]
fn a_jinja_opener_in_an_enum_type_refuses_its_data_test() {
    let body = "enum Mood: sad, ok, happy\n\nshape Row:\n    id: Int\n    mood: Mood\nsource rows: Row = postgres.table(\"app.items\")\n\nquery q:\n    from rows\n    select id\n\ncheck cheerful:\n    from rows\n    ensure mood > \"sad\"\n";
    let run = |schema: &str, name: &str, options: &[&str]| {
        let mood = format!(
            r#"{{"storage":{{"kind":"pg_enum","schema":"{schema}","name":"{name}"}},"nullable":false,"domain":{{"kind":"enum","labels":["sad","ok","happy"]}}}}"#
        );
        let fields = [("id", "id", INT8), ("mood", "mood", &*mood)];
        let modules = [("m.pietto", body.to_owned())];
        let root = project(&modules, &[source("m.pietto", "rows", ITEMS, &fields)]);
        export_with(&root, "shop", None, MAX_BATCH_BYTES, options)
    };
    for (schema, name) in [
        ("app", "{{ x }}"),
        ("app", "{% raw %}"),
        ("{# note", "mood"),
    ] {
        refused(
            &run(schema, name, &["--data-tests"]),
            1,
            &["dbt_statement: check cheerful in m.pietto has a Jinja opener in its SQL."],
        );
    }
    if !writable() {
        return;
    }
    // Without its test no file holds the name, and a brace alone opens nothing.
    assert_eq!(run("app", "{{ x }}", &[]).exit, 0);
    let written = texts(&run("app", "mo{od}", &["--data-tests"]));
    let path = "tests/shop__cheerful.sql";
    let (_, file) = (written.iter().find(|(found, _)| found == path)).expect("a file");
    assert!(file.contains("\"mo{od}\""), "{file}");
}

#[test]
fn the_selectors_choose_the_checks_and_the_checks_their_sources() {
    let query = "\nquery names:\n    from rows\n    select name\n";
    let own = "\ncheck own:\n    from rows\n    ensure id > 0\n";
    let far = "shape Far:\n    code: Int\n\nsource far: Far = postgres.table(\"app.far\")\n\ncheck distant:\n    from far\n    ensure code > 0\n";
    let modules = [
        ("a.pietto", format!("{SHAPE}{query}{own}")),
        ("b.pietto", far.to_owned()),
    ];
    let int = whole(INT8);
    let contract = |far_columns: &[(&str, &str, &str)]| {
        let fields = [("id", "id", int.as_str()), ("name", "name", &whole(TEXT))];
        vec![
            source("a.pietto", "rows", ITEMS, &fields),
            source("b.pietto", "far", ("app", "far"), far_columns),
        ]
    };
    let root = project(&modules, &contract(&[("code", "code", &int)]));
    let run = |name, options: &[&str]| {
        let options = [&["--data-tests"], options].concat();
        export_with(&root, "shop", name, MAX_BATCH_BYTES, &options)
    };
    if writable() {
        let files = |run: Run| -> Vec<String> {
            let written = texts(&run);
            let (_, yaml) = (written.iter())
                .find(|(path, _)| path == SOURCES)
                .expect("sources");
            let tests: Vec<_> = (written.iter())
                .filter_map(|(path, _)| path.strip_prefix("tests/shop__")?.strip_suffix(".sql"))
                .map(str::to_owned)
                .collect();
            // The implied rules of a source follow it.
            let far = tests.iter().any(|rule| rule == "far.code.not_null");
            assert_eq!(far, yaml.contains("identifier: \"far\""));
            tests
        };
        let implied = ["rows.id.not_null", "rows.id_key", "rows.name.not_null"];
        assert_eq!(
            files(run(None, &[])),
            [&["distant", "far.code.not_null", "own"], &implied[..]].concat()
        );
        let module = run(None, &["--module", "a.pietto"]);
        assert_eq!(files(module), [&["own"], &implied[..]].concat());
        assert_eq!(files(run(Some("names"), &[])), implied);
        assert_eq!(files(run(None, &["--kind", "query"])), implied);
    }
    // A check is no model: alone it gives no package.
    let alone = run(Some("own"), &[]);
    if writable() {
        assert_eq!(alone.exit, 2);
        assert!(
            alone.stderr.contains("emission_selector"),
            "{}",
            alone.stderr
        );
    }
    // The names of its table are read by dbt as those of a model's are.
    refused(
        &data_tests(
            &project(&modules, &contract(&[("code", "c {{", &int)])),
            "shop",
            None,
        ),
        2,
        &[
            "dbt_input: column app.far.c {{ is not an ASCII identifier.",
            "dbt_input: column app.far.c {{ contains {{, which export-dbt does not write.",
            "dbt_statement: not_null far.code.not_null in b.pietto has a Jinja opener in its SQL.",
            "dbt_statement: check distant in b.pietto has a Jinja opener in its SQL.",
        ],
    );
    // A rule without a statement stops the package and is named.
    let undescribed = project(&modules, &contract(&[("code", "code", &int)])[..1]);
    let run = data_tests(&undescribed, "shop", None);
    if writable() {
        assert_eq!(run.exit, 1);
        let line = "pietto export-dbt: error: dbt_statement: check distant in b.pietto has no SQL, so it cannot become a data test:\npietto.sql-emission.v1 BLOCKED\n";
        assert!(run.stderr.starts_with(line), "{}", run.stderr);
        assert!(!run.out.exists());
    }
}

fn keyed(sources: [&str; 2], key: &str) -> Vec<(&'static str, String)> {
    let body = |source: &str| {
        format!(
            "shape Row:\n    id: Int\n    name: Text\n    {key} = unique(id, name)\n\nsource {source}: Row = postgres.table(\"app.items\")\n\nquery {}_names:\n    from {source}\n    group by id\n    select id, name = first(name, order by name)\n",
            source.to_lowercase()
        )
    };
    let [a, b] = sources;
    vec![("a.pietto", body(a)), ("b.pietto", body(b))]
}

#[test]
fn a_data_test_has_one_name_for_one_rule() {
    let fields = &[("id", "id", &*whole(INT8)), ("name", "name", &*whole(TEXT))];
    let rows = |names: [&str; 2], relations: [&str; 2]| {
        let of = |at: usize, module| source(module, names[at], ("app", relations[at]), fields);
        vec![of(0, "a.pietto"), of(1, "b.pietto")]
    };
    let run = |names: [&str; 2], relations, key: &str| {
        let mut modules = keyed(names, key);
        // Two models of one name are a refusal of their own.
        modules[1].1 = modules[1].1.replace("query ", "query other_");
        let root = project(&modules, &rows(names, relations));
        data_tests(&root, "sales", None)
    };
    let same = run(["rows", "rows"], ["items", "items"], "pair");
    if writable() {
        assert_eq!((same.exit, same.stderr.as_str()), (0, ""));
        let tree = tree(&same.out).into_iter().map(|(path, _)| path);
        let names: Vec<_> = tree.filter(|path| path.starts_with("tests/")).collect();
        let expected = ["id.not_null", "name.collation", "name.not_null", "pair"]
            .map(|rule| format!("tests/sales__rows.{rule}.sql"));
        assert_eq!(names, expected);
    }
    refused(
        &run(["rows", "rows"], ["items", "others"], "pair"),
        1,
        &[
            "dbt_statement: not_null rows.id.not_null in a.pietto, not_null rows.id.not_null in b.pietto all become data test sales__rows.id.not_null.",
            "dbt_statement: not_null rows.name.not_null in a.pietto, not_null rows.name.not_null in b.pietto all become data test sales__rows.name.not_null.",
            "dbt_statement: unique rows.pair in a.pietto, unique rows.pair in b.pietto all become data test sales__rows.pair.",
            "dbt_statement: collation rows.name.collation in a.pietto, collation rows.name.collation in b.pietto all become data test sales__rows.name.collation.",
        ],
    );
    refused(
        &run(["rows", "Rows"], ["items", "items"], "pair"),
        1,
        &[
            "dbt_statement: not_null rows.id.not_null in a.pietto, not_null Rows.id.not_null in b.pietto all become data test sales__rows.id.not_null.",
            "dbt_statement: not_null rows.name.not_null in a.pietto, not_null Rows.name.not_null in b.pietto all become data test sales__rows.name.not_null.",
            "dbt_statement: unique rows.pair in a.pietto, unique Rows.pair in b.pietto all become data test sales__rows.pair.",
            "dbt_statement: collation rows.name.collation in a.pietto, collation Rows.name.collation in b.pietto all become data test sales__rows.name.collation.",
        ],
    );
    // A check takes its name in the same way.
    let own = |table: &str, key: &str| {
        format!(
            "{SHAPE}\nsource others: Row = postgres.table(\"app.others\")\n\nrelationship Same(a: Row, b: Row):\n    a.id == b.id\n\nquery {table}:\n    from rows\n    select id\n\ncheck {key}:\n    from rows\n    ensure any(Same(rows, o) for o in others)\n"
        )
    };
    let modules = [
        ("a.pietto", own("first", "known")),
        ("b.pietto", own("second", "Known")),
    ];
    let sources: Vec<_> = (["a.pietto", "b.pietto"].iter())
        .flat_map(|module| {
            [("rows", "items"), ("others", "others")]
                .map(|(name, relation)| source(module, name, ("app", relation), fields))
        })
        .collect();
    refused(
        &data_tests(&project(&modules, &sources), "sales", None),
        1,
        &[
            "dbt_statement: check known in a.pietto, check Known in b.pietto all become data test sales__known.",
        ],
    );
    // `sales__rows.` and `.sql` take 16 of the 255 bytes.
    let longest = "k".repeat(239);
    let written = run(["rows", "rows"], ["items", "items"], &longest);
    assert_eq!(
        written.exit,
        if writable() { 0 } else { 2 },
        "{}",
        written.stderr
    );
    if writable() {
        assert!(
            written
                .out
                .join("tests")
                .join(format!("sales__rows.{longest}.sql"))
                .is_file()
        );
    }
    let long = "k".repeat(240);
    let line = format!(
        "dbt_statement: unique rows.{long} in a.pietto becomes data test sales__rows.{long}, whose file name is longer than 255 bytes."
    );
    refused(
        &run(["rows", "rows"], ["items", "items"], &long),
        1,
        &[&line],
    );
}

/// The YAML of the semantic models of an export, `""` where it has none.
fn semantics(run: &Run) -> String {
    let path = run.out.join("models/semantic/shop__semantic_models.yml");
    std::fs::read_to_string(path).unwrap_or_default()
}

/// The members that a semantic model leaves out, each with its reason.
fn left_out(yaml: &str) -> Vec<(&str, &str)> {
    let value = |line: &'_ str, key: &str| -> Option<(usize, usize)> {
        let at = line.find(key)? + key.len();
        Some((at, line.len() - 1))
    };
    let lines: Vec<&str> = yaml.lines().collect();
    (lines.windows(2))
        .filter_map(|pair| {
            let (from, to) = value(pair[0], "- member: \"")?;
            let member = &pair[0][from..to];
            let (from, to) = value(pair[1], "reason: \"")?;
            Some((member, &pair[1][from..to]))
        })
        .collect()
}

/// `m.pietto`: orders by day, keyed by `id`, with a text and a time, and `body`.
fn timed(body: &str) -> (Vec<(&'static str, String)>, Vec<String>) {
    let shape = "shape Sale:\n    id: Int\n    buyer: Int\n    name: Text\n    sold: Date\n    id_key = unique(id)\n\nshape Buyer:\n    id: Int\n    name: Text\n    buyer_key = unique(id)\n\nsource sales: Sale = postgres.table(\"app.sales\")\nsource buyers: Buyer = postgres.table(\"app.buyers\")\n\n";
    let date = r#"{"storage":{"kind":"pg_date"},"nullable":false,"domain":{"kind":"date"}}"#;
    let sales = source(
        "m.pietto",
        "sales",
        ("app", "sales"),
        &[
            ("id", "id", INT8),
            ("buyer", "buyer", INT8),
            ("name", "name", TEXT),
            ("sold", "sold", date),
        ],
    );
    let buyers = source(
        "m.pietto",
        "buyers",
        ("app", "buyers"),
        &[("id", "id", INT8), ("name", "name", TEXT)],
    );
    (
        vec![("m.pietto", format!("{shape}{body}"))],
        vec![sales, buyers],
    )
}

fn timed_export(body: &str, options: &[&str]) -> Run {
    let (modules, sources) = timed(body);
    export_with(
        &project(&modules, &sources),
        "shop",
        None,
        MAX_BATCH_BYTES,
        options,
    )
}

#[test]
fn the_models_of_a_project_become_semantic_models() {
    let run = export(&fixture("semantic/project"), "shop", None, MAX_BATCH_BYTES);
    if !writable() {
        return;
    }
    assert_eq!((run.exit, run.stderr.as_str()), (0, ""));
    let counts = "8 models, 4 source tables, 4 semantic models, 10 metrics, 11 omitted members.\n";
    assert!(run.stdout.ends_with(counts), "{}", run.stdout);
    let (golden, written) = (tree(&fixture("semantic/golden")), tree(&run.out));
    let texts = |tree: &[(String, Vec<u8>)]| -> Vec<(String, String)> {
        (tree.iter())
            .map(|(path, data)| (path.clone(), String::from_utf8_lossy(data).into_owned()))
            .collect()
    };
    assert_eq!(texts(&written), texts(&golden));
}

#[test]
fn a_project_without_a_model_has_no_semantic_file() {
    if !writable() {
        return;
    }
    let run = timed_export("query all_sales:\n    from sales\n    select id\n", &[]);
    assert_eq!(run.exit, 0, "{}", run.stderr);
    assert!(run.stdout.ends_with(": 1 model, 1 source table.\n"));
    assert_eq!(semantics(&run), "");
}

#[test]
fn a_model_of_an_exported_query_reads_its_dbt_model() {
    if !writable() {
        return;
    }
    let daily = "query daily:\n    from sales\n    group by sold\n    select:\n        sold\n        number = count()\n\n";
    let plain = format!("{daily}model daily:\n    all_sales = sum(number)\n");
    let run = timed_export(&plain, &[]);
    let yaml = semantics(&run);
    assert!(yaml.contains("model: \"ref('shop_daily')\""), "{yaml}");
    // The key is a time as well, along which the measure is summed.
    assert!(yaml.contains("agg_time_dimension: \"sold\""), "{yaml}");
    assert!(!run.out.join("models/shop__daily.sql").exists());
    // A computed value needs rows of its own.
    let computed = format!("{daily}model daily:\n    twice = sum(number * 2)\n");
    let run = timed_export(&computed, &[]);
    assert!(semantics(&run).contains("model: \"ref('shop__daily')\""));
    let sql = std::fs::read_to_string(run.out.join("models/shop__daily.sql")).expect("rows");
    assert!(sql.contains("AS \"twice\""), "{sql}");
}

#[test]
fn what_metricflow_cannot_hold_is_left_out_with_its_reason() {
    if !writable() {
        return;
    }
    let body = "relationship Bought(s: Sale, b: Buyer):\n    s.buyer == b.id\n\nmodel buyers:\n    sales = sales on Bought(sales, buyers)\n    people = count()\n\nmodel sales:\n    first_buyer = buyers on Bought(sales, first_buyer)\n    second_buyer = buyers on Bought(sales, second_buyer)\n    named = buyers on sales.buyer == named.id and sales.name == named.name\n    week = sold\n    number = count()\n    largest = max(id)\n    mean = avg(id)\n    ratio = largest / number\n    some = any(s.id > 1 for s in group)\n    unnamed = max(id) - min(id)\n    after_mean = mean + 1\n    doubled = 2 * largest - number\n";
    let run = timed_export(body, &[]);
    assert_eq!(run.exit, 0, "{}", run.stderr);
    let yaml = semantics(&run);
    let name = "MetricFlow takes no such name";
    let same = "another path has the same target; give the second role its own table with one path";
    let digits = "MetricFlow averages and divides in other digits";
    let expected = [
        ("sales", "MetricFlow joins no path to several rows"),
        (
            "people",
            "MetricFlow needs a time dimension, a Date or a Timestamp, beside a measure",
        ),
        ("first_buyer", same),
        ("second_buyer", same),
        ("named", same),
        ("week", name),
        ("mean", digits),
        ("ratio", digits),
        (
            "some",
            "MetricFlow has no such aggregate with Pietto's value",
        ),
        (
            "unnamed",
            "a metric adds, subtracts and multiplies measures of its model and numbers; give each aggregate a name",
        ),
        ("after_mean", "it reads a member that is left out"),
    ];
    assert_eq!(left_out(&yaml), expected);
    let doubled = "expr: \"((2 * shop_sales_largest) - shop_sales_number)\"";
    assert!(yaml.contains(doubled), "{yaml}");
}

#[test]
fn a_name_is_one_kind_of_thing_in_all_semantic_models() {
    if !writable() {
        return;
    }
    let body =
        "model sales:\n    seen = sold\n    number = count()\n\nmodel buyers:\n    seen = name\n";
    let run = timed_export(body, &[]);
    let reason = "the name is one of another kind in the exported models";
    let yaml = semantics(&run);
    assert_eq!(left_out(&yaml), [("seen", reason), ("seen", reason)]);
}

#[test]
fn the_selectors_choose_the_models_with_their_relations() {
    if !writable() {
        return;
    }
    let body = "query ids:\n    from sales\n    select id\n\nmodel ids:\n    many = count()\n\nmodel sales:\n    number = count()\n";
    let models = |options: &[&str]| -> Vec<String> {
        let run = timed_export(body, options);
        assert_eq!(run.exit, 0, "{}", run.stderr);
        (semantics(&run).lines())
            .filter_map(|line| Some(line.strip_prefix("    model: \"ref('")?.replace("')\"", "")))
            .collect()
    };
    assert_eq!(models(&[]), ["shop_ids", "shop__sales"]);
    assert_eq!(models(&["--kind", "query"]), ["shop_ids"]);
    // Without a time dimension dbt still asks for a time spine: one without a day.
    let run = timed_export(body, &["--kind", "query"]);
    let spine = std::fs::read_to_string(run.out.join("models/shop__time_spine.sql"));
    let empty = "SELECT CAST(NULL AS date) AS \"date_day\" WHERE false\n";
    assert_eq!(spine.expect("a spine"), empty);
    // A model of a source is no table or query.
    let alone = "model sales:\n    number = count()\n";
    let run = timed_export(alone, &["--kind", "query"]);
    assert_eq!(run.exit, 2);
    assert!(run.stderr.contains("emission_selector"), "{}", run.stderr);
}

#[test]
fn the_rows_of_a_model_keep_the_rules_of_a_dbt_model() {
    if !writable() {
        return;
    }
    let long = "a".repeat(46);
    let body = format!(
        "query {long}:\n    from sales\n    select id\n\nmodel {long}:\n    twice = sum(id * 2)\n"
    );
    let run = timed_export(&body, &[]);
    // `shop_` and the name have 51 bytes, `shop__` and the name 52.
    let line = format!(
        "pietto export-dbt: error: dbt_statement: model {long} in m.pietto becomes model shop__{long}, which is longer than 51 bytes.\n"
    );
    assert_eq!((run.exit, run.stderr.as_str()), (1, line.as_str()));
    let body = "model sales:\n    twice = sum(id * 2)\n    number = count()\n";
    let run = timed_export(body, &["--lineage", "--data-tests", "--model-checks"]);
    assert_eq!(run.exit, 0, "{}", run.stderr);
    let models = std::fs::read_to_string(run.out.join("models/_pietto_models.yml"));
    assert!(models.expect("models").contains("kind: \"model\""));
    assert!(run.out.join("tests/shop__sales.id_key.sql").exists());
}

#[test]
fn the_time_spine_cannot_replace_another_relation() {
    if !writable() {
        return;
    }
    let body = "model sales:\n    number = count()\n";
    let (modules, sources) = timed(body);
    let long = "a".repeat(40);
    let run = export(&project(&modules, &sources), &long, None, MAX_BATCH_BYTES);
    assert!(
        run.stderr
            .contains("__time_spine, which is longer than 51 bytes."),
        "{}",
        run.stderr
    );
    assert!(!run.out.exists());
    for suffix in ["", "__dbt_tmp", "__dbt_backup"] {
        let relation = format!("SHOP__TIME_SPINE{suffix}");
        let (mut modules, mut sources) = timed(body);
        modules[0].1 = modules[0]
            .1
            .replace("app.buyers", &format!("app.{relation}"));
        sources[1] = sources[1].replace(
            r#""relation":{"namespace":"app","name":"buyers""#,
            &format!(r#""relation":{{"namespace":"app","name":"{relation}""#),
        );
        let run = export(&project(&modules, &sources), "shop", None, MAX_BATCH_BYTES);
        assert!(
            run.stderr
                .contains(&format!("would build over relation app.{relation} ")),
            "{}",
            run.stderr
        );
        assert!(!run.out.exists());
    }
}

#[test]
fn the_time_spine_and_the_rows_of_a_model_need_different_names() {
    if !writable() {
        return;
    }
    let (mut modules, mut sources) = timed("model sales:\n    number = count()\n");
    modules[0].1 = modules[0].1.replace("sales", "time_spine");
    sources[0] = sources[0].replace("sales", "time_spine");
    let run = export(&project(&modules, &sources), "shop", None, MAX_BATCH_BYTES);
    assert!(
        run.stderr.contains("all become model shop__time_spine."),
        "{}",
        run.stderr
    );
    assert!(!run.out.exists());
}

#[test]
fn a_foreign_entity_uses_the_bound_fields_of_one_equality() {
    if !writable() {
        return;
    }
    let (mut modules, mut sources) = timed("export source sales\n");
    modules.push((
        "people.pietto",
        "shape Person:\n    person_id: Int\n    alias_id: Int\n    first_key = unique(person_id)\n    other_key = unique(alias_id)\nsource people: Person = postgres.table(\"app.people\")\nexport source people\n".to_owned(),
    ));
    sources.push(source(
        "people.pietto",
        "people",
        ("app", "people"),
        &[
            ("person_id", "person_id", INT8),
            ("alias_id", "alias_id", INT8),
        ],
    ));
    let read = |condition: &str, selection: Option<&str>| {
        let mut modules = modules.clone();
        modules.push((
            "report.pietto",
            format!("from \"m.pietto\" import source sales as orders\nfrom \"people.pietto\" import source people as buyers\n\nmodel orders:\n    person = buyers on {condition}\n\nmodel buyers:\n    copies = person_id\n"),
        ));
        let run = export(
            &project(&modules, &sources),
            "shop",
            selection,
            MAX_BATCH_BYTES,
        );
        assert_eq!(run.exit, 0, "{condition}: {}", run.stderr);
        semantics(&run)
    };
    let qualified = read("orders.buyer == person.person_id", None);
    assert!(
        qualified.contains(
            "name: \"shop_buyers\"\n        type: \"foreign\"\n        expr: \"\\\"buyer\\\"\""
        ),
        "{qualified}"
    );
    for condition in [
        "buyer == person_id",
        "person_id == buyer",
        "person.person_id == buyer",
        "orders.buyer == person_id",
    ] {
        assert_eq!(read(condition, None), qualified, "{condition}");
    }
    let no_key = "its target has no exported model with the joined field as its key";
    for (condition, selection, reason) in [
        ("buyer == alias_id", None, no_key),
        ("buyer == person_id", Some("orders"), no_key),
        (
            "buyer == person_id and orders.id > 0",
            None,
            "MetricFlow joins on one equality of two fields",
        ),
    ] {
        let yaml = read(condition, selection);
        assert_eq!(left_out(&yaml), [("person", reason)], "{yaml}");
        assert!(!yaml.contains("type: \"foreign\""), "{yaml}");
    }
}

#[test]
fn two_paths_to_one_relation_are_both_left_out_even_if_only_one_is_an_equality() {
    if !writable() {
        return;
    }
    let run = timed_export(
        "model buyers:\n    people = count()\n\nmodel sales:\n    buyer_one = buyers on sales.buyer == buyer_one.id\n    same_name = buyers on sales.buyer == same_name.id and sales.name == same_name.name\n    number = count()\n",
        &[],
    );
    assert_eq!(run.exit, 0, "{}", run.stderr);
    let yaml = semantics(&run);
    assert!(!yaml.contains("type: \"foreign\""), "{yaml}");
    for path in ["buyer_one", "same_name"] {
        assert!(
            left_out(&yaml)
                .iter()
                .any(|(name, reason)| *name == path && reason.contains("table")),
            "{yaml}"
        );
    }
}

#[test]
fn a_model_in_a_second_module_keeps_its_own_yaml_checks() {
    if !writable() {
        return;
    }
    let (mut modules, sources) =
        timed("query daily:\n    from sales\n    select id, sold\n\nexport query daily\n");
    modules.push((
        "{{.pietto",
        "from \"m.pietto\" import query daily\n\nmodel daily:\n    number = count()\n".to_owned(),
    ));
    let run = export(&project(&modules, &sources), "shop", None, MAX_BATCH_BYTES);
    assert!(
        run.stderr.contains("module path {{.pietto contains {{"),
        "{}",
        run.stderr
    );
    assert!(!run.out.exists());
}

#[test]
fn metric_names_do_not_hide_entities_or_each_other() {
    if !writable() {
        return;
    }
    let run = timed_export(
        "query sales_number:\n    from sales\n    group by sold\n    select sold, orders = count()\n\nmodel sales_number:\n    days = count()\n\nmodel sales:\n    number = count()\n    twice = number * 2\n",
        &[],
    );
    assert_eq!(run.exit, 0, "{}", run.stderr);
    let yaml = semantics(&run);
    assert_eq!(
        left_out(&yaml)
            .iter()
            .map(|(name, _)| *name)
            .collect::<Vec<_>>(),
        ["number", "twice"],
        "{yaml}"
    );
}

#[test]
fn a_constant_is_a_computed_column_and_a_qualified_measure_is_a_metric() {
    if !writable() {
        return;
    }
    let run = timed_export(
        "RATE: Int = 2\n\nmodel sales:\n    amount = sum(id * RATE)\n    number = count()\n    twice = sales.number * 2\n",
        &[],
    );
    assert_eq!(run.exit, 0, "{}", run.stderr);
    let yaml = semantics(&run);
    assert!(yaml.contains("expr: \"(shop_sales_number * 2)\""), "{yaml}");
    assert!(yaml.contains("expr: \"\\\"amount\\\"\""), "{yaml}");
}

#[test]
fn columns_without_a_dbt_type_leave_the_others_intact() {
    if !writable() {
        return;
    }
    let uuid = r#"{"storage":{"kind":"pg_uuid"},"nullable":false,"domain":{"kind":"uuid","encoding":"standard_bytes"}}"#;
    let (mut modules, mut sources) =
        timed("model sales:\n    buyers = count_distinct(buyer)\n    number = count()\n");
    modules[0].1 = modules[0].1.replace("buyer: Int", "buyer: UUID");
    sources[0] = sources[0].replace(
        &format!("\"column\":\"buyer\",\"representation\":{INT8}"),
        &format!("\"column\":\"buyer\",\"representation\":{uuid}"),
    );
    let run = export(&project(&modules, &sources), "shop", None, MAX_BATCH_BYTES);
    assert_eq!(run.exit, 0, "{}", run.stderr);
    let yaml = semantics(&run);
    assert_eq!(
        left_out(&yaml),
        [
            ("buyer", "export-dbt does not qualify its storage"),
            ("buyers", "it reads a member that is left out")
        ]
    );
    assert!(yaml.contains("shop_sales_number"));
    let root = project(
        &[("m.pietto", "shape K:\n    id: UUID\n\nsource keys: K = postgres.table(\"app.keys\")\n\nmodel keys:\n    number = count()\n".to_owned())],
        &[source("m.pietto", "keys", ("app", "keys"), &[("id", "id", uuid)])],
    );
    let run = export(&root, "shop", None, MAX_BATCH_BYTES);
    assert!(
        run.stderr.contains("has column id of storage pg_uuid"),
        "{}",
        run.stderr
    );
    assert!(!run.out.exists());
}
