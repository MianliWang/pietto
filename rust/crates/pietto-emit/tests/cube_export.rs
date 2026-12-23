//! Public Cube exporter, driven on the same projects as the dbt exporter.
use std::path::Path;
use std::sync::Arc;

use pietto_argparse::Version;
use pietto_emit::_project::project_cube_export::{ExportRequest, run_export_cube};
use pietto_emit::_project::project_sql_emission_cli::ProjectEmitResult;
use pyvalue::PyStr;

use crate::export_cases::{
    INT8, ITEMS, SHAPE, TEXT, fixture, module, project, rows, scratch, source,
};

fn export(
    root: &Path,
    module: Option<&str>,
    kind: Option<&str>,
    name: Option<&str>,
) -> Arc<ProjectEmitResult> {
    export_typed(root, module, kind, name, false)
}

fn export_typed(
    root: &Path,
    module: Option<&str>,
    kind: Option<&str>,
    name: Option<&str>,
    time_dimensions: bool,
) -> Arc<ProjectEmitResult> {
    run_export_cube(
        &ExportRequest {
            time_dimensions,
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
fn a_projected_integer_order_key_keeps_its_own_label() {
    let body = "query q:\n    from rows\n    select opposite = -id\n    order by opposite desc\n";
    let root = project(&module(body), &[rows("m.pietto", ITEMS)]);
    let result = export(&root, None, Some("query"), Some("q"));
    assert!(success(&result).contains("          - column: 'opposite'\n            direction: 'desc'\n            nulls: 'first'\n"));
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
        "query constructor:\n    from rows\n    select sql = id, sql_table = name, class = id\n",
        &[
            "cube_statement: query constructor in m.pietto has reserved cube name constructor.",
            "cube_statement: query constructor in m.pietto has reserved dimension name sql.",
            "cube_statement: query constructor in m.pietto has reserved dimension name sql_table.",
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
    for target in [
        original
            .replace("postgres", "mysql")
            .replace("18.6", "8.4.12"),
        original.replace("18.6", "17.0"),
    ] {
        std::fs::write(&path, target).expect("unsupported target");
        refused(
            &export(&root, None, Some("source"), None),
            2,
            &["cube_input: Use an emission contract for PostgreSQL 18.6."],
        );
    }
}
