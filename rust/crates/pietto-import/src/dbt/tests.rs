use super::*;

const META: &str = r#""dbt_version": "1.12.8", "project_name": "shop", "adapter_type": "postgres""#;

fn node(id: &str, materialized: &str, parents: &[&str], sql: &str) -> String {
    let name = id.rsplit('.').next().unwrap();
    configured((id, name), materialized, "", parents, sql)
}

/// A model with its alias and with more members of its `config`.
fn configured(
    (id, alias): (&str, &str),
    materialized: &str,
    more: &str,
    parents: &[&str],
    sql: &str,
) -> String {
    let name = id.split('.').nth(2).unwrap();
    let version = id.split(".v").nth(1).unwrap_or("null");
    format!(
        r#""{id}": {{"resource_type": "model", "name": "{name}", "package_name": "shop", "language": "sql",
            "original_file_path": "models/staging/{name}.sql", "path": "staging/{name}.sql", "compiled_path": "target/compiled/shop/models/{name}.sql",
            "database": "shop", "schema": "marts", "alias": "{alias}",
            "relation_name": {}, "compiled": true, "compiled_code": {sql:?}, "version": {version},
            "config": {{{more}"materialized": "{materialized}"}}, "depends_on": {{"nodes": {parents:?}}}}}"#,
        if materialized == "ephemeral" {
            "null".to_owned()
        } else {
            format!("{:?}", format!("\"shop\".\"marts\".\"{alias}\""))
        },
    )
}

fn test(kind: &str, on: &str, kwargs: &str, parents: &[&str]) -> String {
    let attached = if on.starts_with("source.") {
        "null".to_owned()
    } else {
        format!("{on:?}")
    };
    let name = format!("{kind}_{}", on.replace('.', "_"));
    format!(
        r#""test.shop.{name}": {{"resource_type": "test", "name": "{name}", "attached_node": {attached},
            "test_metadata": {{"name": "{kind}", "namespace": null, "kwargs": {{{kwargs}}}}},
            "config": {{"enabled": true, "severity": "ERROR", "where": null, "limit": null, "fail_calc": "count(*)", "error_if": "!= 0"}},
            "depends_on": {{"nodes": {parents:?}, "macros": ["macro.dbt.test_{kind}"]}}}}"#
    )
}

fn listed(id: &str, schema: &str, columns: &[(&str, &str)]) -> String {
    let columns: Vec<String> = (columns.iter().enumerate())
        .map(|(i, (name, kind))| {
            format!(
                r#""{name}": {{"name": "{name}", "type": "{kind}", "index": {}}}"#,
                i + 1
            )
        })
        .collect();
    let name = id.rsplit('.').next().unwrap();
    format!(
        r#""{id}": {{"metadata": {{"type": "VIEW", "schema": "{schema}", "name": "{name}", "database": "shop"}}, "columns": {{{}}}}}"#,
        columns.join(", ")
    )
}

const ORDERS: &str = "source.shop.raw.orders";
const STAGED: &str = "model.shop.stg_orders";

fn shop(models: &[String], tests: &[String]) -> Project {
    project(&artifacts(models, tests), "postgres", None).unwrap()
}

/// The two artifacts of a project over one source. The catalog lists it and [`STAGED`].
fn artifacts(models: &[String], tests: &[String]) -> [(String, Vec<u8>); 2] {
    let built = models.iter().any(|m| m.contains(&format!("{STAGED:?}: ")));
    let staged = [("order_id", "bigint"), ("status", "text")];
    let staged = built.then(|| listed(STAGED, "marts", &staged));
    let nodes: Vec<String> = models.iter().chain(tests).cloned().collect();
    let orders = listed(ORDERS, "raw", &[("id", "bigint"), ("status", "text")]);
    written("postgres", &nodes, staged.as_slice(), &[orders])
}

/// The two artifacts of `adapter` with these nodes, and the catalog's entries of the relations that
/// it lists of them and of the sources.
fn written(
    adapter: &str,
    nodes: &[String],
    built: &[String],
    sources: &[String],
) -> [(String, Vec<u8>); 2] {
    let meta = META.replace("postgres", adapter);
    let part = |entry: &str, key: &str| -> String {
        let (_, rest) = entry.split_once(&format!("\"{key}\": \"")).unwrap();
        rest.split('"').next().unwrap().to_owned()
    };
    let source = |entry: &String| {
        let (id, schema, name) = (
            entry.split('"').nth(1).unwrap(),
            part(entry, "schema"),
            part(entry, "name"),
        );
        let relation = format!("\"shop\".\"{schema}\".\"{name}\"");
        format!(
            r#""{id}": {{"resource_type": "source", "database": "shop", "schema": "{schema}", "identifier": "{name}", "relation_name": {relation:?}}}"#
        )
    };
    let declared: Vec<String> = sources.iter().map(source).collect();
    let manifest = format!(
        r#"{{"metadata": {{"dbt_schema_version": "https://schemas.getdbt.com/dbt/manifest/v12.json", {meta}}},
            "nodes": {{{}}}, "sources": {{{}}}}}"#,
        nodes.join(", "),
        declared.join(", ")
    );
    let catalog = format!(
        r#"{{"metadata": {{"dbt_schema_version": "https://schemas.getdbt.com/dbt/catalog/v1.json", {meta}}}, "errors": null,
            "nodes": {{{}}}, "sources": {{{}}}}}"#,
        built.join(", "),
        sources.join(", ")
    );
    [
        ("manifest.json".to_owned(), manifest.into_bytes()),
        ("catalog.json".to_owned(), catalog.into_bytes()),
    ]
}

const RENAMED: &str = "with source as (\n    select * from \"shop\".\"raw\".\"orders\"\n), renamed as (\n    select id as order_id, lower(status) as status from source\n)\nselect * from renamed";

#[test]
fn models_follow_what_they_read_and_an_incremental_one_is_refused() {
    let p = shop(
        &[
            node("model.shop.a_last", "table", &[STAGED], "select 1"),
            node("model.shop.seen", "incremental", &[STAGED], "select 1"),
            node(STAGED, "view", &[ORDERS], RENAMED),
        ],
        &[],
    );
    let order: Vec<_> = p
        .models
        .iter()
        .map(|m| (m.name.as_str(), m.place().module))
        .collect();
    assert_eq!(
        order,
        [
            ("stg_orders", "models/staging/stg_orders.pietto".to_owned()),
            ("a_last", "models/staging/a_last.pietto".to_owned())
        ]
    );
    let refused: Vec<_> = p
        .refused
        .iter()
        .map(|r| (r.path.as_str(), r.detail))
        .collect();
    assert_eq!(
        refused,
        [("models/staging/seen.sql", "dbt_model_not_admitted")]
    );
}

#[test]
fn a_test_of_a_model_that_keeps_every_row_is_stated_of_its_source() {
    let tests = [
        test("unique", STAGED, r#""column_name": "order_id""#, &[STAGED]),
        test(
            "not_null",
            STAGED,
            r#""column_name": "order_id""#,
            &[STAGED],
        ),
    ];
    let filtered = RENAMED.replace("from source", "from source where id > 1");
    let last = |sql: &str| RENAMED.replace("select * from renamed", sql);
    for (sql, count, key) in [
        (RENAMED, 2, true),
        (filtered.as_str(), 0, false),
        (&last("select R.* from renamed r"), 2, true),
        (&last("select renamed.* from renamed r"), 0, false),
        (&last(r#"select "R".* from renamed r"#), 0, false),
        (&last("select r.*, 0 as order_id from renamed r"), 0, false),
        (
            &last("select r.* from renamed r cross join source s"),
            0,
            false,
        ),
    ] {
        let p = shop(&[node(STAGED, "view", &[ORDERS], sql)], &tests);
        let work = p.declare(&BTreeSet::new(), "postgres").unwrap();
        assert_eq!(work.stated.len(), count, "{sql}");
        assert_eq!(p.open(&work).len(), 2 - count, "{sql}");
        let [module] = &work.modules[..] else {
            panic!("one module")
        };
        assert_eq!(module.path, "sources/raw.pietto");
        let text = module.text();
        assert_eq!(
            text.contains("    id: Int\n") && text.contains("orders_id_key = unique(id)"),
            key,
            "{text}"
        );
    }
}

#[test]
fn a_model_that_is_not_converted_is_declared_as_a_table() {
    let p = shop(&[node(STAGED, "incremental", &[ORDERS], RENAMED)], &[]);
    let tables = p.refused.iter().map(|r| r.id.clone()).collect();
    let work = p.declare(&tables, "postgres").unwrap();
    assert_eq!(work.known[STAGED].place.module, "sources/dbt_tables.pietto");
    assert_eq!(work.whole_contract().matches("\"selector\"").count(), 2);
}

#[test]
fn a_model_name_becomes_a_query_name() {
    for (name, query) in [
        ("orders", "orders"),
        ("my-model.x", "my_model_x"),
        ("2024", "_2024"),
        ("order", "order_model"),
    ] {
        assert_eq!(query_name(name), query);
    }
}

#[test]
fn a_test_becomes_the_check_of_the_same_rows() {
    let field = |storage: &str, nullable| {
        let field = crate::convert::Field {
            name: "id".to_owned(),
            column: "id".to_owned(),
            storage: storage.to_owned(),
            decimal: None,
            nullable,
            collation: None,
            labels: Vec::new(),
        };
        let source = crate::convert::Source {
            name: "orders".to_owned(),
            namespace: "raw".to_owned(),
            relation: "orders".to_owned(),
            fields: vec![field],
            left_out: None,
        };
        map::columns_of(&source, "postgres").remove(0)
    };
    let accepted = |values: &[&str], quoted| Claim::AcceptedValues {
        values: values.iter().map(|v| string(*v)).collect(),
        quoted,
    };
    let id = field("pg_int8", true);
    let status = field("pg_text", false);
    let parent = Claim::Relationships {
        parent: String::new(),
        field: String::new(),
    };
    for (claim, of, expected) in [
        (Claim::NotNull, &id, Some("ensure id is not None")),
        (
            Claim::Unique,
            &id,
            Some("where id is not None\n    group by id\n    ensure count() == 1"),
        ),
        (
            parent,
            &id,
            Some("ensure orders.id is None or any(parent.id == orders.id for parent in customers)"),
        ),
        (
            accepted(&["open"], true),
            &status,
            Some("ensure id in (\"open\",)"),
        ),
        (
            accepted(&["1", "2"], true),
            &id,
            Some("ensure id is None or id in (1, 2)"),
        ),
        (accepted(&["01"], true), &id, None),
        (accepted(&["it''s"], true), &status, None),
        (accepted(&["open"], false), &status, None),
        (accepted(&[], true), &status, None),
    ] {
        let found = lines(
            &claim,
            ("orders", of),
            Some(("customers", &id)),
            None,
            "postgres",
        );
        assert_eq!(found, expected.map(|body| format!("    {body}\n")));
    }
}

/// The module calls the output `column_2`, which PostgreSQL names after the column in its ELSE.
#[test]
fn a_test_finds_a_column_by_the_name_that_the_server_gives_it() {
    let sql = "select id, case when id > 2 then 0 else id_2 end from \"shop\".\"raw\".\"pairs\" p order by p.id_2, id";
    let columns = [("id", "bigint"), ("id_2", "bigint")];
    let pairs = "source.shop.raw.pairs";
    let child = "model.shop.child";
    let column = r#""column_name": "id_2""#;
    let to = r#""column_name": "id", "to": "ref('stg_orders')", "field": "id_2""#;
    let nodes = [
        node(STAGED, "table", &[pairs], sql),
        node(
            child,
            "table",
            &[pairs],
            "select id from \"shop\".\"raw\".\"pairs\" p",
        ),
        test("not_null", STAGED, column, &[STAGED]),
        test("unique", STAGED, column, &[STAGED]),
        test("relationships", child, to, &[child, STAGED]),
    ];
    let built = [
        listed(STAGED, "marts", &columns),
        listed(child, "marts", &columns[..1]),
    ];
    let files = written(
        "postgres",
        &nodes,
        &built,
        &[listed(pairs, "raw", &columns)],
    );
    let p = project(&files, "postgres", None).unwrap();
    let work = whole(&p).unwrap();
    assert_eq!(work.left().count(), 0);
    let texts: String = work.modules.iter().map(Module::text).collect();
    for line in [
        "ensure column_2 is not None",
        "group by column_2",
        "parent.column_2 == child.id",
    ] {
        assert!(texts.contains(line), "{line}: {texts}");
    }
}

#[test]
fn an_import_takes_another_name_beside_a_model_of_its_own() {
    let place = Place {
        module: "sources/raw.pietto".to_owned(),
        kind: "source",
        name: "orders".to_owned(),
    };
    let mut imports = Imports {
        taken: BTreeSet::from(["orders".to_owned()]),
        named: Vec::new(),
    };
    assert_eq!(imports.name(&place), "raw_orders");
    assert_eq!(imports.name(&place), "raw_orders");
    assert_eq!(imports.lines(), "");
    imports.read(&place);
    assert_eq!(
        imports.lines(),
        "from \"sources/raw.pietto\" import source orders as raw_orders\n"
    );
}

#[test]
fn a_drafted_relationship_is_found_by_its_equality() {
    let module = "shape Orders:\n    id: Int\n\nsource orders: Orders = x\n\nsource customers: Customers = y\n\nrelationship OrdersCustomers(child: Orders, parent: Customers): child.customer_id == parent.id\n";
    let found = |column| relationship(module, ("orders", column), ("customers", "id"));
    assert_eq!(found("customer_id"), Some("OrdersCustomers"));
    assert_eq!(found("id"), None);
}

/// Each model converted in its order, and each open test as a check.
fn whole(p: &Project) -> Result<Work, DraftError> {
    whole_on(p, "postgres")
}

fn whole_on(p: &Project, dialect: &str) -> Result<Work, DraftError> {
    let tables: BTreeSet<String> = p.refused.iter().map(|r| r.id.clone()).collect();
    let mut work = p.declare(&tables, dialect)?;
    for model in &p.models {
        if let Ok(made) = p.convert(model, &work, dialect) {
            work.add(made, String::new());
        }
    }
    for test in p.open(&work) {
        match p.check(test, &work, dialect) {
            Ok(check) => work.keep(check),
            Err(why) => work.leave(test.name.clone(), why),
        }
    }
    Ok(work)
}

#[test]
fn an_ephemeral_model_that_another_reads_is_inlined_with_it() {
    let base = "select id, status from \"shop\".\"raw\".\"orders\"";
    let open = "select id from __dbt__cte__base where status = 'open'";
    let with = |own: &str, rest: &str| format!("with __dbt__cte__base as (\n{base}\n){own} {rest}");
    let unique = test(
        "unique",
        "model.shop.open",
        r#""column_name": "id""#,
        &["model.shop.open"],
    );
    let p = shop(
        &[
            node("model.shop.base", "ephemeral", &[ORDERS], base),
            node(
                "model.shop.open",
                "ephemeral",
                &["model.shop.base"],
                &with("", open),
            ),
            node(
                "model.shop.report",
                "view",
                &["model.shop.open"],
                &with(
                    &format!(", __dbt__cte__open as (\n{open}\n)"),
                    "select * from __dbt__cte__open",
                ),
            ),
        ],
        &[unique],
    );
    let work = whole(&p).unwrap();
    let [_, base, open, report] = &work.modules[..] else {
        panic!("{:?}", work.modules)
    };
    assert!(base.text().contains("query base:\n    from orders\n"));
    assert!(open.text().contains("    from base\n"), "{}", open.text());
    // The catalog lists no ephemeral model, and its test is a check all the same.
    assert!(
        open.text()
            .contains("    group by id\n    ensure count() == 1\n")
    );
    let expected = "# Imported from the dbt model model.shop.report; review before use.
from \"models/staging/open.pietto\" import query open
export query report

query report:
    from open
    select:
        id
";
    assert_eq!(report.text(), expected);
}

#[test]
fn a_check_takes_no_name_that_the_query_gives() {
    let sql = "with orders as (select * from \"shop\".\"marts\".\"stg_orders\") select order_id from orders";
    let report = "model.shop.report";
    let parent = test(
        "relationships",
        report,
        r#""column_name": "order_id", "to": "source('raw', 'orders')", "field": "id""#,
        &[ORDERS, report],
    );
    let p = shop(
        &[
            node(
                STAGED,
                "view",
                &[ORDERS],
                &RENAMED.replace("from source", "from source where id > 1"),
            ),
            node(report, "ephemeral", &[STAGED], sql),
        ],
        &[parent],
    );
    let work = whole(&p).unwrap();
    let text = work.modules[2].text();
    assert!(
        text.contains("from \"sources/raw.pietto\" import source orders as raw_orders\n")
            && text.contains("    let orders:\n        from stg_orders\n")
            && text.contains("any(parent.id == report.order_id for parent in raw_orders)"),
        "{text}"
    );
}

#[test]
fn a_package_has_a_folder_and_two_models_of_one_name_differ() {
    let own = node("model.shop.orders", "view", &[ORDERS], "select id from t");
    let other = node("model.base.Orders", "view", &[ORDERS], "select id from t")
        .replace(r#""package_name": "shop""#, r#""package_name": "base""#);
    let p = shop(&[own, other], &[]);
    let modules: Vec<_> = p.models.iter().map(|m| m.place().module).collect();
    assert_eq!(
        modules,
        [
            "models/base/staging/Orders.pietto",
            "models/staging/orders_.pietto"
        ]
    );
}

/// The next number of a linear congruential generator.
fn next(state: &mut u64) -> usize {
    *state = state
        .wrapping_mul(6_364_136_223_846_793_005)
        .wrapping_add(1);
    usize::try_from(*state >> 33).unwrap()
}

/// The end of the JSON value that starts at `at`.
fn end_of(text: &str, at: usize) -> usize {
    let (mut depth, mut quoted, mut escaped) = (0, false, false);
    for (i, c) in text[at..].char_indices() {
        let after = at + i + c.len_utf8();
        if quoted {
            (quoted, escaped) = (escaped || c != '"', !escaped && c == '\\');
            if quoted {
                continue;
            }
        } else {
            match c {
                '"' => quoted = true,
                '{' | '[' => depth += 1,
                ',' | '}' | ']' if depth == 0 => return at + i,
                '}' | ']' => depth -= 1,
                _ => {}
            }
        }
        if !quoted && depth == 0 && matches!(c, '"' | '}' | ']') {
            return after;
        }
    }
    text.len()
}

/// The text with the value of one member replaced, by nothing of its type or by another value.
fn mutated(text: &str, state: &mut u64) -> String {
    let starts: Vec<usize> = text.match_indices("\":").map(|(i, _)| i + 2).collect();
    let value = |state: &mut u64| {
        let at = starts[next(state) % starts.len()];
        (at, end_of(text, at))
    };
    let ((a, a_end), (b, b_end)) = (value(state), value(state));
    let put = match next(state) % 9 {
        0 => "null",
        1 => "[]",
        2 => "{}",
        3 => "7",
        4 => "\"\"",
        5 => "[null]",
        _ => &text[b..b_end],
    };
    [&text[..a], put, &text[a_end..]].concat()
}

#[test]
fn mutated_artifacts_are_answered_without_a_panic() {
    let report = "model.shop.report";
    let models = [
        node(STAGED, "view", &[ORDERS], RENAMED),
        node("model.shop.seen", "incremental", &[STAGED], "select 1"),
        node(
            report,
            "table",
            &[STAGED],
            "select status, count(*) as n from \"shop\".\"marts\".\"stg_orders\" group by 1",
        ),
    ];
    let tests = [
        test("unique", STAGED, r#""column_name": "order_id""#, &[STAGED]),
        test(
            "accepted_values",
            STAGED,
            r#""column_name": "status", "values": ["open", "it"]"#,
            &[STAGED],
        ),
        test(
            "relationships",
            ORDERS,
            r#""column_name": "id", "to": "ref('stg_orders')", "field": "order_id""#,
            &[STAGED, ORDERS],
        ),
    ];
    let files = artifacts(&models, &tests);
    let mut state = 20_261_224;
    let (mut read, mut converted, mut checks) = (0, 0, 0);
    for round in 0..4_000 {
        let mut files = files.clone();
        if round > 0 {
            for _ in 0..=next(&mut state) % 2 {
                let file = &mut files[usize::from(next(&mut state).is_multiple_of(4))].1;
                let text = String::from_utf8(std::mem::take(file)).unwrap();
                *file = mutated(&text, &mut state).into_bytes();
            }
        }
        let Ok(p) = project(&files, "postgres", None) else {
            continue;
        };
        read += 1;
        let Ok(work) = whole(&p) else { continue };
        converted += work.models.len();
        checks += work
            .checks
            .iter()
            .filter(|(_, check)| check.is_ok())
            .count();
        assert_ne!(review(&p, &work, &files), Value::Null);
        if round == 0 {
            assert_eq!((converted, checks), (2, 2));
        }
    }
    assert!(
        read > 1_000 && converted > read,
        "{read} {converted} {checks}"
    );
}

const COLUMNS: &[(&str, &str)] = &[("id", "bigint"), ("status", "text")];

/// The one model of the project, converted, or the words of its refusals with their parts.
fn only_model(p: &Project, dialect: &str) -> Result<String, Vec<(&'static str, Option<String>)>> {
    let work = p.declare(&BTreeSet::new(), dialect).unwrap();
    match p.convert(&p.models[0], &work, dialect) {
        Ok(made) => Ok(made.module().text()),
        Err(refused) => Err(refused
            .refusals
            .into_iter()
            .map(|r| (r.word, r.part))
            .collect()),
    }
}

#[test]
fn a_duckdb_table_is_found_in_any_schema_and_two_of_one_name_are_named() {
    let read = |schema: &str, of: &[String]| {
        let sql = format!("select id from \"shop\".\"{schema}\".\"orders\"");
        let model = node("model.shop.a", "view", &[ORDERS], &sql);
        let p = project(&written("duckdb", &[model], &[], of), "duckdb", None).unwrap();
        only_model(&p, "duckdb")
    };
    let columns = [("id", "BIGINT"), ("status", "VARCHAR")];
    let main = listed(ORDERS, "main", &columns);
    let text = read("main", std::slice::from_ref(&main)).unwrap();
    assert!(text.contains("import source orders\n"), "{text}");
    // Arrow registers both under `orders`.
    let other = listed("source.shop.crm.orders", "crm", &columns);
    let refused = read("main", &[main, other]).unwrap_err();
    let [("dbt_table", Some(why))] = &refused[..] else {
        panic!("{refused:?}")
    };
    assert!(why.contains("crm.orders and main.orders"), "{why}");
}

#[test]
fn an_enforced_contract_has_to_keep_each_value_and_the_order_of_a_text() {
    let sql = "select id, amount * 0.15 as tax, note, placed from \"shop\".\"raw\".\"orders\"";
    let given = [
        ("id", "bigint"),
        ("amount", "numeric(12,2)"),
        ("note", "text"),
        ("placed", "timestamp(6) without time zone"),
    ];
    let contract = r#""contract": {"enforced": true}, "#;
    let of = |materialized: &str, more: &str, types: [&str; 4]| {
        let model = configured(("model.shop.a", "a"), materialized, more, &[ORDERS], sql);
        let names = ["id", "tax", "note", "placed"];
        let columns: Vec<_> = names.into_iter().zip(types).collect();
        let built = listed("model.shop.a", "marts", &columns);
        let files = written(
            "postgres",
            &[model],
            &[built],
            &[listed(ORDERS, "raw", &given)],
        );
        only_model(&project(&files, "postgres", None).unwrap(), "postgres")
    };
    let kept = [
        "integer",
        "numeric(14,4)",
        "text",
        "timestamp without time zone",
    ];
    assert!(of("table", contract, kept).is_ok());
    // dbt lists the columns as the contract does, and `SELECT *` over the table with them.
    let swapped = [("status", "text"), ("id", "bigint")];
    let sql = "select id, status from \"shop\".\"raw\".\"orders\"";
    let model = configured(("model.shop.a", "a"), "table", contract, &[ORDERS], sql);
    let built = [listed("model.shop.a", "marts", &swapped)];
    let files = written(
        "postgres",
        &[model],
        &built,
        &[listed(ORDERS, "raw", COLUMNS)],
    );
    let refused = only_model(&project(&files, "postgres", None).unwrap(), "postgres");
    let order = Some("its columns in another order".to_owned());
    assert_eq!(refused, Err(vec![("dbt_contract", order)]));
    for (at, other) in [
        (1, "numeric(12,2)"),
        (1, "bigint"),
        (2, "character varying(5)"),
        (3, "timestamp(0) without time zone"),
        (3, "date"),
    ] {
        let mut types = kept;
        types[at] = other;
        let refused = of("table", contract, types).unwrap_err();
        let [("dbt_contract", Some(column))] = &refused[..] else {
            panic!("{refused:?}")
        };
        assert!(column.ends_with(&format!(" as {other}")), "{column}");
        // Without a contract the table has the types of the SQL, and a view is never cast.
        assert!(of("table", "", types).is_ok(), "{other}");
        assert!(of("view", contract, types).is_ok(), "{other}");
    }
}

#[test]
fn a_test_of_what_the_draft_leaves_out_is_no_declaration() {
    let time = [("id", "bigint"), ("at", "time without time zone")];
    let day = [("id", "bigint")];
    let of =
        |kind, on: &str, column| test(kind, on, &format!(r#""column_name": "{column}""#), &[on]);
    let days = "source.shop.raw.2024_days";
    let tests = [
        of("not_null", ORDERS, "at"),
        of("unique", ORDERS, "id"),
        of("not_null", days, "id"),
    ];
    let sources = [listed(ORDERS, "raw", &time), listed(days, "raw", &day)];
    let p = project(
        &written("postgres", &tests, &[], &sources),
        "postgres",
        None,
    )
    .unwrap();
    let work = whole(&p).unwrap();
    let stated: Vec<_> = (work.stated.iter())
        .map(|i| p.artifacts.tests[*i].name.as_str())
        .collect();
    assert_eq!(stated, ["unique_source_shop_raw_orders"]);
    let left: Vec<_> = (work.checks.iter())
        .map(|(name, check)| (name.as_str(), check.clone().unwrap_err()))
        .collect();
    let (table, column) = (
        "the project does not declare its table".to_owned(),
        "the project does not declare its column".to_owned(),
    );
    assert_eq!(
        left,
        [
            ("not_null_source_shop_raw_2024_days", table),
            ("not_null_source_shop_raw_orders", column)
        ]
    );
}

#[test]
fn a_key_that_an_input_does_not_prove_is_stated_by_a_test() {
    let unique = test("unique", ORDERS, r#""column_name": "id""#, &[ORDERS]);
    let files = artifacts(&[], &[unique]);
    // What `--from` says of the table: a unique index with a WHERE clause.
    let mut known = project(&files, "postgres", None)
        .unwrap()
        .artifacts
        .snapshot;
    known.relations[0].keys = vec![UniqueKey {
        name: "orders_open".to_owned(),
        kind: KeyKind::Index,
        columns: vec!["id".to_owned()],
        unproven: Some("partial"),
    }];
    let p = project(&files, "postgres", Some(known)).unwrap();
    let work = p.declare(&BTreeSet::new(), "postgres").unwrap();
    let text = work.modules[0].text();
    assert!(text.contains("    orders_id_key = unique(id)\n"), "{text}");
    assert_eq!(work.stated.len(), 1);
}

#[test]
fn a_macro_that_the_project_gives_in_the_place_of_dbts_proves_nothing() {
    let model = node(STAGED, "view", &[ORDERS], RENAMED);
    let unique = test("unique", ORDERS, r#""column_name": "id""#, &[ORDERS]);
    for (own, stated, converted) in [
        ("macro.dbt.default__test_unique", 1, 1),
        ("macro.dbt_postgres.postgres__get_where_subquery", 1, 1),
        ("macro.shop.generate_schema_name", 1, 1),
        ("macro.shop.default__test_unique", 0, 1),
        ("macro.shop.get_where_subquery", 0, 1),
        ("macro.shop.materialization_test_default", 0, 1),
        ("macro.shop.materialization_view_postgres", 1, 0),
    ] {
        let [(name, manifest), catalog] =
            artifacts(std::slice::from_ref(&model), std::slice::from_ref(&unique));
        let manifest = String::from_utf8(manifest).unwrap();
        let macros = format!(r#""macros": {{"{own}": {{}}}}, "nodes": "#);
        let manifest = manifest.replacen(r#""nodes": "#, &macros, 1);
        let p = project(&[(name, manifest.into_bytes()), catalog], "postgres", None).unwrap();
        let work = p.declare(&BTreeSet::new(), "postgres").unwrap();
        assert_eq!(
            (work.stated.len(), p.models.len()),
            (stated, converted),
            "{own}"
        );
        // What it stops says which one it is.
        let by = (stated == 0).then(|| own.rsplit(['.', '_']).next().unwrap());
        let names = |of: Option<String>| of.map(|name| name.rsplit('_').next().unwrap().to_owned());
        assert_eq!(names(p.without_keys("postgres")).as_deref(), by, "{own}");
        let unread: Vec<_> = p.unread().iter().map(|(_, by)| names(by.clone())).collect();
        let expected: Vec<_> = by.iter().map(|by| Some((*by).to_owned())).collect();
        assert_eq!(unread, expected, "{own}");
    }
}

#[test]
fn a_long_chain_of_ephemeral_models_is_read_once_each() {
    let mut models = Vec::new();
    let mut inside: Vec<String> = Vec::new();
    for i in 0..30 {
        let (parent, table) = match i {
            0 => (ORDERS.to_owned(), "\"shop\".\"raw\".\"orders\"".to_owned()),
            _ => (
                format!("model.shop.e{}", i - 1),
                format!("__dbt__cte__e{}", i - 1),
            ),
        };
        let own = format!(
            "a as (select id from {table}), b as (select id from {table}) select a.id from b join a on a.id = b.id"
        );
        let with: String = inside.iter().map(|cte| format!("{cte}, ")).collect();
        let sql = format!("with {with}{own}");
        let id = format!("model.shop.e{i}");
        models.push(node(&id, "ephemeral", &[&parent], &sql));
        inside.push(format!("__dbt__cte__e{i} as (\nwith {own}\n)"));
    }
    let p = shop(&models, &[]);
    assert_eq!(p.models.len(), 30);
    // The JOIN keeps no row for sure, but its inputs do.
    assert!(p.passed.is_empty());
    assert_eq!(whole(&p).unwrap().models.len(), 30);
}

#[test]
fn an_ephemeral_model_has_the_name_of_its_alias() {
    let base = "select id from \"shop\".\"raw\".\"orders\"";
    for (id, alias) in [("model.shop.dim.v2", "dim_v2"), ("model.shop.dim", "other")] {
        let reader =
            format!("with __dbt__cte__{alias} as (\n{base}\n) select id from __dbt__cte__{alias}");
        let models = [
            configured((id, alias), "ephemeral", "", &[ORDERS], base),
            node("model.shop.r", "view", &[id], &reader),
        ];
        let work = whole(&shop(&models, &[])).unwrap();
        assert_eq!(work.models.len(), 2, "{alias}");
        let text = work.modules[2].text();
        assert!(text.contains("import query dim"), "{text}");
    }
}

#[test]
fn tables_of_one_name_have_a_module_each() {
    let table = |id: &str| configured((id, "orders"), "incremental", "", &[ORDERS], "select 1");
    let seen = |id: &str, schema: &str| {
        listed(id, schema, COLUMNS).replace(r#""name": "fin""#, r#""name": "orders""#)
    };
    let (fin, ops) = ("model.shop.fin", "model.shop.ops");
    let ops_table = table(ops)
        .replace(r#""schema": "marts""#, r#""schema": "ops""#)
        .replace(r#"\"marts\""#, r#"\"ops\""#);
    let both = "select a.id from \"shop\".\"marts\".\"orders\" a join \"shop\".\"ops\".\"orders\" b on a.id = b.id";
    let nodes = [
        table(fin),
        ops_table,
        node("model.shop.both", "view", &[fin, ops], both),
    ];
    let built = [
        seen(fin, "marts"),
        listed(ops, "ops", COLUMNS).replace(r#""name": "ops""#, r#""name": "orders""#),
    ];
    let files = written(
        "postgres",
        &nodes,
        &built,
        &[listed(ORDERS, "raw", COLUMNS)],
    );
    let work = whole(&project(&files, "postgres", None).unwrap()).unwrap();
    let paths: Vec<_> = work.modules.iter().map(|m| m.path.as_str()).collect();
    assert_eq!(
        paths,
        [
            "sources/dbt_tables.pietto",
            "sources/dbt_tables_2.pietto",
            "sources/raw.pietto",
            "models/staging/both.pietto"
        ]
    );
    assert!(
        work.modules[1]
            .text()
            .contains("postgres.table(\"ops.orders\")")
    );
    let text = work.modules[3].text();
    assert!(
        text.contains("from \"sources/dbt_tables.pietto\" import source orders\n")
            && text.contains(
                "from \"sources/dbt_tables_2.pietto\" import source orders as dbt_tables_2_orders\n"
            ),
        "{text}"
    );
}

#[test]
fn a_catalog_of_another_target_is_refused() {
    let model = node(STAGED, "view", &[ORDERS], RENAMED);
    let [manifest, (name, catalog)] = artifacts(&[model], &[]);
    let catalog = String::from_utf8(catalog).unwrap();
    for (old, new, whole) in [
        (r#""schema": "marts""#, r#""schema": "prod""#, false),
        (r#""name": "orders""#, r#""name": "orders_v1""#, false),
        (r#""database": "shop""#, r#""database": "shop_prod""#, false),
        // dbt pairs the two without letter case.
        (r#""schema": "marts""#, r#""schema": "Marts""#, true),
    ] {
        assert!(catalog.contains(old));
        let catalog = (name.clone(), catalog.replace(old, new).into_bytes());
        match project(&[manifest.clone(), catalog], "postgres", None) {
            Ok(_) => assert!(whole, "{new}"),
            Err(error) => {
                assert_eq!(
                    (error.kind, whole),
                    ("draft_input_mismatch", false),
                    "{new}"
                );
                assert!(
                    error.message.contains("dbt docs generate"),
                    "{}",
                    error.message
                );
            }
        }
    }
}

#[test]
fn a_model_whose_hook_may_change_its_rows_is_not_converted() {
    let of = |materialized: &str, hook: &str| {
        let more = format!(r#""post-hook": [{{"sql": {hook:?}, "transaction": true}}], "#);
        shop(
            &[configured(
                (STAGED, "stg_orders"),
                materialized,
                &more,
                &[ORDERS],
                RENAMED,
            )],
            &[test(
                "unique",
                STAGED,
                r#""column_name": "order_id""#,
                &[STAGED],
            )],
        )
    };
    for hook in [
        "",
        "grant select on {{ this }} to {{ target.user }};",
        "ANALYZE {{ this }}",
        "create unique index if not exists i on {{ this }} (order_id)",
        "alter table {{ this }} add primary key (order_id)",
        "alter table {{ this }} add primary key (order_id, status)",
        "alter table {{ ref('stg_orders') }} add constraint c check (status not in ('),', 'b'))",
        "alter table {{ this }} owner to reports",
        // A name of a relation brings no action, and where only a name can stand, any value.
        "alter table {{ this }} add constraint pk_{{ this.name }} primary key (order_id)",
        "alter table {{ this }} add foreign key (order_id) references {{ ref('stg_orders') }} (order_id)",
        "alter table {{ target.schema }}.stg_orders owner to \"{{ var('owner') }}\"",
        "alter table {{ target.schema }}.{{ this.name }} add primary key (order_id)",
        "alter table {{ target.database }}.{{ var('schema') }}.{{ this.identifier }} add unique (order_id)",
        "alter table {{ target.schema }}._orders owner to {{ var('owner') }}",
        "grant select on {{ this }} to {{ env_var('READER') }}, {{ var('other') }}",
    ] {
        let p = of("table", hook);
        assert_eq!((p.models.len(), p.models[0].hooks), (1, 1), "{hook}");
        assert!(p.passed.contains_key(STAGED));
    }
    for hook in [
        "delete from {{ this }} a using {{ this }} b where a.id = b.id and a.v < b.v",
        "{{ audit(this) }}",
        "{% if target.name == 'prod' %} grant select on {{ this }} to x {% endif %}",
        "grant select on {{ this }} to x; delete from {{ this }}",
        "alter table {{ this }} alter column id type integer",
        "analyze {{ this",
        // One ALTER TABLE has any number of actions.
        "alter table {{ this }} add primary key (order_id), alter column status type varchar(1)",
        "alter table {{ this }} owner to x, alter column status type varchar(1)",
        "alter table {{ this }} add constraint c check (status <> '('), alter column status type varchar(1)",
        "alter table {{ this }} add constraint c check (order_id > 0), alter column status type varchar(1) using upper(status)",
        // A macro may write one more.
        "alter table {{ this }} add primary key (order_id) {{ further(this) }}",
        "grant select on {{ ref('stg_orders') ~ further() }} to x",
        // So may any other value.
        "alter table {{ this }} add primary key (order_id) {{ var('more') }}",
        "alter table {{ this }} add primary key (order_id) {{ ', alter column status type int' if true }}",
        "alter table {{ this }} add primary key (order_id) {{ this ~ ', alter column status type int' }}",
        "alter table {{ this }} add primary key (order_id) {{ ref('a') ~ ', alter column status type int' }}",
        "alter table {{ this }} add constraint c check (order_id > {{ env_var('LEAST') }})",
        "alter table {{ this }}{{ var('more') }} add primary key (order_id)",
        "alter table {{ target.schema }}.{{ var('more') }}{{ this.name }} add primary key (order_id)",
        "alter table {{ this }} owner to reports {{ var('more') }}",
        "alter view {{ this }} owner to x {{ ref( }}",
        "grant select on {{ this }} to x {{ '; delete from ' ~ this }}",
    ] {
        let p = of("table", hook);
        assert_eq!((p.models.len(), p.refused.len()), (0, 1), "{hook}");
        assert!(p.refused[0].why.contains("hook"), "{}", p.refused[0].why);
        // The test ran on the table, not on what the SQL gives.
        let tables = BTreeSet::from([STAGED.to_owned()]);
        let work = p.declare(&tables, "postgres").unwrap();
        assert!(!work.whole_contract().is_empty());
        let raw = work.modules.iter().find(|m| m.path == "sources/raw.pietto");
        assert!(!raw.unwrap().text().contains("unique("), "{hook}");
        // dbt never runs an ephemeral model, nor its hooks.
        assert_eq!(of("ephemeral", hook).models.len(), 1, "{hook}");
    }
}

#[test]
fn a_model_that_a_hook_of_another_one_may_change_is_not_converted() {
    let changed = |by: &str, hook: &str| {
        let more = format!(r#""post-hook": [{{"sql": {hook:?}}}], "#);
        let kept = configured((STAGED, "Staged"), "table", "", &[ORDERS], RENAMED);
        let sql = "select order_id from \"shop\".\"marts\".\"Staged\"";
        let other = match by {
            "operation" => format!(
                r#""operation.shop.shop-on-run-end-0": {{"resource_type": "operation", "name": "shop-on-run-end-0", "raw_code": {hook:?}}}"#
            ),
            kind => configured(("model.shop.b", "b"), kind, &more, &[STAGED], sql),
        };
        let [manifest, (name, catalog)] = artifacts(&[kept, other], &[]);
        let catalog = String::from_utf8(catalog).unwrap();
        let catalog = catalog.replace(r#""name": "stg_orders""#, r#""name": "Staged""#);
        let files = [manifest, (name, catalog.into_bytes())];
        let p = project(&files, "postgres", None).unwrap();
        p.refused
            .iter()
            .find(|r| r.id == STAGED)
            .map(|r| r.why.clone())
    };
    for hook in [
        "delete from {{ ref('stg_orders') }} where order_id > 2",
        "delete from {{ ref(\"stg_orders\") }} where order_id > 2",
        "update marts.staged set status = 'x'",
        "alter table \"marts\".\"Staged\" owner to x, alter column status type varchar(1)",
        "{{ purge('stg_orders') }}",
    ] {
        for by in ["table", "incremental", "operation"] {
            let why = changed(by, hook).unwrap_or_else(|| panic!("{by}: {hook}"));
            assert!(
                why.contains("names it") && why.contains(hook.split(' ').next().unwrap()),
                "{why}"
            );
        }
        // Its hooks never run.
        assert_eq!(changed("ephemeral", hook), None, "{hook}");
    }
    let header = r#""sql_header": "delete from marts.staged;", "#;
    let models = [
        node(STAGED, "table", &[ORDERS], RENAMED),
        configured(("model.shop.b", "b"), "table", header, &[], "select 1 as x"),
        configured(
            ("model.shop.staged", "c"),
            "table",
            "",
            &[],
            "select 1 as x",
        ),
    ];
    let p = shop(&models, &[]);
    let refused: Vec<_> = p.refused.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(refused, ["model.shop.b", "model.shop.staged"]);
    for hook in [
        "grant select on {{ ref('stg_orders') }} to x",
        "delete from {{ this }} where order_id > 2",
        "delete from old_stg_orders",
        "delete from staged_2",
    ] {
        assert_eq!(changed("table", hook), None, "{hook}");
    }
}

#[test]
fn a_column_or_a_table_that_no_name_fits_is_left_out_with_its_reason() {
    let columns = [("id", "bigint"), ("Order Date", "date"), ("window", "text")];
    let days = "source.shop.raw.2024_days";
    let sources = [
        listed(ORDERS, "raw", &columns),
        listed(days, "raw", COLUMNS),
    ];
    let of = |sql: &str| {
        let model = node("model.shop.a", "view", &[ORDERS, days], sql);
        let files = written("postgres", &[model], &[], &sources);
        only_model(&project(&files, "postgres", None).unwrap(), "postgres")
    };
    assert!(of("select id from \"shop\".\"raw\".\"orders\"").is_ok());
    let refused = of("select * from \"shop\".\"raw\".\"orders\"").unwrap_err();
    let [("sql_star", Some(columns))] = &refused[..] else {
        panic!("{refused:?}")
    };
    assert_eq!(columns, "Order Date (its name), window (its name)");
    let refused =
        of("select id, \"Order Date\" as placed from \"shop\".\"raw\".\"orders\"").unwrap_err();
    assert_eq!(
        refused,
        [("sql_column_name", Some("Order Date".to_owned()))]
    );
    let refused = of("select id from \"shop\".\"raw\".\"2024_days\"").unwrap_err();
    let [("dbt_table", Some(why))] = &refused[..] else {
        panic!("{refused:?}")
    };
    assert!(why.contains("no source can have its name"), "{why}");
    // The name is why also where no column is left.
    let only = [listed(ORDERS, "raw", &[("Order Date", "date")])];
    let count = node(
        "model.shop.a",
        "view",
        &[ORDERS],
        "select count(*) as n from \"shop\".\"raw\".\"orders\"",
    );
    let files = written("postgres", &[count], &[], &only);
    let refused = only_model(&project(&files, "postgres", None).unwrap(), "postgres").unwrap_err();
    let [("dbt_table", Some(why))] = &refused[..] else {
        panic!("{refused:?}")
    };
    assert_eq!(why, "no field can have the name of any of its columns");
    // A name that the SQL has from nowhere has no reason of the draft.
    let refused = of("select id from \"shop\".\"raw\".\"gone\"").unwrap_err();
    assert_eq!(refused, [("dbt_table", None)]);
}

#[test]
fn a_table_has_more_columns_than_a_contract_of_convert() {
    let names: Vec<String> = (0..300).map(|i| format!("c{i}")).collect();
    let columns: Vec<_> = names.iter().map(|name| (name.as_str(), "bigint")).collect();
    let files = written("postgres", &[], &[], &[listed(ORDERS, "raw", &columns)]);
    let work = whole(&project(&files, "postgres", None).unwrap()).unwrap();
    assert_eq!(work.known[ORDERS].columns.len(), 300);
}

#[test]
fn a_relationship_that_takes_the_name_of_a_table_loses_no_table() {
    // The relationship of the first two would take the name of the shape of the third.
    let tables = ["orders", "customers", "orders_customers"];
    let ids = tables.map(|name| format!("source.shop.raw.{name}"));
    let sources = ids.each_ref().map(|id| listed(id, "raw", COLUMNS));
    let kwargs = r#""column_name": "id", "field": "id", "to": "source('raw', 'customers')""#;
    let tests = [test("relationships", &ids[0], kwargs, &[&ids[0], &ids[1]])];
    let p = project(
        &written("postgres", &tests, &[], &sources),
        "postgres",
        None,
    )
    .unwrap();
    let work = whole(&p).unwrap();
    let place = |id: &String| work.known[id].place.module.as_str();
    assert_eq!(ids.each_ref().map(place), ["sources/raw.pietto"; 3]);
    let module = &work.modules[0].rest;
    assert!(
        module.contains("relationship OrdersCustomers_2("),
        "{module}"
    );
    assert_eq!(work.left().count(), 0);
}
