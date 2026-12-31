//! Public Cube exporter, driven on the same projects as the dbt exporter.
use std::path::Path;
use std::sync::Arc;

use pietto_argparse::Version;
use pietto_emit::_project::project_cube_export::{ExportRequest, run_export_cube};
use pietto_emit::_project::project_sql_emission_cli::ProjectEmitResult;
use pyvalue::PyStr;

use crate::export_cases::{
    INT8, ITEMS, SHAPE, TEXT, covered_modules, fixture, module, project, rows, scratch, source,
    two_modules,
};

fn export(
    root: &Path,
    module: Option<&str>,
    kind: Option<&str>,
    name: Option<&str>,
) -> Arc<ProjectEmitResult> {
    export_with(root, module, kind, name, false, false)
}

fn export_typed(
    root: &Path,
    module: Option<&str>,
    kind: Option<&str>,
    name: Option<&str>,
    time_dimensions: bool,
) -> Arc<ProjectEmitResult> {
    export_with(root, module, kind, name, time_dimensions, false)
}

fn export_with(
    root: &Path,
    module: Option<&str>,
    kind: Option<&str>,
    name: Option<&str>,
    time_dimensions: bool,
    lineage: bool,
) -> Arc<ProjectEmitResult> {
    run_export_cube(
        &ExportRequest {
            report: None,
            sqlite: false,
            time_dimensions,
            lineage,
            project: &PyStr::from(root.to_str().expect("UTF-8")),
            contract: &PyStr::from("contract.json"),
            settings: &[],
            module: module.map(PyStr::from).as_ref(),
            kind,
            name: name.map(PyStr::from).as_ref(),
        },
        Version::ANCHOR,
    )
}

fn success(result: &ProjectEmitResult) -> &str {
    assert_eq!(result.exit_code, 0, "{:?}", result.stderr);
    assert_eq!(result.stderr.as_str(), Some(""));
    assert!(!result.written);
    std::str::from_utf8(&result.stdout).expect("YAML")
}

fn refused(result: &ProjectEmitResult, exit: i64, lines: &[&str]) {
    let expected: String = lines
        .iter()
        .map(|line| format!("pietto export-cube: error: {line}\n"))
        .collect();
    assert_eq!(result.stderr.as_str(), Some(expected.as_str()));
    assert_eq!(result.exit_code, exit);
    assert!(result.stdout.is_empty());
    assert!(!result.written);
}

#[test]
fn the_shop_document_includes_the_unread_source_in_declaration_order() {
    let root = scratch();
    for path in ["pietto.toml", "contract.json"] {
        std::fs::copy(fixture("project").join(path), root.join(path)).expect("project");
    }
    let source = std::fs::read_to_string(fixture("project/models/shop.pietto")).expect("shop");
    // Omit the tagged query: its PostgreSQL Text literal contains backslashes.
    let (shop, _) = source.split_once("query tagged:").expect("tagged");
    std::fs::create_dir(root.join("models")).expect("models");
    std::fs::write(root.join("models/shop.pietto"), shop).expect("write");
    for _ in 0..2 {
        let result = export(&root, None, None, None);
        assert_eq!(success(&result), include_str!("fixtures/cube_export.yml"));
    }
    let lineage = export_with(&root, None, None, None, false, true);
    assert_eq!(
        success(&lineage),
        include_str!("fixtures/cube_export_lineage.yml")
    );
    for (kind, name, number) in [
        ("source", "orders", 2),
        ("table", "paid_orders", 2),
        ("query", "recent_orders", 1),
    ] {
        let base = export(&root, None, Some(kind), Some(name));
        let timed = export_typed(&root, None, Some(kind), Some(name), true);
        let output = success(&timed);
        assert_eq!(output.matches("type: 'time'").count(), number);
        assert_eq!(
            output.replace("type: 'time'", "type: 'string'"),
            success(&base)
        );
    }
    let one = export(
        &root,
        Some("models/shop.pietto"),
        Some("source"),
        Some("audits"),
    );
    assert!(success(&one).contains("    sql_table: '\"sales\".\"audits\"'"));
    assert!(!success(&one).contains("customers"));
    let miss = export(
        &root,
        Some("models/shop.pietto"),
        Some("query"),
        Some("audits"),
    );
    assert_eq!(miss.exit_code, 2);
    assert!(miss.stdout.is_empty());
    assert!(
        miss.stderr
            .as_str()
            .expect("text")
            .contains("emission_selector")
    );
    refused(
        &export(&fixture("project"), None, None, None),
        1,
        &[
            "cube_statement: query tagged in models/shop.pietto: SQL contains U+005C, which export-cube does not write.",
        ],
    );
}

#[test]
fn source_only_binds_the_logical_names_and_quotes_physical_columns() {
    let module = "m.pietto";
    let uuid = r#"{"storage":{"kind":"pg_uuid"},"nullable":false,"domain":{"kind":"uuid","encoding":"standard_bytes"}}"#;
    let body = "shape K:\n    id: UUID\n\nsource keys: K = postgres.table(\"app.keys\")\n";
    let entry = source(
        module,
        "keys",
        ("O'Neil", r#"a\"b"#),
        &[("id", r#"q\"'x"#, uuid)],
    );
    let root = project(&[(module, body.into())], std::slice::from_ref(&entry));
    let result = export(&root, None, None, None);
    let yaml = success(&result);
    assert!(yaml.contains("sql_table: '\"O''Neil\".\"a\"\"b\"'"));
    assert!(
        yaml.contains("name: 'id'\n        sql: '{CUBE}.\"q\"\"''x\"'\n        type: 'string'")
    );
    for (invalid, kind) in [
        (
            entry.replace("relation_rows", "other"),
            "emission_contract_schema",
        ),
        (
            entry.replace("\"ordinal\":0", "\"ordinal\":9"),
            "emission_selector",
        ),
        (
            entry.replace("pg_uuid", "unknown"),
            "emission_contract_schema",
        ),
    ] {
        let root = project(&[(module, body.into())], &[invalid]);
        let result = export(&root, None, Some("source"), None);
        assert_eq!(result.exit_code, 2);
        assert!(result.stdout.is_empty());
        assert!(result.stderr.as_str().expect("text").contains(kind));
    }
    let unmapped = project(&[(module, body.into())], &[]);
    refused(
        &export(&unmapped, None, Some("source"), None),
        2,
        &[
            "cube_input: source keys in m.pietto needs a relation_rows mapping in the emission contract.",
        ],
    );
}

/// A dimension over `char(n)` gives the value that Pietto's SQL reads: text without the padding.
#[test]
fn a_source_char_column_is_a_text_dimension() {
    let char = TEXT.replace(r#""pg_text""#, r#""pg_char","length":64"#);
    let varchar = TEXT.replace(r#""pg_text""#, r#""pg_varchar","length":null"#);
    let input = source(
        "m.pietto",
        "rows",
        ITEMS,
        &[("code", "code", &char), ("name", "name", &varchar)],
    );
    let shape = "shape Row:\n    code: Text\n    name: Text\n\nsource rows: Row = postgres.table(\"app.items\")\n";
    let root = project(&[("m.pietto", shape.into())], &[input]);
    let result = export(&root, None, None, None);
    let yaml = success(&result);
    for dimension in [
        "name: 'code'\n        sql: 'CAST({CUBE}.\"code\" AS pg_catalog.text)'\n        type: 'string'",
        "name: 'name'\n        sql: '{CUBE}.\"name\"'\n        type: 'string'",
    ] {
        assert!(yaml.contains(dimension), "{yaml}");
    }
}

#[test]
fn every_written_string_rejects_cube_syntax_and_yaml_controls() {
    for code in [
        0x7b, 0x7d, 0x5c, 0x60, 0x24, 0x1f, 0x7f, 0x85, 0x9f, 0x2028, 0x2029, 0xfeff, 0xfffe,
        0xffff,
    ] {
        let value = format!("items\\u{code:04x}");
        let root = project(&module(""), &[rows("m.pietto", ("shop", &value))]);
        refused(
            &export(&root, None, None, None),
            2,
            &[&format!(
                "cube_input: source rows in m.pietto: sql_table contains U+{code:04X}, which export-cube does not write."
            )],
        );
    }
    let field = source(
        "m.pietto",
        "rows",
        ITEMS,
        &[("id", "a$b", INT8), ("name", "name", TEXT)],
    );
    let root = project(&module(""), &[field]);
    refused(
        &export(&root, None, None, None),
        2,
        &[
            "cube_input: source rows in m.pietto: dimension id contains U+0024, which export-cube does not write.",
        ],
    );
}

#[test]
fn a_lineage_module_path_with_cube_syntax_is_refused() {
    let (modules, sources) = two_modules("a$b.pietto");
    let root = project(&modules, &sources);
    let run = |lineage| export_with(&root, None, Some("query"), Some("report"), false, lineage);
    let plain = run(false);
    success(&plain);
    refused(
        &run(true),
        1,
        &[
            "cube_statement: query report in m.pietto: module path a$b.pietto contains U+0024, which export-cube does not write.",
        ],
    );
}

#[test]
fn a_cube_names_the_keys_and_the_checks_that_it_relies_on() {
    let run = |checks, lineage| {
        let (modules, sources) = covered_modules(checks);
        let root = project(&modules, &sources);
        export_with(&root, None, Some("query"), Some("joined"), false, lineage)
    };
    let premise = |kind: &str, rule: &str, module: &str, proof: &str| {
        format!(
            "          - kind: '{kind}'\n            rule: '{rule}'\n            module: '{module}'\n            subject: 'rows'\n            fields: ['id']\n            proofs: ['{proof}']\n"
        )
    };
    let premises = [
        "        order_by: []\n        premises:\n".to_owned(),
        premise("not_null", "rows.id.not_null", "base.pietto", "read"),
        premise("unique", "rows.row_key", "base.pietto", "fan_out"),
        premise("check", "matched", "checks.pietto", "row_preservation"),
        "    dimensions:\n".to_owned(),
    ];
    let written = run("checks.pietto", true);
    let yaml = success(&written);
    assert!(yaml.contains(&premises.concat()), "{yaml}");
    // A module that a premise alone names is judged as those of the dimensions are.
    success(&run("a$b.pietto", false));
    refused(
        &run("a$b.pietto", true),
        1,
        &[
            "cube_statement: query joined in m.pietto: module path a$b.pietto contains U+0024, which export-cube does not write.",
        ],
    );
}

#[test]
fn a_projected_integer_order_key_keeps_its_own_label() {
    let body = "query q:\n    from rows\n    where any(r.id * 0.5 > 1 for r in rows)\n    select opposite = -id\n    order by opposite desc\n";
    let root = project(&module(body), &[rows("m.pietto", ITEMS)]);
    let result = export(&root, None, Some("query"), Some("q"));
    assert!(success(&result).contains(
        "          - column: 'opposite'\n            direction: 'desc'\n            nulls: 'last'\n"
    ));
}

/// Text between quotes as it is written has none of the characters that a cube cannot hold.
#[test]
fn a_plain_text_literal_is_exported_and_an_escaped_one_is_refused() {
    let written = |text: &str| {
        let body =
            format!("query q:\n    from rows\n    where name == \"{text}\"\n    select id\n");
        let root = project(&module(&body), &[rows("m.pietto", ITEMS)]);
        export(&root, None, Some("query"), Some("q"))
    };
    for text in ["AIR REG", "Brand#23, 50+ (a_b-c.d/e) & f=g", ""] {
        let result = written(text);
        let sql = format!(" = CAST(''{text}'' AS pg_catalog.text))");
        assert!(success(&result).contains(&sql), "{text}");
    }
    for text in ["it's", "50%", "{CUBE}", "a:b", "café"] {
        refused(
            &written(text),
            1,
            &[
                "cube_statement: query q in m.pietto: SQL contains U+005C, which export-cube does not write.",
            ],
        );
    }
}

#[test]
fn a_statement_refusal_keeps_all_other_cubes_off_stdout() {
    let check = |body: &str, lines: &[&str]| {
        let root = project(&module(body), &[rows("m.pietto", ITEMS)]);
        refused(&export(&root, None, None, None), 1, lines);
    };
    check(
        "query p(cutoff: Int):\n    from rows\n    where id > cutoff\n    select id\n",
        &[
            "cube_statement: query p in m.pietto reads query header parameters, which a Cube model cannot bind.",
            "cube_statement: query p in m.pietto: SQL contains U+0024, which export-cube does not write.",
        ],
    );
    for body in [
        "select id\n    order by name",
        "select id\n    order by -id",
        "select id\n    order by id * 0 desc",
        "select a = id, b = id\n    order by id",
    ] {
        check(
            &format!("query q:\n    from rows\n    {body}\n"),
            &[
                "cube_statement: query q in m.pietto orders by a key that is not exactly one of its output columns, which a Cube model cannot name.",
            ],
        );
    }
    check(
        "query q:\n    let recent:\n        from rows\n        select:\n            id\n        order by id\n    from rows\n    select:\n        name\n        ids = collect recent\n",
        &[
            "cube_statement: query q in m.pietto has collect column ids, whose carrier only Pietto reassembles.",
        ],
    );
    check(
        "query Bad:\n    from rows\n    select Alias = id\n",
        &[
            "cube_statement: query Bad in m.pietto has cube name Bad, which is not a lowercase snake-case name.",
            "cube_statement: query Bad in m.pietto has dimension name Alias, which is not a lowercase snake-case name.",
        ],
    );
    check(
        "query constructor:\n    from rows\n    select sql = id, sql_table = name, extends = id, class = id\n",
        &[
            "cube_statement: query constructor in m.pietto has reserved cube name constructor.",
            "cube_statement: query constructor in m.pietto has reserved dimension name sql.",
            "cube_statement: query constructor in m.pietto has reserved dimension name sql_table.",
            "cube_statement: query constructor in m.pietto has reserved dimension name extends.",
            "cube_statement: query constructor in m.pietto has reserved dimension name class.",
        ],
    );
    let label = "x".repeat(61);
    check(
        &format!("query q:\n    from rows\n    select {label} = id\n"),
        &[&format!(
            "cube_statement: query q in m.pietto has alias q__{label}, which is longer than 63 bytes."
        )],
    );
    let ok = project(
        &module(&format!(
            "query q:\n    from rows\n    select {} = id, raw_sql = name\n",
            "x".repeat(60)
        )),
        &[rows("m.pietto", ITEMS)],
    );
    assert!(success(&export(&ok, None, None, None)).contains("name: 'raw_sql'"));
}

#[test]
fn collisions_list_the_whole_selected_bucket_once() {
    let paths = ["a.pietto", "b.pietto", "c.pietto"];
    let modules = paths.map(|path| {
        (
            path,
            format!("{SHAPE}\nquery q:\n    from rows\n    select id\n"),
        )
    });
    let root = project(&modules, &paths.map(|path| rows(path, ITEMS)));
    refused(
        &export(&root, None, None, None),
        2,
        &[
            "cube_input: source rows in a.pietto, source rows in b.pietto, source rows in c.pietto all become cube rows.",
            "cube_statement: query q in a.pietto, query q in b.pietto, query q in c.pietto all become cube q.",
        ],
    );
    refused(
        &export(&root, None, Some("query"), None),
        1,
        &[
            "cube_statement: query q in a.pietto, query q in b.pietto, query q in c.pietto all become cube q.",
        ],
    );
    assert!(
        success(&export(&root, Some(paths[1]), Some("query"), Some("q")))
            .contains("module: 'b.pietto'")
    );
}

#[test]
fn report_inputs_before_the_statement_outcomes_in_authority_order() {
    let first = format!(
        "{SHAPE}\nsource others: Row = postgres.table(\"app.others\")\nquery Bad:\n    from rows\n    select id\n\nquery missing:\n    from others\n    select name\n"
    );
    let second = SHAPE.replace("source rows:", "source Later:");
    let root = project(
        &[("a.pietto", first), ("b.pietto", second)],
        &[
            rows("a.pietto", ITEMS),
            source(
                "b.pietto",
                "Later",
                ITEMS,
                &[("id", "id", INT8), ("name", "name", TEXT)],
            ),
        ],
    );
    let result = export(&root, None, None, None);
    assert_eq!(result.exit_code, 2);
    assert!(result.stdout.is_empty());
    let text = result.stderr.as_str().expect("errors");
    assert!(text.starts_with(concat!(
        "pietto export-cube: error: cube_input: source others in a.pietto needs a relation_rows mapping in the emission contract.\n",
        "pietto export-cube: error: cube_input: source Later in b.pietto has cube name Later, which is not a lowercase snake-case name.\n",
        "pietto export-cube: error: cube_statement: query Bad in a.pietto has cube name Bad, which is not a lowercase snake-case name.\n",
        "pietto.sql-emission.v1 BLOCKED\n",
    )), "{text}");
}

#[test]
fn mapped_sources_require_exactly_the_shape_in_ordinal_order() {
    let complete = rows("m.pietto", ITEMS);
    let id_only = source("m.pietto", "rows", ITEMS, &[("id", "id", INT8)]);
    let reversed = source(
        "m.pietto",
        "rows",
        ITEMS,
        &[("name", "name", TEXT), ("id", "id", INT8)],
    )
    .replace("\"ordinal\":0", "\"ordinal\":9")
    .replace("\"ordinal\":1", "\"ordinal\":0")
    .replace("\"ordinal\":9", "\"ordinal\":1");
    let empty = source("m.pietto", "rows", ITEMS, &[]);
    let modules = module("query q:\n    from rows\n    select id\n");
    for entry in [id_only, reversed, empty] {
        let root = project(&modules, &[entry]);
        let query = export(&root, None, Some("query"), None);
        assert_eq!(query.exit_code, 1);
        assert!(
            query
                .stderr
                .as_str()
                .expect("text")
                .contains("contract_fields_mismatch")
        );
        let result = export(&root, None, Some("source"), None);
        refused(
            &result,
            2,
            &[
                "cube_input: source rows in m.pietto must map every field of its shape once, in shape order.",
            ],
        );
    }
    let root = project(&modules, &[complete]);
    assert!(success(&export(&root, None, Some("source"), None)).contains("name: 'name'"));
}

#[test]
fn physical_identifiers_follow_postgresql_byte_lengths_and_exact_column_identity() {
    let modules = module("query q:\n    from rows\n    select id, name\n");
    let allowed = "x".repeat(63);
    let extra = format!("{allowed}x");
    let second = format!("{allowed}y");
    let with = |schema: &str, table: &str, id: &str, name: &str| {
        let input = source(
            "m.pietto",
            "rows",
            (schema, table),
            &[("id", id, INT8), ("name", name, TEXT)],
        );
        project(&modules, &[input])
    };
    let valid = with(&allowed, &allowed, &allowed, &allowed.to_uppercase());
    for kind in ["query", "source"] {
        assert!(success(&export(&valid, None, Some(kind), None)).contains(&allowed));
    }
    let failure = "cube_input: source rows in m.pietto has a physical namespace or table name that PostgreSQL cannot represent.";
    let id_failure = "cube_input: source rows in m.pietto has a physical column for id that PostgreSQL cannot represent.";
    let name_failure = "cube_input: source rows in m.pietto has a physical column for name that PostgreSQL cannot represent.";
    for (root, lines) in [
        (with(&extra, "items", "id", "name"), vec![failure]),
        (with("app", &extra, "id", "name"), vec![failure]),
        (
            with("app", "items", &"é".repeat(32), "name"),
            vec![id_failure],
        ),
        (
            with("app", "items", &extra, &second),
            vec![id_failure, name_failure],
        ),
    ] {
        refused(&export(&root, None, Some("source"), None), 2, &lines);
        let query = export(&root, None, Some("query"), None);
        assert_eq!(query.exit_code, 1);
        assert!(query.stderr.as_str().expect("text").contains("PIE-B1001"));
    }
    let duplicate = with("app", "items", "same", "same");
    for kind in ["source", "query"] {
        let run = export(&duplicate, None, Some(kind), None);
        assert_eq!(run.exit_code, 2);
        assert!(run.stdout.is_empty());
        assert!(
            run.stderr
                .as_str()
                .expect("text")
                .contains("emission_contract_schema")
        );
    }
}

#[test]
fn source_storage_matches_logical_type_and_nullability() {
    let modules = module("query q:\n    from rows\n    select id, name\n");
    for invalid in [
        TEXT.to_owned(),
        INT8.replace("false", "true"),
        INT8.replace("pg_int8", "my_bigint"),
    ] {
        let input = source(
            "m.pietto",
            "rows",
            ITEMS,
            &[("id", "id", &invalid), ("name", "name", TEXT)],
        );
        let root = project(&modules, &[input]);
        refused(
            &export(&root, None, Some("source"), None),
            2,
            &[
                "cube_input: source rows in m.pietto maps field id to a PostgreSQL representation incompatible with its declaration.",
            ],
        );
        let query = export(&root, None, Some("query"), None);
        assert_eq!(query.exit_code, 1);
        assert!(query.stdout.is_empty());
    }
}

#[test]
fn all_mapped_sources_keep_their_place_and_collision_even_on_bad_field_contracts() {
    let paths = ["a.pietto", "b.pietto", "c.pietto"];
    let modules = paths.map(|path| (path, SHAPE.to_owned()));
    let first = rows(paths[0], ("app", "items$"));
    let last = rows(paths[2], ITEMS).replace(
        r#""premises":["#,
        r#""premises":[{"key":"collation","scope":"source","value":"X"},"#,
    );
    let short = source(paths[1], "rows", ITEMS, &[("id", "id", INT8)]);
    let root = project(&modules, &[last.clone(), short, first]);
    refused(
        &export(&root, None, None, None),
        2,
        &[
            "cube_input: source rows in a.pietto: sql_table contains U+0024, which export-cube does not write.",
            "cube_input: source rows in a.pietto, source rows in b.pietto, source rows in c.pietto all become cube rows.",
            "cube_input: source rows in b.pietto must map every field of its shape once, in shape order.",
            "cube_input: source rows in c.pietto declares a premise inconsistent with the domain of field name.",
        ],
    );
    let module = format!("{SHAPE}\nquery q:\n    from rows\n    select id\n");
    let root = project(&[(paths[2], module)], &[last]);
    let query = export(&root, None, Some("query"), None);
    assert_eq!(query.exit_code, 1);
    assert!(
        query
            .stderr
            .as_str()
            .expect("text")
            .contains("field_domain_premise_mismatch")
    );
}

#[test]
fn every_selected_root_source_needs_a_mapping_even_when_no_query_reads_it() {
    let modules = module(
        "source unused: Row = postgres.table(\"app.unused\")\nquery q:\n    from rows\n    select id\n",
    );
    let root = project(&modules, &[rows("m.pietto", ITEMS)]);
    for (kind, name) in [
        (None, None),
        (Some("source"), None),
        (Some("source"), Some("unused")),
        (None, Some("unused")),
    ] {
        refused(
            &export(&root, None, kind, name),
            2,
            &[
                "cube_input: source unused in m.pietto needs a relation_rows mapping in the emission contract.",
            ],
        );
    }
    for (kind, name) in [
        (Some("source"), Some("rows")),
        (Some("query"), None),
        (None, Some("q")),
    ] {
        assert!(!success(&export(&root, None, kind, name)).contains("unused"));
    }
    let missing = export(&root, None, Some("source"), Some("absent"));
    assert_eq!(missing.exit_code, 2);
    assert!(missing.stdout.is_empty());
    assert!(
        missing
            .stderr
            .as_str()
            .expect("text")
            .contains("emission_selector")
    );
}

#[test]
fn missing_source_mappings_still_participate_in_the_whole_collision_bucket() {
    let paths = ["a.pietto", "b.pietto", "c.pietto"];
    let modules = paths.map(|path| (path, SHAPE.to_owned()));
    let root = project(&modules, &[rows(paths[1], ITEMS)]);
    refused(
        &export(&root, None, Some("source"), None),
        2,
        &[
            "cube_input: source rows in a.pietto needs a relation_rows mapping in the emission contract.",
            "cube_input: source rows in a.pietto, source rows in b.pietto, source rows in c.pietto all become cube rows.",
            "cube_input: source rows in c.pietto needs a relation_rows mapping in the emission contract.",
        ],
    );
    assert!(success(&export(&root, Some(paths[1]), None, None)).contains("module: 'b.pietto'"));
}

#[test]
fn a_constraint_only_shape_cannot_export_an_empty_column_mapping() {
    let module = "m.pietto";
    let body = "shape R:\n    c = check(True)\nsource t: R = postgres.table(\"public.t\")\n";
    let input = source(module, "t", ("public", "t"), &[]);
    let root = project(&[(module, body.into())], &[input]);
    for kind in [None, Some("source")] {
        refused(
            &export(&root, None, kind, None),
            2,
            &["cube_input: source t in m.pietto needs at least one mapped field."],
        );
    }
}

#[test]
fn source_contract_headers_keep_schema_errors_and_distinguish_unsupported_targets() {
    let modules = module("query q:\n    from rows\n    select id\n");
    let root = project(&modules, &[rows("m.pietto", ITEMS)]);
    let path = root.join("contract.json");
    let original = std::fs::read_to_string(&path).expect("contract");
    for (contract, paths) in [
        (
            original.replace("pietto.emission-contract.v1", "not-a-contract"),
            vec!["format"],
        ),
        (
            original.replace(r#","release":"18.6""#, ""),
            vec!["target/release"],
        ),
        (
            original
                .replace("pietto.emission-contract.v1", "not-a-contract")
                .replace(r#""postgres""#, r#""other""#)
                .replace("18.6", " 18.6")
                .replace("relation_rows", "other"),
            vec![
                "format",
                "target/family",
                "target/release",
                "sources/0/scan",
            ],
        ),
    ] {
        std::fs::write(&path, contract).expect("mutated header");
        let source = export(&root, None, Some("source"), None);
        let query = export(&root, None, Some("query"), None);
        assert_eq!(source.exit_code, 2);
        assert!(source.stdout.is_empty());
        assert_eq!(source.stderr, query.stderr);
        let errors: Vec<_> = source
            .stderr
            .as_str()
            .expect("errors")
            .lines()
            .skip(1)
            .collect();
        assert_eq!(errors.len(), paths.len());
        for (line, path) in errors.iter().zip(paths) {
            assert!(
                line.starts_with("error emission_contract_schema: "),
                "{line}"
            );
            assert!(line.ends_with(&format!("(path: {path})")), "{line}");
        }
    }
    std::fs::write(&path, original.replace("18.6", "17.0")).expect("unsupported release");
    refused(
        &export(&root, None, Some("source"), None),
        2,
        &["cube_input: Use an emission contract for PostgreSQL 18.6."],
    );
    let target = original
        .replace("postgres", "mysql")
        .replace("18.6", "8.4.12");
    std::fs::write(&path, target).expect("unsupported target");
    let other = export(&root, None, Some("source"), None);
    assert_eq!((other.exit_code, other.stdout.len()), (2, 0));
    let error = other.stderr.as_str().expect("error");
    assert!(
        error.contains(
            "Emission contract contract.json is for mysql, not for postgres: `pietto emit-sql \
             --dialect mysql` takes it. For postgres, `pietto contract draft "
        ),
        "{error}"
    );
}

/// The document of the TPC-H models: `customer` and `lineitem` stand behind `orders`.
#[test]
fn models_add_keys_joins_measures_and_a_view_for_each() {
    let result = export(&fixture_of_models(), None, None, None);
    assert_eq!(success(&result), include_str!("fixtures/cube_models.yml"));
}

fn fixture_of_models() -> std::path::PathBuf {
    let root = scratch();
    let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/cube_models");
    for path in ["pietto.toml", "shop.pietto", "contract.json"] {
        std::fs::copy(from.join(path), root.join(path)).expect("fixture");
    }
    root
}

/// `path:` lines of `what` in the `omitted` of a document, each with its reason.
fn omitted(yaml: &str) -> Vec<(&str, &str)> {
    let lines: Vec<&str> = yaml.lines().collect();
    let text = |line: &'_ str| -> Option<usize> { line.find('\'').map(|at| at + 1) };
    (lines.windows(2))
        .filter(|pair| pair[1].starts_with("            reason: "))
        .map(|pair| {
            let of = |line: &str| (text(line).expect("quoted"), line.len() - 1);
            let ((a, b), (c, d)) = (of(pair[0]), of(pair[1]));
            (&pair[0][a..b], &pair[1][c..d])
        })
        .collect()
}

#[test]
fn a_selected_cube_is_joined_to_no_cube_outside_the_selection() {
    let result = export(&fixture_of_models(), None, None, Some("orders"));
    let yaml = success(&result);
    assert!(!yaml.contains("joins:"), "{yaml}");
    let reason = "its relation is not in this export";
    assert!(
        omitted(yaml).starts_with(&[("customer", reason), ("lines", reason)]),
        "{yaml}"
    );
    // A member of its own rows stays.
    let count =
        "- name: 'order_count'\n        sql: '{CUBE}.\"o_orderkey\"'\n        type: 'count'\n";
    assert!(yaml.contains(count), "{yaml}");
}

/// The outputs of `kept` have the names that the SQL gives to the columns at other places.
const KEPT: &str =
    "table kept:\n    from rows\n    where id > 1\n    select c1 = id, c0 = name\n\n";

#[test]
fn a_model_of_a_table_reads_its_outputs_by_their_names() {
    let body = format!(
        "{KEPT}model kept:\n    twice = c1 * 2\n    highest = max(c1)\n    names = count_distinct(c0)\n"
    );
    let root = project(&module(&body), &[rows("m.pietto", ITEMS)]);
    let result = export(&root, None, Some("table"), None);
    let yaml = success(&result);
    for member in [
        "name: 'twice'\n        sql: '({CUBE}.\"c1\" * CAST(2 AS pg_catalog.int8))'\n        type: 'number'",
        "name: 'highest'\n        sql: '{CUBE}.\"c1\"'\n        type: 'max'",
        "name: 'names'\n        sql: '{CUBE}.\"c0\"'\n        type: 'count_distinct'",
        "name: 'c1'\n        sql: '{CUBE}.\"c1\"'\n        type: 'number'\n        primary_key: true\n        public: true",
    ] {
        assert!(yaml.contains(member), "{member}\n{yaml}");
    }
}

#[test]
fn a_path_that_cube_cannot_follow_is_left_out_with_its_reason() {
    let two = "shape Free:\n    id: Int\n    name: Text\nsource free: Free = postgres.table(\"app.free\")\nsource more: Row = postgres.table(\"app.more\")\n\n";
    let free = source(
        "m.pietto",
        "free",
        ("app", "free"),
        &[("id", "id", INT8), ("name", "name", TEXT)],
    );
    let more = source(
        "m.pietto",
        "more",
        ("app", "more"),
        &[("id", "id", INT8), ("name", "name", TEXT)],
    );
    let body = format!(
        "{two}model rows:\n    peer = rows on rows.name == peer.name\n    open = free on rows.id == open.id\n    same_name = more on rows.name == same_name.name\n    first = more on rows.id == first.id\n    again = more on rows.id == again.id\n    far = again.name\n"
    );
    let root = project(&module(&body), &[rows("m.pietto", ITEMS), free, more]);
    let result = export(&root, None, None, None);
    let yaml = success(&result);
    assert_eq!(
        omitted(yaml),
        [
            ("peer", "Cube joins no cube to itself"),
            (
                "open",
                "Cube joins cubes with a primary key, and no key of its relation has only fields that are never None"
            ),
            (
                "same_name",
                "several paths lead to this relation; give the second role its own table with one path"
            ),
            (
                "first",
                "several paths lead to this relation; give the second role its own table with one path"
            ),
            (
                "again",
                "several paths lead to this relation; give the second role its own table with one path"
            ),
        ]
    );
    assert!(!yaml.contains("relationship:"));
    // A field over a path needs no join of Cube.
    let far = "sql: '(SELECT \"_p1\".\"name\" FROM \"app\".\"more\" AS \"_p1\" WHERE ({CUBE}.\"id\" = \"_p1\".\"id\"))'";
    assert!(yaml.contains(far), "{yaml}");
}

/// Cube reads a cube that stands twice in a view over its first place, whatever a request asks.
#[test]
fn a_view_holds_each_cube_once() {
    let two = "source hub: Row = postgres.table(\"app.hub\")\nsource more: Row = postgres.table(\"app.more\")\n\n";
    let fields = [("id", "id", INT8), ("name", "name", TEXT)];
    let input = |name: &str| source("m.pietto", name, ("app", name), &fields);
    let body = format!(
        "{two}model rows:\n    hub = hub on rows.id == hub.id\n    more = more on rows.id == more.id\n\nmodel more:\n    hub = hub on more.id == hub.id\n    hub_name = hub.name\n    n = count()\n"
    );
    let root = project(
        &module(&body),
        &[rows("m.pietto", ITEMS), input("hub"), input("more")],
    );
    let result = export(&root, None, None, None);
    let yaml = success(&result);
    assert_eq!(
        omitted(yaml),
        [
            (
                "more.hub",
                "several paths lead to this relation; give the second role its own table with one path"
            ),
            (
                "hub",
                "several paths lead to this relation; give the second role its own table with one path"
            ),
            // The view of `more` has a member of its own with that name.
            ("hub.name", "another member of the view is hub_name too"),
        ]
    );
    let (_, view) = yaml.split_once("- name: 'rows_view'").expect("a view");
    let (view, _) = view
        .split_once("- name: 'more_view'")
        .expect("another view");
    assert_eq!(view.matches("join_path: ").count(), 2, "{view}");
    assert!(!view.contains("join_path: 'rows.hub'"));
    assert!(!view.contains("join_path: 'rows.more.hub'"));
    // It reads its own hub, wherever it stands.
    assert!(
        view.contains("- 'hub_name'\n") && view.contains("- 'n'\n"),
        "{view}"
    );
}

#[test]
fn a_member_that_cube_cannot_hold_is_left_out_with_its_reason() {
    let long = "a_name_of_a_measure_that_is_as_long_as_a_name_may_be_in_a_database";
    let body = format!(
        "model rows:\n    n = count()\n    sql = id * 2\n    {long} = max(id)\n    quoted = concat(name, \"it's\")\n    share = n / total(n)\n    half_share = share / 2\n"
    );
    let root = project(&module(&body), &[rows("m.pietto", ITEMS)]);
    let result = export(&root, None, None, None);
    let alias = format!("the alias rows__{long} is longer than 63 bytes");
    let total = "Cube has no measure for total(...)";
    assert_eq!(
        omitted(success(&result)),
        [
            ("sql", "its name is reserved"),
            (long, alias.as_str()),
            (
                "quoted",
                "its SQL contains U+005C, which export-cube does not write"
            ),
            ("share", total),
            ("half_share", total),
        ]
    );
}

/// Cube may count distinct arguments even after it has grouped the rows by key.
#[test]
fn counts_keep_the_whole_key_and_the_null_test_on_the_argument() {
    let result = export(&fixture_of_models(), None, None, None);
    let yaml = success(&result);
    for count in [
        r#"- name: 'line_count'
        sql: 'ROW({CUBE}."l_orderkey", {CUBE}."l_linenumber")'
        type: 'count'
        filters:
          - sql: '{CUBE}."l_orderkey" IS NOT NULL'"#,
        r#"- name: 'big_count'
        sql: 'CASE WHEN (CAST(1 AS pg_catalog.int8)) IS NOT NULL THEN {CUBE}."o_orderkey" END'"#,
        r#"- name: 'mean_count'
        sql: 'CASE WHEN ({CUBE}."o_totalprice") IS NOT NULL THEN {CUBE}."o_orderkey" END'"#,
    ] {
        assert!(yaml.contains(count), "{yaml}");
    }
}

#[test]
fn a_date_dimension_of_a_model_is_a_time_on_request() {
    let timed = export_typed(&fixture_of_models(), None, None, None, true);
    let yaml = success(&timed);
    let (_, month) = yaml
        .split_once("- name: 'order_month'")
        .expect("a dimension");
    let kind = month
        .lines()
        .find_map(|line| line.trim().strip_prefix("type: "));
    assert_eq!(kind, Some("'time'"));
}

/// The queries that read the members stand in the module of the model, which exports nothing.
#[test]
fn a_model_that_a_module_keeps_to_itself_is_exported() {
    let base = format!("{SHAPE}\nexport (source rows)\n");
    let model = "from \"base.pietto\" import (source rows)\n\nmodel rows:\n    n = count()\n    double = id * 2\n";
    let modules = [("base.pietto", base), ("m.pietto", model.to_owned())];
    let root = project(&modules, &[rows("base.pietto", ITEMS)]);
    let result = export(&root, None, None, None);
    let yaml = success(&result);
    assert!(
        yaml.contains("- name: 'double'\n") && yaml.contains("- name: 'rows_view'\n"),
        "{yaml}"
    );
    assert!(omitted(yaml).is_empty(), "{yaml}");
}

/// Cube's own types compute a measure over distinct rows; what they do not have is left out.
#[test]
fn an_aggregate_without_a_type_of_cube_is_left_out() {
    let body = "model rows:\n    mean = avg(id)\n    middle = median(id)\n    names = string_agg(name, \"-\", order by id)\n    any_big = any(o.id > 2 for o in group)\n";
    let root = project(&module(body), &[rows("m.pietto", ITEMS)]);
    let result = export(&root, None, None, None);
    let yaml = success(&result);
    assert_eq!(
        omitted(yaml),
        [
            ("middle", "Cube has no measure that computes it"),
            ("names", "Cube has no measure that computes it"),
        ]
    );
    assert!(
        yaml.contains("- name: 'mean'\n") && yaml.contains("type: 'avg'\n"),
        "{yaml}"
    );
    // A row that a join of Cube did not find passes no test and counts for none.
    let part = "- name: 'any_big_count'\n        sql: 'CASE WHEN (1) IS NOT NULL THEN {CUBE}.\"id\" END'\n        type: 'count'\n        filters:\n          - sql: '{CUBE}.\"id\" IS NOT NULL AND (({CUBE}.\"id\" > CAST(2 AS pg_catalog.int8)))'\n        public: false\n";
    assert!(yaml.contains(part), "{yaml}");
}

#[test]
fn a_model_join_needs_at_most_one_row_in_one_direction() {
    let source_more = source(
        "m.pietto",
        "more",
        ("app", "more"),
        &[("id", "id", INT8), ("name", "name", TEXT)],
    );
    let body = "source more: Row = postgres.table(\"app.more\")\n\nmodel rows:\n    matches = more on rows.name == matches.name\n";
    let root = project(&module(body), &[rows("m.pietto", ITEMS), source_more]);
    let result = export(&root, None, None, None);
    let yaml = success(&result);
    assert!(!yaml.contains("joins:"));
    assert_eq!(
        omitted(yaml),
        [(
            "matches",
            "it reaches several rows, each of which several rows reach, and Cube has no such join"
        )]
    );
}

#[test]
fn a_collision_leaves_neither_join_nor_a_measure_over_one_of_them() {
    let extra = source(
        "m.pietto",
        "more",
        ("app", "more"),
        &[("id", "id", INT8), ("name", "name", TEXT)],
    );
    let body = "source more: Row = postgres.table(\"app.more\")\n\nmodel more:\n    n = count()\n\nmodel rows:\n    billing = more on rows.id == billing.id\n    shipping = more on rows.id == shipping.id\n    n = count()\n    portion = billing.n / n\n";
    let root = project(&module(body), &[rows("m.pietto", ITEMS), extra]);
    let result = export(&root, None, None, None);
    let yaml = success(&result);
    assert!(!yaml.contains("joins:"));
    let left = omitted(yaml);
    assert_eq!(
        left.iter().map(|&(name, _)| name).collect::<Vec<_>>(),
        ["billing", "shipping", "portion"]
    );
    assert!(left[2].1.contains("billing"), "{yaml}");
}

#[test]
fn a_view_does_not_replace_an_exported_cube() {
    let extra = source(
        "m.pietto",
        "rows_view",
        ("app", "more"),
        &[("id", "id", INT8), ("name", "name", TEXT)],
    );
    let body =
        "source rows_view: Row = postgres.table(\"app.more\")\n\nmodel rows:\n    n = count()\n";
    let root = project(&module(body), &[rows("m.pietto", ITEMS), extra]);
    let result = export(&root, None, None, None);
    let yaml = success(&result);
    assert!(yaml.contains("  - name: 'rows_view'\n    sql_table:"));
    assert!(!yaml.contains("views:"));
    assert_eq!(
        omitted(yaml),
        [("rows_view", "the cube rows_view has the name of its view")]
    );
}

#[test]
fn the_model_module_is_checked_even_if_the_relation_is_declared_elsewhere() {
    let base = format!("{SHAPE}\nexport (source rows)\n");
    let body = "from \"base.pietto\" import (source rows)\n\nmodel rows:\n    n = count()\n";
    let modules = [("base.pietto", base), ("a$b.pietto", body.to_owned())];
    let root = project(&modules, &[rows("base.pietto", ITEMS)]);
    let result = export(&root, None, None, None);
    let yaml = success(&result);
    assert!(!yaml.contains('$'));
    assert!(!yaml.contains("views:"));
    assert_eq!(
        omitted(yaml),
        [(
            "rows_view",
            "its module path contains U+0024, which export-cube does not write"
        )]
    );
}

#[test]
fn a_selected_model_checks_columns_of_unselected_sources_too() {
    let extra = source(
        "m.pietto",
        "more",
        ("app", "more"),
        &[("id", "id", INT8), ("name", "na$me", TEXT)],
    );
    let body = "source more: Row = postgres.table(\"app.more\")\n\nmodel rows:\n    peer = more on rows.id == peer.id\n    other = peer.name\n";
    let root = project(&module(body), &[rows("m.pietto", ITEMS), extra]);
    let result = export(&root, None, None, Some("rows"));
    let yaml = success(&result);
    assert!(!yaml.contains('$'));
    assert!(
        omitted(yaml).contains(&(
            "other",
            "its SQL contains U+0024, which export-cube does not write"
        )),
        "{yaml}"
    );
}

#[test]
fn model_members_have_lineage_and_quotients_guard_the_denominator() {
    let root = fixture_of_models();
    let result = export_with(&root, None, None, None, false, true);
    let yaml = success(&result);
    for (name, field) in [
        ("segment", "c_mktsegment"),
        ("order_total", "o_totalprice"),
        ("per_line", "l_quantity"),
    ] {
        let (_, member) = yaml
            .split_once(&format!("      - name: '{name}'\n"))
            .expect("member");
        let member = member.split("\n      - name:").next().expect("member");
        assert!(
            member.contains("lineage:") && member.contains(&format!("field: '{field}'")),
            "{member}"
        );
    }
    assert!(yaml.contains("NULLIF({CUBE.order_count},"), "{yaml}");
    assert!(yaml.contains("premises:\n"), "{yaml}");
}

#[test]
fn private_measures_fit_postgres_aliases_and_avoid_other_members() {
    let long = "x".repeat(55);
    let body = format!("model rows:\n    p1 = count()\n    {long} = sum(id)\n");
    let root = project(&module(&body), &[rows("m.pietto", ITEMS)]);
    let result = export(&root, None, None, None);
    let yaml = success(&result);
    assert!(
        yaml.contains("- name: 'p2'\n") && yaml.contains("{CUBE.p2}"),
        "{yaml}"
    );
    assert!(!yaml.contains(&format!("{long}_sum")));
}

#[test]
fn a_projected_measure_keeps_its_own_path_and_key_fields() {
    let fields = [("id", "id", INT8), ("cid", "cid", INT8), ("v", "v", INT8)];
    let sources =
        ["orders", "clients"].map(|name| source("m.pietto", name, ("app", name), &fields));
    for condition in ["orders.cid == buyer.id", "orders.id == buyer.cid"] {
        let body = format!(
            r#"shape Row:
    id: Int
    cid: Int
    v: Int
    id_key = unique(id)
source orders: Row = postgres.table("app.orders")
source clients: Row = postgres.table("app.clients")
model orders:
    buyer = clients on {condition}
    gross = sum(v)
    ratio = gross / buyer.amount
    both = gross + buyer.amount
    reverse = buyer.amount + gross
model clients:
    amount = sum(v)
"#
        );
        let root = project(&[("m.pietto", body)], &sources);
        for lineage in [false, true] {
            let result = export_with(&root, None, None, None, false, lineage);
            let yaml = success(&result);
            assert!(omitted(yaml).is_empty(), "{yaml}");
            for (name, sql) in [
                ("ratio", " / NULLIF({CUBE.clients.amount},"),
                ("both", " + {CUBE.clients.amount}"),
                ("reverse", "{CUBE.clients.amount} + "),
            ] {
                let (_, member) = yaml
                    .split_once(&format!("      - name: '{name}'\n"))
                    .expect("measure");
                let member = member.split("\n      - name:").next().expect("measure");
                assert!(member.contains(sql), "{member}");
                if lineage {
                    for source in ["orders", "clients"] {
                        assert!(
                            member.contains(&format!(
                                "source: '{source}'\n                  field: 'v'"
                            )),
                            "{member}"
                        );
                    }
                }
            }
        }
    }
}
#[test]
fn model_lineage_refusals_stay_with_their_sources_and_statements() {
    let upstream = format!("{SHAPE}\nexport (source rows)\n");
    let body = format!(
        r#"from "a$b.pietto" import (source rows as more)
from "base.pietto" import (source rows as base)

table kept:
    from base
    select id, name

{SHAPE}
model kept:
    peer = more on kept.id == peer.id
    other = peer.name

model rows:
    peer = more on rows.id == peer.id
    other = peer.name

query wont:
    from rows
    select sql = id
"#
    );
    let modules = [
        ("a$b.pietto", upstream.clone()),
        ("base.pietto", upstream),
        ("m.pietto", body),
    ];
    let sources = [
        rows("a$b.pietto", ("app", "more")),
        rows("base.pietto", ("app", "base")),
        rows("m.pietto", ITEMS),
    ];
    let root = project(&modules, &sources);
    let run = |kind, lineage| export_with(&root, Some("m.pietto"), kind, None, false, lineage);
    let input = "cube_input: source rows in m.pietto: module path a$b.pietto contains U+0024, which export-cube does not write.";
    let table = "cube_statement: table kept in m.pietto: module path a$b.pietto contains U+0024, which export-cube does not write.";
    let query = "cube_statement: query wont in m.pietto has reserved dimension name sql.";
    refused(&run(None, true), 2, &[input, table, query]);
    refused(&run(Some("source"), true), 2, &[input]);
    refused(&run(Some("table"), true), 1, &[table]);
    refused(&run(None, false), 1, &[query]);
}

fn row_source(name: &str) -> String {
    source(
        "m.pietto",
        name,
        ("app", name),
        &[("id", "id", INT8), ("name", "name", TEXT)],
    )
}

#[test]
fn a_path_dimension_requires_a_matching_row_even_for_constants() {
    for condition in ["rows.id == side.id", "rows.id == side.owner"] {
        let body = format!(
            r#"shape Child:
    id: Int
    owner: Int
    key_id = unique(id)
source children: Child = postgres.table("app.children")
source leaves: Row = postgres.table("app.leaves")
model rows:
    side = children on {condition}
model children:
    leaf = leaves on children.owner == leaf.id
    flat = 42
    band = 1 if id > 0 else 0
model leaves:
    label = "matched"
"#
        );
        let child = source(
            "m.pietto",
            "children",
            ("app", "children"),
            &[("id", "child_key", INT8), ("owner", "owner", INT8)],
        );
        let root = project(
            &module(&body),
            &[rows("m.pietto", ITEMS), child, row_source("leaves")],
        );
        let result = export(&root, None, None, None);
        let yaml = success(&result);
        assert!(omitted(yaml).is_empty(), "{yaml}");
        for (member, key) in [
            ("flat", "child_key"),
            ("band", "child_key"),
            ("label", "id"),
        ] {
            let start = format!(
                "name: '{member}'\n        sql: 'CASE WHEN {{CUBE}}.\"{key}\" IS NOT NULL THEN "
            );
            assert!(yaml.contains(&start), "{start}\n{yaml}");
        }
        assert!(yaml.contains("join_path: 'rows.children.leaves'"));
    }
}

#[test]
fn float_dimensions_show_one_zero_without_changing_aggregate_inputs() {
    let float = r#"{"storage":{"kind":"pg_float8"},"domain":{"kind":"finite_float","format":"binary64"},"nullable":true}"#;
    let body = r#"shape Readings:
    id: Int
    metric: Float | None
    key_id = unique(id)
source readings: Readings = postgres.table("app.readings")
model readings:
    twice = metric * 2
    samples = count(metric)
"#;
    let root = project(
        &[("m.pietto", body.to_owned())],
        &[source(
            "m.pietto",
            "readings",
            ("app", "readings"),
            &[("id", "id", INT8), ("metric", "metric", float)],
        )],
    );
    let result = export(&root, None, None, None);
    let yaml = success(&result);
    assert!(omitted(yaml).is_empty(), "{yaml}");
    let (dimensions, measures) = yaml.split_once("    measures:").expect("measures");
    for name in ["metric", "twice"] {
        let (_, tail) = dimensions
            .split_once(&format!("name: '{name}'\n"))
            .expect("dimension");
        assert!(
            tail.lines()
                .next()
                .is_some_and(|sql| sql.starts_with("        sql: '((") && sql.ends_with(" + 0e0)'")),
            "{yaml}"
        );
    }
    assert!(
        measures.contains("WHEN ({CUBE}.\"metric\") IS NOT NULL"),
        "{yaml}"
    );
    assert!(!measures.contains("+ 0e0"));
}

#[test]
fn local_measure_reads_keep_their_cube_when_other_names_match() {
    let body = r#"source gross_sum: Row = postgres.table("app.gross_sum")
source clients: Row = postgres.table("app.clients")
model rows:
    buyer = clients on rows.id == buyer.id
    clients_view = count()
    gross = sum(id)
    unit = gross / clients_view
    combined = clients_view + buyer.n
model clients:
    n = count()
"#;
    let root = project(
        &module(body),
        &[
            rows("m.pietto", ITEMS),
            row_source("gross_sum"),
            row_source("clients"),
        ],
    );
    let result = export(&root, None, None, None);
    let yaml = success(&result);
    assert!(omitted(yaml).is_empty(), "{yaml}");
    assert!(yaml.contains("COALESCE({CUBE.gross_sum},"), "{yaml}");
    assert!(yaml.contains("NULLIF({CUBE.clients_view},"), "{yaml}");
    assert!(
        yaml.contains("{CUBE.clients_view} + {CUBE.clients.n}"),
        "{yaml}"
    );
}

#[test]
fn a_dotted_step_cannot_cross_a_member_or_the_sql_property() {
    for target in ["name", "clients", "sql", "gross_sum"] {
        let body = format!(
            r#"source {target}: Row = postgres.table("app.{target}")
source outer_rows: Row = postgres.table("app.outer_rows")
model outer_rows:
    inner_rows = rows on outer_rows.id == inner_rows.id
model rows:
    peer = {target} on rows.id == peer.id
    clients = count()
    gross = sum(id)
    combined = clients + peer.n
model {target}:
    n = count()
"#
        );
        let root = project(
            &module(&body),
            &[
                rows("m.pietto", ITEMS),
                row_source(target),
                row_source("outer_rows"),
            ],
        );
        let result = export(&root, None, None, None);
        let yaml = success(&result);
        for name in ["peer", "inner_rows.peer", "combined"] {
            assert!(
                omitted(yaml).iter().any(
                    |(member, reason)| *member == name && reason.contains("property or member")
                ),
                "{yaml}"
            );
        }
        assert!(
            !yaml.contains(&format!("join_path: 'rows.{target}'")),
            "{yaml}"
        );
        assert!(yaml.contains("join_path: 'outer_rows.rows'"));
        assert!(yaml.contains(&format!("{{{target}}}.\"id\"")));
    }
}

#[test]
fn constructor_is_never_a_view_member_or_measure_reference() {
    for expression in ["count()", "id + 1", "sum(id)"] {
        let body =
            format!("model rows:\n    constructor = {expression}\n    builder = count() + 1\n");
        let root = project(&module(&body), &[rows("m.pietto", ITEMS)]);
        let result = export(&root, None, None, None);
        let yaml = success(&result);
        assert_eq!(
            omitted(yaml),
            [(
                "constructor",
                "Cube reserves constructor in member references"
            )]
        );
        assert!(yaml.contains("      - name: 'constructor'\n        "));
        assert!(!yaml.contains("{CUBE.constructor}"));
        assert!(!yaml.contains("          - 'constructor'"));
        assert!(yaml.contains("          - 'builder'"));
    }
}

#[test]
fn a_view_includes_only_names_both_cube_compilers_read() {
    let body =
        "model rows:\n    f = count()\n    fr = id + 2\n    rf = sum(id)\n    ff = count()\n";
    let root = project(&module(body), &[rows("m.pietto", ITEMS)]);
    let result = export(&root, None, None, None);
    let yaml = success(&result);
    assert!(omitted(yaml).is_empty(), "{yaml}");
    let (cube, view) = yaml.split_once("views:").expect("view");
    for name in ["f", "fr", "rf"] {
        assert!(cube.contains(&format!("      - name: '{name}'")));
        assert!(!view.contains(&format!("          - '{name}'")));
    }
    // The wildcard must include every public name and exclude exactly the private sum.
    assert!(cube.contains("      - name: 'ff'"));
    assert!(
        view.ends_with("        includes: '*'\n        excludes:\n          - 'rf_sum'\n"),
        "{view}"
    );
}

#[test]
fn a_short_path_name_is_safe_even_in_omission_metadata() {
    let body = "source more: Row = postgres.table(\"app.more\")\nmodel rows:\n    fr = more on rows.id == fr.id\n    n = count()\n";
    let root = project(
        &module(body),
        &[rows("m.pietto", ITEMS), row_source("more")],
    );
    let result = export(&root, None, None, None);
    let yaml = success(&result);
    assert_eq!(
        omitted(yaml),
        [(
            "rows.fr",
            "Cube 1.6.79 cannot read this name as a string in a view"
        )]
    );
    assert!(!yaml.contains("alias: 'fr'"));
    assert!(yaml.contains("          - 'n'"));
}

#[test]
fn a_function_named_total_keeps_its_own_meaning_and_dependents() {
    let definition = "def cost(level: Int) -> Int:\n    return level + 3\n";
    for imported in [true, false] {
        let (mut modules, local) = if imported {
            (
                vec![("fn.pietto", format!("{definition}\nexport (def cost)\n"))],
                "from \"fn.pietto\" import (def cost as total)\n".to_owned(),
            )
        } else {
            (Vec::new(), definition.replace("cost", "total"))
        };
        modules.push(("m.pietto",format!("{local}\n{SHAPE}\nmodel rows:\n    n = count()\n    k = total(id)\n    higher = total(n)\n    bonus = higher * 2\n    priced = sum(k)\n")));
        let root = project(&modules, &[rows("m.pietto", ITEMS)]);
        let result = export(&root, None, None, None);
        let yaml = success(&result);
        assert!(omitted(yaml).is_empty(), "{yaml}");
        for name in ["k", "higher", "bonus", "priced"] {
            assert!(yaml.contains(&format!("          - '{name}'")), "{yaml}");
        }
        assert!(yaml.contains(" + CAST(3 AS pg_catalog.int8)"), "{yaml}");
    }
}

#[test]
fn a_second_simple_path_can_end_in_a_back_edge() {
    let left = "    via_l = lrows on rows.id == via_l.id";
    let right = "    via_r = rrows on rows.id == via_r.id";
    for (first, second) in [(left, right), (right, left)] {
        let body = format!(
            r#"source lrows: Row = postgres.table("app.lrows")
source rrows: Row = postgres.table("app.rrows")
source child: Row = postgres.table("app.child")
model rows:
{first}
{second}
    n = count()
    both = n + via_l.n
model lrows:
    leaf = child on lrows.id == leaf.id
    n = count()
model rrows:
    leaf = child on rrows.id == leaf.id
model child:
    back = lrows on child.id == back.id
"#
        );
        let root = project(
            &module(&body),
            &[
                rows("m.pietto", ITEMS),
                row_source("lrows"),
                row_source("rrows"),
                row_source("child"),
            ],
        );
        let result = export(&root, None, None, None);
        let yaml = success(&result);
        let (_, views) = yaml.split_once("views:\n").expect("views");
        let (view, _) = views
            .split_once("  - name: 'lrows_view'")
            .expect("first view");
        for name in ["via_l", "via_r.leaf.back", "via_l.leaf", "via_r.leaf"] {
            assert!(
                omitted(view)
                    .iter()
                    .any(|(member, why)| *member == name && why.contains("second role")),
                "{yaml}"
            );
        }
        assert!(view.contains("join_path: 'rows.rrows'"));
        assert!(!view.contains("rows.lrows"));
        assert!(
            omitted(yaml)
                .iter()
                .any(|(member, why)| *member == "both" && why.contains("second role"))
        );
    }
}

#[test]
fn a_model_of_an_import_names_its_view_after_the_declaration() {
    for other in ["rows_view", "basket_view"] {
        let base = format!(
            "{SHAPE}\nsource {other}: Row = postgres.table(\"app.extra\")\nexport (source rows)\n"
        );
        let body = "from \"base.pietto\" import (source rows as basket)\n\nmodel basket:\n    n = count()\n";
        let extra = source(
            "base.pietto",
            other,
            ("app", "extra"),
            &[("id", "id", INT8), ("name", "name", TEXT)],
        );
        let root = project(
            &[("base.pietto", base), ("shop.pietto", body.to_owned())],
            &[rows("base.pietto", ITEMS), extra],
        );
        let result = export(&root, None, None, None);
        let yaml = success(&result);
        if other == "rows_view" {
            assert!(yaml.contains("views:\n  - name: 'basket_view'"), "{yaml}");
            assert!(yaml.contains("join_path: 'rows'"));
            assert!(omitted(yaml).is_empty());
        } else {
            assert!(!yaml.contains("views:"));
            assert_eq!(
                omitted(yaml),
                [(
                    "basket_view",
                    "the cube basket_view has the name of its view"
                )]
            );
        }
    }
}

#[test]
fn only_a_written_join_marks_a_target_without_a_model() {
    for value in ["it's", "plain"] {
        let body = format!(
            "source more: Row = postgres.table(\"app.more\")\nmodel rows:\n    peer = more on rows.id == peer.id and peer.name != \"{value}\"\n"
        );
        let root = project(
            &module(&body),
            &[rows("m.pietto", ITEMS), row_source("more")],
        );
        let result = export(&root, None, None, None);
        let yaml = success(&result);
        let (start, target) = yaml
            .split_once("  - name: 'more'\n    sql_table:")
            .expect("target");
        assert!(start.contains("primary_key: true"));
        assert_eq!(start.contains("relationship:"), value == "plain", "{yaml}");
        assert_eq!(
            target.contains("primary_key: true"),
            value == "plain",
            "{yaml}"
        );
        assert_eq!(target.contains("public: true"), value == "plain");
    }
}

#[test]
fn joins_need_a_bare_reference_even_when_the_view_step_is_shadowed() {
    for target in [
        "this",
        "default",
        "let",
        "groups",
        "user_attributes",
        "security_context",
        "cube",
    ] {
        let body = format!(
            r#"source {target}: Row = postgres.table("app.{target}")
model rows:
    buyer = {target} on rows.id == buyer.id
    n = count()
    combined = n + buyer.m
    default = count()
model {target}:
    m = count()
"#
        );
        let root = project(
            &module(&body),
            &[rows("m.pietto", ITEMS), row_source(target)],
        );
        let result = export(&root, None, None, None);
        let yaml = success(&result);
        assert!(
            yaml.contains("join_path: 'rows'") && yaml.contains("      - name: 'n'"),
            "{yaml}"
        );
        let usable = target == "cube";
        assert_eq!(yaml.contains("relationship:"), usable, "{yaml}");
        assert_eq!(
            yaml.contains(&format!("{{{target}}}.\"id\"")),
            usable,
            "{yaml}"
        );
        assert_eq!(
            yaml.contains("      - name: 'combined'\n        sql:"),
            usable,
            "{yaml}"
        );
        if !usable {
            let entries = omitted(yaml);
            assert!(
                entries.contains(&("combined", "the path buyer has no exported join")),
                "{yaml}"
            );
            assert!(
                entries
                    .iter()
                    .any(|(n, why)| *n == "buyer" && why.contains("join target")),
                "{yaml}"
            );
        }
    }
}

#[test]
fn a_view_starts_at_a_cube_even_when_the_model_uses_an_import_alias() {
    for target in [
        "cube",
        "view",
        "context",
        "view_group",
        "memo",
        "security_context",
        "this",
        "default",
        "require",
    ] {
        for alias in ["", " as basket"] {
            let model = if alias.is_empty() { target } else { "basket" };
            let base = format!(
                "{SHAPE}\nsource {target}: Row = postgres.table(\"app.other\")\nexport (source {target})\n"
            );
            let body = format!(
                "from \"base.pietto\" import (source {target}{alias})\nmodel {model}:\n    n = count()\n"
            );
            let extra = source(
                "base.pietto",
                target,
                ("app", "other"),
                &[("id", "id", INT8), ("name", "name", TEXT)],
            );
            let root = project(
                &[("base.pietto", base), ("shop.pietto", body)],
                &[rows("base.pietto", ITEMS), extra],
            );
            let result = export(&root, None, None, None);
            let yaml = success(&result);
            assert!(yaml.contains("      - name: 'n'"), "{yaml}");
            if target == "require" {
                assert!(yaml.contains("join_path: 'require'"), "{yaml}");
                assert!(omitted(yaml).is_empty(), "{yaml}");
            } else {
                assert!(!yaml.contains("views:"), "{yaml}");
                assert_eq!(
                    omitted(yaml),
                    [(
                        format!("{model}_view").as_str(),
                        format!("Cube cannot start a view at {target}; rename the relation")
                            .as_str()
                    )]
                );
            }
        }
    }
}

#[test]
fn only_exported_calculations_shadow_a_join_target() {
    for expression in [
        "n + buyer.mean",
        "n + buyer.m + count()",
        "n + buyer.m",
        "n + agent.m",
    ] {
        let local = format!(
            "model rows:\n    buyer = clients on rows.id == buyer.id\n    agent = staff on rows.id == agent.id\n    n = count()\n    clients = {expression}\n    other = n + buyer.m\n"
        );
        let remote =
            "model clients:\n    m = count()\n    mean = avg(id)\nmodel staff:\n    m = count()\n";
        for (first, second) in [(local.as_str(), remote), (remote, local.as_str())] {
            let body = format!(
                "source clients: Row = postgres.table(\"app.clients\")\nsource staff: Row = postgres.table(\"app.staff\")\n{first}{second}"
            );
            let root = project(
                &module(&body),
                &[
                    rows("m.pietto", ITEMS),
                    row_source("clients"),
                    row_source("staff"),
                ],
            );
            let result = export(&root, None, None, None);
            let yaml = success(&result);
            let shadowed = expression == "n + agent.m";
            assert_eq!(
                yaml.contains("join_path: 'rows.clients'"),
                !shadowed,
                "{yaml}"
            );
            assert_eq!(yaml.contains("{CUBE.clients.m}"), !shadowed, "{yaml}");
            assert_eq!(yaml.contains("{CUBE.staff.m}"), shadowed, "{yaml}");
            assert_eq!(
                omitted(yaml).iter().any(|(name, _)| *name == "clients"),
                !shadowed,
                "{yaml}"
            );
        }
    }
}

#[test]
fn a_conflict_cycle_does_not_shadow_an_independent_calculation() {
    let body = r#"source clients: Row = postgres.table("app.clients")
source staff: Row = postgres.table("app.staff")
model rows:
    buyer = clients on rows.id == buyer.id
    agent = staff on rows.id == agent.id
    n = count()
    clients = n + agent.m
    staff = n + buyer.m
    other = n + buyer.m
model clients:
    m = count()
model staff:
    m = count()
"#;
    let root = project(
        &module(body),
        &[
            rows("m.pietto", ITEMS),
            row_source("clients"),
            row_source("staff"),
        ],
    );
    let result = export(&root, None, None, None);
    let yaml = success(&result);
    let names: Vec<_> = omitted(yaml).into_iter().map(|(name, _)| name).collect();
    assert_eq!(names, ["clients", "staff"], "{yaml}");
    assert!(yaml.contains("join_path: 'rows.clients'"));
    assert!(yaml.contains("join_path: 'rows.staff'"));
    assert!(yaml.contains("{CUBE.clients.m}"));
}

#[test]
fn each_ambiguous_route_names_its_shared_tail_in_declaration_order() {
    let left = "    lefty = apples on rows.id == lefty.id";
    let right = "    righty = plums on rows.id == righty.id";
    for (first, second, paths) in [
        (left, right, ["lefty.merge.tail", "righty.pick.tail"]),
        (right, left, ["righty.pick.tail", "lefty.merge.tail"]),
    ] {
        let body = format!(
            r#"source apples: Row = postgres.table("app.apples")
source plums: Row = postgres.table("app.plums")
source pears: Row = postgres.table("app.pears")
source seeds: Row = postgres.table("app.seeds")
model rows:
{first}
{second}
model apples:
    merge = pears on apples.id == merge.id
model plums:
    pick = pears on plums.id == pick.id
model pears:
    tail = seeds on pears.id == tail.id
model seeds:
    back = rows on seeds.id == back.id
"#
        );
        let root = project(
            &module(&body),
            &[
                rows("m.pietto", ITEMS),
                row_source("apples"),
                row_source("plums"),
                row_source("pears"),
                row_source("seeds"),
            ],
        );
        let result = export(&root, None, None, None);
        let yaml = success(&result);
        let view = yaml
            .split_once("  - name: 'rows_view'")
            .expect("root view")
            .1
            .split_once("  - name: 'apples_view'")
            .expect("next view")
            .0;
        let names: Vec<_> = omitted(view)
            .into_iter()
            .filter_map(|(name, reason)| {
                assert!(reason.contains("second role"), "{view}");
                name.ends_with(".tail").then_some(name)
            })
            .collect();
        assert_eq!(names, paths, "{view}");
        assert_eq!(omitted(view).len(), 4, "{view}");
        assert!(
            view.contains("join_path: 'rows.apples'") && view.contains("join_path: 'rows.plums'")
        );
    }
}

#[test]
fn too_many_ambiguous_paths_refuse_the_whole_export() {
    // Every permutation of the other eight cubes is a simple path.
    let mut body = String::new();
    let mut sources = vec![rows("m.pietto", ITEMS)];
    for i in 0..9 {
        body.push_str(&format!(
            "source t{i}: Row = postgres.table(\"app.t{i}\")\n"
        ));
        sources.push(row_source(&format!("t{i}")));
    }
    for i in 0..9 {
        body.push_str(&format!("model t{i}:\n"));
        for j in (0..9).filter(|j| *j != i) {
            body.push_str(&format!("    via{j} = t{j} on t{i}.id == via{j}.id\n"));
        }
    }
    let root = project(&module(&body), &sources);
    refused(
        &export(&root, None, None, None),
        2,
        &[
            "batch_output_limit: Cube path omissions exceed the 64 MiB output limit; narrow the exact selectors.",
        ],
    );
}
