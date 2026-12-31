mod subtotals;

use super::*;
use crate::parse::{PG_NEEDS_AS, inspect};
use pietto_emit::_project::project_sql_emission_rendering::{MysqlNeeds, mysql_hint};

type Fields<'a> = &'a [(&'a str, &'a str, &'a str, bool)];

fn source(namespace: &str, relation: &str, name: &str, fields: Fields<'_>) -> Source {
    Source {
        name: name.into(),
        namespace: namespace.into(),
        relation: relation.into(),
        fields: fields
            .iter()
            .map(|&(name, column, storage, nullable)| Field {
                name: name.into(),
                column: column.into(),
                storage: storage.into(),
                decimal: None,
                nullable,
                collation: None,
                labels: Vec::new(),
            })
            .collect(),
        left_out: Some(Vec::new()),
    }
}

fn lines() -> Source {
    let fields = [
        ("id", "line_id", "pg_int8", false),
        ("units", "qty", "pg_int4", true),
        ("note", "Note", "pg_text", true),
    ];
    source("app", "lines", "items", &fields)
}

/// Contract order differs from the FROM and JOIN order.
fn tables() -> Vec<Source> {
    let orders = [
        ("id", "id", "pg_int8", false),
        ("buyer", "customer_id", "pg_int8", true),
        ("units", "qty", "pg_int4", true),
    ];
    let customers = [
        ("id", "id", "pg_int8", false),
        ("age", "age", "pg_int2", true),
    ];
    let lines = [
        ("id", "id", "pg_int8", false),
        ("order_id", "order_id", "pg_int8", false),
    ];
    vec![
        source("app", "orders", "orders", &orders),
        source("app", "customers", "customers", &customers),
        source("app", "lines", "lines", &lines),
    ]
}

fn pg(sql: &str, sources: &[Source]) -> crate::R<String> {
    match convert(sql, sources, "review", "postgres", "warehouse", &[], &[]) {
        Ok(converted) => Ok(converted.text),
        Err(refused) => Err(refused.refusals[0].clone().into()),
    }
}

fn query(sql: &str, sources: &[Source]) -> String {
    let text = pg(sql, sources).unwrap_or_else(|word| panic!("{word}: {sql}"));
    text.split_once("query review:\n").unwrap().1.to_owned()
}

fn reject(sql: &str) -> &'static str {
    pg(sql, &[lines()]).unwrap_err()
}

/// One nullable integer column of the table `visits`, whose Pietto name is `id`.
fn direct(dialect: &str, column: &str, sql: &str) -> crate::R<String> {
    let (ns, storage) = match dialect {
        "duckdb" => ("arrow", "arrow_int64"),
        "sqlite" => ("main", "sqlite_integer"),
        _ => ("app", "my_bigint"),
    };
    let sources = [source(
        ns,
        "visits",
        "visits",
        &[("id", column, storage, true)],
    )];
    match convert(sql, &sources, "report", dialect, ns, &[], &[]) {
        Ok(converted) => Ok(converted.text),
        Err(refused) => Err(refused.refusals[0].clone().into()),
    }
}

const TARGETS: [(&str, &str); 3] = [
    ("sqlite", "main.visits"),
    ("duckdb", "visits"),
    ("mysql", "app.visits"),
];

#[test]
fn a_day_moves_as_the_engines_move_it() {
    let moved = |day: &str, months: i64, days: i64| {
        let day = add_months(full_day(day).unwrap(), months).unwrap() + days;
        day_text(day).unwrap()
    };
    assert_eq!(moved("1998-12-01", 0, -90), "1998-09-02");
    assert_eq!(moved("1996-01-31", 1, 0), "1996-02-29");
    assert_eq!(moved("1900-01-31", 1, 0), "1900-02-28");
    assert_eq!(moved("1996-02-29", 12, 0), "1997-02-28");
    assert_eq!(moved("1996-03-31", -1, 0), "1996-02-29");
    assert_eq!(moved("1999-12-31", 0, 1), "2000-01-01");
    assert!(day_text(full_day("9999-12-31").unwrap() + 1).is_err());
    let mut day = full_day("1000-01-01").unwrap();
    for year in 1000..=9999 {
        for month in 1..=12 {
            for date in 1..=month_days(year, month) {
                assert_eq!(civil(day), (year, month, date));
                assert_eq!(day_number(year, month, date), day);
                day += 1;
            }
        }
    }
    for text in [
        "1996-2-29",
        "1997-02-29",
        "0999-01-01",
        "1996-02-29 ",
        "1996-13-01",
    ] {
        assert_eq!(full_day(text), None, "{text}");
    }
}

#[test]
fn a_pattern_keeps_its_meaning_under_another_escape_character() {
    for (pattern, escape, pietto) in [
        ("a%_", Some('\\'), "a%_"),
        (r"a\%\_\\\b", Some('\\'), r"a!%!_\b"),
        ("a!%", Some('\\'), "a!!%"),
        ("a!%!!", Some('!'), "a!%!!"),
        (r"a\%", None, r"a\%"),
    ] {
        assert_eq!(pattern_of(pattern, escape).unwrap(), pietto);
    }
    assert!(pattern_of(r"a\", Some('\\')).is_err());
}

#[test]
fn a_draft_holds_the_converted_parts_and_marks_the_others() {
    let sql = "SELECT qty % 2 AS a, qty AS b FROM app.lines l\nWHERE qty > 1 AND qty ~ 'x' AND md5(qty) = \"Note\" ORDER BY b";
    let refused = convert(sql, &[lines()], "review", "postgres", "w", &[], &[]).unwrap_err();
    let draft = refused.draft.unwrap();
    let query = draft.split_once("query review:\n").unwrap().1;
    assert_eq!(
        query,
        "    from items
    where:
        units > 1
        # pietto import: unconverted 2:19 operator
        ...
        # pietto import: unconverted 2:33 function call
        ...
    select:
        # pietto import: unconverted 1:8 operator
        a = ...
        b = units
    order by b nulls last
"
        .replace(" nulls last", "")
    );
    assert_eq!(refused.refusals.len(), 3);
    let nothing = convert("SELECT (", &[lines()], "review", "postgres", "w", &[], &[]);
    assert!(nothing.unwrap_err().draft.is_none());
}

#[test]
fn unquoted_keyword_table_alias_is_not_a_label() {
    assert!(pg("SELECT month.qty FROM app.lines AS month", &[lines()]).is_ok());
    for token in ["where", "select", "NULL", "left", "user"] {
        assert!(pg(&format!("SELECT qty FROM app.lines AS {token}"), &[lines()]).is_err());
    }
    let quoted = r#"SELECT "where".qty FROM app.lines AS "where""#;
    assert!(pg(quoted, &[lines()]).is_ok());
}

#[test]
fn inventory_counts_only_top_level_queries_in_the_requested_dialect() {
    for dialect in ["postgres", "mysql", "duckdb", "sqlite"] {
        assert_eq!(inspect("SELECT ';'; -- ;\n SELECT 2;", dialect), Ok(2));
        assert_eq!(inspect("-- only a comment", dialect), Err("sql_empty"));
        assert_eq!(inspect("SELECT 'unfinished", dialect), Err("sql_syntax"));
    }
    assert_eq!(inspect("SELECT `x` FROM t", "mysql"), Ok(1));
    assert_eq!(inspect("SELECT 1", "generic"), Err("sql_dialect"));
    assert_eq!(reject("SELECT 1; SELECT 2"), "sql_multiple");
}

#[test]
fn no_conditional_comments_hints_templates_or_nuls() {
    for q in [
        "SELECT 1 /*! +1 */",
        "/*M! SELECT 1 */",
        "/*m! SET x=1 */",
        "SELECT /*+ hint */ 1",
    ] {
        assert_eq!(inspect(q, "mysql"), Err("sql_conditional_comment"));
    }
    // Pietto's own hints, byte for byte and on MySQL alone.
    let own = |needs: u8| {
        let [
            windows,
            sets,
            again,
            stored,
            doubled,
            unjoined,
            many,
            batched,
        ] = [1, 2, 4, 8, 16, 32, 64, 128].map(|bit| needs & bit > 0);
        let hint = mysql_hint(MysqlNeeds {
            windows,
            sets,
            again,
            stored,
            doubled,
            unjoined,
            many: many.then_some(4),
            batched,
        });
        format!("SELECT {hint} 1")
    };
    for needs in 1..=255 {
        let q = own(needs);
        assert_eq!(inspect(&q, "mysql"), Ok(1), "{q}");
        let q = (q.replace("=off", "=on").replace("=ON", "=OFF")).replace("=4", "=3");
        assert_eq!(inspect(&q, "mysql"), Err("sql_conditional_comment"), "{q}");
    }
    let own = own(0);
    assert_eq!(inspect(&own, "mysql"), Ok(1));
    for q in [
        own.replace("firstmatch=on", "firstmatch=off"),
        own.replace(" */", " MAX_EXECUTION_TIME(9) */"),
        own.replace("1", "(SELECT /*+ hint */ 1)"),
        own.replace("1", "1 /*! +1 */"),
    ] {
        assert_eq!(inspect(&q, "mysql"), Err("sql_conditional_comment"), "{q}");
    }
    for dialect in ["postgres", "duckdb", "sqlite"] {
        assert_eq!(inspect(&own, dialect), Err("sql_conditional_comment"));
    }
    for q in ["{{ ref('t') }}", "{% if t %}", "{# note #}"] {
        assert_eq!(inspect(q, "postgres"), Err("sql_template"));
    }
    assert_eq!(inspect("SELECT 1\0;", "postgres"), Err("sql_syntax"));
}

#[test]
fn recursive_union_and_union_all_are_not_flattened() {
    for flag in ["", "ALL"] {
        let q = format!(
            "WITH RECURSIVE walk(id) AS (SELECT 1 UNION {flag} SELECT e.dst FROM walk w JOIN edges e ON w.id=e.src) SELECT id FROM walk"
        );
        assert_eq!(inspect(&q, "postgres"), Ok(1));
        assert_eq!(reject(&q), "sql_unsupported");
    }
}

#[test]
fn writes_schema_changes_and_mixed_scripts_are_never_candidates() {
    for q in [
        "INSERT INTO app.lines(qty) VALUES (1)",
        "UPDATE app.lines SET qty = 2",
        "DELETE FROM app.lines RETURNING qty",
        "MERGE INTO app.lines t USING app.lines s ON t.qty = s.qty WHEN MATCHED THEN DELETE",
        "CREATE TABLE app.lines(qty INT)",
        "ALTER TABLE app.lines ADD COLUMN active BOOLEAN",
        "DROP TABLE app.lines",
        "TRUNCATE app.lines",
        "CREATE VIEW app.lines_view AS SELECT qty FROM app.lines",
        "COPY app.lines TO STDOUT",
        "BEGIN; SELECT qty FROM app.lines; COMMIT;",
        "SELECT qty FROM app.lines; DELETE FROM app.lines",
    ] {
        assert_eq!(reject(q), "sql_not_query", "{q}");
    }
    for q in [
        "WITH d AS (DELETE FROM app.lines RETURNING qty) SELECT qty FROM app.lines",
        "SELECT qty INTO app.backup FROM app.lines",
        "SELECT qty FROM app.lines FOR UPDATE",
        "SELECT nextval('seq') FROM app.lines",
    ] {
        assert_eq!(inspect(q, "postgres"), Ok(1));
        assert_eq!(reject(q), "sql_unsupported", "{q}");
    }
}

#[test]
fn a_text_at_the_limits_is_read_and_dropped() {
    for sql in [
        " ".repeat(65537),
        format!("SELECT {}1", "1+".repeat(1024)),
        format!("SELECT {}1{}", "(".repeat(33), ")".repeat(33)),
        format!("SELECT * FROM t{}", " JOIN t".repeat(33)),
    ] {
        assert_eq!(inspect(&sql, "postgres"), Err("sql_limit"));
    }
    let from = "FROM app.lines";
    for (value, item) in [
        (format!("{}1", "qty+".repeat(1020)), "column_1 = "),
        (
            format!("{}qty{}", "(".repeat(32), ")".repeat(32)),
            "qty = units",
        ),
        (format!("{}qty", "- ".repeat(20)), "column_1 = -(-("),
    ] {
        let sql = format!("SELECT {value} {from}");
        let made = convert(&sql, &[lines()], "r", "postgres", "w", &[], &[]);
        let text = made
            .unwrap_or_else(|r| panic!("{:?}: {value}", r.refusals))
            .text;
        assert!(text.contains(item));
    }
    let tests = "qty = 1 OR ".repeat(500);
    assert!(
        pg(
            &format!("SELECT qty {from} WHERE {tests} qty = 2"),
            &[lines()]
        )
        .is_ok()
    );
}

#[test]
fn labels_nullability_and_column_names_are_those_of_the_contract() {
    let mut other = lines();
    other.name = "prev".into();
    other.namespace = "archive".into();
    let sql = r#"SELECT l.QTY, l."Note" "Memo", l.line_id item FROM APP.Lines l WHERE l."Note" IS NOT NULL;"#;
    let text = pg(sql, &[other, lines()]).unwrap();
    assert!(text.starts_with("shape ImportedRow1:\n    id: Int\n    units: Int | None\n    note: Text | None\n\nsource prev: ImportedRow1 = postgres.table(\"archive.lines\")\n\nshape ImportedRow2:"));
    assert!(text.ends_with("source items: ImportedRow2 = postgres.table(\"app.lines\")\n\nquery review:\n    from items\n    where note is not None\n    select:\n        qty = units\n        Memo = note\n        item = id\n"));
    for sql in [
        "SELECT note FROM app.lines",
        "SELECT units FROM app.lines",
        "SELECT lines.qty FROM app.lines AS l",
    ] {
        assert_eq!(reject(sql), "sql_column", "{sql}");
    }
}

#[test]
fn groups_need_their_keys() {
    let sql =
        "SELECT l.qty AS n, COUNT(*) FROM app.lines AS l WHERE l.line_id >= 1 GROUP BY l.qty;";
    assert!(query(sql, &[lines()]).ends_with(
        "    where id >= 1\n    group by units\n    select:\n        n = units\n        count = count()\n"
    ));
    // The mapper keeps this grouping clause for the compiler, which checks for a total.
    let rollup = "SELECT qty FROM app.lines GROUP BY ROLLUP (qty)";
    assert_eq!(
        query(rollup, &[lines()]),
        "    from items\n    group by rollup(units)\n    select:\n        qty = units\n"
    );
    for sql in [
        "SELECT qty, count(*) FROM app.lines",
        "SELECT qty, count(*) FROM app.lines GROUP BY line_id",
        "SELECT qty + sum(line_id) AS s FROM app.lines",
        "SELECT qty, coalesce(sum(line_id), 0) AS s FROM app.lines",
        "SELECT count(*) FILTER (WHERE qty > 1) FROM app.lines",
        "SELECT string_agg(note, ',') FILTER (WHERE qty > 1) FROM app.lines",
        "SELECT qty FROM app.lines GROUP BY 2",
        "SELECT qty FROM app.lines GROUP BY 0",
        "SELECT count(*) FROM app.lines GROUP BY 1",
        // One group or none, and nothing in the module shows which.
        "SELECT 1 AS one FROM app.lines HAVING count(*) > 0",
        // SQL's one row of an aggregate exists whatever the table holds.
        "SELECT qty FROM app.lines l WHERE EXISTS (SELECT coalesce(sum(qty), 0) FROM app.lines k WHERE k.qty = l.qty)",
        "SELECT qty FROM app.lines l WHERE EXISTS (SELECT my_total(qty) FROM app.lines k WHERE k.qty = l.qty)",
    ] {
        let word = reject(sql);
        assert!(
            matches!(word, "sql_unsupported" | "sql_ungrouped"),
            "{word}: {sql}"
        );
    }
    for position in ["0", "-1", "1.0", "3", "9999999999999999999999999", "1+1"] {
        let sql =
            format!("SELECT count(1) AS n, qty AS x FROM app.lines GROUP BY 2 ORDER BY {position}");
        assert!(pg(&sql, &[lines()]).is_err(), "{position}");
    }
}

#[test]
fn syntax_that_the_engine_reads_otherwise_is_refused() {
    for sql in [
        "SELECT qty FROM app.lines WHERE qty == 1",
        "SELECT qty FROM app.lines WHERE qty NOT NULL",
        "SELECT qty FROM app.lines LIMIT ALL",
        "SELECT * FROM app.lines",
        "SELECT qty FROM ONLY app.lines",
        "SELECT qty FROM app.lines AS l(a,b,c)",
        "SELECT l.qty FROM app.lines l JOIN app.lines k USING(line_id)",
        "SELECT l.qty FROM app.lines l NATURAL JOIN app.lines k",
        "SELECT qty FROM app.lines, app.lines",
        "SELECT qty FROM app.lines TABLESAMPLE SYSTEM(10)",
        "SELECT qty FROM app.lines WHERE qty = '5'",
        r#"SELECT qty FROM app.lines WHERE "Note" = 3"#,
        "SELECT qty FROM app.lines WHERE qty",
        "SELECT qty FROM app.lines WHERE CAST(qty AS INT) = 1",
        "SELECT qty FROM app.lines WHERE CAST(qty AS foo.int8) = 1",
        "SELECT qty FROM app.lines WHERE TRY_CAST(qty AS BIGINT) = 1",
        "SELECT qty FROM app.lines WHERE CAST(1.2 AS BIGINT) = 1",
        "SELECT current_setting('role') FROM app.lines",
        r#"SELECT qty FROM app.lines WHERE "Note" = current_user"#,
    ] {
        assert!(
            matches!(reject(sql), "sql_unsupported" | "sql_source"),
            "{sql}"
        );
    }
    for role in [
        "USER",
        "SESSION_USER",
        "CURRENT_USER",
        "CURRENT_ROLE",
        "SYSTEM_USER",
        "CURRENT_SCHEMA",
        "CURRENT_CATALOG",
    ] {
        let mut source = lines();
        source.fields[1].column = role.to_ascii_lowercase();
        let sql = format!("SELECT {role} FROM app.lines");
        assert_eq!(pg(&sql, &[source]), Err("sql_unsupported"), "{role}");
    }
}

#[test]
fn duplicate_or_unsafe_names_are_refused() {
    let sql = "SELECT qty FROM app.lines";
    assert_eq!(
        reject("SELECT line_id AS q, qty AS Q FROM app.lines"),
        "sql_output"
    );
    for label in ["True", "None", "a b", "qty\n    limit 0", &"x".repeat(64)] {
        let sql = format!("SELECT qty AS \"{label}\" FROM app.lines");
        assert_eq!(reject(&sql), "sql_identifier");
    }
    let named = |query| {
        let refused = convert(sql, &[lines()], query, "postgres", "warehouse", &[], &[]);
        <&str>::from(refused.unwrap_err().refusals[0].clone())
    };
    assert_eq!(named("review\n"), "sql_identifier");
    assert_eq!(named("items"), "sql_source");
    let changed = |change: fn(&mut Source)| {
        let mut source = lines();
        change(&mut source);
        pg(sql, &[source]).unwrap_err()
    };
    assert_eq!(
        changed(|s| s.fields[1].column = "line_id".into()),
        "sql_column"
    );
    assert_eq!(changed(|s| s.fields[1].name = "id".into()), "sql_column");
    assert_eq!(
        changed(|s| s.fields[2].storage = "unknown".into()),
        "sql_storage"
    );
}

#[test]
fn a_table_is_found_by_its_whole_name() {
    for sql in [
        "SELECT qty FROM lines",
        "SELECT qty FROM archive.lines",
        "SELECT qty FROM db.app.lines",
        r#"SELECT qty FROM "APP".lines"#,
        r#"SELECT qty FROM "Warehouse"."app"."lines""#,
    ] {
        assert_eq!(reject(sql), "sql_source", "{sql}");
    }
    let sql = r#"SELECT qty FROM "warehouse"."app"."lines""#;
    assert!(
        pg(sql, &[lines()])
            .unwrap()
            .contains(r#"postgres.table("app.lines")"#)
    );
    let sql = "SELECT app.lines.qty FROM app.lines WHERE app.lines.line_id = 1";
    assert!(pg(sql, &[lines()]).is_ok());
    assert_eq!(reject("SELECT app.l.qty FROM app.lines l"), "sql_column");
    assert_eq!(reject("SELECT old.lines.qty FROM app.lines"), "sql_column");
    let mut alias = lines();
    alias.name = "other".into();
    let sql = "SELECT qty FROM app.lines";
    assert_eq!(pg(sql, &[lines(), alias]), Err("sql_table_twice"));
    assert_eq!(pg(sql, &[]), Err("sql_source"));
}

#[test]
fn postgres_checks_column_and_relation_heads_without_restricting_suffixes() {
    for sql in [
        r#"SELECT select.id FROM app.orders AS "select""#,
        r#"SELECT "analyse".id FROM app.orders AS analyse"#,
        r#"WITH isnull AS (SELECT id FROM app.orders) SELECT id FROM "isnull""#,
        r#"WITH "select" AS (SELECT id FROM app.orders) SELECT id FROM select"#,
        "SELECT id AS analyse FROM app.orders ORDER BY analyse",
    ] {
        assert!(pg(sql, &tables()).is_err(), "{sql}");
    }
    let mut inputs = tables();
    inputs[0].namespace = "order".into();
    inputs[0].relation = "select".into();
    inputs[0].fields[0].column = "select".into();
    for sql in [
        "SELECT id FROM order.select",
        r#"SELECT select AS n FROM "order".select"#,
        r#"SELECT qty FROM "order".select WHERE select = 1"#,
    ] {
        assert_eq!(pg(sql, &inputs), Err("sql_identifier"), "{sql}");
    }
    let sql =
        r#"SELECT "order".select AS select FROM "order".select AS "order" WHERE "select" = 1"#;
    assert!(query(sql, &inputs).contains("select = id"));
}

#[test]
fn postgres_postfix_null_test_cannot_be_reinterpreted_as_an_alias() {
    for word in PG_NEEDS_AS.split_ascii_whitespace() {
        let sql = format!("SELECT qty {word} FROM app.orders");
        assert!(pg(&sql, &tables()).is_err(), "{word}");
    }
    for sql in [
        "SELECT qty ISNULL FROM app.orders",
        "SELECT qty /* 中文 */ isnull FROM app.orders",
        "SELECT qty year FROM app.orders",
        "WITH r AS (SELECT qty isnull FROM app.orders) SELECT r.isnull FROM r",
    ] {
        assert_eq!(inspect(sql, "postgres"), Ok(1));
        assert_eq!(pg(sql, &tables()), Err("sql_unsupported"), "{sql}");
    }
    for alias in ["AS ISNULL", "AS /* 中文 */ isnull", r#""isnull""#] {
        let sql = format!("SELECT qty {alias} FROM app.orders");
        assert!(query(&sql, &tables()).contains("isnull = units"));
    }
    for alias in ["AS year", "total"] {
        assert!(pg(&format!("SELECT qty {alias} FROM app.orders"), &tables()).is_ok());
    }
}

#[test]
fn postgres_requires_a_separator_between_integer_and_word() {
    let sql = |s| format!("SELECT qty FROM app.orders WHERE qty=2{s}AND id=1");
    assert_eq!(inspect(&sql(""), "postgres"), Ok(1));
    assert_eq!(pg(&sql(""), &tables()), Err("sql_syntax"));
    for sep in [" ", "\t", "\u{b}", "/* 中文 */", "-- 中文\u{2028}\n"] {
        assert!(pg(&sql(sep), &tables()).is_ok(), "{sep:?}");
    }
    assert!(pg("SELECT qty AS total\u{2028} FROM app.orders", &tables()).is_err());
}

#[test]
fn joins_keep_the_written_order_and_the_inputs_of_a_self_join_apart() {
    let sql = "SELECT c.id, o.id AS order_id, l.id AS line_id FROM app.customers c
        LEFT JOIN app.orders o ON c.id = o.customer_id AND o.id = c.id
        INNER JOIN app.lines l ON l.order_id = o.id
        WHERE (o.qty >= 3 AND c.age <= 4) AND l.id IS NOT NULL";
    assert_eq!(
        query(sql, &tables()),
        "    let c = customers
    let o = orders
    let l = lines
    from c
    left join o on c.id == o.buyer and o.id == c.id
    inner join l on l.order_id == o.id
    where:
        o.units >= 3
        c.age <= 4
        l.id is not None
    select:
        id = c.id
        order_id = o.id
        line_id = l.id
"
    );
    let sql = "SELECT a.id, b.id AS peer FROM app.customers a LEFT OUTER JOIN app.customers b ON b.id = a.id WHERE b.age IS NULL ORDER BY peer DESC NULLS FIRST";
    let text = query(sql, &tables());
    assert!(
        text.contains("left join b on b.id == a.id\n    where b.age is None"),
        "{text}"
    );
    assert!(
        text.ends_with("    order by peer desc nulls first\n"),
        "{text}"
    );
    for sql in [
        "SELECT id FROM app.orders o JOIN app.customers c ON o.customer_id=c.id",
        "SELECT orders.id FROM app.orders o JOIN app.customers c ON o.customer_id=c.id",
        "SELECT o.id FROM app.orders o JOIN app.customers o ON o.id=o.id",
        "SELECT o.id FROM app.orders o JOIN app.customers c ON c.id=other.id",
        "SELECT o.id FROM app.orders o JOIN app.customers c USING(id)",
        "SELECT o.id FROM app.orders o JOIN app.customers c ON l.id=o.id JOIN app.lines l ON l.id=o.id",
        "SELECT o.id AS id,c.id AS id FROM app.orders o JOIN app.customers c ON c.id=o.customer_id",
    ] {
        assert!(pg(sql, &tables()).is_err(), "{sql}");
    }
}

#[test]
fn a_cast_that_changes_no_integer_goes_away() {
    for ty in ["pg_catalog.int8", "BIGINT", r#""pg_catalog"."int8""#] {
        let sql = format!(
            "SELECT CAST(SUM(CAST(id AS {ty})) AS {ty}) AS total FROM app.orders WHERE CAST(-12 AS {ty}) < id"
        );
        let converted = convert(&sql, &tables(), "review", "postgres", "w", &[], &[]).unwrap();
        assert!(converted.text.contains("where -12 < id"));
        let total = "total = sum(id) if count(id) > 0 else None";
        assert!(converted.text.contains(total), "{}", converted.text);
        // The cast fails where Pietto's Int sum does.
        assert!(converted.certificates.iter().all(|c| c.premises.is_empty()));
    }
    let bare = "SELECT SUM(id) AS total FROM app.orders";
    let converted = convert(bare, &tables(), "review", "postgres", "w", &[], &[]).unwrap();
    let premises: Vec<_> = (converted.certificates.iter())
        .flat_map(|c| c.premises.iter().map(|p| p.key))
        .collect();
    assert_eq!(premises, ["total_range"]);
}

#[test]
fn a_cte_of_the_same_name_inside_reads_no_outer_one() {
    let inside = "w AS (WITH z AS (SELECT id FROM a) SELECT id FROM z)";
    let sql = |outer: &str| {
        format!("WITH a AS (SELECT id FROM app.orders), {outer}{inside} SELECT id FROM w")
    };
    let read = |sql: &str| convert(sql, &tables(), "q", "postgres", "db", &[], &[]);
    assert!(read(&sql("")).is_ok());
    let refused = read(&sql("z AS (SELECT id FROM a), "))
        .unwrap_err()
        .refusals;
    let words: Vec<_> = refused.iter().map(|r| r.word).collect();
    assert_eq!(words, ["sql_unused_cte"]);
}

#[test]
fn blocks_keep_their_names_and_hide_the_inner_labels() {
    let input = "WITH r(k, v) AS (SELECT customer_id AS old, qty AS price FROM app.orders)";
    let text = query(&format!("{input} SELECT v, k FROM r"), &tables());
    assert!(
        text.contains("            k = buyer\n            v = units\n"),
        "{text}"
    );
    assert!(pg(&format!("{input} SELECT old FROM r"), &tables()).is_err());
    // Unquoted names fold, in the checker too.
    let sql = r#"WITH Big AS (SELECT ID, Qty FROM APP.Orders O WHERE o.qty > 1)
        SELECT B.id FROM "big" b JOIN BIG AS C ON c.ID = B.Id"#;
    assert!(query(sql, &tables()).contains("inner join c on c.id == b.id"));
    for list in ["k", "k,v,w", "k,K", "k,select"] {
        let sql = format!("WITH r({list}) AS (SELECT id, qty FROM app.orders) SELECT k FROM r");
        assert!(pg(&sql, &tables()).is_err(), "{list}");
    }
}

#[test]
fn an_order_names_the_place_of_none_where_a_key_can_be_none() {
    let sql = "SELECT qty FROM app.orders ORDER BY qty";
    for (suffix, order) in [
        ("", ""),
        (" ASC NULLS FIRST", " nulls first"),
        (" DESC", " desc nulls first"),
        (" DESC NULLS LAST", " desc"),
    ] {
        let text = query(&format!("{sql}{suffix}"), &tables());
        assert!(text.ends_with(&format!("order by qty{order}\n")), "{text}");
    }
    for suffix in [" USING >", " + 1, 7", ", 2"] {
        assert!(
            pg(&format!("{sql}{suffix}"), &tables()).is_err(),
            "{suffix}"
        );
    }
    let text = query(
        "SELECT id, count(*) AS n FROM app.orders GROUP BY id ORDER BY n DESC, id",
        &tables(),
    );
    assert!(text.ends_with("order by n desc, id\n"));
    for key in ["where", "all"] {
        let sql = format!("SELECT qty AS \"{key}\" FROM app.orders ORDER BY ");
        assert!(pg(&format!("{sql}{key}"), &tables()).is_err());
        assert!(pg(&format!("{sql}\"{key}\""), &tables()).is_ok());
    }
}

/// `HAVING` could read the label for the column that the key computes with.
#[test]
fn a_label_that_is_a_column_in_other_letters_hides_it_from_having() {
    let sql = "SELECT upper(s) AS S, count(*) AS n FROM @t GROUP BY upper(s)";
    for dialect in ["postgres", "mysql", "duckdb", "sqlite"] {
        assert_eq!(refusals(dialect, sql), [], "{dialect}");
        let having = format!("{sql} HAVING upper(s) <> 'x'");
        // The parser's place of a call ends before its last parenthesis.
        let hidden = [("sql_hidden", "upper(s".to_owned())];
        let expected = &hidden[usize::from(dialect == "postgres")..];
        assert_eq!(refusals(dialect, &having), expected, "{dialect}");
        let other = having.replace(" AS S,", " AS label,");
        assert_eq!(refusals(dialect, &other), [], "{dialect}");
    }
}

#[test]
fn the_day_of_a_day_is_the_day() {
    for (dialect, table, at, day) in [
        ("postgres", "app.log", "pg_timestamp", "pg_date"),
        ("mysql", "app.log", "my_datetime", "my_date"),
        ("duckdb", "log", "arrow_timestamp_us", "arrow_date32"),
    ] {
        let namespace = if dialect == "duckdb" { "arrow" } else { "app" };
        let fields = [("at", "at", at, true), ("day", "day", day, true)];
        let log = source(namespace, "log", "log", &fields);
        for (value, read) in [
            ("CAST(at AS DATE)", "date_of(at)"),
            ("CAST((CAST(at AS DATE)) AS DATE)", "date_of(at)"),
            (
                "CAST(CAST(CAST(at AS DATE) AS DATE) AS DATE)",
                "date_of(at)",
            ),
            ("CAST(day AS DATE)", "day"),
        ] {
            let sql = format!("SELECT {value} AS d FROM {table}");
            let sources = std::slice::from_ref(&log);
            let made = convert(&sql, sources, "report", dialect, namespace, &[], &[]);
            let made = made.unwrap_or_else(|r| panic!("{dialect} {sql}: {:?}", r.refusals));
            let line = format!("        d = {read}\n");
            assert!(made.text.contains(&line), "{}", made.text);
        }
    }
}

/// What is made of tests for NULL is never NULL, and needs no place for it.
#[test]
fn an_order_by_tests_for_null_names_no_place_of_none() {
    for dialect in ["postgres", "mysql", "duckdb", "sqlite"] {
        for (word, direction) in [("AND", ""), ("OR", " DESC")] {
            let order = |other: &str| {
                let sql = format!(
                    "SELECT id, a IS NULL {word} {other} AS x FROM @t ORDER BY x{direction}, id"
                );
                let made =
                    over(dialect, &sql).unwrap_or_else(|r| panic!("{:?}: {sql}", r.refusals));
                made.text.contains("nulls first")
            };
            assert!(!order("s IS NULL"), "{dialect}");
            // NULL comes first there without a word for it.
            let first = match direction {
                "" => ["mysql", "sqlite"].contains(&dialect),
                _ => dialect == "postgres",
            };
            assert_eq!(order("a_key = 1"), first, "{dialect}");
        }
    }
}

#[test]
fn duckdb_region_is_a_column_without_broadening_other_roles() {
    for path in ["region", "v.region", "\"region\""] {
        let sql = format!("SELECT {path} FROM visits v WHERE {path} > 1");
        assert!(
            direct("duckdb", "region", &sql)
                .unwrap()
                .contains("region = id")
        );
    }
    assert!(direct("duckdb", "region", "SELECT region FROM visits region").is_err());
    // Neither engine tells the cases of a name apart, and both take the word as a column.
    for (dialect, sql) in [
        ("duckdb", "SELECT Region FROM VISITS v WHERE V.REGION > 1"),
        (
            "sqlite",
            "SELECT Region FROM main.Visits WHERE visits.region > 1",
        ),
        (
            "sqlite",
            "WITH a AS (SELECT Region FROM visits) SELECT region AS Region FROM A WHERE a.REGION > 1",
        ),
    ] {
        let text = direct(dialect, "region", sql).unwrap();
        let shown = text.split_once("query report:").unwrap().1;
        let label = if sql.starts_with("WITH") {
            "Region"
        } else {
            "region"
        };
        assert!(shown.contains(&format!("        {label} = ")), "{text}");
    }
}

#[test]
fn a_filter_keeps_the_ends_of_the_integers() {
    for (dialect, table) in TARGETS {
        let run = |predicate: &str| {
            let sql = format!("SELECT r.seq AS n FROM {table} r WHERE {predicate}");
            direct(dialect, "seq", &sql)
        };
        let text =
            run("(-9223372036854775808 <= r.seq OR seq IS NULL) AND seq < +09223372036854775807")
                .unwrap();
        assert!(text.contains(
            "    where:\n        (-9223372036854775808 <= id or id is None)\n        id < 9223372036854775807\n"
        ), "{text}");
        for predicate in [
            "seq <= -9223372036854775809",
            "9223372036854775808 > seq",
            "seq = 2AND seq > 0",
            "seq = '2'",
            "seq = 1e1",
            "seq = 0x01",
            "n = 2",
            "other.seq = 2",
        ] {
            assert!(run(predicate).is_err(), "{dialect} {predicate}");
        }
    }
}

#[test]
fn postfix_tests_and_renames_depend_on_the_dialect_and_position() {
    for (dialect, table) in TARGETS {
        let accepts =
            |label: &str| direct(dialect, "id", &format!("SELECT id {label} FROM {table}")).is_ok();
        assert_eq!(accepts("isNULL"), dialect == "mysql");
        assert_eq!(accepts("AS isnull"), dialect != "sqlite");
        assert!(accepts(if dialect == "mysql" {
            "AS `isnull`"
        } else {
            r#"AS "isnull""#
        }));
    }
    let duck = |sql| direct("duckdb", "id", sql);
    for sql in [
        r#"SELECT id AS "from", id ISNULL FROM visits"#,
        "SELECT id minutes FROM visits",
        "SELECT id FROM visits AS isnull",
        r#"SELECT analyse.id FROM visits AS "analyse""#,
    ] {
        assert!(duck(sql).is_err(), "{sql}");
    }
    assert!(duck("SELECT minutes.id AS minutes FROM visits minutes").is_ok());
    assert!(direct("duckdb", "isnull", "SELECT r.isnull FROM visits r").is_ok());
    assert!(direct("sqlite", "isnull", "SELECT r.isnull FROM main.visits r").is_err());
}

#[test]
fn mysql_clock_functions_cannot_be_substituted_for_columns() {
    for word in ["utc_date", "UTC_TIME", "Utc_Timestamp", "dual"] {
        let accepts = |expr: &str| {
            let sql = format!("SELECT {expr} AS result_id FROM app.visits n");
            direct("mysql", word, &sql).is_ok()
        };
        assert!(!accepts(word));
        assert!(accepts(&format!("`{word}`")));
        assert!(accepts(&format!("n .{word}")));
        assert!(!accepts(&format!("n. {word}")));
    }
    let mysql = |sql| direct("mysql", "id", sql);
    for sql in [
        "SELECT UTC_DATE .id FROM app.visits AS `UTC_DATE`",
        "SELECT UTC_DATE. id FROM app.visits AS `UTC_DATE`",
        "SELECT UTC_DATE.`id` FROM app.visits AS `UTC_DATE`",
        "SELECT id AS accessible FROM app.visits",
        "SELECT id sounds FROM app.visits",
    ] {
        assert!(mysql(sql).is_err(), "{sql}");
    }
    assert!(mysql("SELECT `UTC_DATE`.id AS sounds FROM app.visits AS `UTC_DATE`").is_ok());
}

#[test]
fn a_space_or_comment_that_the_engine_ends_elsewhere_is_refused() {
    for (dialect, table, separator) in [
        ("duckdb", "visits", '\u{2028}'),
        ("sqlite", "main.visits", '\u{b}'),
    ] {
        let sql = format!("SELECT id AS MyCase{separator} FROM {table}");
        assert_eq!(inspect(&sql, dialect), Ok(1));
        assert_eq!(direct(dialect, "id", &sql).unwrap_err(), "sql_unsupported");
        assert!(direct(dialect, "id", &sql.replace(separator, "\t\r\n")).is_ok());
    }
    assert!(direct("duckdb", "id", "SELECT\u{2003}id\u{b}FROM visits").is_ok());
    assert!(direct("mysql", "id", "SELECT\u{b}id FROM app.visits").is_ok());
    assert!(direct("sqlite", "id", "SELECT \u{b}\u{b}id FROM main.visits").is_ok());
    assert!(direct("duckdb", "id", "SELECT id FROM visits\u{a0}").is_err());
    for (dialect, table) in TARGETS {
        let run = |comment: &str| {
            direct(
                dialect,
                "id",
                &format!("-- note\r\nSELECT id {comment} FROM {table}\n-- end"),
            )
        };
        assert!(run("/* a note */").is_ok(), "{dialect}");
        assert!(run("-- to here\n").is_ok(), "{dialect}");
        for comment in ["/* a /* note */", "-- note\r, id AS b\n"] {
            assert!(run(comment).is_err(), "{dialect} {comment:?}");
        }
    }
    assert!(direct("mysql", "id", "SELECT id # note\nFROM app.visits").is_ok());
}

#[test]
fn no_reader_leaves_out_what_duckdb_reads_behind_a_carriage_return() {
    use crate::inventory::classify;
    let script = "SELECT 1; -- note\rDELETE FROM t;";
    assert_eq!(inspect(script, "duckdb"), Err("sql_conditional_comment"));
    assert_eq!(
        classify("SELECT 1 -- note\r; SELECT 2", Some("duckdb")),
        ("sql_conditional_comment", None)
    );
    // The parser ends the comment there for PostgreSQL, and MySQL and SQLite read on as it does.
    assert_eq!(inspect(script, "postgres"), Err("sql_not_query"));
    for dialect in ["mysql", "sqlite"] {
        assert_eq!(inspect(script, dialect), Ok(1));
    }
    for sql in [
        script
            .replace('\r', "\r\n")
            .replace("DELETE FROM t", "SELECT 2"),
        "SELECT '-- a\rb'; SELECT 2 -- end\r".to_owned(),
    ] {
        assert_eq!(inspect(&sql, "duckdb"), Ok(2), "{sql:?}");
    }
}

/// SQL's sum of nothing is NULL and Pietto's is 0: a SUM that can have nothing to add keeps its NULL.
#[test]
fn a_sum_that_can_be_null_stays_none() {
    let running = "window(order by id rows between 1 preceding and current row)";
    let before = "window(order by id rows between 3 preceding and 1 preceding)";
    for (sql, line) in [
        (
            "SELECT sum(a) AS v FROM @t",
            "v = sum(a) if count(a) > 0 else None".to_owned(),
        ),
        (
            "SELECT sum(id) AS v FROM @t",
            "v = sum(id) if count(id) > 0 else None".to_owned(),
        ),
        (
            "SELECT a, sum(id) AS v FROM @t GROUP BY a",
            "v = sum(id)".to_owned(),
        ),
        (
            "SELECT id, sum(a) * 2 AS v FROM @t GROUP BY id",
            "v = (sum(a) if count(a) > 0 else None) * 2".to_owned(),
        ),
        (
            "SELECT coalesce(sum(a), 0) AS v FROM @t",
            "v = sum(a)".to_owned(),
        ),
        (
            "SELECT coalesce(sum(a), 0) + 1 AS v FROM @t",
            "v = sum(a) + 1".to_owned(),
        ),
        (
            "SELECT coalesce(sum(a), 1) AS v FROM @t",
            "v = coalesce(sum(a) if count(a) > 0 else None, 1)".to_owned(),
        ),
        (
            "SELECT id FROM @t GROUP BY id HAVING sum(a) > 1",
            "having (sum(a) if count(a) > 0 else None) > 1".to_owned(),
        ),
        (
            "SELECT id, sum(id) OVER (ORDER BY id ROWS BETWEEN 1 PRECEDING AND CURRENT ROW) AS v FROM @t",
            format!("v = sum(id) {running}"),
        ),
        (
            "SELECT id, sum(id) OVER (ORDER BY id ROWS BETWEEN 3 PRECEDING AND 1 PRECEDING) AS v FROM @t",
            format!("v = sum(id) {before} if count(id) {before} > 0 else None"),
        ),
        (
            "SELECT sum(1) AS v FROM @t",
            "v = sum(1) if count() > 0 else None".to_owned(),
        ),
        (
            "SELECT id, sum(1.5) OVER (ORDER BY id ROWS BETWEEN 3 PRECEDING AND 1 PRECEDING) AS v FROM @t",
            format!("v = sum(1.5) {before} if count() {before} > 0 else None"),
        ),
    ] {
        for dialect in ["postgres", "mysql", "duckdb", "sqlite"] {
            let text = over(dialect, sql).unwrap_or_else(|r| panic!("{:?}: {sql}", r.refusals));
            assert!(
                text.text.contains(&format!("{line}\n")),
                "{dialect} {sql}: {}",
                text.text
            );
        }
    }
}

#[test]
fn an_integer_that_postgres_holds_as_numeric_has_no_integer_quotient() {
    for value in ["qty / 2", "count(qty) / 2", "CAST(sum(qty) AS bigint) / 2"] {
        let sql = format!("SELECT {value} AS half FROM app.orders");
        assert!(pg(&sql, &tables()).is_ok(), "{value}");
    }
    // sum(bigint) and EXTRACT are numeric there, so the quotient has decimal places.
    for value in ["sum(qty) / 2", "(coalesce(sum(qty), 0) + 1) / 2"] {
        let sql = format!("SELECT {value} AS half FROM app.orders");
        assert_eq!(pg(&sql, &tables()), Err("sql_unsupported"), "{value}");
    }
    let sql = "WITH t AS (SELECT sum(qty) AS n FROM app.orders) SELECT n / 2 AS half FROM t";
    assert_eq!(pg(sql, &tables()), Err("sql_unsupported"));
}

#[test]
fn groups_that_show_every_key_and_no_total_are_the_distinct_rows() {
    for (columns, keys, distinct) in [
        ("id, qty", "id, qty", true),
        ("CAST(id AS bigint) AS k", "id", true),
        ("qty + 1 AS k, id", "qty + 1, id", true),
        ("id", "id, qty", false),
        ("id, rank() OVER (ORDER BY id) AS r", "id", false),
        ("id, count(*) AS n", "id", false),
    ] {
        let sql = format!("SELECT {columns} FROM app.orders GROUP BY {keys}");
        let text = query(&sql, &tables());
        assert_eq!(text.contains("select distinct:"), distinct, "{text}");
        assert_eq!(text.contains("group by"), !distinct, "{text}");
    }
}

#[test]
fn a_mysql_word_that_is_not_reserved_is_a_name() {
    for word in ["month", "value", "date", "status", "user_name"] {
        let sql = format!("SELECT {word} AS {word} FROM app.visits AS {word} WHERE {word} > 1");
        assert!(direct("mysql", word, &sql).is_ok(), "{word}");
    }
    for word in ["rank", "key", "groups", "member"] {
        let sql = format!("SELECT {word} FROM app.visits");
        assert!(direct("mysql", word, &sql).is_err(), "{word}");
        assert!(direct("mysql", word, &format!("SELECT `{word}` FROM app.visits")).is_ok());
    }
}

/// The word of the first refusal over a `char(3)`, a text that sorts by a language, and a text.
fn over_texts(sql: &str) -> Option<&'static str> {
    let fields = [
        ("id", "id", "pg_int8", false),
        ("code", "code", "pg_char", true),
        ("name", "name", "pg_text", true),
        ("tag", "tag", "pg_text", true),
    ];
    let mut table = source("app", "items", "items", &fields);
    table.fields[2].collation = Some("en_US.utf8".into());
    let made = convert(sql, &[table], "report", "postgres", "w", &[], &[]);
    made.err().map(|refused| refused.refusals[0].word)
}

#[test]
fn a_text_that_sorts_by_a_language_has_no_order_in_pietto() {
    let from = "FROM app.items i";
    for sql in [
        "SELECT count(DISTINCT name) AS n FROM app.items WHERE name = 'a' OR name LIKE 'b%'",
        "SELECT name, count(*) AS n FROM app.items GROUP BY name HAVING name IN ('a', 'b')",
        "SELECT DISTINCT name FROM app.items",
        "SELECT max(tag) AS m FROM app.items WHERE tag < 'b' OR tag BETWEEN 'a' AND 'c'",
    ] {
        assert_eq!(over_texts(sql), None, "{sql}");
    }
    for rest in [
        format!("id {from} WHERE name < 'b'"),
        format!("id {from} WHERE 'b' <= coalesce(name, 'x')"),
        format!("id {from} WHERE name BETWEEN 'a' AND 'b'"),
        format!("id {from} WHERE tag BETWEEN 'a' AND name"),
        format!("max(name) AS m {from}"),
        format!("min(substring(name, 1, 2)) AS m {from}"),
        format!("id, name {from} ORDER BY 2"),
        format!("id {from} ORDER BY name"),
        format!("id, rank() OVER (ORDER BY name) AS r {from}"),
        "id, n FROM (SELECT id, CASE WHEN id > 1 THEN name END AS n FROM app.items) t ORDER BY n"
            .into(),
        "name AS n FROM app.items UNION SELECT tag FROM app.items ORDER BY n".into(),
    ] {
        assert_eq!(
            over_texts(&format!("SELECT {rest}")),
            Some("sql_collation"),
            "{rest}"
        );
    }
}

#[test]
fn a_padded_text_is_compared_and_not_shown() {
    for sql in [
        "SELECT id FROM app.items WHERE code = 'ab' AND code <> tag AND code IN ('a', 'b')",
        "SELECT id FROM app.items WHERE code BETWEEN 'a' AND 'b' AND code IS NOT NULL",
        "SELECT count(code) AS n, count(DISTINCT code) AS d FROM app.items",
        "SELECT count(*) AS n FROM app.items GROUP BY code",
        "SELECT i.id AS i FROM app.items i JOIN app.items k ON i.code = k.code",
    ] {
        assert_eq!(over_texts(sql), None, "{sql}");
    }
    for sql in [
        "SELECT code FROM app.items",
        "SELECT coalesce(code, 'x') AS c FROM app.items",
        "SELECT substring(code, 1, 2) AS c FROM app.items",
        "SELECT max(code) AS c FROM app.items",
        "SELECT id FROM app.items WHERE code LIKE 'a%'",
        "SELECT id FROM app.items ORDER BY code",
        "SELECT code, count(*) AS n FROM app.items GROUP BY code",
        "SELECT id FROM app.items WHERE id IN (SELECT id FROM app.items WHERE code = 'a ')",
        "SELECT id FROM app.items WHERE code IN ('a', 'b ')",
    ] {
        assert_eq!(over_texts(sql), Some("sql_padded"), "{sql}");
    }
}

#[test]
fn an_amount_of_sqlite_is_read_where_the_file_keeps_its_value() {
    let run = |storage: &str, sql: &str| {
        let fields = [
            ("id", "id", "sqlite_integer", false),
            ("fee", "fee", storage, true),
        ];
        let mut table = source("main", "bills", "bills", &fields);
        table.fields[1].decimal = Some((12, 2));
        let made = convert(sql, &[table], "report", "sqlite", "main", &[], &[]);
        made.err().map(|refused| refused.refusals[0].word)
    };
    for storage in ["sqlite_decimal_text", "sqlite_decimal_integer"] {
        for sql in [
            "SELECT id FROM main.bills WHERE fee IS NOT NULL",
            "SELECT count(fee) AS n FROM main.bills",
        ] {
            assert_eq!(run(storage, sql), None, "{storage} {sql}");
        }
        for sql in SQLITE_AMOUNTS {
            assert_eq!(run(storage, sql), Some("sql_units"), "{storage} {sql}");
        }
        let shown = run(storage, "SELECT id, fee FROM main.bills");
        assert_eq!(shown.is_none(), storage == "sqlite_decimal_text");
    }
    // A REAL column holds the value itself.
    for sql in SQLITE_AMOUNTS {
        assert_eq!(run("sqlite_decimal_real", sql), None, "{sql}");
    }
}

const SQLITE_AMOUNTS: [&str; 5] = [
    "SELECT id FROM main.bills WHERE fee > 100",
    "SELECT fee + 1 AS f FROM main.bills",
    "SELECT max(fee) AS f FROM main.bills",
    "SELECT DISTINCT fee FROM main.bills",
    "SELECT id, fee FROM main.bills ORDER BY fee",
];

/// The file's integer sorts as its time does and is no time.
#[test]
fn a_time_that_sqlite_keeps_as_an_integer_is_no_output() {
    let run = |storage: &str, sql: &str| {
        let fields = [
            ("id", "id", "sqlite_integer", false),
            ("at", "at", storage, true),
        ];
        let table = source("main", "log", "log", &fields);
        let made = convert(sql, &[table], "report", "sqlite", "main", &[], &[]);
        made.err().map(|refused| refused.refusals[0].word)
    };
    let (integer, text) = ("sqlite_instant_integer_us", "sqlite_instant_text_us");
    for sql in [
        "SELECT id FROM main.log WHERE at IS NOT NULL ORDER BY at DESC, id",
        "SELECT count(at) AS n, count(DISTINCT at) AS days FROM main.log",
        "SELECT count(*) AS n FROM main.log GROUP BY at",
        "SELECT id, rank() OVER (PARTITION BY id ORDER BY at) AS r FROM main.log",
        "SELECT id, row_number() OVER (PARTITION BY at ORDER BY id) AS r FROM main.log",
    ] {
        for storage in [integer, text] {
            assert_eq!(run(storage, sql), None, "{storage} {sql}");
        }
    }
    for sql in [
        "SELECT id, at FROM main.log",
        "SELECT DISTINCT at FROM main.log",
        "SELECT min(at) AS start FROM main.log",
        "SELECT at, count(*) AS n FROM main.log GROUP BY at",
        "SELECT id FROM (SELECT id, at FROM main.log) x",
        "SELECT at FROM main.log UNION ALL SELECT at FROM main.log",
    ] {
        assert_eq!(run(integer, sql), Some("sql_units"), "{sql}");
        assert_eq!(run(text, sql), None, "{sql}");
    }
}

#[test]
fn a_day_moves_as_sqlite_moves_it() {
    let moved = |day: &str, modifier: &str| {
        modified(full_day(day).unwrap(), modifier).map(|d| day_text(d).unwrap())
    };
    for (day, modifier, expected) in [
        ("1998-12-01", "-90 days", "1998-09-02"),
        ("1994-01-01", "+1 years", "1995-01-01"),
        ("1994-01-01", "+123456 days", "2332-01-06"),
        ("1996-01-31", "+1 month", "1996-03-02"),
        ("1995-01-31", "1 month", "1995-03-03"),
        ("1996-02-29", "+1 year", "1997-03-01"),
        ("1996-03-31", "-1 months", "1996-03-02"),
        ("1995-12-31", "+2 MONTH", "1996-03-02"),
    ] {
        let day = moved(day, modifier);
        assert_eq!(day.as_deref(), Some(expected), "{modifier}");
    }
    for modifier in [
        "start of month",
        "+1.5 days",
        "+1  day",
        "+1day",
        "+ 1 day",
        "9000 years",
        "-3000 years",
    ] {
        assert_eq!(moved("1996-01-31", modifier), None, "{modifier}");
    }
}

#[test]
fn a_constant_of_binary64_is_told_from_its_decimal() {
    let number = Number::of;
    let with = |a, op, b| number(a).with(&op, number(b), false);
    let divided = |a, b| number(a).with(&BinaryOperator::Divide, number(b), true);
    for (value, same) in [
        (number("0.07"), true),
        (number("24"), true),
        (number("0.1234567890123456"), false),
        (with("0.06", BinaryOperator::Plus, "0.01"), false),
        (with("0.06", BinaryOperator::Minus, "0.01"), false),
        (with("0.5", BinaryOperator::Plus, "0.25"), true),
        (with("100.00", BinaryOperator::Multiply, "3"), true),
        (with("0.21", BinaryOperator::Divide, "3"), false),
        (with("2.10", BinaryOperator::Divide, "4"), true),
        // Pietto's 12 places do not hold these two, and SQLite's integers drop the places.
        (with("1.0", BinaryOperator::Divide, "3"), false),
        (with("1.0", BinaryOperator::Divide, "0"), false),
        (divided("7", "2"), true),
        (divided("7", "0"), false),
        (number(&"9".repeat(40)), false),
    ] {
        assert_eq!(value.same_in_binary(), same, "{value:?}");
    }
    assert_eq!(divided("-7", "2"), number("-3"));
    let (one, other) = (number("0.06"), number("0.01"));
    let (sum, rows) = (with("0.06", BinaryOperator::Plus, "0.01"), Number::OfRows);
    for (among, is) in [
        (&[one, one][..], one),
        (&[one, other], Number::Several),
        (&[one, rows, other], rows),
        (&[rows, sum, one], Number::Unknown),
        (&[], rows),
    ] {
        assert_eq!(Number::one_of(Kind::Decimal, among.iter().copied()), is);
    }
    // A Float has more digits than SQLite keeps of a Decimal.
    let either = |kind| Number::one_of(kind, [rows, number("0.12345678901234567")]);
    assert_eq!(
        [Kind::Float, Kind::Decimal].map(either),
        [rows, Number::Unknown]
    );
    let after = |n: Number| n.with(&BinaryOperator::Plus, one, false);
    assert_eq!([Number::Several, rows].map(after), [Number::Unknown, rows]);
}

/// The table `written` of a dbt model, declared as `lines` or as a converted model.
fn table(written: &str, kind: &'static str, inlined: Option<&str>) -> Table {
    let source = lines();
    Table {
        written: written.into(),
        module: format!("{kind}/raw.pietto"),
        kind,
        declared: "items".into(),
        name: "raw_items".into(),
        columns: columns_of(&source, "postgres"),
        checked: crate::certify::columns_of(&source, "postgres"),
        left_out: Vec::new(),
        inlined: inlined.map(str::to_owned),
    }
}

fn modelled(sql: &str, table: &Table) -> Result<String, &'static str> {
    let head = |read: &[usize]| {
        let import = format!(
            "from \"{}\" import {} items as raw_items\n",
            table.module, table.kind
        );
        import.repeat(read.len()) + "export query review\n\n"
    };
    match model(
        sql,
        std::slice::from_ref(table),
        ("review", true, false),
        "postgres",
        &head,
    ) {
        Ok(converted) => Ok(converted.text),
        Err(refused) => Err(refused.refusals[0].word),
    }
}

#[test]
fn a_dbt_model_reads_what_dbt_wrote_into_its_text() {
    let lines = table("\"shop\".\"app\".\"lines\"", "source", None);
    let sql = "with source as (\n    -- every line\n    select * from \"shop\".\"app\".\"lines\"\n)\nselect * from source";
    let text = modelled(sql, &lines).unwrap();
    let expected = "from \"source/raw.pietto\" import source items as raw_items
export query review

query review:
    let source_rows:
        from raw_items
        select:
            line_id = id
            qty = units
            Note = note
    from source_rows
    select:
        line_id
        qty
        Note
";
    assert_eq!(text, expected);
    // The schema can stand before the table, as in any SQL.
    let sql = "select app.lines.qty from \"shop\".\"app\".\"lines\"";
    assert!(modelled(sql, &lines).is_ok());
    let part = Table {
        left_out: vec![("at".into(), WhyLeftOut::Type("interval".into()))],
        ..lines.clone()
    };
    let star = "select * from \"shop\".\"app\".\"lines\"";
    assert_eq!(modelled(star, &part), Err("sql_star"));
    // A table that dbt did not write, by the same name.
    assert_eq!(
        modelled("select qty from shop.app.lines", &lines),
        Err("dbt_table")
    );
}

#[test]
fn the_text_of_an_ephemeral_model_is_an_import() {
    let recent = "with __dbt__cte__base as (\nselect 1\n) select qty from __dbt__cte__base";
    let own = table("__dbt__cte__recent", "query", Some(recent));
    let sql = |text: &str| {
        format!(
            "with __dbt__cte__recent as (\n{text}\n), a as (select qty from __dbt__cte__recent) select qty from a"
        )
    };
    // dbt writes the CTEs of the further ephemeral models beside it.
    let text = modelled(&sql("select  qty from __dbt__cte__base"), &own).unwrap();
    assert!(
        text.contains("    let a:\n        from raw_items\n"),
        "{text}"
    );
    assert!(!text.contains("__dbt__"), "{text}");
    let other = sql("select qty from __dbt__cte__base where qty > 1");
    assert_eq!(modelled(&other, &own), Err("dbt_inlined"));
}

/// A conversion over the tables `t` and `u` of any dialect, whose texts compare by bytes.
fn over(dialect: &str, sql: &str) -> Result<Converted, Refused> {
    let (ns, prefix) = match dialect {
        "duckdb" => ("arrow", "arrow"),
        "sqlite" => ("main", "sqlite"),
        "mysql" => ("app", "my"),
        _ => ("app", "pg"),
    };
    let storage = |kind: &str| match (dialect, kind) {
        ("postgres", "int") => "pg_int8".to_owned(),
        ("mysql", "int") => "my_bigint".to_owned(),
        ("duckdb", "int") => "arrow_int64".to_owned(),
        ("sqlite", "int") => "sqlite_integer".to_owned(),
        ("duckdb", "text") => "arrow_string".to_owned(),
        ("duckdb", "dec") => "arrow_decimal128".to_owned(),
        ("sqlite", "dec") => "sqlite_decimal_text".to_owned(),
        ("postgres", "dec") => "pg_numeric".to_owned(),
        ("postgres", "float") => "pg_float8".to_owned(),
        ("mysql", "float") => "my_double".to_owned(),
        ("duckdb", "float") => "arrow_float64".to_owned(),
        ("sqlite", "float") => "sqlite_real".to_owned(),
        (_, "dec") => "my_decimal".to_owned(),
        (_, "date") if dialect == "sqlite" => "sqlite_date_text".to_owned(),
        (_, "date") if dialect == "duckdb" => "arrow_date32".to_owned(),
        (_, kind) => format!("{prefix}_{kind}"),
    };
    let table = |name: &str| {
        let kinds = ["int", "int", "int", "dec", "text", "date", "float"];
        let names = ["id", "a", "a_key", "c", "s", "d", "f"];
        let storages: Vec<String> = kinds.iter().map(|k| storage(k)).collect();
        let fields: Vec<_> = (names.iter().zip(&storages))
            .map(|(name, storage)| (*name, *name, storage.as_str(), *name != "id"))
            .collect();
        let mut table = source(ns, name, name, &fields);
        table.fields[3].decimal = Some((12, 2));
        table
    };
    let sql = match dialect {
        "duckdb" => sql.replace('@', ""),
        _ => sql.replace('@', &format!("{ns}.")),
    };
    convert(
        &sql,
        &[table("t"), table("u")],
        "report",
        dialect,
        ns,
        &[],
        &[],
    )
}

/// The words of the refusals, each with the SQL text of its place on the first line.
fn refusals(dialect: &str, sql: &str) -> Vec<(&'static str, String)> {
    let refused = over(dialect, sql).err().map_or(Vec::new(), |r| r.refusals);
    let text = match dialect {
        "duckdb" => sql.replace('@', ""),
        "sqlite" => sql.replace('@', "main."),
        _ => sql.replace('@', "app."),
    };
    let place = |refusal: &Refusal| {
        let span = refusal.span.unwrap();
        let (from, to) = (span.start.column as usize - 1, span.end.column as usize - 1);
        text.chars().take(to).skip(from).collect()
    };
    refused.iter().map(|r| (r.word, place(r))).collect()
}

/// The premises of a conversion, each once.
fn premises(dialect: &str, sql: &str) -> BTreeSet<(&'static str, String)> {
    let made = over(dialect, sql).unwrap_or_else(|r| panic!("{:?}: {sql}", r.refusals));
    let all = made.certificates.into_iter().flat_map(|c| c.premises);
    all.map(|p| (p.key, p.about)).collect()
}

const SIZE: &str = "CASE WHEN a > 1 THEN 'Low' ELSE 'high' END";

/// The database's collation orders such a text on PostgreSQL. On MySQL the connection's also
/// decides which texts are equal.
#[test]
fn a_text_of_constants_has_the_collation_of_no_column() {
    let sorted = [
        "SELECT id, $ AS b FROM @t ORDER BY b, id",
        "SELECT id, rank() OVER (ORDER BY $) AS r FROM @t",
        "SELECT id FROM @t WHERE $ < 'k'",
        "SELECT id FROM @t WHERE $ BETWEEN 'a' AND 'k'",
        "SELECT max($) AS m FROM @t",
        "SELECT id, lower($) AS b FROM @t ORDER BY b",
        "SELECT * FROM (SELECT id, $ AS b FROM @t) q ORDER BY b",
        "SELECT id, b FROM (SELECT id, coalesce($, 'x') AS b FROM @t) q ORDER BY b",
        "SELECT 'apples' AS b, id FROM @t UNION ALL SELECT 'Oranges', id FROM @u ORDER BY 1, 2",
        "SELECT id FROM @t WHERE 'a' < 'B'",
    ];
    let matched = [
        "SELECT $ AS b, count(*) AS n FROM @t GROUP BY 1",
        "SELECT DISTINCT $ AS b FROM @t",
        "SELECT count(DISTINCT $) AS n FROM @t",
        "SELECT id, row_number() OVER (PARTITION BY $ ORDER BY id) AS n FROM @t",
        "SELECT id FROM @t WHERE $ = 'low'",
        "SELECT id FROM @t WHERE $ IN ('low', 'x')",
        "SELECT id FROM @t WHERE $ LIKE 'l%'",
        "SELECT CASE $ WHEN 'low' THEN 1 ELSE 2 END AS n FROM @t",
        "SELECT nullif($, 'low') AS n FROM @t",
        "SELECT 'a' AS b FROM @t UNION SELECT 'A' FROM @u",
        "SELECT 'a' AS b FROM @t EXCEPT ALL SELECT 'A' FROM @u",
        "SELECT q.b FROM (SELECT $ AS b FROM @t) q JOIN (SELECT $ AS b FROM @u) k ON q.b = k.b",
    ];
    let unread = [
        "SELECT id, $ AS b FROM @t",
        "SELECT 'a' AS b FROM @t UNION ALL SELECT 'A' FROM @u",
        "SELECT id FROM @t WHERE s = 'low' OR s < 'k' OR coalesce(s, 'x') IN ('low', 'x')",
        "SELECT s, count(*) AS n FROM @t GROUP BY s ORDER BY s",
        "SELECT s FROM @t UNION SELECT 'A' FROM @u",
        "SELECT CASE WHEN a > 1 THEN s ELSE 'x' END AS b, id FROM @t ORDER BY b, id",
    ];
    let connection = ("text_collation", "the connection's collation".to_owned());
    for (texts, orders, needs) in [
        (&sorted[..], true, true),
        (&matched[..], false, true),
        (&unread[..], false, false),
    ] {
        for text in texts {
            let sql = text.replace('$', SIZE);
            let words: Vec<_> = refusals("postgres", &sql).iter().map(|r| r.0).collect();
            assert_eq!(!words.is_empty(), orders, "{sql}");
            assert!(
                words.iter().all(|w| *w == "sql_collation"),
                "{sql}: {words:?}"
            );
            assert_eq!(
                premises("mysql", &sql).contains(&connection),
                needs,
                "{sql}"
            );
            assert!(
                premises("duckdb", &sql)
                    .iter()
                    .all(|p| p.0 != "text_collation")
            );
        }
    }
    // PostgreSQL changes the letters of such a text by the collation of the database.
    let database = ("text_collation", "the database's collation".to_owned());
    for (text, needs) in [(SIZE, true), ("s", false), ("coalesce(s, 'x')", false)] {
        for (dialect, named) in [("postgres", needs), ("mysql", false), ("duckdb", false)] {
            let sql = format!("SELECT id, upper({text}) AS b FROM @t");
            let found = premises(dialect, &sql).contains(&database);
            assert_eq!(found, named, "{dialect}: {sql}");
        }
    }
}

#[test]
fn a_test_within_a_test_needs_parentheses() {
    for (loose, clear) in [
        ("a = id IN (1, 2)", "a = id AND id IN (1, 2)"),
        ("(a = id) = a > 3", "(a = id) = (a > 3)"),
        ("a = id = TRUE", "(a = id) = TRUE"),
        (
            "a <> id BETWEEN 1 AND 3",
            "(a <> id) = (id BETWEEN 1 AND 3)",
        ),
        ("id BETWEEN 1 AND a IN (3)", "id BETWEEN 1 AND a"),
        ("a = id IS NULL", "(a = id) IS NULL"),
        ("a IS NULL IS NOT NULL", "(a IS NULL) IS NOT NULL"),
        (
            "NOT EXISTS (SELECT 1 FROM @u k WHERE k.id = t.id) IS NULL",
            "(NOT EXISTS (SELECT 1 FROM @u k WHERE k.id = t.id)) IS NULL",
        ),
        ("TRUE = s LIKE 'a'", "TRUE = (s LIKE 'a')"),
    ] {
        for dialect in ["postgres", "mysql", "duckdb"] {
            let sql = |test: &str| format!("SELECT id FROM @t t WHERE a > 0 AND {test}");
            let words: Vec<_> = refusals(dialect, &sql(loose)).iter().map(|r| r.0).collect();
            assert_eq!(words, ["sql_precedence"], "{dialect} {loose}");
            assert_eq!(refusals(dialect, &sql(clear)), [], "{dialect} {clear}");
        }
    }
}

#[test]
fn a_nested_case_with_an_operand_does_not_double_the_module() {
    let nested = |whens: &str, levels: usize| {
        let tail = format!(" {whens} ELSE 9 END").repeat(levels);
        format!("SELECT {}a{tail} AS c FROM @t", "CASE ".repeat(levels))
    };
    let two = "WHEN 0 THEN 0 WHEN 1 THEN 1";
    assert_eq!(refusals("postgres", &nested(two, 3)), []);
    let one = format!(
        "SELECT CASE a {} END AS c FROM @t",
        "WHEN 5 THEN 1 ".repeat(200)
    );
    assert_eq!(refusals("postgres", &one), []);
    for levels in [14, 30] {
        let found = refusals("postgres", &nested(two, levels));
        assert_eq!((found.len(), found[0].0), (1, "sql_limit"), "{levels}");
        assert!(found[0].1.starts_with("CASE "), "{levels}: {found:?}");
    }
    let four = "WHEN 1 THEN 1 WHEN 2 THEN 2 WHEN 3 THEN 3 WHEN 4 THEN 4";
    assert_eq!(refusals("mysql", &nested(four, 8))[0].0, "sql_limit");
    // One CASE alone can pass the limit too.
    let long = format!("coalesce(s, '{}')", "x".repeat(900));
    let whens: String = (0..80).map(|n| format!("WHEN 'k{n}' THEN {n} ")).collect();
    let refused = over(
        "postgres",
        &format!("SELECT CASE {long} {whens}END AS v FROM @t"),
    );
    let construct = refused.unwrap_err().refusals[0].construct;
    assert_eq!(construct, Some("copies of the x of CASE x WHEN"));
}

/// None of them is a fault of the importer, and each gives a draft.
#[test]
fn a_statement_that_pietto_cannot_write_is_refused_at_its_place() {
    let sql = "SELECT id FROM @t ORDER BY row_number() OVER (ORDER BY a, id)";
    let refused = over("postgres", sql).unwrap_err();
    let window = Some("window that is no output");
    assert_eq!(refused.refusals[0].construct, window);
    let sql = format!(
        "SELECT CASE a {}END AS c FROM @t",
        "WHEN 1 THEN 1 ".repeat(400)
    );
    let refused = over("postgres", &sql).unwrap_err();
    let report = refused.refusals[0].report("postgres").unwrap();
    assert_eq!(
        (report.detail, report.construct),
        ("sql_text_limit_exceeded", "nesting too deep")
    );
    assert!(
        refused
            .draft
            .unwrap()
            .contains("# pietto import: unconverted 1:1 nesting too deep\n")
    );
}

#[test]
fn the_name_of_a_group_is_no_field_and_no_other_output() {
    let made = |sql: &str| over("postgres", sql).unwrap().text;
    let text = made("SELECT coalesce(a, 0) AS a, count(*) AS n FROM @t GROUP BY 1");
    assert!(
        text.contains("    let a_key_2 = coalesce(a, 0)\n"),
        "{text}"
    );
    let text = made("SELECT count(*) AS key FROM @t GROUP BY a + 1");
    assert!(text.contains("    let key_key = a + 1\n"), "{text}");
}

#[test]
fn each_block_has_the_aliases_of_its_own() {
    let block = "SELECT o.id FROM @t o JOIN @u l ON l.id = o.a";
    let sql = format!(
        "WITH a AS ({block}), b AS ({block}) SELECT o.id FROM a o JOIN b l ON o.id = l.id \
         WHERE o.id IN ({block})"
    );
    let text = over("postgres", &sql).unwrap().text;
    assert_eq!(text.matches("let o = t\n").count(), 3, "{text}");
    assert_eq!(text.matches("let o = a\n").count(), 1, "{text}");
    // The name of a table or a CTE stays its own.
    let sql = "WITH o AS (SELECT id FROM @t) SELECT u.id FROM o u JOIN @t o ON o.id = u.id";
    let text = over("postgres", sql).unwrap().text;
    assert!(
        text.contains("let u_2 = o\n") && text.contains("let o_2 = t\n"),
        "{text}"
    );
    // Two inputs of one block cannot share a name.
    let sql = "SELECT o.id FROM @t o JOIN @u o ON o.id = o.a";
    assert_eq!(refusals("postgres", sql)[0].0, "sql_alias_taken");
}

/// The clauses of a query read the labels of its own, and not those of a column list around it.
#[test]
fn a_column_list_changes_no_name_within_the_query() {
    let made = |sql: &str| {
        over("postgres", sql)
            .unwrap_or_else(|r| panic!("{:?}: {sql}", r.refusals))
            .text
    };
    let text =
        made("WITH w (p, q) AS (SELECT id AS a, a AS c FROM @t ORDER BY a, c) SELECT p, q FROM w");
    assert!(
        text.contains("order by p, q nulls last\n") || text.contains("order by p, q\n"),
        "{text}"
    );
    let text = made(
        "WITH w (c, p) AS (SELECT a + 1 AS x, count(*) AS c FROM @t GROUP BY x) SELECT p FROM w",
    );
    assert!(text.contains("let c_key = a + 1\n"), "{text}");
    let set = "SELECT id AS x, a AS y FROM @t UNION ALL SELECT id, a FROM @u ORDER BY";
    let text = made(&format!("WITH w (y, x) AS ({set} 1) SELECT x FROM w"));
    assert!(text.contains("order by y\n"), "{text}");
    let refused = refusals(
        "postgres",
        &format!("WITH w (y, x) AS ({set} x) SELECT x FROM w"),
    );
    assert_eq!(refused[0].1, "x", "{refused:?}");
}

/// SQLite takes the name from the first of the queries that has it: as a label behind AS, or as a
/// column that one table alone has there.
#[test]
fn the_order_of_a_set_operation_names_the_output_that_sqlite_finds() {
    let joined = "FROM @t x JOIN @u y ON y.id = x.id";
    for (first, second, key, found) in [
        (format!("x.id, x.a {joined}"), "a, id FROM @u", "id", false),
        (
            format!("x.id, x.a {joined}"),
            "a, a_key AS id FROM @u",
            "id",
            false,
        ),
        (
            format!("x.id, x.a {joined}"),
            "* FROM (SELECT a, id FROM @u) k",
            "id",
            false,
        ),
        (format!("x.id, x.a {joined}"), "id, a FROM @u", "id", true),
        (format!("x.id, x.a {joined}"), "a, id FROM @u", "1", true),
        (
            format!("x.id AS id, x.a {joined}"),
            "a, id FROM @u",
            "id",
            true,
        ),
        ("id, a FROM @t".to_owned(), "a, id FROM @u", "id", true),
        (
            "* FROM (SELECT id, a FROM @t) k".to_owned(),
            "a, id FROM @u",
            "id",
            true,
        ),
        // The first output that is the column.
        (
            "a AS k, a FROM @t".to_owned(),
            "id, a_key FROM @u",
            "a",
            false,
        ),
        (
            "a, a AS k FROM @t".to_owned(),
            "id, a_key FROM @u",
            "a",
            true,
        ),
    ] {
        let sql = format!("SELECT {first} UNION ALL SELECT {second} ORDER BY {key}");
        let refused = [("sql_set_order", key.to_owned())];
        assert_eq!(
            refusals("sqlite", &sql),
            refused[usize::from(found)..],
            "{sql}"
        );
        for dialect in ["postgres", "mysql", "duckdb"] {
            assert_eq!(refusals(dialect, &sql), [], "{dialect}: {sql}");
        }
    }
    // Of two outputs of a name SQLite takes the one with the label, and DuckDB the first.
    for (items, found) in [("a, id AS a", false), ("id AS a, a", true)] {
        let sql = format!("SELECT {items} FROM @t UNION ALL SELECT id, a FROM @u ORDER BY a");
        let refused = [("sql_set_order", "a".to_owned())];
        assert_eq!(
            refusals("sqlite", &sql),
            refused[usize::from(found)..],
            "{sql}"
        );
        assert_eq!(refusals("duckdb", &sql), [], "{sql}");
    }
}

/// One refused output is one refusal, however often the query around it reads the column.
#[test]
fn the_readers_of_a_refused_output_are_no_refusals() {
    let block = "SELECT md5(s) AS k, sum(a) AS n FROM @t GROUP BY md5(s)";
    let sql = format!(
        "WITH q AS ({block}) SELECT k, n + 1 AS m, coalesce(k, 'x') AS c, \
         CASE WHEN n > 1 THEN k ELSE 'y' END AS e FROM q JOIN @u z ON q.k = z.s \
         WHERE k > 'a' AND k LIKE 'b%' AND k IN ('a') AND k BETWEEN 'a' AND 'b' AND k / 2 > 1"
    );
    assert_eq!(
        refusals("postgres", &sql),
        [("sql_unsupported", "md5(s".to_owned())]
    );
    let sql = "SELECT md5(s) AS k, coalesce(md5(s), 'x') AS c FROM @t GROUP BY 1";
    assert_eq!(refusals("postgres", sql).len(), 1);
}

/// A clause or a label without a rule hides no other part, and the draft has a comment for each.
#[test]
fn a_refused_clause_hides_no_other_refusal() {
    for (sql, expected) in [
        (
            "SELECT id, a AS \"total sum\", a % 2 AS y, c AS \"\u{e9}\" FROM @t WHERE s ~ 'x' ORDER BY a % 3",
            &[
                "a AS \"total sum\"",
                "a % 2",
                "\"\u{e9}\"",
                "s ~ 'x'",
                "a % 3",
            ][..],
        ),
        (
            "SELECT id FROM @t WHERE a % 2 = 0 GROUP BY ALL",
            &["a % 2", "GROUP BY ALL"],
        ),
        (
            "SELECT md5(s) AS k FROM @t WHERE a % 2 = 0 GROUP BY ROLLUP (a)",
            &["md5(s", "a % 2"],
        ),
        // The columns beside an unknown key count as keys.
        (
            "SELECT a % 2 AS k, s ~ 'x' AS m, md5(s) AS h, a AS b, count(*) % 2 AS n FROM @t GROUP BY ALL",
            &["a % 2", "s ~ 'x'", "md5(s", "count(*) % 2", "GROUP BY ALL"],
        ),
        (
            "SELECT a, c + a AS d FROM @t GROUP BY GROUPING SETS ((a), ()) HAVING a % 2 = 0",
            &["c", "a % 2"],
        ),
        (
            "SELECT order2.id FROM (SELECT a % 2 AS id FROM @t) order2 JOIN @u ON md5(s) = 'a'",
            &["a % 2", "md5(s"],
        ),
        (
            "SELECT a % 2 AS a, md5(s) AS a FROM @t",
            &["a % 2", "md5(s) AS a", "md5(s"],
        ),
        (
            "WITH q AS (SELECT a % 2 AS a FROM @t) VALUES (1)",
            &["a % 2", "(1)"],
        ),
    ] {
        let found = refusals("postgres", sql);
        assert_eq!(found.len(), expected.len(), "{sql}: {found:?}");
        let draft = over("postgres", sql).unwrap_err().draft.unwrap();
        let comments = draft.matches(UNCONVERTED).count();
        assert_eq!(comments, expected.len(), "{draft}");
        for part in &expected[1..] {
            assert!(
                found.iter().any(|(_, text)| text.contains(part)),
                "{part}: {found:?}"
            );
        }
    }
}

#[test]
fn an_integer_beside_a_real_of_sqlite_rests_on_its_size() {
    let needs = |sql: &str| {
        premises("sqlite", sql)
            .iter()
            .any(|p| p.0 == "integer_range")
    };
    for test in [
        "f = a",
        "a > f",
        "f IN (a, 1)",
        "f BETWEEN 1 AND a",
        "nullif(f, a) IS NULL",
        "nullif(a, f) = id",
        "coalesce(f, a) > 1.5",
        "CASE WHEN id > 1 THEN a ELSE f END > 1.5",
        "CASE WHEN id > 1 THEN f WHEN id > 0 THEN 1.5 ELSE a END IS NULL",
        "f = count(a)",
    ] {
        let sql = match test.contains("count") {
            true => format!("SELECT f FROM @t GROUP BY f HAVING {test}"),
            false => format!("SELECT id FROM @t WHERE {test}"),
        };
        assert!(needs(&sql), "{test}");
    }
    assert!(needs("SELECT t.id FROM @t t JOIN @u u ON t.f = u.a"));
    for test in [
        "f = 3",
        "f > -9007199254740992",
        "a = id",
        "f = f + a",
        "f IN (CAST(3 AS INTEGER), abs(-1), 2 + 1)",
        "nullif(f, 0) IS NULL",
        "coalesce(f, 0) > 1.5",
        "coalesce(a, id) > 1",
        "CASE WHEN a > 1 THEN f ELSE 0 END > 1.5",
    ] {
        assert!(!needs(&format!("SELECT id FROM @t WHERE {test}")), "{test}");
    }
    let sql = "SELECT id FROM @t WHERE f = 9007199254740993";
    assert_eq!(refusals("sqlite", sql)[0].0, "sql_unsupported");
    assert!(premises("postgres", "SELECT id FROM @t WHERE f = a").is_empty());
}

#[test]
fn a_number_that_pietto_cannot_hold_is_a_premise() {
    let range = |sql: &str, dialect: &str| {
        let found = premises(dialect, sql).into_iter();
        let mut found = found.filter(|p| p.0 == "number_range").map(|p| p.1);
        found.next()
    };
    let decimal = Some("at most 38 digits".to_owned());
    let integer = Some("signed 64 bits".to_owned());
    for (value, expected) in [
        // Twelve digits each: three fit, and four do not.
        ("c * c * c", None),
        ("c * c * c * c", decimal.clone()),
        ("c * (1 - c) + 1.25", None),
        ("a * c + 1", None),
        ("a * a * c", None),
        ("a * a", None),
        (
            "CASE WHEN a > 1 THEN c * c ELSE 0 END * c * c",
            decimal.clone(),
        ),
        ("sum(c)", None),
        ("sum(c) * 100", None),
        ("sum(c) * sum(c)", decimal.clone()),
        ("round(c, 1) * c * c", None),
        ("sum(a) * 2", integer.clone()),
        ("CAST(sum(a) AS #) - 1.5", None),
        ("max(a) * 2", None),
        // An Int has at most 19 digits, however it was computed.
        ("CAST(a * a AS #) * c", None),
    ] {
        for dialect in ["postgres", "mysql"] {
            let value = value.replace(
                '#',
                if dialect == "mysql" {
                    "SIGNED"
                } else {
                    "BIGINT"
                },
            );
            let sql = format!("SELECT {value} AS v FROM @t");
            assert_eq!(range(&sql, dialect), expected, "{dialect} {value}");
        }
    }
    // DuckDB fails past the digits of its own type, and Pietto's SQL before it only with more places.
    for (value, expected) in [
        ("c * c * c * c", None),
        ("sum(c) * 100 * 1.5", None),
        ("coalesce(sum(c), 0.00) + 1", None),
        ("coalesce(sum(c), 0.000) + 1", decimal.clone()),
    ] {
        let sql = format!("SELECT {value} AS v FROM @t");
        assert_eq!(range(&sql, "duckdb"), expected, "{value}");
    }
    // Pietto's quotient has 12 places, where MySQL counts four more than the dividend has.
    for (value, expected) in [
        ("avg(c) * avg(c)", decimal.clone()),
        ("avg(c) * 100", None),
        ("max(c / 3.0) * min(c / 3.0)", decimal.clone()),
        ("coalesce(avg(c), 0) * -avg(c)", decimal.clone()),
        ("(avg(c) + 1) * nullif(avg(c), 0)", decimal.clone()),
        ("round(avg(c), 2) * round(avg(c), 2)", None),
        ("round(max(c), 12) * round(max(c), 12)", decimal.clone()),
    ] {
        for dialect in ["postgres", "mysql"] {
            let sql = format!("SELECT {value} AS v FROM @t");
            assert_eq!(range(&sql, dialect), expected, "{dialect} {value}");
        }
    }
    let test = "SELECT id FROM (SELECT id, c / 3.0 AS q FROM @t) x WHERE q * q > 1";
    assert_eq!(range(test, "mysql"), decimal);
    let cast = "SELECT CAST(c AS numeric(30, 2)) * c AS v FROM @t";
    assert_eq!(range(cast, "postgres"), decimal);
    let small =
        "SELECT CAST(q.n AS bigint) * q.v AS v FROM (SELECT 2 AS n, c * c * c AS v FROM @t) q";
    assert_eq!(range(small, "postgres"), None);
    let block = "SELECT q.v * q.v AS v FROM (SELECT c * c AS v FROM @t) q";
    assert_eq!(range(block, "postgres"), decimal);
    assert_eq!(range("SELECT c / 0.01 AS v FROM @t", "postgres"), None);
    assert_eq!(
        range(
            "SELECT q.v * (1 - sum(q.n / 3)) AS v FROM (SELECT 2 AS n, 1.5 AS v FROM @t) q GROUP BY q.v",
            "postgres"
        ),
        integer
    );
    assert_eq!(
        range("SELECT sum(c) / sum(c) AS v FROM @t", "mysql"),
        decimal
    );
    assert_eq!(range("SELECT sum(a) + 1 AS v FROM @t", "duckdb"), integer);
    // SQLite goes on with a REAL.
    assert_eq!(range("SELECT a + 1 AS v FROM @t", "sqlite"), integer);
    let quotient = "SELECT a / id AS v FROM @t";
    assert_eq!(range(quotient, "sqlite"), integer);
    assert_eq!(range(quotient, "postgres"), None);
    assert_eq!(range("SELECT a // id AS v FROM @t", "duckdb"), None);
    for value in [
        "-a",
        "a / -1",
        "-(-9223372036854775808)",
        "-9223372036854775808 / id",
    ] {
        let sql = format!("SELECT {value} AS v FROM @t");
        assert_eq!(range(&sql, "sqlite"), integer, "{value}");
    }
    for value in [
        "-1",
        "-9223372036854775808",
        "-9223372036854775807",
        "a / 2",
        "1 / a",
        "-f",
        "abs(a)",
        "-abs(a)",
        "a / abs(id)",
        "-count(*)",
        "-CAST(strftime('%d', d) AS INTEGER)",
        "-(CASE WHEN a > 0 THEN 1 ELSE 2 END)",
    ] {
        let sql = format!("SELECT {value} AS v FROM @t");
        assert_eq!(range(&sql, "sqlite"), None, "{value}");
    }
    for (value, expected) in [("a", integer.clone()), ("-1", None), ("abs(a)", None)] {
        let sql = format!("SELECT -q.x AS v FROM (SELECT {value} AS x FROM @t) q");
        assert_eq!(range(&sql, "sqlite"), expected, "{value}");
    }
    // The type of a total holds the negative of the smallest Int. That of a column does not.
    let servers = &["postgres", "mysql", "duckdb"][..];
    for (dialects, value, expected) in [
        (servers, "-sum(a)", integer.clone()),
        (servers, "abs(sum(a))", integer.clone()),
        (servers, "abs(coalesce(sum(a), a_key))", integer.clone()),
        (servers, "-(-9223372036854775808)", integer.clone()),
        (servers, "-count(a)", None),
        (servers, "-a_key", None),
        (servers, "abs(a_key)", None),
        (servers, "-EXTRACT(YEAR FROM max(d))", None),
        (&["postgres"], "-CAST(sum(a) AS bigint)", None),
        (&["duckdb"], "sum(a) // -1", integer.clone()),
        (&["duckdb"], "a_key // sum(a)", integer),
        (&["duckdb"], "sum(a) // 2", None),
        (&["duckdb"], "a_key // -1", None),
        (&["sqlite"], "abs(sum(a))", None),
    ] {
        for dialect in dialects {
            let value = match *dialect {
                "duckdb" if value.contains("EXTRACT") => "-year(max(d))",
                _ => value,
            };
            let sql = format!("SELECT a_key, {value} AS v FROM @t GROUP BY a_key");
            assert_eq!(range(&sql, dialect), expected, "{dialect} {value}");
        }
    }
}

/// Pietto's SQL gives each value of a CASE the places of all, where the engine keeps the value.
#[test]
fn a_value_that_can_be_a_decimal_has_the_places_of_the_others() {
    let range = |dialect: &str, value: &str| {
        let found = premises(dialect, &format!("SELECT {value} AS v FROM @t"));
        let mut found = found.into_iter().filter(|p| p.0 == "number_range");
        found.next().map(|p| p.1)
    };
    for (value, needs) in [
        ("CASE WHEN id > 1 THEN a ELSE 0.5 END", true),
        ("coalesce(a, 0.5)", true),
        ("nullif(a, 0.5)", true),
        ("nullif(0.5, a)", false),
        ("coalesce(0.5, a)", false),
        ("CASE WHEN id > 1 THEN 100 ELSE 0.5 END", false),
        (
            "CASE WHEN id > 1 THEN 12345678901234567 ELSE 0.5 END",
            false,
        ),
        (
            "CASE WHEN id > 1 THEN 1234567890123456789 ELSE 0.5 END",
            true,
        ),
        ("CASE WHEN id > 1 THEN a ELSE 0 END", false),
        // These have all places already.
        ("abs(0.5 / 3)", false),
        ("coalesce(0.5 / nullif(3.0, id), 1.0)", false),
    ] {
        let units = "signed 64 bits in units of the last decimal place";
        let expected = needs.then(|| units.to_owned());
        assert_eq!(range("sqlite", value), expected, "{value}");
        assert_eq!(range("postgres", value), None, "{value}");
    }
    for dialect in ["postgres", "mysql"] {
        let decimal = Some("at most 38 digits".to_owned());
        let long = "coalesce(max(c * c * c), avg(c))";
        assert_eq!(range(dialect, long), decimal, "{dialect}");
        for value in [
            "coalesce(max(c * c), avg(c))",
            "coalesce(max(c * c * c), 0)",
        ] {
            assert_eq!(range(dialect, value), None, "{dialect} {value}");
        }
    }
}

#[test]
fn a_total_names_the_range_that_its_sql_has() {
    for (dialect, namespace, storage, about) in [
        (
            "sqlite",
            "main",
            "sqlite_decimal_real",
            "signed 64 bits in units of the last decimal place",
        ),
        ("duckdb", "arrow", "arrow_decimal128", "at most 38 digits"),
    ] {
        let mut table = source(namespace, "t", "t", &[("p", "p", storage, false)]);
        table.fields[0].decimal = Some((12, 2));
        let sql = "SELECT sum(p) AS s FROM t";
        let made = convert(sql, &[table], "report", dialect, namespace, &[], &[]).unwrap();
        let mut premises = made.certificates.iter().flat_map(|c| &c.premises);
        let range = premises.find(|p| p.key == "total_range").unwrap();
        assert_eq!(range.about, about, "{dialect}");
    }
}

/// DuckDB finds one type of at most 38 digits for the values, and a total has 38 of its own.
#[test]
fn a_value_that_duckdb_rounds_beside_a_total_is_refused() {
    let words = |dialect: &str, sql: &str| -> Vec<_> {
        refusals(dialect, sql).into_iter().map(|r| r.0).collect()
    };
    for (item, rounds) in [
        ("coalesce(sum(c), 0.125)", true),
        // The total is never read, and still gives the type.
        ("coalesce(0.125, sum(c))", true),
        ("coalesce(0.25, sum(c), 0.125)", false),
        ("coalesce(0.125, max(c))", false),
        (
            "CASE WHEN count(*) > 1 THEN sum(c) ELSE max(c * c) END",
            true,
        ),
        ("coalesce(sum(a) + 0.5, 0.125)", true),
        ("coalesce(sum(a), max(c), 0.125)", true),
        ("coalesce(sum(a), max(c), 0.25)", false),
        ("coalesce(-sum(c) * 2, sum(c * c))", true),
        ("coalesce(round(sum(c), 1), 0.25)", true),
        ("coalesce(sum(c), 0.25)", false),
        ("coalesce(sum(c), 0.000)", false),
        ("coalesce(sum(c), CAST(0 AS DECIMAL(18, 4)))", false),
        ("coalesce(sum(c), CAST(0.5 AS DECIMAL(18, 4)))", true),
        // DuckDB's type has the places of the total alone, and not those of the 0.
        (
            "CASE WHEN count(*) > 1 THEN coalesce(sum(c), 0.000) ELSE 0.125 END",
            true,
        ),
        (
            "CASE WHEN count(*) > 1 THEN coalesce(sum(c), 0.000) ELSE 0.25 END",
            false,
        ),
        (
            "CASE WHEN count(*) > 1 THEN coalesce(1, sum(c), 0.125) ELSE 0.125 END",
            true,
        ),
        // A constant has ten digits in the type of a product, which are 41 then.
        ("coalesce(min(a * c) * 1, 0.125)", true),
        ("coalesce(min(a * c) * 1, 0.25)", false),
        ("coalesce(min(a * c), 0.125)", false),
        // The type of the sum has 38 digits, and none for the third place of the 0.
        (
            "coalesce(nullif(min(CAST(c AS DECIMAL(38, 2))), 0.000) + 0, 0.125)",
            true,
        ),
        ("coalesce(nullif(min(c), 0.000) + 0, 0.125)", false),
        // A product of numbers of at most 18 digits has 18, and `round` keeps the digits of a type.
        ("coalesce(max(c) * min(c) * max(c) * min(c), 0.125)", false),
        (
            "coalesce(round(max(CAST(c AS DECIMAL(38, 9))), 2), 0.125)",
            true,
        ),
        (
            "coalesce(round(max(CAST(c AS DECIMAL(38, 9))), 2), 0.25)",
            false,
        ),
        // The first two have the type DECIMAL(21, 2), and its product 38 digits.
        (
            "coalesce((CASE WHEN count(*) > 1 THEN max(c) ELSE 10000000000 END) * count(*), 0.125)",
            true,
        ),
        (
            "coalesce((CASE WHEN count(*) > 1 THEN max(c) ELSE 1 END) * count(*), 0.125)",
            false,
        ),
        // An integer takes no place from a decimal number that it meets, and has the digits of its
        // type beside the next one. DuckDB begins with the ELSE.
        ("coalesce(max(CAST(c AS DECIMAL(38, 20))), max(a))", false),
        (
            "coalesce(max(c), max(a), max(CAST(c AS DECIMAL(38, 20))))",
            true,
        ),
        (
            "coalesce(max(CAST(c AS DECIMAL(38, 20))), max(c), max(a))",
            false,
        ),
        (
            "CASE min(a) WHEN 1 THEN max(a) WHEN 2 THEN max(CAST(c AS DECIMAL(38, 20))) ELSE max(c) END",
            true,
        ),
        (
            "CASE min(a) WHEN 1 THEN max(CAST(c AS DECIMAL(38, 20))) WHEN 2 THEN max(a) ELSE max(c) END",
            false,
        ),
        (
            "CASE min(a) WHEN 1 THEN max(CAST(c AS DECIMAL(38, 20))) WHEN 2 THEN max(c) ELSE max(a) END",
            false,
        ),
        // Ten digits of a constant, 19 of its BIGINT, and the zero before a point.
        (
            "coalesce(nullif(1, 2), nullif(0.5, 1), max(CAST(c AS DECIMAL(38, 28))))",
            false,
        ),
        (
            "coalesce(nullif(1, 2), nullif(0.5, 1), max(CAST(c AS DECIMAL(38, 29))))",
            true,
        ),
        (
            "coalesce(CAST(1 AS BIGINT) * max(CAST(c AS DECIMAL(19, 2))), 0.125)",
            true,
        ),
        ("coalesce(1 * max(CAST(c AS DECIMAL(19, 2))), 0.125)", false),
        ("coalesce(max(CAST(c AS DECIMAL(38, 38))), 0.5)", true),
        ("coalesce(max(CAST(c AS DECIMAL(38, 37))), 0.5)", false),
        // `nullif` has the type of its first argument, and is no DOUBLE.
        ("coalesce(nullif(0.125, avg(c)), sum(c))", true),
        ("coalesce(nullif(0.25, avg(c)), sum(c))", false),
        ("coalesce(sum(a), 0.125)", false),
        ("coalesce(max(c), 0.125)", false),
        ("coalesce(CAST(sum(c) AS DECIMAL(18, 2)), 0.125)", false),
        ("coalesce(avg(c), 0.125)", false),
        ("nullif(sum(c), 0.125)", false),
        ("sum(c) + 0.125", false),
    ] {
        for sql in [
            format!("SELECT {item} AS v FROM @t"),
            format!("SELECT coalesce(x.v, 0.000) AS v FROM (SELECT {item} AS v FROM @t) x"),
        ] {
            let expected = if rounds {
                &["sql_total_places"][..]
            } else {
                &[]
            };
            assert_eq!(words("duckdb", &sql), expected, "{sql}");
            assert!(words("postgres", &sql).is_empty(), "{sql}");
        }
    }
    // The total of a group is a value, and the other one, which would be rounded, is never read.
    let sql = "SELECT coalesce(x.v, 0.125) AS v FROM (SELECT a, sum(id * 0.25) AS v FROM @t GROUP BY a) x";
    assert!(words("duckdb", sql).is_empty());
    let within = "SELECT x.v FROM (SELECT sum(c) AS v FROM @t) x WHERE";
    for (test, rounds) in [
        ("coalesce(x.v, 0.125) > 1", true),
        ("x.v IN (SELECT c * c FROM @u)", true),
        ("x.v IN (SELECT c FROM @u)", false),
        ("x.v > 0.125 AND x.v IN (0.125, 1)", false),
    ] {
        let sql = format!("{within} {test}");
        let expected = if rounds {
            &["sql_total_places"][..]
        } else {
            &[]
        };
        assert_eq!(words("duckdb", &sql), expected, "{sql}");
        assert!(words("postgres", &sql).is_empty(), "{sql}");
    }
}

/// `true` is a word of the other dialects. SQLite looks for a column of this name first, in every
/// query around the constant, and for a label.
#[test]
fn a_constant_that_sqlite_reads_as_a_column_is_refused() {
    let run = |column: &str, left_out: Option<LeftOut>, sql: &str| {
        let fields = [
            ("id", "id", "sqlite_integer", false),
            ("open", column, "sqlite_integer", false),
        ];
        let mut flags = source("main", "flags", "flags", &fields);
        flags.left_out = Some(left_out.into_iter().collect());
        let days = source("main", "days", "days", &fields[..1]);
        let made = convert(sql, &[flags, days], "report", "sqlite", "main", &[], &[]);
        made.err().map(|refused| refused.refusals[0].word)
    };
    let left_out = |name: &str| Some((name.to_owned(), WhyLeftOut::Open));
    let refused = Some("sql_word_column");
    for sql in [
        "SELECT id, TRUE AS t FROM flags",
        "SELECT id FROM days WHERE EXISTS (SELECT 1 FROM flags f WHERE f.id = days.id AND true)",
        "SELECT id FROM flags WHERE EXISTS (SELECT 1 FROM days d WHERE d.id = flags.id AND true)",
        "SELECT id FROM flags WHERE id IN (SELECT id FROM days WHERE true)",
        "SELECT id FROM flags WHERE id IN (SELECT x.id FROM (SELECT id FROM days WHERE true) x)",
        "SELECT id, (SELECT count(*) FROM days WHERE true) AS n FROM flags",
    ] {
        assert_eq!(run("True", None, sql), refused, "{sql}");
        assert_eq!(run("open", left_out("true"), sql), refused, "{sql}");
        assert_eq!(run("open", left_out("false"), sql), None, "{sql}");
        assert_eq!(
            run(
                "True",
                None,
                &sql.replace("true", "false").replace("TRUE", "false")
            ),
            None,
            "{sql}"
        );
    }
    for (sql, taken) in [
        ("SELECT id, true AS t FROM days", false),
        ("SELECT id - 1 AS \"TRUE\" FROM days WHERE true", true),
        ("SELECT id - 1 TRUE FROM days WHERE true", true),
        (
            "SELECT id - 1 AS \"TRUE\" FROM days ORDER BY CASE WHEN true THEN id ELSE 0 END",
            true,
        ),
        (
            "SELECT id - 1 AS \"TRUE\" FROM days WHERE id IN (SELECT id FROM days WHERE true)",
            true,
        ),
        // Its name is `column2` for the query that reads it.
        (
            "WITH x (id, \"TRUE\") AS (SELECT id, id - 1 FROM days) SELECT id FROM x WHERE true",
            false,
        ),
        (
            "SELECT id FROM days WHERE EXISTS (SELECT 1 AS \"TRUE\" FROM days d WHERE d.id = days.id AND true)",
            true,
        ),
        ("SELECT id - 1 AS \"TRUE\" FROM days WHERE NOT false", false),
        // The SELECT list reads no label.
        (
            "SELECT max(CASE WHEN true THEN id END) AS \"TRUE\", id FROM days WHERE id > 1 GROUP BY id",
            false,
        ),
        (
            "SELECT CASE WHEN id > 1 THEN true ELSE false END AS t FROM days GROUP BY CASE WHEN id > 1 THEN true ELSE false END",
            false,
        ),
    ] {
        assert_eq!(
            run("true", None, sql),
            taken.then_some("sql_word_column"),
            "{sql}"
        );
    }
}

/// `y."true"` is no column there, and `"true"` alone is a text.
#[test]
fn an_output_true_has_no_name_for_another_query_of_sqlite() {
    let of = |name: &str, order: &str| {
        format!("SELECT y.id FROM (SELECT id, a AS \"{name}\" FROM @t) y ORDER BY {order}")
    };
    for (sql, refused) in [
        (of("TRUE", "y.\"true\""), true),
        (of("FALSE", "\"false\""), true),
        (of("truth", "y.\"truth\""), false),
        (
            "WITH y (id, \"TRUE\") AS (SELECT id, a FROM @t) SELECT y.id FROM y ORDER BY \"true\""
                .into(),
            true,
        ),
        (
            "SELECT id, a AS \"TRUE\" FROM @t ORDER BY \"true\"".into(),
            false,
        ),
    ] {
        let words = refusals("sqlite", &sql).into_iter().map(|r| r.0);
        assert_eq!(
            words.collect::<Vec<_>>(),
            ["sql_column"][usize::from(!refused)..],
            "{sql}"
        );
        assert_eq!(refusals("duckdb", &sql), [], "{sql}");
    }
}

/// SQLite shows it as `column2` where a `*` reads it, and by its name where the statement itself has it.
#[test]
fn a_star_of_sqlite_shows_an_output_true_under_a_number() {
    let block = "(SELECT id, a AS \"TRUE\" FROM @t)";
    let label = ("output_label", "TRUE".to_owned());
    for (sql, named) in [
        (format!("SELECT * FROM {block} x"), true),
        (format!("WITH y AS {block} SELECT y.*, 1 AS n FROM y"), true),
        ("SELECT id, a AS \"TRUE\" FROM @t".into(), false),
    ] {
        assert_eq!(premises("sqlite", &sql).contains(&label), named, "{sql}");
        assert!(!premises("duckdb", &sql).contains(&label), "{sql}");
    }
}

/// MySQL calls an output without a label that is a constant by its text, and an ORDER BY reads it
/// before the column of the name.
#[test]
fn an_order_that_mysql_reads_as_a_constant_is_refused() {
    let hidden = [("sql_hidden", "a".to_owned())];
    for (sql, refused) in [
        ("SELECT 'a', id FROM @t ORDER BY a", true),
        ("SELECT id, ('A'), a FROM @t ORDER BY a DESC", true),
        ("SELECT ' \ta', id FROM @t ORDER BY a", true),
        ("SELECT 'a' AS k, id FROM @t ORDER BY a", false),
        ("SELECT 'a', id FROM @t t ORDER BY t.a", false),
        ("SELECT 'a', id FROM @t ORDER BY a + 0", false),
        // It reads the first output of the name that is no column of a table.
        ("SELECT id + 1 AS a, 'a' FROM @t ORDER BY a", false),
        ("SELECT 'a', id + 1 AS a FROM @t ORDER BY a", true),
        ("SELECT id AS a, 'a' FROM @t ORDER BY a", true),
        (
            "SELECT a, 'a' FROM (SELECT id + 1 AS a FROM @t) x ORDER BY a",
            false,
        ),
        (
            "SELECT a, 'a' FROM (SELECT id AS a FROM @t) x ORDER BY a",
            true,
        ),
        ("SELECT 'a', rank() OVER (ORDER BY a) AS r FROM @t", false),
        (
            "SELECT 'a', count(*) AS n FROM @t GROUP BY a HAVING a > 1",
            false,
        ),
    ] {
        assert_eq!(
            refusals("mysql", sql),
            hidden[usize::from(!refused)..],
            "{sql}"
        );
        assert_eq!(refusals("sqlite", sql), [], "{sql}");
    }
    let column = "false";
    let fields = [
        ("id", "id", "my_bigint", false),
        ("open", column, "my_bigint", false),
    ];
    let flags = [source("app", "flags", "flags", &fields)];
    for (value, refused) in [("FALSE", Some("sql_hidden")), ("1 = 0", None)] {
        let sql = format!("SELECT {value}, id FROM app.flags ORDER BY `{column}`");
        let made = convert(&sql, &flags, "report", "mysql", "app", &[], &[]);
        let word = made.err().map(|refused| refused.refusals[0].word);
        assert_eq!(word, refused, "{sql}");
    }
}

/// The queries around a constant of MySQL without a label read it by its text, and so do a HAVING
/// and a GROUP BY that name no column of a table. Elsewhere it has no such name.
#[test]
fn a_constant_of_mysql_has_its_text_for_a_name() {
    let block = "(SELECT ' a', id AS i FROM @u) q";
    let exists = |inner: &str| {
        format!(
            "SELECT id FROM @t t WHERE EXISTS (SELECT 1 FROM {inner} WHERE q.i = t.id AND a = 'x')"
        )
    };
    let joined = |rest: &str| format!("FROM {block} JOIN @t t ON t.id = q.i {rest}");
    let computed = |distinct: &str, outputs: &str, rest: &str| {
        let rows = format!("(SELECT {distinct} id, a + 1 AS z FROM @t) q");
        format!("SELECT {outputs}, count(*) AS n FROM {rows} GROUP BY z {rest}")
    };
    let read = |sql: &str| match over("mysql", sql) {
        Ok(made) => made.text,
        Err(refused) => refused.refusals[0].word.to_owned(),
    };
    for (sql, found) in [
        (exists(block), "q_row.column_1 == \"x\""),
        (
            exists("(SELECT DISTINCT 'a', id AS i FROM @u) q"),
            "q_row.column_1 == \"x\"",
        ),
        (
            "SELECT id FROM @t t WHERE EXISTS (SELECT 1 FROM (SELECT +a, id AS i FROM @u) q WHERE q.i = t.id AND a = 1)".into(),
            "q_row.column_1 == 1",
        ),
        // A label gives it another name.
        (exists("(SELECT 'a' AS b, id AS i FROM @u) q"), NO_RULE),
        (
            format!("SELECT q.* {}", joined("ORDER BY a")),
            "order by q.column_1\n",
        ),
        (
            format!("SELECT q.* {}", joined("ORDER BY t.a")),
            "order by t.a nulls first",
        ),
        (
            format!("SELECT t.id {}", joined("WHERE a = 'x'")),
            "sql_ambiguous",
        ),
        (
            format!("SELECT count(*) AS n {}", joined("GROUP BY t.id, a")),
            "sql_ambiguous",
        ),
        (format!("SELECT * FROM {block}"), "        a = column_1\n"),
        (
            "SELECT 'a', id FROM @t UNION ALL SELECT s, id FROM @u ORDER BY a, id".into(),
            "order by column_1 nulls first, id",
        ),
        (
            "SELECT 'x', count(*) AS n FROM @t GROUP BY x".into(),
            "    let key = \"x\"\n",
        ),
        (
            "SELECT 'a', a + 1 AS b, count(*) AS n FROM @t GROUP BY a + 1 HAVING a + 1 > 7".into(),
            "sql_hidden",
        ),
        (
            "SELECT 'a', a + 1 AS b, count(*) AS n FROM @t GROUP BY a + 1 HAVING count(*) > 7"
                .into(),
            "having count() > 7",
        ),
        // A key that is a column of a table goes before it.
        (
            "SELECT 'a', a + 1 AS b, count(*) AS n FROM @t GROUP BY a, a + 1 HAVING a + 1 > 7"
                .into(),
            "having b > 7",
        ),
        // One that a merged query computes does so only as an output that stands before it.
        (computed("", "'z', z", "HAVING z > 7"), "sql_hidden"),
        (computed("", "z, 'z'", "HAVING z > 7"), "having z > 7"),
        (computed("DISTINCT", "'z', z", "HAVING z > 7"), "having z > 7"),
        (
            computed("", "'z', z", "ORDER BY z + count(*)"),
            "order_key = z + count()",
        ),
        // No output in Pietto can have this name.
        (
            "SELECT * FROM (SELECT 'and', id FROM @t) q".into(),
            "        column_1\n",
        ),
    ] {
        let text = read(&sql);
        assert!(text.contains(found), "{sql}\n{text}");
    }
    // Where a view computes the key, HAVING reads the constant.
    let table = |sql: &str| premises("mysql", sql).contains(&("base_table", "app.t".into()));
    for (sql, named) in [
        (
            "SELECT 'a', a, count(*) AS n FROM @t GROUP BY a HAVING a > 7",
            true,
        ),
        (
            "SELECT 'a', a + 1 AS b, count(*) AS n FROM @t GROUP BY a, a + 1 HAVING a + 1 > 7",
            true,
        ),
        (
            "SELECT 'b', a, count(*) AS n FROM @t GROUP BY a HAVING a > 7",
            false,
        ),
        (
            "SELECT 'a', a, count(*) AS n FROM @t GROUP BY a HAVING count(*) > 7",
            false,
        ),
        (&computed("DISTINCT", "'z', z", "HAVING z > 7"), false),
    ] {
        assert_eq!(table(sql), named, "{sql}");
    }
    // The other databases name it by the text of the SQL, or by nothing.
    for dialect in ["postgres", "duckdb", "sqlite"] {
        let made = over(dialect, &exists(block))
            .err()
            .map(|r| r.refusals[0].word);
        assert_eq!(made, Some(NO_RULE), "{dialect}");
    }
}

/// SQLite takes each number as it is. Pietto's SQL counts the units of the finer one in 64 bits,
/// or holds a quotient and what stands beside it in two parts.
#[test]
fn a_number_beside_a_finer_one_fits_the_units_or_the_parts() {
    let fields = [
        ("id", "id", "sqlite_integer", false),
        ("n", "n", "sqlite_integer", false),
        ("p", "p", "sqlite_decimal_real", false),
        ("w", "w", "sqlite_decimal_real", true),
        ("f", "f", "sqlite_real", false),
    ];
    let mut table = source("main", "t", "t", &fields);
    table.fields[2].decimal = Some((12, 2));
    table.fields[3].decimal = Some((15, 12));
    let tables = [table];
    let range = |sql: &str| {
        let made = convert(sql, &tables, "report", "sqlite", "main", &[], &[]);
        let made = made.unwrap_or_else(|r| panic!("{:?}: {sql}", r.refusals));
        let all = made.certificates.into_iter().flat_map(|c| c.premises);
        let ranges = all.filter(|p| p.key == "number_range").map(|p| p.about);
        ranges.collect::<BTreeSet<_>>()
    };
    let units = &["signed 64 bits in units of the last decimal place"][..];
    let parts = &["a whole part up to 4 * 10^18"][..];
    for (test, expected) in [
        ("n > p / 3", parts),
        ("n > -(p / 3 * 2 + p)", parts),
        ("p / 3 IN (n, 2)", parts),
        ("p BETWEEN n AND p / 3", parts),
        ("2 IN (n, p / 3)", parts),
        ("CASE n WHEN abs(p / 3) THEN 1 ELSE 2 END = 1", parts),
        ("nullif(p / 3, n) > 1", parts),
        ("n > (SELECT avg(p) FROM t)", parts),
        ("n > p * p", units),
        ("n IN (id, p)", units),
        ("n BETWEEN id AND p", units),
        ("n > p * w", parts),
        ("n > p * p * p", units),
        ("p BETWEEN n AND id", &[]),
        ("n IN (id, 2.5)", &[]),
        // The units of a constant can be too many as well.
        ("n IN (p, 9223372036854775807)", units),
        ("n BETWEEN p AND 100000000000000000", units),
        ("92233720368547760 IN (p, n)", units),
        ("-92233720368547760 BETWEEN p AND 92233720368547760", units),
        ("-92233720368547760 BETWEEN p AND 5", &[]),
        ("n IN (p, 5)", &[]),
        ("p IN (n, 9223372036854775807)", &[]),
        ("f BETWEEN n AND p / 3", &[]),
        // One side always fits, or is a constant.
        ("n > p", &[]),
        ("n > w", &[]),
        ("p > w", &[]),
        ("p > p / 3", &[]),
        ("p > p * w", &[]),
        ("n / 2.5 > p / 3", &[]),
        ("p > (SELECT avg(p) FROM t)", &[]),
        ("p / 3 > 10000000", &[]),
        ("n > 30.0 / 4", &[]),
    ] {
        let sql = format!("SELECT id FROM t WHERE {test}");
        let expected: BTreeSet<_> = expected.iter().map(|&s| s.to_owned()).collect();
        assert_eq!(range(&sql), expected, "{test}");
    }
    for (test, expected) in [
        ("sum(p) < max(n)", units),
        ("sum(p) = sum(w)", units),
        ("sum(w) < max(p)", units),
        ("avg(p) < max(n)", parts),
        ("avg(p) < sum(p)", parts),
        ("avg(p) < max(p)", &[]),
        ("sum(p) > max(w)", &[]),
        ("sum(p) > 92233720368547759", &[]),
        ("nullif(sum(p), max(n)) > 1", &[]),
        ("sum(third) > max(n)", parts),
        ("sum(third) > max(p)", &[]),
    ] {
        let rows = "(SELECT id, n, p, w, p / 3 AS third FROM t) x";
        let sql = format!("SELECT id FROM {rows} GROUP BY id HAVING {test}");
        let expected: BTreeSet<_> = expected.iter().map(|&s| s.to_owned()).collect();
        assert_eq!(range(&sql), expected, "{test}");
    }
    for (value, expected) in [
        ("CASE WHEN id > 1 THEN n ELSE p END", units),
        ("CASE WHEN id > 1 THEN p ELSE w END", units),
        ("coalesce(w, p)", units),
        ("CASE WHEN id > 1 THEN n ELSE p / 3 END", parts),
        ("coalesce(w, n, p / 3)", parts),
        ("nullif(n, p / 3)", parts),
        // What is computed fits them too, and not the 38 digits of the other targets.
        ("p * p * p * p", units),
        ("p * p * p / p", parts),
        ("CASE WHEN id > 1 THEN p ELSE p / 3 END", &[]),
        ("coalesce(w, p / 3, p)", &[]),
    ] {
        let sql = format!("SELECT {value} AS v FROM t");
        let expected: BTreeSet<_> = expected.iter().map(|&s| s.to_owned()).collect();
        assert_eq!(range(&sql), expected, "{value}");
    }
}

#[test]
fn a_float_that_leaves_binary64_is_a_premise_where_the_engine_goes_on() {
    let range = |dialect: &str, value: &str| {
        let sql = format!("SELECT a_key, {value} AS v FROM @t GROUP BY a_key");
        let found = premises(dialect, &sql).into_iter();
        let ranges = found.filter(|p| p.1 == FINITE || p.1 == FINITE_ABOVE_ZERO);
        ranges.map(|p| p.0).collect::<Vec<_>>()
    };
    for dialect in ["duckdb", "sqlite"] {
        for (value, about) in [
            ("max(f) + 1", FINITE),
            // A number that is too small is 0 there too, also the quotient by an integer.
            ("max(f) * max(f)", FINITE_ABOVE_ZERO),
            ("max(a) / max(f)", FINITE_ABOVE_ZERO),
            ("max(f) / 0.01", FINITE_ABOVE_ZERO),
            ("max(f) / 100", FINITE_ABOVE_ZERO),
            (
                "CASE WHEN max(a) > 1 THEN max(f) ELSE avg(a) END * 2",
                FINITE_ABOVE_ZERO,
            ),
        ] {
            let sql = format!("SELECT a_key, {value} AS v FROM @t GROUP BY a_key");
            let premise = ("number_range", about.to_owned());
            assert!(
                premises(dialect, &sql).contains(&premise),
                "{dialect} {value}"
            );
            assert_eq!(range(dialect, value), ["number_range"], "{dialect} {value}");
        }
        for value in ["sum(f)", "avg(f)"] {
            assert_eq!(range(dialect, value), ["total_range"], "{dialect} {value}");
        }
        // What a few integers and decimal numbers give is far from it.
        for value in [
            "-max(f)",
            "abs(max(f))",
            "avg(a) * 100",
            "coalesce(sum(a), avg(a)) * 2.5",
        ] {
            assert_eq!(range(dialect, value), [""; 0], "{dialect} {value}");
        }
    }
    assert_eq!(range("duckdb", "sum(a) / sum(id) * 100"), [""; 0]);
    assert_eq!(range("duckdb", "sum(a / id) * 100"), [""; 0]);
    for value in ["max(f) * max(f)", "sum(f)"] {
        assert_eq!(range("postgres", value), [""; 0]);
        assert_eq!(range("mysql", value), [""; 0]);
    }
    // MySQL ends where Pietto does at the large end, and gives 0 at the small one.
    for (value, small) in [
        ("max(f) * max(f)", true),
        ("max(a) / max(f)", true),
        ("max(f) / 100", true),
        ("max(f) + max(f)", false),
        ("sum(f)", false),
    ] {
        let sql = format!("SELECT a_key, {value} AS v FROM @t GROUP BY a_key");
        let premise = ("number_range", ABOVE_ZERO.to_owned());
        assert_eq!(premises("mysql", &sql).contains(&premise), small, "{value}");
        assert!(!premises("postgres", &sql).contains(&premise), "{value}");
    }
}

/// `YEAR(x)` of MySQL has a type of its own. Its `nullif` is a VARCHAR too, which sorts by its digits
/// beside other numbers, and a set of years has 0 for one that the type lacks.
#[test]
fn a_year_of_mysql_is_no_integer_of_its_own() {
    let of = |year: &str| format!("SELECT {year} AS y FROM @t");
    for (sql, refused) in [
        (of("nullif(year(d), 2024)"), true),
        (of("coalesce(nullif((year(d)), 2024), a)"), true),
        (of("nullif(coalesce(year(d), year(d)), 0)"), true),
        (of("nullif(CASE WHEN a > 1 THEN year(d) END, 0)"), true),
        (of("nullif(max(year(d)), 0)"), true),
        (
            "SELECT nullif(x.y, 0) AS z FROM (SELECT year(d) AS y FROM @t) x".into(),
            true,
        ),
        (of("nullif(EXTRACT(YEAR FROM d), 2024)"), false),
        (of("nullif(month(d), 1)"), false),
        (of("nullif(year(d) + 0, 2024)"), false),
        (of("nullif(CAST(year(d) AS SIGNED), 2024)"), false),
        (of("nullif(coalesce(year(d), a), 2024)"), false),
        (of("nullif(2024, year(d))"), false),
    ] {
        let word = over("mysql", &sql).err().map(|r| r.refusals[0].word);
        assert_eq!(word, refused.then_some(NO_RULE), "{sql}");
    }
    let years = ("number_range", "the years 1901 to 2155".to_owned());
    for (sets, named) in [
        (
            "year(d) AS y FROM @t UNION ALL SELECT year(d) FROM @u",
            true,
        ),
        (
            "year(d) AS y FROM @t EXCEPT SELECT max(year(d)) FROM @u",
            true,
        ),
        ("year(d) AS y FROM @t UNION SELECT a FROM @u", false),
        (
            "EXTRACT(YEAR FROM d) AS y FROM @t UNION SELECT year(d) FROM @u",
            false,
        ),
    ] {
        let found = premises("mysql", &format!("SELECT {sets}"));
        assert_eq!(found.contains(&years), named, "{sets}");
    }
    let duckdb = "SELECT nullif(year(d), 2024) AS y FROM @t UNION SELECT year(d) FROM @u";
    assert_eq!(premises("duckdb", duckdb), BTreeSet::new());
}

/// `nullif` of two days or times is a VARCHAR on MySQL: the text shows, and a function of a time reads
/// it without its fraction.
#[test]
fn mysql_makes_a_text_of_the_nullif_of_days() {
    for dialect in ["postgres", "mysql", "duckdb", "sqlite"] {
        let word = |sql: &str| over(dialect, sql).err().map(|r| r.refusals[0].word);
        let text = (dialect == "mysql").then_some(NO_RULE);
        for item in ["nullif(d, max(d))", "coalesce(nullif(d, max(d)), max(d))"] {
            let sql = format!("SELECT d, {item} AS x FROM @t GROUP BY d");
            assert_eq!(word(&sql), text, "{dialect}: {sql}");
        }
        for item in ["nullif(a, id)", "coalesce(d, d)"] {
            let sql = format!("SELECT {item} AS x FROM @t");
            assert_eq!(word(&sql), None, "{dialect}: {sql}");
        }
    }
}

/// The letters of a column's name without a label, as SQLite 3.53.2, MySQL 8.4.13 and DuckDB 2.0.1
/// show them. The column of the table is `a`.
#[test]
fn an_output_without_a_label_has_the_letters_that_the_server_shows() {
    for (sql, sqlite, mysql, duckdb) in [
        ("SELECT A FROM @t", "a", "A", "a"),
        ("SELECT A FROM (SELECT a FROM @t) x", "a", "a", "a"),
        ("SELECT x.a FROM (SELECT A FROM @t) x", "A", "A", "a"),
        ("SELECT B FROM (SELECT a AS b FROM @t) x", "b", "b", "b"),
        ("SELECT B FROM (SELECT a + 1 AS b FROM @t) x", "b", "b", "b"),
        (
            "WITH x AS (SELECT A FROM @t) SELECT * FROM x",
            "A",
            "A",
            "a",
        ),
        // MySQL stores this block, and reads the column of it by the name in the SELECT.
        (
            "SELECT B FROM (SELECT DISTINCT a AS b FROM @t) x",
            "b",
            "B",
            "b",
        ),
        ("SELECT A FROM @t UNION ALL SELECT a FROM @u", "a", "A", "a"),
    ] {
        for (dialect, shown) in [("sqlite", sqlite), ("mysql", mysql), ("duckdb", duckdb)] {
            let made = over(dialect, sql).unwrap_or_else(|r| panic!("{:?}: {sql}", r.refusals));
            assert_eq!(made.outputs[0].name, shown, "{dialect}: {sql}");
        }
    }
}

/// MySQL 8.4.13 gives both outputs of one constant the label of the last in a temporary table.
#[test]
fn an_output_that_repeats_a_constant_of_mysql_can_lose_its_label() {
    let block = |item: &str| format!("FROM (SELECT {item} AS k, 1 AS m, id FROM @t) x");
    for (sql, lost) in [
        (
            format!("SELECT DISTINCT x.k AS p, x.k AS q {}", block("1")),
            &["p"][..],
        ),
        (
            format!(
                "SELECT x.k AS p, x.id, x.k AS q, x.k AS r {} ORDER BY x.id",
                block("1")
            ),
            &["p", "q"],
        ),
        (
            "SELECT 'a' AS p, 'a' AS q FROM @t GROUP BY 1".into(),
            &["p"],
        ),
        (
            format!(
                "SELECT x.k AS p, x.k AS q, rank() OVER (ORDER BY x.id) AS r {}",
                block("1")
            ),
            &["p"],
        ),
        // A merged query between gives the one constant two names.
        (
            format!(
                "SELECT DISTINCT y.p, y.q FROM (SELECT x.k AS p, x.k AS q {}) y",
                block("1")
            ),
            &["p"],
        ),
        (
            format!(
                "SELECT DISTINCT y.p, y.q FROM (SELECT x.k AS p, x.m AS q {}) y",
                block("1")
            ),
            &[],
        ),
        (
            format!(
                "SELECT DISTINCT y.p, y.q FROM (SELECT DISTINCT x.k AS p, x.k AS q {}) y",
                block("1")
            ),
            &[],
        ),
        (format!("SELECT x.k AS p, x.k AS q {}", block("1")), &[]),
        (
            format!("SELECT DISTINCT x.k AS p, x.m AS q {}", block("1")),
            &[],
        ),
        (
            format!("SELECT DISTINCT x.k AS p, x.k AS q {}", block("a")),
            &[],
        ),
        // Pietto's query shows the column alone.
        (
            format!("SELECT DISTINCT +x.k AS p, x.k AS q {}", block("1")),
            &["p"],
        ),
        // Pietto's query rounds this constant, and the next one is NULL where no row matches.
        (
            format!("SELECT DISTINCT x.k AS p, x.k AS q {}", block("0.5 / 7")),
            &[],
        ),
        (
            "SELECT x.k AS p, x.k AS q FROM @u u LEFT JOIN (SELECT 1 AS k FROM @t) x ON 1 = 1 GROUP BY 1"
                .into(),
            &[],
        ),
        ("SELECT DISTINCT 'a' AS p, 'a' AS q FROM @t".into(), &[]),
        (
            format!(
                "SELECT count(*) AS n FROM (SELECT DISTINCT x.k AS p, x.k AS q {}) y",
                block("1")
            ),
            &[],
        ),
    ] {
        let labels = |dialect: &str| {
            let found = premises(dialect, &sql).into_iter();
            let labels = found.filter(|p| p.0 == "output_label").map(|p| p.1);
            labels.collect::<Vec<_>>()
        };
        assert_eq!(labels("mysql"), lost, "{sql}");
        assert!(labels("sqlite").is_empty(), "{sql}");
    }
}

/// The rows without a day tie in a key with the day, so no key with it orders all rows.
#[test]
fn the_key_that_an_order_needs_has_no_field_that_can_be_none() {
    let fields = |order: &str| {
        let sql = format!("SELECT x.d FROM @t x JOIN @u y ON y.id = x.id ORDER BY {order} LIMIT 3");
        let made = over("sqlite", &sql).unwrap_or_else(|r| panic!("{:?}: {sql}", r.refusals));
        let of = made.limited[0].1.iter();
        of.map(|(_, fields)| fields.join(" ")).collect::<Vec<_>>()
    };
    assert_eq!(fields("x.d, x.id"), ["id"]);
    assert_eq!(fields("x.id, x.d"), ["id"]);
    assert_eq!(fields("x.d, x.id, y.a"), ["id", "a"]);
    // No other field is there: the refusal asks for a test of these.
    assert_eq!(fields("x.d, x.a"), ["d a"]);
}

/// A source, the query or a field can have a name that the importer would give.
#[test]
fn the_names_of_the_importer_leave_those_of_the_contract() {
    let fields = [
        ("id", "id", "sqlite_integer", false),
        ("imported_key", "imported_key", "sqlite_integer", false),
    ];
    let sources = [
        source("main", "a", "ImportedRow1", &fields),
        source("main", "b", "b", &fields[..1]),
    ];
    let key = |name: &str, field: &str| (name.to_owned(), vec![field.to_owned()]);
    let keys = [
        key("ImportedRow1", "id"),
        key("ImportedRow1", "imported_key"),
        key("b", "id"),
    ];
    let sql = "SELECT b.id FROM b JOIN a ON a.id = b.id";
    let made = convert(sql, &sources, "ImportedRow3", "sqlite", "main", &keys, &[]);
    let text = made.unwrap_or_else(|r| panic!("{:?}", r.refusals)).text;
    for line in [
        "shape ImportedRow2:\n    id: Int\n    imported_key: Int\n    imported_key_2 = unique(id)\n    \
         imported_key_3 = unique(imported_key)\n\nsource ImportedRow1: ImportedRow2 = ",
        "shape ImportedRow4:\n    id: Int\n    imported_key = unique(id)\n\nsource b: ImportedRow4 = ",
    ] {
        assert!(text.contains(line), "{line}\n{text}");
    }
}

/// MySQL groups, sorts and counts by the places of a value's type, and so does the module. What it
/// computes with a quotient has more digits than that too.
#[test]
fn a_key_of_a_quotient_has_the_places_of_its_type() {
    let x = "FROM (SELECT id, a, a / c AS q FROM @t) x";
    for (sql, line) in [
        (
            "SELECT q, count(*) AS n # GROUP BY q",
            "let q_key = round(q, 4)",
        ),
        ("SELECT DISTINCT q #", "q = round(q, 4)"),
        ("SELECT q # GROUP BY q", "let q_key = round(q, 4)"),
        (
            "SELECT count(DISTINCT q) AS n #",
            "count_distinct(round(q, 4))",
        ),
        (
            "SELECT id, count(*) OVER (PARTITION BY q) AS n #",
            "partition by round(q, 4)",
        ),
        (
            "SELECT id, rank() OVER (ORDER BY q DESC) AS n #",
            "order by round(q, 4) desc",
        ),
        (
            "SELECT id # ORDER BY q DESC, id",
            "order by round(q, 4) desc",
        ),
        ("SELECT id, q AS a # ORDER BY q", "order by round(x.q, 4)"),
        ("SELECT id, q AS p # ORDER BY p", "order by p"),
        ("SELECT max(q) AS m #", "m = round(max(q), 4)"),
        ("SELECT min(q) AS m #", "m = round(min(q), 4)"),
        (
            "SELECT sum(q) AS m #",
            "m = round(sum(q) if count(q) > 0 else None, 4)",
        ),
        (
            "SELECT id, sum(q) OVER (ORDER BY id) AS m #",
            "m = sum(round(q, 4)) window(",
        ),
        // A window function has the rows stored first, with each part that has none.
        (
            "SELECT id, CASE WHEN q * 2 = max(q * 2) OVER () THEN q END AS t #",
            "round(q, 4) if round(q * 2, 4) == max(round(q * 2, 4)) window() else None",
        ),
        (
            "SELECT id, -q * 10 * rank() OVER (ORDER BY id) AS p #",
            "p = round(-q * 10, 4) * rank() window(",
        ),
        (
            "SELECT id, q * 10 AS p, 1 / 3.0 * rank() OVER (ORDER BY id) AS r #",
            "p = round(q * 10, 4)",
        ),
        (
            "SELECT id, q * 10 AS p, 1 / 3.0 * rank() OVER (ORDER BY id) AS r #",
            "r = round(1 / 3.0 * rank() window(order by id), 4)",
        ),
        (
            "SELECT a, sum(q) * 2 AS p, rank() OVER (ORDER BY a) AS r # GROUP BY a",
            "p = round(sum(q) if count(q) > 0 else None, 4) * 2",
        ),
        (
            "SELECT a, max(id) / max(q) * 2 AS p, rank() OVER (ORDER BY a) AS r # GROUP BY a",
            "p = round(max(id) / round(max(q), 4) * 2, 4)",
        ),
        (
            "SELECT a, rank() OVER (ORDER BY 2 * max(q) DESC) AS r # GROUP BY a",
            "order by 2 * round(max(q), 4) desc",
        ),
        (
            "SELECT a, rank() OVER (PARTITION BY 1.5 / max(id) ORDER BY a) AS r # GROUP BY a",
            "partition by round(1.5 / max(id), 5)",
        ),
        (
            "SELECT a, rank() OVER (ORDER BY 1.5 / max(id)) AS r # GROUP BY a",
            "order by round(1.5 / max(id), 5)",
        ),
        (
            "SELECT a, sum(q) * 2 AS p # GROUP BY a",
            "p = round((sum(q) if count(q) > 0 else None) * 2, 4)",
        ),
        // Values that a quotient is part of.
        ("SELECT id, q * 1.25 AS p #", "p = round(q * 1.25, 6)"),
        ("SELECT id, 1.5 - -q AS p #", "p = round(1.5 - -q, 4)"),
        ("SELECT id, abs(q) AS p #", "p = round(abs(q), 4)"),
        (
            "SELECT id, coalesce(q, 0) AS p #",
            "p = round(coalesce(q, 0), 4)",
        ),
        (
            "SELECT id, nullif(q, 1.000000) AS p #",
            "p = round(nullif(q, 1.000000), 4)",
        ),
        (
            "SELECT id, CASE WHEN a > 1 THEN q ELSE 0.12345 END AS p #",
            "p = round(q if a > 1 else 0.12345, 5)",
        ),
        ("SELECT id, q / 3 AS p #", "p = round(q / 3, 8)"),
        (
            "SELECT id # ORDER BY q * 100, id",
            "order by round(q * 100, 4)",
        ),
        (
            "SELECT count(*) AS n # GROUP BY q + 1",
            "let key = round(q + 1, 4)",
        ),
    ] {
        let text = over("mysql", &sql.replace('#', x)).unwrap().text;
        assert!(text.contains(line), "{sql}: {text}");
        let other = over("postgres", &sql.replace('#', x)).unwrap().text;
        assert!(!other.contains("round("), "{sql}: {other}");
    }
    // It rounds those of a table itself too.
    for (sql, line) in [
        (
            "SELECT a / c AS q, count(*) AS n FROM @t GROUP BY a / c",
            "let q = round(a / c, 4)",
        ),
        (
            "SELECT id FROM @t ORDER BY a / c DESC",
            "order by round(a / c, 4) desc",
        ),
        // A `round` of the statement has the places that it names.
        (
            "SELECT id, round(a / c, 2) * 100 AS p FROM @t ORDER BY round(a / c, 3)",
            "p = round(a / c, 2) * 100",
        ),
        (
            "SELECT id, round(a / c, 2) * 100 AS p FROM @t ORDER BY round(a / c, 3)",
            "order by round(a / c, 3)",
        ),
    ] {
        let text = over("mysql", sql).unwrap().text;
        assert!(text.contains(line), "{sql}: {text}");
    }
}

/// MySQL rounds beside a window function what it stores for it: totals and parts that read a
/// column, and the result.
#[test]
fn a_constant_beside_a_window_function_keeps_its_digits() {
    for (sql, line) in [
        (
            "SELECT id, # * rank() OVER (ORDER BY id) AS p FROM @t",
            "p = round(scalar one_row.avg * rank() window(order by id), 6)",
        ),
        (
            "SELECT id, (# + 1) * rank() OVER (ORDER BY id) AS p FROM @t",
            "p = round((scalar one_row.avg + 1) * rank() window(order by id), 6)",
        ),
        (
            "SELECT id, a * # * rank() OVER (ORDER BY id) AS p FROM @t",
            "p = round(a * scalar one_row.avg, 6) * rank() window(order by id)",
        ),
        (
            "SELECT id, sum(#) OVER () * 2 AS p FROM @t",
            "p = (round(sum(scalar one_row.avg) window(), 6) if count(scalar one_row.avg) window() > 0 else None) * 2",
        ),
        (
            "SELECT id, sum(a * #) OVER () * 2 AS p FROM @t",
            "p = (sum(round(a * scalar one_row.avg, 6)) window() if count(round(a * scalar one_row.avg, 6)) window() > 0 else None) * 2",
        ),
        (
            "SELECT id, # AS p, 1 / 3.0 AS q, rank() OVER (ORDER BY id) AS r FROM @t",
            "p = round(scalar one_row.avg, 6)",
        ),
        // A column chooses the constant.
        (
            "SELECT id, CASE WHEN a > 1 THEN 1 / 3.0 ELSE 2 / 3.0 END * rank() OVER (ORDER BY id) AS p FROM @t",
            "p = round(1 / 3.0 if a > 1 else 2 / 3.0, 4) * rank() window(order by id)",
        ),
        // A block that the server merges gives the constant itself, but for a row without it.
        (
            "SELECT id, n * rank() OVER (ORDER BY id) AS p FROM (SELECT id, 1 / 3.0 AS n FROM @t) x",
            "p = round(n * rank() window(order by id), 4)",
        ),
        (
            "SELECT o.id, n * rank() OVER (ORDER BY o.id) AS p FROM @t o LEFT JOIN (SELECT id, 1 / 3.0 AS n FROM @u) x ON o.id = x.id",
            "p = round(x.n, 4) * rank() window(order by o.id)",
        ),
        (
            "SELECT a, a / 3.0 * rank() OVER (ORDER BY a) AS p, a / 3.0 * 2 AS r FROM @t GROUP BY a",
            "p = round(a / 3.0, 4) * rank() window(",
        ),
        (
            "SELECT a, a / 3.0 * rank() OVER (ORDER BY a) AS p, a / 3.0 * 2 AS r FROM @t GROUP BY a",
            "r = round(a / 3.0 * 2, 4)",
        ),
        (
            "SELECT a, max(id) * (a / 3.0) AS p, rank() OVER (ORDER BY a) AS r FROM @t GROUP BY a",
            "p = max(id) * round(a / 3.0, 4)",
        ),
        (
            "SELECT a, max(#) * 2 AS p, rank() OVER (ORDER BY a) AS r FROM @t GROUP BY a",
            "p = round(max(scalar one_row.avg), 6) * 2",
        ),
        (
            "SELECT a, max(max(id) / 3.0) OVER () * 2 AS p FROM @t GROUP BY a",
            "p = round(max(max(id) / 3.0) window(), 4) * 2",
        ),
        // A subquery stands by itself.
        (
            "SELECT id, CASE WHEN rank() OVER (ORDER BY id) IN (SELECT a FROM @u GROUP BY a HAVING avg(c) > 1.5) THEN 1 ELSE 0 END AS p FROM @t",
            "having avg(c) > 1.5",
        ),
        (
            "SELECT a, CASE WHEN max(id) IN (SELECT a FROM @u GROUP BY a HAVING avg(c) > 1.5) THEN 1 ELSE 0 END AS p, rank() OVER (ORDER BY a) AS r FROM @t GROUP BY a",
            "having avg(c) > 1.5",
        ),
    ] {
        let sql = sql.replace('#', "(SELECT avg(c) FROM @u)");
        let text = over("mysql", &sql).unwrap().text;
        assert!(text.contains(line), "{sql}: {text}");
    }
}

/// Each CTE doubles the decimal places of the one before.
#[test]
fn a_long_chain_of_products_converts() {
    for start in ["c / a", "c", "0.0"] {
        let mut sql = format!("WITH a0 AS (SELECT id, {start} AS x FROM @t)");
        for i in 1..40 {
            sql += &format!(", a{i} AS (SELECT id, x * x AS x FROM a{})", i - 1);
        }
        sql += " SELECT id, x FROM a39";
        for dialect in ["mysql", "postgres"] {
            let made = over(dialect, &sql);
            assert!(
                made.is_ok(),
                "{dialect} {start}: {:?}",
                made.unwrap_err().refusals
            );
        }
    }
}

/// MySQL shows and stores a quotient with four places more than its dividend, and computes with
/// more of them.
#[test]
fn a_quotient_that_a_query_reads_itself_keeps_its_places() {
    let made = |sql: &str| over("mysql", sql).unwrap().text;
    let session = ("quotient_places", "div_precision_increment is 4".to_owned());
    for sql in [
        "SELECT id FROM (SELECT id, a / c AS q FROM @t) x WHERE q > 0.33331",
        "WITH x AS (SELECT id, a / c AS q FROM @t) SELECT id FROM x WHERE 100 * q > 33.331",
        "SELECT id FROM @t WHERE c > (SELECT avg(c) AS q FROM @t)",
        "SELECT x.id FROM (SELECT id, a / c AS q FROM @t) x JOIN @t y ON x.q = y.c",
        // Of these subqueries none reads a column of the block.
        "SELECT id FROM (SELECT id, a / c AS q FROM @t WHERE id IN (SELECT a FROM @u)) x WHERE q > 1",
        "SELECT id FROM (SELECT id, a / c AS q, (SELECT max(id) FROM @u) + 1 AS n FROM @t) x WHERE q > 1",
        "SELECT id FROM (SELECT id, a / c AS q, CASE WHEN 3 IN (SELECT id FROM @u) THEN 1 ELSE 0 END AS n FROM @t) x WHERE q > 1",
        "SELECT id FROM (SELECT id, a / c AS q, CASE WHEN EXISTS (SELECT 1 FROM @u y WHERE EXISTS (SELECT 1 FROM @u z WHERE z.id = y.a)) THEN 1 ELSE 0 END AS n FROM @t) x WHERE q > 1",
        "SELECT id FROM (SELECT id, a / c AS q, n * 2 AS m FROM (SELECT id, a, c, (SELECT max(id) FROM @u) AS n FROM @t) y) x WHERE q > 1",
        "SELECT id FROM (SELECT id, a / c AS q, n + id AS m FROM (SELECT id, a, c, id * (SELECT max(id) FROM @u) AS n FROM @t) y) x WHERE q > 1",
    ] {
        assert!(!made(sql).contains("round("), "{sql}");
        assert!(premises("mysql", sql).contains(&session));
    }
    // The rows of these blocks are stored first.
    for block in [
        "SELECT a, avg(c) AS q FROM @t GROUP BY a",
        "SELECT avg(c) AS q FROM @t",
        "SELECT DISTINCT c / a AS q FROM @t",
        "SELECT c / a AS q FROM @t UNION ALL SELECT c / id FROM @u",
        "SELECT c / a AS q, row_number() OVER (ORDER BY id) AS n FROM @t",
        "SELECT c / a AS q, coalesce(a, sum(a) OVER ()) AS n FROM @t",
        // An output has a subquery and a column of the row.
        "SELECT c / (SELECT max(id) FROM @u) AS q FROM @t",
        "SELECT c / a AS q, id * (SELECT max(id) FROM @u) AS n FROM @t",
        "SELECT c / a AS q, CASE WHEN id IN (SELECT a FROM @u) THEN 1 ELSE 0 END AS n FROM @t",
        "SELECT o.c / o.a AS q, CASE WHEN EXISTS (SELECT 1 FROM @u y WHERE y.id = o.id) THEN 1 ELSE 0 END AS n FROM @t o",
        "SELECT o.c / o.a AS q, CASE WHEN EXISTS (SELECT 1 FROM @u y WHERE EXISTS (SELECT 1 FROM @u z WHERE z.id = o.id)) THEN 1 ELSE 0 END AS n FROM @t o",
        "SELECT c / a AS q, m + id AS n FROM (SELECT id, a, c, (SELECT max(id) FROM @u) AS m FROM @t) y",
        "SELECT o.c / o.a AS q, y.m AS n FROM @t o LEFT JOIN (SELECT id, (SELECT max(id) FROM @u) AS m FROM @u) y ON o.id = y.id",
        "SELECT c / a AS q, n * (SELECT max(id) FROM @u) AS m FROM (SELECT id, a, c, 1 AS n, rank() OVER (ORDER BY id) AS r FROM @t) y",
    ] {
        for sql in [
            format!("SELECT q * 100 AS p FROM ({block}) x WHERE q > 0.33331"),
            format!("WITH x AS ({block}) SELECT q FROM x"),
        ] {
            let text = made(&sql);
            assert!(
                text.contains(", 6)\n") && !text.contains("round(q"),
                "{text}"
            );
        }
        let sql = format!("SELECT id FROM @t WHERE c IN (SELECT q FROM ({block}) x)");
        assert!(made(&sql).contains(", 6)\n"), "{sql}");
    }
    // Also where the statement shows the column of a block as it is.
    let text = made("SELECT q FROM (SELECT a / c AS q FROM @t) x");
    assert!(
        text.contains("q = a / c") && text.contains("q = round(q, 4)"),
        "{text}"
    );
    let text = made("SELECT id, (SELECT avg(c) FROM @u) AS q FROM @t");
    assert!(
        text.contains("= avg(c)") && text.contains("q = round(scalar one_row.avg, 6)"),
        "{text}"
    );
    let sql = "SELECT a / c AS q FROM @t UNION ALL SELECT avg(c * 1.00) FROM @t";
    assert_eq!(
        over("mysql", sql).unwrap_err().refusals[0].word,
        "sql_unsupported"
    );
    let sql = "SELECT c / a AS q FROM @t UNION ALL SELECT avg(c) FROM @t ORDER BY q";
    let text = made(sql);
    assert!(
        text.contains("round(c / a, 6)") && text.contains("round(avg(c), 6)"),
        "{text}"
    );
    // A view of dbt is merged as a subquery is, and a table of it is stored.
    let mut raw = table("`app`.`raw`", "source", None);
    let mut fields = source("app", "raw", "raw", &[("c", "c", "my_decimal", true)]);
    fields.fields[0].decimal = Some((12, 2));
    raw.columns = columns_of(&fields, "mysql");
    raw.checked = crate::certify::columns_of(&fields, "mysql");
    let head = |_: &[usize]| {
        "from \"source/raw.pietto\" import source items as raw_items\nexport query review\n\n"
            .into()
    };
    for (stored, line) in [(true, "q = round(c / 7, 6)"), (false, "q = c / 7")] {
        let sql = "select c / 7 as q from `app`.`raw`";
        let text = model(
            sql,
            std::slice::from_ref(&raw),
            ("review", stored, false),
            "mysql",
            &head,
        );
        assert!(text.unwrap().text.contains(line), "{line}");
    }
    // PostgreSQL's own quotient has places that no cast of Pietto's value can give.
    let block = "SELECT avg(c) AS q FROM @t";
    let sql = format!("SELECT CAST(q AS numeric(30, 12)) AS q FROM ({block}) x");
    assert_eq!(
        over("postgres", &sql).unwrap_err().refusals[0].word,
        "sql_rounding"
    );
    // An average divides by the number of its rows.
    let zero = |sql: &str| premises("mysql", sql).iter().any(|p| p.0 == "zero_divisor");
    assert!(zero("SELECT c / a AS q FROM @t") && !zero("SELECT avg(c) AS q FROM @t"));
}

#[test]
fn a_day_outside_the_years_of_every_target_is_named_so() {
    for test in [
        "d < DATE '9999-12-31' + INTERVAL '1' DAY",
        "d < DATE '1000-01-01' - INTERVAL '1' MONTH",
        "d < DATE '1996-01-01' + INTERVAL '99999999999' DAY",
    ] {
        let sql = format!("SELECT id FROM @t WHERE {test}");
        let refused = over("postgres", &sql).unwrap_err();
        let report = refused.refusals[0].report("postgres").unwrap();
        assert_eq!(
            report.message, "the day lies outside the years 1000 to 9999",
            "{test}"
        );
    }
}

/// All but PostgreSQL read a label in any letter case, and DuckDB and SQLite an alias and a CTE.
#[test]
fn names_are_found_in_the_letter_case_of_the_dialect() {
    let labels = [
        (
            "SELECT id, 0 - a AS A FROM @t ORDER BY a, id LIMIT 2",
            "order by A",
        ),
        (
            "SELECT 0 - a AS Total FROM @t ORDER BY total",
            "order by Total",
        ),
        (
            "SELECT a AS K, count(*) AS n FROM @t GROUP BY k",
            "group by a\n",
        ),
    ];
    let tables = [
        (
            "SELECT O.id AS i FROM @t o JOIN @u l ON o.a = L.a",
            "on o.a == l.a",
        ),
        ("WITH Q AS (SELECT id FROM @t) SELECT id FROM q", "from Q"),
        ("SELECT Q.* FROM (SELECT id FROM @t) q", "from q"),
    ];
    for (sql, _) in tables {
        assert!(over("mysql", sql).is_err(), "{sql}");
    }
    for dialect in ["mysql", "duckdb", "sqlite"] {
        let tables = tables.iter().filter(|_| dialect != "mysql");
        for (sql, line) in labels.iter().chain(tables) {
            let made = over(dialect, sql).unwrap_or_else(|r| panic!("{dialect} {:?}", r.refusals));
            assert!(made.text.contains(line), "{dialect} {sql}\n{}", made.text);
        }
        let sql = "SELECT 0 - a AS A FROM @t ORDER BY a + 1";
        assert_eq!(refusals(dialect, sql)[0].0, "sql_hidden", "{dialect}");
        // MySQL reads `a` there as the label.
        let having = |label: &str| {
            format!("SELECT count(*) AS {label} FROM @t GROUP BY 2 * a HAVING 2 * a > 3")
        };
        assert_eq!(
            refusals(dialect, &having("a"))[0].0,
            "sql_hidden",
            "{dialect}"
        );
        assert_eq!(refusals(dialect, &having("n")), [], "{dialect}");
        // The label is the column's own name there.
        let own = "SELECT a AS a, count(*) AS n FROM @t GROUP BY 2 * A, a HAVING 2 * A > 3";
        assert_eq!(refusals(dialect, own), [], "{dialect}");
    }
    // The output is a column of a merged query, which MySQL's GROUP BY reads before the column `a`.
    let sql = "SELECT s AS a, count(*) AS n FROM # GROUP BY a, s";
    let block = sql.replace('#', "(SELECT a, s FROM @u) z");
    assert_eq!(refusals("mysql", &block)[0].0, "sql_hidden");
    let stored = block.replace("SELECT a, s", "SELECT DISTINCT a, s");
    for from in [
        sql.replace('#', "@u"),
        stored,
        block.replace("s AS a", "x.s AS b"),
    ] {
        assert_eq!(refusals("mysql", &from.replace("x.s", "s")), []);
    }
    assert_eq!(refusals("postgres", &block), []);
    let sql = "SELECT count(*) AS a FROM @t GROUP BY 2 * a HAVING 2 * a > 3";
    assert_eq!(refusals("postgres", sql), []);
    let sql = "SELECT 0 - a AS \"A\" FROM @t ORDER BY a";
    assert!(over("postgres", sql).unwrap().text.contains("order by a\n"));
    assert_eq!(
        refusals("postgres", "SELECT a AS \"K\" FROM @t ORDER BY k")[0].0,
        "sql_column"
    );
}

/// MySQL reads a key of a window that is a name alone as the label of an output that shows the column
/// of a merged query (measured on 8.4.13). Every other key and every other server reads the column.
#[test]
fn a_window_key_that_mysql_reads_as_a_label_is_refused() {
    let block = |outputs: &str, tail: &str| format!("(SELECT id, {outputs} FROM @t{tail}) x");
    let merged = block("a_key AS a, c AS d", "");
    let over = |window: &str, output: &str, from: &str| {
        format!("SELECT x.id, rank() OVER ({window}) AS r, {output} FROM {from}")
    };
    let word = |dialect: &str, sql: &str| {
        let refused = refusals(dialect, sql);
        assert!(refused.len() < 2, "{refused:?}: {sql}");
        refused.into_iter().next()
    };
    let hidden = |key: &str| Some(("sql_hidden", key.to_owned()));
    for (window, key) in [
        ("ORDER BY a", "a"),
        ("ORDER BY (a) DESC", "a"),
        ("ORDER BY +a", "a"),
        ("ORDER BY A", "A"),
        ("ORDER BY x.id, a", "a"),
        ("PARTITION BY a", "a"),
        ("PARTITION BY x.id, a ORDER BY x.id", "a"),
    ] {
        for output in [
            "x.d AS a",
            "d AS a",
            "(d) AS a",
            "+d AS a",
            "d AS A",
            "x.id AS a",
        ] {
            let sql = over(window, output, &merged);
            assert_eq!(word("mysql", &sql), hidden(key), "{sql}");
            for dialect in ["postgres", "duckdb", "sqlite"] {
                if !sql.contains('+') {
                    assert_eq!(word(dialect, &sql), None, "{dialect} {sql}");
                }
            }
        }
    }
    let read = |window: &str, output: &str, from: &str| {
        let sql = over(window, output, from);
        assert_eq!(word("mysql", &sql), None, "{sql}");
        assert_eq!(premises("mysql", &sql), BTreeSet::new(), "{sql}");
    };
    // The key says its table, or is an expression, or the output is one or another column.
    for (window, output) in [
        ("ORDER BY x.a", "x.d AS a"),
        ("ORDER BY a + 0", "x.id AS a"),
        ("PARTITION BY coalesce(a, 0)", "x.id AS a"),
        ("ORDER BY a", "x.id + 0 AS a"),
        ("ORDER BY a", "7 AS a"),
        ("ORDER BY a", "x.a AS a"),
        ("ORDER BY a", "a"),
        ("ORDER BY a", "x.d AS b"),
        ("ORDER BY x.id", "x.d AS a"),
    ] {
        read(window, output, &merged);
    }
    // MySQL merges the first of these queries and stores the rows of the others, or computes `d`.
    let limit = " ORDER BY id LIMIT 3";
    let made = [
        (block("a, id AS d", " WHERE id > 1"), true),
        (block("a + 1 AS a, id AS d", ""), true),
        (
            block("a, d", "").replace("@t", "(SELECT DISTINCT id, a, id AS d FROM @t) y"),
            true,
        ),
        (
            block("a, d", "").replace("@t", "(SELECT id, a, id + 1 AS d FROM @t) y"),
            false,
        ),
        (block("a, id + 1 AS d", ""), false),
        (block("a, 4 AS d", ""), false),
        (
            block("a, id AS d", "").replace("SELECT id", "SELECT DISTINCT id"),
            false,
        ),
        (block("a, id AS d", " GROUP BY id, a"), false),
        (
            block("a, id AS d, rank() OVER (ORDER BY id) AS n", ""),
            false,
        ),
        (
            block("a, id AS d", " UNION ALL SELECT id, a, id FROM @u"),
            false,
        ),
        (
            block("a, id AS d, id + (SELECT max(id) AS m FROM @u) AS n", ""),
            false,
        ),
    ];
    for (from, label) in &made {
        let sql = over("ORDER BY a", "d AS a", from);
        match label {
            true => assert_eq!(word("mysql", &sql), hidden("a"), "{sql}"),
            false => read("ORDER BY a", "d AS a", from),
        }
        // A CTE is as the derived table of its text.
        let body = from.strip_suffix(" x").unwrap();
        let sql = format!("WITH x AS {body} {}", over("ORDER BY a", "d AS a", "x"));
        assert_eq!(word("mysql", &sql).is_some(), *label, "{sql}");
    }
    assert!(over("", "", &block("a", limit)).contains("LIMIT"));
    let cut = refusals(
        "mysql",
        &over("ORDER BY a", "d AS a", &block("a, id AS d", limit)),
    );
    assert!(cut.iter().all(|(word, _)| *word != "sql_hidden"), "{cut:?}");
    // Only the output's side of a JOIN counts, and the names are those within a column list.
    let join = |a: &str, b: &str| format!("{a} JOIN {b} ON y.k = x.id");
    let other = "(SELECT id AS k, s AS h FROM @u) y";
    let sql = over("ORDER BY a", "h AS a", &join("@t x", other));
    assert_eq!(word("mysql", &sql), hidden("a"));
    let listed = over("ORDER BY a", "d AS a", &merged);
    let listed = format!("WITH w (id, r, z) AS ({listed}) SELECT id, r, z FROM w");
    assert_eq!(word("mysql", &listed), hidden("a"));
    let listed = over("ORDER BY a", "d AS z", &merged);
    let listed = format!("WITH w (id, r, a) AS ({listed}) SELECT id, r, a FROM w");
    assert_eq!(word("mysql", &listed), None);
    // An item keeps the label from within a column list until an output gives it another.
    for (inner, output, found) in [
        ("a AS d, id AS nam", "k", true),
        ("a AS d, id AS nam", "x.k", true),
        ("a AS d, id AS nam", "k AS z", false),
        ("a AS nam, id AS d", "k", false),
        ("a, id", "k", false),
        ("DISTINCT a AS d, id AS nam", "k", false),
        ("a AS d, id + 1 AS nam", "k", false),
    ] {
        let block = format!("SELECT {inner} FROM @t");
        for sql in [
            format!("SELECT {output}, rank() OVER (ORDER BY nam) AS r FROM ({block}) x (nam, k)"),
            format!("SELECT {output}, count(*) AS n FROM ({block}) x (nam, k) GROUP BY nam, k"),
            format!("WITH x (nam, k) AS ({block}) SELECT {output} FROM x ORDER BY nam, x.k"),
        ] {
            let expected = if found { hidden("nam") } else { None };
            assert_eq!(word("mysql", &sql), expected, "{sql}");
            assert_eq!(word("postgres", &sql), None, "{sql}");
        }
    }
}

/// MySQL compares an expression among the keys with the outputs by the names of its columns, and an
/// output that shows a merged column has the names of the merged query (measured on 8.4.13).
#[test]
fn a_key_that_mysql_reads_by_its_text_is_refused() {
    let clauses = |key: &str, output: &str, from: &str| {
        [
            format!("SELECT x.id, rank() OVER (ORDER BY {key}) AS r, {output} FROM {from}"),
            format!("SELECT x.id, count(*) OVER (PARTITION BY {key}) AS r, {output} FROM {from}"),
            format!("SELECT count(*) AS n, {output} FROM {from} GROUP BY {key}, x.h, x.a"),
            format!("SELECT x.id, {output} FROM {from} ORDER BY {key}"),
        ]
    };
    let words = |key: &str, output: &str, from: &str| {
        let mut found = Vec::new();
        // An order by `x.a` beside an output `a` has no rule in Pietto on any server.
        let label = output.ends_with(" AS a");
        for sql in clauses(key, output, from)
            .iter()
            .take(if label { 3 } else { 4 })
        {
            let refused: BTreeSet<_> = refusals("mysql", sql).iter().map(|r| r.0).collect();
            assert!(refused.len() < 2, "{refused:?}: {sql}");
            assert_eq!(refusals("postgres", sql), [], "{sql}");
            found.push(refused.first().copied().unwrap_or_default());
        }
        assert!(
            found.iter().all(|word| *word == found[0]),
            "{found:?}: {key} | {from}"
        );
        found[0]
    };
    let block = |h: &str| format!("(SELECT id, a_key AS a, {h} AS h FROM @t) x");
    for (key, h) in [
        ("a + 1", "a + 1"),
        ("a + 1", "t.a + 1"),
        ("(A + 1)", "(a) + 1"),
        ("a * 1.50", "a * 1.5"),
        ("coalesce(a, 0)", "coalesce(a, 0)"),
        ("CAST(a AS BIGINT)", "CAST(a AS BIGINT)"),
        (
            "CASE WHEN a > 1 THEN a ELSE 0 END",
            "CASE WHEN a > 1 THEN a ELSE 0 END",
        ),
        ("abs(a - 2) * 3", "abs(a - 2) * 3"),
    ] {
        let from = block(h);
        // `CAST(x AS SIGNED)` is MySQL's word.
        let (key, from) = (key.to_owned(), from);
        let found = clauses(&key, "x.h AS o", &from).map(|sql| {
            let sql = sql.replace("BIGINT", "SIGNED");
            let refused = refusals("mysql", &sql);
            refused.iter().map(|(word, _)| *word).collect::<Vec<_>>()
        });
        assert!(
            found.iter().all(|words| words == &["sql_same_text"]),
            "{found:?}: {key} | {from}"
        );
        assert_eq!(
            refusals("postgres", &clauses(&key, "x.h AS o", &from)[0]),
            []
        );
    }
    for (key, h) in [
        ("x.a + 1", "a + 1"),
        ("a + 1", "1 + a"),
        ("a + 1", "a + 2"),
        ("a + 1", "a - 1"),
        ("a + 1", "id + 1"),
        ("coalesce(a, 0)", "coalesce(a, 1)"),
        ("a + 1", "a + 1 + 2"),
    ] {
        assert_eq!(words(key, "x.h AS o", &block(h)), "", "{key} | {h}");
    }
    let same = "sql_same_text";
    for (key, output, from, word) in [
        // The output shows the column in `()`, and computes with it.
        ("a + 1", "(x.h) AS o", block("a + 1"), same),
        ("a + 1", "x.h * 1 AS o", block("a + 1"), ""),
        ("a + 1", "x.a AS o", block("a + 1"), ""),
        // The key has the column that the query computes with.
        (
            "a + 1",
            "x.h AS o",
            "(SELECT id, a, a + 1 AS h FROM @t) x".into(),
            "",
        ),
        (
            "a + 1",
            "x.h AS o",
            "(SELECT t.id, t.a, u.a + 1 AS h FROM @t t JOIN @u u ON u.id = t.id) x".into(),
            same,
        ),
        // A function over its own result, and an operator.
        (
            "coalesce(a, 0)",
            "x.a AS o",
            "(SELECT id, coalesce(a, 0) AS a, id AS h FROM @t) x".into(),
            "",
        ),
        (
            "a + 1",
            "x.a AS o",
            "(SELECT id, a + 1 AS a, id AS h FROM @t) x".into(),
            same,
        ),
        // Stored rows, and a column that a further query shows or computes.
        (
            "a + 1",
            "x.h AS o",
            "(SELECT DISTINCT id, a_key AS a, a + 1 AS h FROM @t) x".into(),
            "",
        ),
        (
            "a + 1",
            "x.h AS o",
            "(SELECT id, a, h FROM (SELECT id, a_key AS a, a + 1 AS h FROM @t) i) x".into(),
            "",
        ),
        (
            "a + 1",
            "x.h AS o",
            "(SELECT id, a_key AS a, a + 1 AS h FROM (SELECT id, a_key, id + 2 AS a FROM @t) i) x"
                .into(),
            "",
        ),
        (
            "a + 1",
            "x.h AS o",
            "(SELECT id, a_key AS a, a + 1 AS h FROM (SELECT id, a_key, id AS a FROM @t) i) x"
                .into(),
            same,
        ),
        // A table before the name: the alias of a table with rows of its own within the query.
        (
            "x.a + 1",
            "x.h AS o",
            "(SELECT x.id, x.a_key AS a, x.a + 1 AS h FROM @t x) x".into(),
            same,
        ),
        (
            "x.a + 1",
            "x.h AS o",
            "(SELECT id, a_key AS a, a + 1 AS h FROM (SELECT DISTINCT id, a, a_key FROM @t) x) x"
                .into(),
            same,
        ),
        (
            "x.a + 1",
            "x.h AS o",
            "(SELECT x.id, x.a_key AS a, x.a + 1 AS h FROM (SELECT id, a, a_key FROM @t) x) x"
                .into(),
            "",
        ),
        (
            "x.a",
            "x.h AS a",
            "(SELECT x.id, x.a_key AS a, x.id AS h FROM @t x) x".into(),
            "sql_hidden",
        ),
        (
            "x.a",
            "x.h AS a",
            "(SELECT i.id, i.a_key AS a, i.id AS h FROM @t i) x".into(),
            "",
        ),
        (
            "x.a",
            "x.h AS a",
            "(SELECT x.id, x.a_key AS a, x.id AS h FROM (SELECT id, a_key FROM @t) x) x".into(),
            "",
        ),
    ] {
        assert_eq!(words(key, output, &from), word, "{key} | {output} | {from}");
    }
    // The parts of a text that are no columns, where a column has their name.
    for (key, output) in [
        ("EXTRACT(DAY FROM d)", "x.day AS o"),
        ("d < DATE '2021-01-01'", "x.h AS o"),
    ] {
        for (stored, other) in [("d AS f", ""), ("d AS e", "sql_same_text")] {
            let from = format!(
                "(SELECT id, id AS date, EXTRACT(DAY FROM d) AS day, d < DATE '2021-01-01' AS h, {} AS d FROM (SELECT DISTINCT id, d, {stored} FROM @t) i) x",
                if other.is_empty() { "d" } else { "e" }
            );
            let sql =
                format!("SELECT x.id, rank() OVER (ORDER BY {key}) AS r, {output} FROM {from}");
            let found = refusals("mysql", &sql).first().map_or("", |r| r.0);
            assert_eq!(found, other, "{sql}");
        }
    }
    // A label renames the one item that MySQL has for a merged column, wherever it stands.
    let rows = "(SELECT id, a_key AS a, a AS k, c FROM @t) x";
    for (key, outputs, from, refused) in [
        ("a + 1", "x.k AS a, x.k + 1 AS o", rows, true),
        ("a + 1", "x.k + 1 AS o, (x.k) AS a", rows, true),
        ("a + 1", "x.k AS p, x.k AS a, x.k + 1 AS o", rows, true),
        ("a + 1", "x.k AS a, x.k AS p, x.k + 1 AS o", rows, false),
        ("a + 1", "x.k * 1 AS a, x.k + 1 AS o", rows, false),
        // The first output of the text is the key, wherever the label stands.
        ("a + 1", "x.k AS a, x.k + 1 AS o, x.a + 1 AS q", rows, true),
        ("a + 1", "x.a + 1 AS q, x.k AS a, x.k + 1 AS o", rows, false),
        ("a + 1", "x.a + 1 AS q, x.k + 1 AS o, x.k AS a", rows, false),
        ("k + 1", "x.k AS a, x.k + 1 AS o", rows, false),
        (
            "a + 1",
            "x.k AS a, x.k + 1 AS o",
            "(SELECT DISTINCT id, a_key AS a, a AS k FROM @t) x",
            false,
        ),
        // Through a query, whose own label counts as well, and by the alias of the table behind it.
        (
            "q + 1",
            "x.p AS q, x.h AS o",
            "(SELECT i.id, i.c AS q, i.a AS p, i.a + 1 AS h FROM (SELECT id, a, c FROM @t) i) x",
            true,
        ),
        (
            "a + 1",
            "x.h AS o",
            "(SELECT i.id, i.a_key AS a, i.a AS p, i.a + 1 AS h FROM (SELECT id, a, a_key FROM @t) i) x",
            false,
        ),
        (
            "x.a + 1",
            "x.h AS o",
            "(SELECT i.id, i.a_key AS a, i.a + 1 AS h FROM (SELECT x.id, x.a, x.a_key FROM @t x) i) x",
            true,
        ),
        (
            "x.a",
            "x.p AS a",
            "(SELECT i.id, i.a_key AS a, i.a AS p FROM (SELECT x.id, x.a, x.a_key FROM @t x) i) x",
            true,
        ),
        (
            "x.a",
            "x.p AS a",
            "(SELECT x.id, x.a_key AS a, x.a AS p FROM (SELECT t.id, t.a, t.a_key FROM @t t) x) x",
            false,
        ),
    ] {
        let sql = format!("SELECT x.id, rank() OVER (ORDER BY {key}) AS r, {outputs} FROM {from}");
        assert_eq!(!refusals("mysql", &sql).is_empty(), refused, "{sql}");
        assert_eq!(refusals("postgres", &sql), [], "{sql}");
    }
    for (outputs, refused) in [
        ("x.k AS a, x.k AS p", false),
        ("x.k AS p, x.k AS a", true),
        ("x.k AS a, x.k", true),
        ("x.k AS a, x.k + 1 AS p", true),
    ] {
        for sql in [
            format!("SELECT x.id, rank() OVER (ORDER BY a) AS r, {outputs} FROM {rows}"),
            format!("SELECT count(*) AS n, {outputs} FROM {rows} GROUP BY a, x.k"),
        ] {
            let hidden = refusals("mysql", &sql).iter().any(|r| r.0 == "sql_hidden");
            assert_eq!(hidden, refused, "{sql}");
        }
    }
    // A column list gives the item no name.
    let listed =
        "(SELECT i.id, i.c AS v, i.v + 1 AS h FROM (SELECT id, a, c FROM @t) i (id, v, c)) x";
    for (from, refused) in [
        (listed.to_owned(), false),
        (listed.replace("c AS v", "c AS a"), true),
    ] {
        let key = if refused { "a" } else { "v" };
        let sql =
            format!("SELECT x.id, rank() OVER (ORDER BY {key} + 1) AS r, x.h AS o FROM {from}");
        assert_eq!(!refusals("mysql", &sql).is_empty(), refused, "{sql}");
    }
    let totals = "SELECT count(*) OVER (PARTITION BY max(a)) AS r, k AS a, max(k) AS m FROM (SELECT a AS k, a_key AS a FROM @t) x GROUP BY k";
    assert_eq!(refusals("mysql", totals)[0].0, "sql_same_text");
}

/// Which texts MySQL takes for one (measured on 8.4.13 over 335 spellings, each against each): the
/// key is `left` over another column of a merged query than the output, which is `right` there.
#[test]
fn the_texts_that_mysql_takes_for_one_are_those_of_its_parser() {
    let word = |left: &str, right: &str, beside: &str| {
        let rows = "SELECT DISTINCT id, a, c, s, d, a AS a2, c AS c2, s AS s2, d AS d2 FROM @t";
        let block = format!(
            "(SELECT id, a2 AS a, c2 AS c, s2 AS s, d2 AS d, {right} AS h FROM ({rows}) i) x"
        );
        let sql = format!(
            "SELECT x.id{beside}, x.h AS o, rank() OVER (ORDER BY {left}) AS r FROM {block}"
        );
        match over("mysql", &sql) {
            Err(refused) => refused.refusals[0].word,
            Ok(made) => {
                let mut premises = made.certificates.iter().flat_map(|c| &c.premises);
                let texts = premises.any(|p| p.key == "text_collation");
                if texts { "text_collation" } else { "" }
            }
        }
    };
    let flag = |test: &str| format!("CASE WHEN {test} THEN 1 ELSE 0 END");
    let tests = [
        vec![
            "a = 1",
            "a IN (1)",
            "NOT a <> 1",
            "NOT NOT a = 1",
            "(a) = 01",
            "NOT a NOT IN (1)",
        ],
        vec![
            "a <> 1",
            "a != 1",
            "NOT a = 1",
            "a NOT IN (1)",
            "NOT a IN (1)",
        ],
        vec!["a = 1.50", "a = 1.5"],
        vec!["1 = a"],
        vec!["a < 1", "NOT a >= 1"],
        vec!["a >= 1", "NOT (a < 1)"],
        vec!["a > 1", "NOT a <= 1"],
        vec!["a <= 1", "NOT a > 1"],
        vec!["a IS NULL", "NOT a IS NOT NULL", "(a) IS NULL"],
        vec!["a IS NOT NULL", "NOT a IS NULL"],
        vec!["a IN (1, 2)", "NOT a NOT IN (1, 2)"],
        vec!["a NOT IN (1, 2)", "NOT a IN (1, 2)"],
        vec!["a IN (2, 1)"],
        vec!["a BETWEEN 1 AND 2", "NOT a NOT BETWEEN 1 AND 2"],
        vec!["a NOT BETWEEN 1 AND 2", "NOT a BETWEEN 1 AND 2"],
        vec!["a >= 1 AND a <= 2"],
        vec!["a <> 1 AND a <> 2", "NOT (a = 1 OR a = 2)"],
        vec!["a <> 1 OR c <> 2", "NOT (a = 1 AND c = 2)"],
        vec!["a = 1 OR a = 2 OR c = 3", "a = 1 OR (a = 2 OR c = 3)"],
        vec![
            "(a = 1 OR a = 2) AND c = 3",
            "NOT (NOT (a = 1 OR a = 2) OR c <> 3)",
        ],
        vec!["a = 1 OR a = 2 AND c = 3", "a = 1 OR (a = 2 AND c = 3)"],
        // A single NOT ends the chain around it.
        vec![
            "a = 1 AND c = 2 AND a < 9",
            "a = 1 AND (c = 2 AND a < 9)",
            "NOT NOT (a = 1 AND c = 2) AND a < 9",
        ],
        vec!["NOT (a <> 1 OR c <> 2) AND a < 9"],
        vec!["(a = 1) <> (c = 2)", "NOT (a = 1) = (c = 2)"],
        vec!["s = 'a'", "s = \"a\"", "s IN ('a')"],
        vec!["s LIKE 'a|%' ESCAPE '|'"],
        vec!["s LIKE 'a|%'"],
        vec!["s NOT LIKE 'a|%'", "NOT s LIKE 'a|%'"],
        vec!["d > DATE '1996-01-31'", "d > date'1996-01-31'"],
        vec!["d > '1996-01-31'"],
        vec!["d >= DATE '1996-01-01' + INTERVAL 1 MONTH"],
        vec!["d >= DATE '1996-01-01' + INTERVAL 1 YEAR"],
    ];
    let mut classes: Vec<Vec<String>> = (tests.iter())
        .map(|class| class.iter().map(|test| flag(test)).collect())
        .collect();
    for class in [
        vec!["a + 1", "a + 01", "+(a + 1)", "(a) + 1"],
        vec!["a + 1.0", "a + 1.00"],
        vec!["1 + a"],
        vec!["a - c - 1", "(a - c) - 1"],
        vec!["a - (c - 1)"],
        vec!["a * c + 1", "(a * c) + 1"],
        vec!["a * (c + 1)"],
        vec!["-a + 1", "(- a) + 1"],
        vec!["-(a + 1)"],
        vec!["CAST(a AS SIGNED)", "CAST(a AS SIGNED INTEGER)"],
        vec!["round(c)", "round(c, 0)", "ROUND(c, 0)"],
        vec!["round(c, 1)"],
        vec!["coalesce(a, 0)", "COALESCE((a), 0)"],
        vec!["substr(s, 1, 2)", "SUBSTRING(s FROM 1 FOR 2)"],
        vec!["substr(s, 2, 1)"],
        vec!["year(d)"],
        vec!["EXTRACT(YEAR FROM d)", "extract(year FROM (d))"],
        vec!["EXTRACT(MONTH FROM d)"],
        vec![
            "CASE a WHEN 1 THEN 1 ELSE 0 END",
            "CASE (a) WHEN 01 THEN 1 ELSE 0 END",
        ],
        vec!["CASE WHEN a = 1 THEN 1 END"],
    ] {
        classes.push(class.into_iter().map(str::to_owned).collect());
    }
    let all: Vec<(usize, &String)> = (classes.iter().enumerate())
        .flat_map(|(n, class)| class.iter().map(move |text| (n, text)))
        .collect();
    for (n, left) in classes.iter().map(|class| &class[0]).enumerate() {
        for (m, right) in &all {
            let expected = if n == *m { "sql_same_text" } else { "" };
            assert_eq!(word(left, right, ""), expected, "{left} | {right}");
            // The key itself as an output of the query comes first.
            if n == *m {
                assert_eq!(word(left, right, &format!(", {left} AS p")), "", "{left}");
            }
        }
    }
    // The spelling of a text is none of it.
    for (right, expected) in [
        ("s = \"it's\"", "sql_same_text"),
        ("s = 'it\\'s'", "sql_same_text"),
        ("s = 'IT''S'", "text_collation"),
        ("s <> 'it''s'", ""),
    ] {
        assert_eq!(
            word(&flag("s = 'it''s'"), &flag(right), ""),
            expected,
            "{right}"
        );
    }
}

/// An output is the key itself where its tree is: parentheses and signs count, and the first output
/// that has the text decides.
#[test]
fn an_output_is_a_key_by_its_tree() {
    let block = |h: &str| format!("(SELECT id, a_key AS a, {h} AS h FROM @t) x");
    let rank = |beside: &str, key: &str, from: &str| {
        format!("SELECT x.id{beside}, rank() OVER (ORDER BY {key}) AS r FROM {from}")
    };
    for (key, beside) in [
        ("a * (a + 1)", "x.a * x.a + 1 AS p"),
        ("a - (id - 1)", "a - id - 1 AS p"),
        ("a * (2 + 1)", "a * 2 + 1 AS p"),
        (
            "CASE WHEN a = 1 THEN 1 ELSE 0 END",
            "CASE WHEN a <> 1 THEN 1 ELSE 0 END AS p",
        ),
        (
            "CASE WHEN a > 1 THEN 1 ELSE 0 END",
            "CASE WHEN a <= 1 THEN 1 ELSE 0 END AS p",
        ),
        (
            "CASE WHEN a IS NULL THEN 1 ELSE 0 END",
            "CASE WHEN a IS NOT NULL THEN 1 ELSE 0 END AS p",
        ),
    ] {
        let from = block(key);
        for outputs in [
            format!(", {beside}, x.h AS o"),
            format!(", x.h AS o, {beside}"),
        ] {
            let sql = rank(&outputs, key, &from);
            let words: Vec<_> = refusals("mysql", &sql).iter().map(|r| r.0).collect();
            assert_eq!(words, ["sql_same_text"], "{sql}");
            assert_eq!(refusals("postgres", &sql), [], "{sql}");
        }
        let own = rank(&format!(", {beside}, x.h AS o, {key} AS q"), key, &from);
        assert_eq!(premises("mysql", &own), BTreeSet::new(), "{own}");
        // Alone it is another value, which takes nothing away.
        let sql = rank(&format!(", {beside}"), key, "@t x");
        assert_eq!(premises("mysql", &sql), BTreeSet::new(), "{sql}");
    }
    // In ORDER BY too, where the text of the key repeats an output behind the other one.
    let rows = "(SELECT id, a_key AS a, a AS k FROM @t) x";
    for (outputs, refused) in [
        ("x.k AS b, x.k + 1 AS o, a + 1 AS q", false),
        ("x.k + 1 AS o, a + 1 AS q, k AS a", true),
        ("a + 1 AS q, x.k + 1 AS o, k AS a", false),
    ] {
        let sql = format!("SELECT id, {outputs} FROM {rows} ORDER BY a + 1, id");
        let found = refusals("mysql", &sql);
        assert_eq!(
            found.iter().any(|r| r.0 == "sql_same_text"),
            refused,
            "{found:?} {sql}"
        );
    }
}

/// A key that stands twice has two names in the module, where it is computed or rounded.
#[test]
fn a_key_that_stands_twice_is_read_by_either_name() {
    let block = "(SELECT id, c / 2.5 AS q FROM @t) x";
    for key in ["q", "x.q"] {
        let sql = format!(
            "SELECT count(*) AS n, {key} AS v, rank() OVER (ORDER BY {key}) AS r FROM {block} GROUP BY q, x.q"
        );
        assert_eq!(refusals("mysql", &sql), [], "{sql}");
    }
}

/// The words of a CASE and a LIKE are names of columns too.
#[test]
fn a_column_named_end_is_a_key() {
    let fields = [
        ("id", "id", "my_bigint", false),
        ("start", "start", "my_bigint", true),
        ("end_", "end", "my_bigint", true),
        ("escape", "escape", "my_bigint", true),
    ];
    let spans = source("app", "spans", "spans", &fields);
    for (sql, expected) in [
        (
            "SELECT id, start AS end, rank() OVER (ORDER BY end) AS r FROM app.spans",
            "base_table",
        ),
        (
            "SELECT id, end + 1 AS k, start AS `end`, rank() OVER (ORDER BY `end` + 1) AS r FROM app.spans",
            "base_table",
        ),
        (
            "SELECT start AS end, count(*) AS n FROM app.spans GROUP BY end, start",
            "base_table",
        ),
        (
            "SELECT id, end - start AS k, rank() OVER (ORDER BY end - start) AS r FROM app.spans",
            "",
        ),
        (
            "SELECT id, start AS escape, rank() OVER (ORDER BY escape) AS r FROM (SELECT id, start, escape FROM app.spans) x",
            "sql_hidden",
        ),
        (
            "SELECT id, n, rank() OVER (ORDER BY CASE WHEN end > 1 THEN end ELSE escape END) AS r FROM (SELECT id, start AS end, escape, CASE WHEN end > 1 THEN end ELSE escape END AS n FROM app.spans) x",
            "sql_same_text",
        ),
    ] {
        let sources = std::slice::from_ref(&spans);
        let found = match convert(sql, sources, "report", "mysql", "app", &[], &[]) {
            Ok(made) => {
                let mut premises = made.certificates.iter().flat_map(|c| &c.premises);
                premises.next().map_or("", |p| p.key)
            }
            Err(refused) => refused.refusals[0].word,
        };
        assert_eq!(found, expected, "{sql}");
    }
}

/// MySQL compares the constant texts of two values by the collation of the connection when it asks
/// whether they are one (measured on 8.4.13): a key and an output, two keys, the outputs of a
/// DISTINCT, and the operands of tests of which one is an equality.
#[test]
fn values_that_a_constant_text_tells_apart_rest_on_the_collation() {
    let upper = "CASE WHEN s LIKE 'A%' THEN 1 ELSE 0 END";
    let lower = "CASE WHEN s LIKE 'a%' THEN 1 ELSE 0 END";
    let connection = BTreeSet::from([("text_collation", "the connection's collation".to_owned())]);
    let cases = [
        (
            "SELECT id, $ AS u, rank() OVER (ORDER BY #) AS r FROM @t",
            true,
        ),
        (
            "SELECT id, $ AS u, count(*) OVER (PARTITION BY #) AS r FROM @t",
            true,
        ),
        ("SELECT id, $ AS u FROM @t ORDER BY #, id", true),
        ("SELECT id, $ AS u, # AS l FROM @t ORDER BY #, id", true),
        ("SELECT id, $ AS u, # AS l FROM @t ORDER BY u, l, id", true),
        // The first output is the key.
        ("SELECT id, # AS l, $ AS u FROM @t ORDER BY #, id", false),
        ("SELECT id FROM @t ORDER BY $, #, id", true),
        (
            "SELECT id, rank() OVER (ORDER BY $) AS u, rank() OVER (ORDER BY #) AS l FROM @t",
            true,
        ),
        (
            "SELECT $ AS u, # AS l, count(*) AS n FROM @t GROUP BY 1, 2",
            true,
        ),
        (
            "SELECT $ AS u, # AS l, count(*) AS n FROM @t GROUP BY u, l",
            true,
        ),
        (
            "SELECT $ AS u, # AS l, count(*) AS n FROM @t GROUP BY $, #",
            true,
        ),
        ("SELECT $ AS u, count(*) AS n FROM @t GROUP BY $, #", true),
        ("SELECT DISTINCT $ AS u, # AS l FROM @t", true),
        (
            "SELECT u, l, count(*) AS n FROM (SELECT $ AS u, # AS l FROM @t) x GROUP BY u, l",
            true,
        ),
        (
            "SELECT DISTINCT u, l FROM (SELECT u, l FROM (SELECT $ AS u, # AS l FROM @t) x) y",
            true,
        ),
        (
            "SELECT u, count(*) AS n FROM (SELECT s, $ AS u FROM @t) x GROUP BY u, #",
            true,
        ),
        ("SELECT id FROM @t WHERE $ = 1 AND # = 0", true),
        ("SELECT id FROM @t WHERE $ > 0 AND NOT # <> 1", true),
        (
            "SELECT id FROM @t WHERE $ IN (1) AND # BETWEEN 0 AND 0",
            true,
        ),
        (
            "SELECT a, count(*) AS n FROM @t GROUP BY a HAVING max($) = 1 AND max(#) = 0",
            true,
        ),
        ("SELECT id, $ AS u, # AS l FROM @t", false),
        ("SELECT id, $ AS u, # AS l FROM @t ORDER BY l, id", false),
        (
            "SELECT id, $ AS u, rank() OVER (ORDER BY $) AS r FROM @t",
            false,
        ),
        (
            "SELECT a, max($) AS u, max(#) AS l FROM @t GROUP BY a ORDER BY a",
            false,
        ),
        ("SELECT # AS l, max($) AS u FROM @t GROUP BY #", false),
        ("SELECT id FROM @t WHERE $ > 0 AND # < 1", false),
        ("SELECT id FROM @t WHERE s = 'A' AND s <> 'a'", false),
        (
            "SELECT u, l, count(*) AS n FROM (SELECT $ AS u, # AS l, rank() OVER (ORDER BY id) AS r FROM @t) x GROUP BY u, l",
            false,
        ),
        (
            "SELECT x.id, rank() OVER (ORDER BY CASE WHEN x.s LIKE 'a%' THEN 1 ELSE 0 END) AS r, CASE WHEN y.s LIKE 'A%' THEN 1 ELSE 0 END AS u FROM @t x JOIN @u y ON y.id = x.id",
            false,
        ),
    ];
    for (sql, rests) in cases {
        let text = |u: &str, l: &str| sql.replace('$', u).replace('#', l);
        let expected = if rests {
            connection.clone()
        } else {
            BTreeSet::new()
        };
        for (u, l) in [(upper, lower), (lower, upper)] {
            let sql = text(u, l);
            let mut found = premises("mysql", &sql);
            found.retain(|(key, _)| *key != "total_range");
            assert_eq!(found, expected, "{sql}");
            let on_postgres = premises("postgres", &sql);
            assert!(on_postgres.iter().all(|p| p.0 != "text_collation"), "{sql}");
        }
        // Of equal texts nothing is asked.
        let sql = text(upper, upper);
        assert!(
            premises("mysql", &sql)
                .iter()
                .all(|p| p.0 != "text_collation"),
            "{sql}"
        );
    }
    // A key beside another column of the name, whose text only the constant tells apart; and a value
    // over one that a merged query computes, beside the same written out.
    for sql in [
        "SELECT id, h, rank() OVER (ORDER BY coalesce(s, 'a')) AS r FROM (SELECT id, k AS s, coalesce(s, 'A') AS h FROM (SELECT DISTINCT id, s, s AS k FROM @t) i) x",
        "SELECT DISTINCT p, coalesce(l, 'a') AS q FROM (SELECT lower(s) AS l, coalesce(lower(s), 'A') AS p FROM @t) x",
    ] {
        assert_eq!(premises("mysql", sql), connection, "{sql}");
    }
    // A value of many parts is written out in no other, and is one of its own.
    let many = |text: &str| {
        let whens = (0..40).map(|n| format!(" WHEN s = '{text}{n}' THEN {n}"));
        format!("CASE{} END", whens.collect::<String>())
    };
    let long = format!(
        "SELECT u, l, count(*) AS n FROM (SELECT {} AS u, {} AS l FROM @t) x GROUP BY u, l",
        many("A"),
        many("a")
    );
    assert_eq!(premises("mysql", &long), connection);
    // A chain of CTEs doubles a value without end.
    let doubled =
        (0..60).map(|n| format!(", w{} AS (SELECT coalesce(v, v) AS v FROM w{n})", n + 1));
    let doubled = format!(
        "WITH w0 AS (SELECT s AS v FROM @t){} SELECT DISTINCT coalesce(v, 'a') AS u, coalesce(v, 'A') AS l FROM w60",
        doubled.collect::<String>()
    );
    assert_eq!(premises("mysql", &doubled), connection);
}

/// MySQL compares the parts of a CASE and not whether the first of them is a test or a value.
#[test]
fn a_case_that_mysql_takes_for_another_is_refused() {
    let tested = "CASE WHEN a = 1 THEN c > 1 ELSE a > 2 END";
    let valued = "CASE a > 2 WHEN a = 1 THEN c > 1 END";
    for sql in [
        format!("SELECT {tested} AS x, {valued} AS y, count(*) AS n FROM @t GROUP BY 1, 2"),
        format!("SELECT DISTINCT {tested} AS x, {valued} AS y FROM @t"),
        format!("SELECT id, {valued} AS y FROM @t ORDER BY {tested}, id"),
        format!("SELECT id, {tested} AS x FROM @t WHERE ({valued}) = TRUE AND ({tested}) = TRUE"),
    ] {
        let words: BTreeSet<_> = refusals("mysql", &sql).iter().map(|r| r.0).collect();
        assert_eq!(words, BTreeSet::from(["sql_same_case"]), "{sql}");
        assert_eq!(refusals("postgres", &sql), [], "{sql}");
    }
    let sql = format!("SELECT id, {tested} AS x, {valued} AS y FROM @t ORDER BY id");
    assert_eq!(premises("mysql", &sql), BTreeSet::new());
}

/// A label in an EXISTS renames the one item that MySQL has for a merged column, and the keys of
/// every query around it read the new name (measured on 8.4.13).
#[test]
fn an_exists_that_labels_an_outer_column_is_refused() {
    let from = "(SELECT id, a_key AS a, c AS k, a AS b FROM @t) x";
    let exists = |item: &str| format!("EXISTS (SELECT {item} FROM @u u WHERE u.id < x.id)");
    for item in ["x.b AS a", "(x.b) AS a", "b AS z", "1 AS n, x.b AS a"] {
        // `b` is no column of `@u`.
        for sql in [
            format!(
                "SELECT x.id, rank() OVER (ORDER BY a) AS r FROM {from} WHERE {}",
                exists(item)
            ),
            format!("SELECT x.id FROM {from} WHERE NOT {}", exists(item)),
            format!(
                "SELECT x.id FROM {from} JOIN @u w ON w.id = x.id AND {}",
                exists(item)
            ),
            format!("SELECT x.id, {} AS e FROM {from}", exists(item)),
            format!(
                "SELECT x.id FROM {from} WHERE EXISTS (SELECT 1 FROM @t v WHERE v.id = x.id AND {})",
                exists(item)
            ),
        ] {
            let label = item.rsplit(", ").next().unwrap();
            let label = label.trim_start_matches('(').to_owned();
            assert_eq!(
                refusals("mysql", &sql),
                [("sql_unsupported", label)],
                "{sql}"
            );
            assert_eq!(refusals("postgres", &sql), [], "{sql}");
        }
    }
    let rank = |item: &str, from: &str| {
        format!(
            "SELECT x.id, rank() OVER (ORDER BY a) AS r FROM {from} WHERE {}",
            exists(item)
        )
    };
    // No label, no column of the query around it, what a merged query computes, or stored rows.
    let stored = from.replace("SELECT id", "SELECT DISTINCT id");
    let computed = from.replace("a AS b", "a + 1 AS b");
    for (item, from) in [
        ("x.b", from),
        ("u.a AS a", from),
        ("x.b + 0 AS a", from),
        ("1 AS a", from),
        ("x.b AS a", stored.as_str()),
        ("x.b AS a", computed.as_str()),
    ] {
        assert_eq!(
            premises("mysql", &rank(item, from)),
            BTreeSet::new(),
            "{item} {from}"
        );
    }
    // The relation can be a view, whose columns are such items.
    let table = BTreeSet::from([("base_table", "app.t".to_owned())]);
    assert_eq!(premises("mysql", &rank("x.c AS a", "@t x")), table);
    assert_eq!(premises("mysql", &rank("x.c", "@t x")), BTreeSet::new());
    assert_eq!(
        premises("postgres", &rank("x.c AS a", "@t x")),
        BTreeSet::new()
    );
}

/// The compiler has no rule for a scalar in the test of an `any`.
#[test]
fn a_scalar_subquery_in_an_exists_is_refused() {
    let scalar = "SELECT min(a) AS m FROM @t";
    for dialect in ["postgres", "mysql", "duckdb", "sqlite"] {
        let exists = |from: &str, test: &str| {
            format!(
                "SELECT t.id FROM @t t WHERE EXISTS (SELECT 1 FROM {from} WHERE w.a = t.a AND {test})"
            )
        };
        let sql = exists("@u w", &format!("w.a_key > ({scalar})"));
        let text = scalar.replace(
            '@',
            match dialect {
                "duckdb" => "",
                "sqlite" => "main.",
                _ => "app.",
            },
        );
        assert_eq!(
            refusals(dialect, &sql),
            [("sql_unsupported", text)],
            "{dialect}"
        );
        let below = exists(
            &format!("(SELECT a FROM @u WHERE a_key > ({scalar})) w"),
            "w.a > 0",
        );
        assert_eq!(refusals(dialect, &below), [], "{dialect}");
        let listed = exists("@u w", "w.a_key IN (SELECT a FROM @t)");
        assert_eq!(refusals(dialect, &listed), [], "{dialect}");
    }
}

/// MySQL shows, sorts and groups a TIMESTAMP in the time zone of the session.
#[test]
fn a_timestamp_of_mysql_rests_on_the_time_zone_of_the_session() {
    let fields = [
        ("id", "id", "my_bigint", false),
        ("at", "at", "my_timestamp", true),
        ("seen", "seen", "my_datetime", true),
    ];
    let visits = source("app", "visits", "visits", &fields);
    let zone = ("session_time_zone", "time_zone is +00:00");
    for (sql, reads) in [
        ("SELECT id, seen FROM app.visits", 0),
        ("SELECT id, at FROM app.visits", 1),
        ("SELECT id FROM app.visits ORDER BY at, id", 1),
        ("SELECT at, count(*) AS n FROM app.visits GROUP BY at", 1),
        ("SELECT max(at) AS last FROM app.visits", 1),
        ("SELECT DISTINCT v.at FROM app.visits v", 1),
        (
            "WITH v AS (SELECT id, at AS t FROM app.visits) SELECT t FROM v",
            1,
        ),
        (
            "SELECT id FROM app.visits v WHERE EXISTS (SELECT 1 FROM app.visits w WHERE w.at IS NULL)",
            1,
        ),
    ] {
        let sources = std::slice::from_ref(&visits);
        let made = convert(sql, sources, "report", "mysql", "app", &[], &[]);
        let made = made.unwrap_or_else(|r| panic!("{:?}: {sql}", r.refusals));
        let all = made.certificates.iter().flat_map(|c| &c.premises);
        let found: Vec<_> = all.map(|p| (p.key, p.about.as_str())).collect();
        assert_eq!(found, vec![zone; reads], "{sql}");
    }
}

/// A view that the server merges reads as such a query, and no contract tells it from a table.
#[test]
fn a_key_that_a_view_would_hide_rests_on_a_table() {
    let table = |name: &str| BTreeSet::from([("base_table", format!("app.{name}"))]);
    let ranks = "SELECT x.id, rank() OVER (ORDER BY a) AS r, a_key AS a FROM @t x";
    let groups = "SELECT a_key AS a, count(*) AS n FROM @t GROUP BY a, a_key";
    for sql in [
        ranks,
        &ranks.replace("ORDER BY a)", "PARTITION BY +a ORDER BY x.id)"),
        // Beside `x.a_key + 1` as well, whose column a view has under the label `a`.
        &ranks.replace("ORDER BY a)", "ORDER BY a + 1)"),
        groups,
        &groups.replace("BY a,", "BY +a,"),
    ] {
        assert_eq!(premises("mysql", sql), table("t"), "{sql}");
    }
    let join = "SELECT x.id, rank() OVER (ORDER BY a) AS r, h AS a FROM (SELECT id, a FROM @t) x, (SELECT id AS k, a_key AS h FROM @u) y WHERE x.id = y.k";
    assert_eq!(refusals("mysql", join)[0].0, "sql_hidden");
    for sql in [
        &ranks.replace("a_key AS a", "a_key AS b"),
        &ranks.replace("a_key AS a", "a_key + 1 AS a"),
        &ranks.replace("ORDER BY a)", "ORDER BY x.a)"),
        &ranks.replace("a_key AS a", "a"),
    ] {
        assert_eq!(premises("mysql", sql), BTreeSet::new(), "{sql}");
    }
    assert_eq!(premises("postgres", ranks), BTreeSet::new());
}

/// A query of its own that an EXISTS reads, and one beside an EXISTS, is a table of the module: the
/// compiler has no `any` in a query with a `let` block.
#[test]
fn an_exists_reads_a_query_as_a_table() {
    let text = |dialect: &str, sql: &str| {
        let made = over(dialect, sql).unwrap_or_else(|r| panic!("{dialect} {:?}", r.refusals));
        let from = made.query_line() - 1;
        let lines: Vec<&str> = made.text.lines().skip(from).collect();
        lines.join("\n")
    };
    let derived =
        "SELECT a FROM @t t WHERE EXISTS (SELECT 1 FROM (SELECT a AS x FROM @u) y WHERE y.x = t.a)";
    let expected = "table y:
    from u
    select:
        x = a

query report:
    from t
    where any(y_row.x == t.a for y_row in y)
    select:
        a";
    let cte = "WITH y AS (SELECT a AS x FROM @u) SELECT a FROM @t t WHERE EXISTS (SELECT 1 FROM y WHERE y.x = t.a)";
    for dialect in ["postgres", "mysql", "duckdb", "sqlite"] {
        assert_eq!(text(dialect, derived), expected, "{dialect}");
        assert_eq!(text(dialect, cte), expected, "{dialect}");
        let not = text(dialect, &derived.replace("EXISTS", "NOT EXISTS"));
        assert_eq!(not, expected.replace("any(", "not any("), "{dialect}");
    }
    // Without a block the text is as before, and so are the blocks without an EXISTS.
    let one = "SELECT a FROM @t t WHERE EXISTS (SELECT 1 FROM @u y WHERE y.a = t.a)";
    assert!(text("postgres", one).starts_with("query report:\n    from t\n"));
    let list = "SELECT a FROM @t WHERE a IN (SELECT a FROM @u)";
    assert!(text("postgres", list).starts_with("query report:\n    let listed:\n        from u\n"));
    for (sql, lines) in [
        (
            // A query within the query, groups, a set operation.
            "SELECT a FROM @t t WHERE EXISTS (SELECT 1 FROM (SELECT x FROM (SELECT a AS x, max(id) AS m FROM @u GROUP BY a) i WHERE m > 1) y WHERE y.x = t.a)",
            [
                "table i:\n",
                "table y:\n    from i\n    where m > 1\n",
                "in y)",
            ],
        ),
        (
            "SELECT a FROM @t t WHERE EXISTS (SELECT 1 FROM (SELECT a FROM @u UNION ALL SELECT id FROM @t) y WHERE y.a = t.a)",
            [
                "table operand:\n",
                "table y:\n    union all operand, operand_2\n",
                "in y)",
            ],
        ),
        (
            // Two over one table, one in a query that another reads, and an `in` beside them.
            "WITH w AS (SELECT a, id FROM @t t WHERE EXISTS (SELECT 1 FROM @u k WHERE k.a = t.a)) SELECT w.a FROM w WHERE NOT EXISTS (SELECT 1 FROM @u k WHERE k.id = w.id) AND w.id IN (SELECT id FROM @u)",
            [
                "table w:\n    from t\n    where any(k.a == t.a for k in u)\n",
                "table listed:\n",
                "not any(",
            ],
        ),
    ] {
        let text = text("postgres", sql);
        assert!(
            lines.iter().all(|line| text.contains(line)) && !text.contains("let "),
            "{text}"
        );
    }
    // What has no rule stays refused by its name.
    let word = |body: &str| {
        let sql = format!("SELECT a FROM @t t WHERE EXISTS ({body})");
        let refused = over("mysql", &sql).unwrap_err().refusals;
        (refused[0].word, refused[0].construct.unwrap())
    };
    let inner = "SELECT 1 FROM (SELECT a AS x FROM @u) y WHERE y.x = t.a";
    for (body, construct) in [
        (format!("{inner} LIMIT 1"), "EXISTS with WITH or LIMIT"),
        (
            inner.replace("SELECT 1", "SELECT DISTINCT 1"),
            "EXISTS with DISTINCT or ORDER BY",
        ),
        (
            format!("{inner} UNION ALL {inner}"),
            "EXISTS over a set operation",
        ),
        (
            inner.replace(" WHERE y.x = t.a", ""),
            "EXISTS without a WHERE",
        ),
        (
            inner.replace("1 FROM", "max(x) FROM"),
            "EXISTS over a JOIN or groups",
        ),
    ] {
        assert_eq!(word(&body), (NO_RULE, construct), "{body}");
    }
    let inside = "SELECT 1 FROM (SELECT u.a FROM @u u WHERE u.a = t.a) y WHERE y.a = 1";
    assert_eq!(word(inside), ("sql_column", "column"));
}

/// A table of a module reads no parameter of the query.
#[test]
fn an_exists_beside_a_block_with_a_parameter_is_refused() {
    let made = |sql: &str| {
        let parameters = ["arg1".to_owned()];
        let made = convert(
            sql,
            &tables(),
            "review",
            "postgres",
            "warehouse",
            &[],
            &parameters,
        );
        made.map(|made| made.text).map_err(|refused| {
            let refusal = refused.refusals.into_iter().next().unwrap();
            (refusal.word, refusal.construct.unwrap())
        })
    };
    let exists = "EXISTS (SELECT 1 FROM app.lines l WHERE l.order_id = o.id)";
    let block = "WITH o AS (SELECT id FROM app.orders WHERE qty > $1) SELECT o.id FROM o";
    assert!(made(block).unwrap().contains("    let o:\n"));
    assert_eq!(
        made(&format!("{block} WHERE {exists}")),
        Err((
            NO_RULE,
            "EXISTS beside a CTE or subquery that reads a parameter"
        ))
    );
    let after = block.replace("WHERE qty > $1", "") + " WHERE o.id > $1 AND " + exists;
    let text = made(&after).unwrap();
    let query =
        "table o:\n    from orders\n    select:\n        id\n\nquery review(arg1: Int | None):\n";
    assert!(text.contains(query), "{text}");
}

#[test]
fn the_order_of_added_floats_and_of_null_are_premises() {
    let sql = "SELECT a, sum(f) AS s, avg(f) AS m FROM @t GROUP BY a ORDER BY a";
    let keys = |dialect: &str, sql: &str| -> Vec<_> {
        premises(dialect, sql).into_iter().map(|p| p.0).collect()
    };
    assert_eq!(
        keys("duckdb", sql),
        ["float_order", "null_order", "total_range"]
    );
    assert_eq!(keys("postgres", sql), ["float_order"]);
    let sql = "SELECT id, a FROM @t ORDER BY a NULLS FIRST, id";
    assert_eq!(keys("duckdb", sql), [""; 0]);
}

#[test]
fn a_comma_list_counts_as_joins() {
    let list = |tables: usize| {
        let tables: Vec<_> = (0..tables).map(|i| format!("@t a{i}")).collect();
        format!("SELECT a0.id FROM {}", tables.join(", "))
    };
    assert_eq!(refusals("postgres", &list(33)), []);
    assert_eq!(
        refusals("postgres", &list(34)),
        [("sql_limit", "app.t a33".to_owned())]
    );
    // Those of every block count, with the JOINs.
    let sql = format!("{} JOIN @u k ON k.id = a0.id", list(20));
    let both = format!("WITH q AS ({sql}) SELECT q.id FROM q, ({sql}) p");
    assert_eq!(refusals("postgres", &both)[0].0, "sql_limit");
}

#[test]
fn an_output_that_is_always_null_has_no_type() {
    for value in ["NULL", "CASE WHEN a > 1 THEN NULL END"] {
        let sql = format!("SELECT id, {value} AS x FROM @t");
        assert_eq!(
            refusals("postgres", &sql)[0].0,
            "sql_unsupported",
            "{value}"
        );
    }
}

const LATE: &str = "SELECT o.id FROM app.orders o WHERE EXISTS (SELECT 1 FROM app.lines l WHERE l.order_id = o.id AND qty = 1)";
const LABEL: &str =
    "SELECT l.id + 1 AS qty, count(*) AS n FROM app.lines l GROUP BY l.order_id, l.id, qty";

/// [`tables`], whose `lines` have these columns without a field.
fn lines_with(left_out: Option<(&str, WhyLeftOut)>) -> Vec<Source> {
    let mut all = tables();
    all[2].left_out = left_out.map(|(name, why)| vec![(name.to_owned(), why)]);
    all
}

#[test]
fn a_column_without_a_field_is_no_outer_column_and_no_label() {
    let word = |sql: &str, sources: &[Source]| {
        let made = convert(sql, sources, "review", "postgres", "warehouse", &[], &[]);
        made.map(|_| ())
            .map_err(|r| (r.refusals[0].word, r.refusals[0].part.clone()))
    };
    let not = LATE.replace("EXISTS", "NOT EXISTS");
    for sql in [LATE, &not, LABEL] {
        assert_eq!(word(sql, &tables()), Ok(()), "{sql}");
        for (left_out, refusal, part) in [
            (None, "sql_column_open", None),
            (
                Some(("qty", WhyLeftOut::Open)),
                "sql_column_left_out",
                Some("lines.qty"),
            ),
            (
                Some(("qty", WhyLeftOut::Type("numeric".into()))),
                "sql_column",
                Some("qty (numeric)"),
            ),
            (
                Some(("qty", WhyLeftOut::Name)),
                "sql_column_name",
                Some("qty"),
            ),
        ] {
            let refused = Err((refusal, part.map(str::to_owned)));
            assert_eq!(word(sql, &lines_with(left_out)), refused, "{sql}");
        }
        assert_eq!(
            word(sql, &lines_with(Some(("other", WhyLeftOut::Open)))),
            Ok(()),
            "{sql}"
        );
    }
    // The name of the outer table says which column it is; that of the inner one does as well.
    let outer = LATE.replace("AND qty", "AND o.qty");
    assert_eq!(word(&outer, &lines_with(None)), Ok(()));
    let inner =
        "SELECT id FROM app.orders o WHERE EXISTS (SELECT 1 FROM app.lines o WHERE o.qty = 1)";
    let left_out = lines_with(Some(("qty", WhyLeftOut::Open)));
    assert_eq!(word(inner, &left_out).unwrap_err().0, "sql_column_left_out");
    // Beside a table that has a field for it, the name has two columns: MySQL groups by the output.
    let both = "SELECT 2 AS qty, count(*) AS n FROM app.orders o JOIN app.lines l ON l.order_id = o.id GROUP BY qty";
    assert_eq!(
        word(both, &lines_with(Some(("other", WhyLeftOut::Open)))),
        Ok(())
    );
    for why in [WhyLeftOut::Open, WhyLeftOut::Name] {
        let two = word(both, &lines_with(Some(("qty", why))));
        assert_eq!(two, Err(("sql_ambiguous", None)));
    }
    // No list of a table's columns has PostgreSQL's own ones.
    let own = LABEL.replace("qty", "xmin");
    assert_eq!(word(&own, &tables()).unwrap_err().0, "sql_column_open");
    // The columns of a block are all known.
    let block = "WITH l AS (SELECT order_id FROM app.lines) SELECT o.id FROM app.orders o WHERE EXISTS (SELECT 1 FROM l WHERE order_id = o.id AND qty = 1)";
    assert_eq!(word(block, &lines_with(None)), Ok(()));
    // A `*` needs the order of the columns, which nobody states.
    assert_eq!(
        word("SELECT * FROM app.lines", &tables()).unwrap_err().0,
        "sql_star"
    );
}

#[test]
fn on_duckdb_a_name_before_a_column_can_be_a_column_with_parts() {
    let fields = [
        ("id", "id", "arrow_int64", false),
        ("x", "x", "arrow_int64", false),
    ];
    let with = |storage: &str, left_out: &[(&str, Option<&str>)]| {
        let lines = [
            ("id", "id", "arrow_int64", false),
            ("doc", "doc", storage, true),
        ];
        let mut lines = source("arrow", "lines", "lines", &lines);
        let why = |of: &str| WhyLeftOut::Type(of.to_owned());
        let owned = |(name, of): &(&str, Option<&str>)| {
            ((*name).to_owned(), of.map_or(WhyLeftOut::Open, why))
        };
        lines.left_out = Some(left_out.iter().map(owned).collect());
        vec![source("arrow", "orders", "orders", &fields), lines]
    };
    let word = |sql: &str, sources: &[Source]| {
        let made = convert(sql, sources, "review", "duckdb", "arrow", &[], &[]);
        made.map(|_| ())
            .map_err(|r| (r.refusals[0].word, r.refusals[0].part.clone()))
    };
    let parts = |column: &str| Err(("sql_column_part", Some(column.to_owned())));
    let value = |column: &str| Err(("sql_value_part", Some(column.to_owned())));
    let text = with("arrow_string", &[("o", Some("STRUCT(x BIGINT)"))]);
    let sql =
        "SELECT o.id FROM orders o WHERE EXISTS (SELECT 1 FROM lines l WHERE l.id = 1 AND o.x = 3)";
    assert_eq!(word(sql, &text), parts("o"));
    assert_eq!(word(&sql.replace("o.x", "\"O\".x"), &text), parts("o"));
    // Also behind a query between the two, and beside a table of the name without the column.
    let far = "SELECT o.id FROM orders o WHERE EXISTS (SELECT 1 FROM lines l WHERE EXISTS (SELECT 1 FROM orders b WHERE b.id = l.id AND o.x = 3))";
    assert_eq!(word(far, &text), parts("o"));
    let beside = "SELECT o.id FROM orders o WHERE o.id IN (SELECT l.id FROM (SELECT id FROM orders) o JOIN lines l ON l.id = o.id WHERE o.x = 3)";
    assert_eq!(word(beside, &text), parts("o"));
    // No table is meant where none has the column.
    for sql in [
        "SELECT o.x AS x FROM lines l",
        "SELECT l.id FROM lines l WHERE l.o.x = 3",
        "SELECT id FROM lines ORDER BY o.x",
        "SELECT r.id FROM orders r WHERE EXISTS (SELECT 1 FROM lines l WHERE o.x = r.id)",
    ] {
        assert_eq!(word(sql, &text), value("o"), "{sql}");
    }
    // The table is read first where it has the column, and another alias is no column.
    let same = "SELECT o.id FROM orders o, lines l WHERE o.id = l.id AND o.x = 3";
    assert_eq!(word(same, &text), Ok(()));
    let renamed = sql.replace("orders o", "orders r").replace("o.", "r.");
    assert_eq!(word(&renamed, &text), Ok(()));
    // JSON has parts, and it has a field; a text or a number has none.
    let doc = sql.replace("orders o", "orders doc").replace("o.", "doc.");
    assert_eq!(word(&doc, &with("arrow_json_utf8", &[])), parts("doc"));
    let block = doc.replace("FROM lines l", "FROM (SELECT id, doc FROM lines) l");
    assert_eq!(word(&block, &with("arrow_json_utf8", &[])), parts("doc"));
    assert_eq!(word(&doc, &with("arrow_string", &[])), Ok(()));
    // The same of a column without a field, unless its type is known to have none.
    for (why, read) in [
        (WhyLeftOut::Json, parts("o")),
        (WhyLeftOut::Name, parts("o")),
        (WhyLeftOut::Open, Ok(())),
    ] {
        let mut sources = with("arrow_string", &[]);
        sources[1].left_out = Some(vec![("o".to_owned(), why)]);
        assert_eq!(word(sql, &sources), read);
    }
    let mut sources = with("arrow_string", &[]);
    sources[1].left_out = Some(vec![("o".to_owned(), WhyLeftOut::Json)]);
    let whole = "SELECT id FROM lines WHERE o IS NULL";
    let column = Err(("sql_column_left_out", Some("lines.o".to_owned())));
    assert_eq!(word(whole, &sources), column);
}

/// DuckDB reads the name of a table as its row, and DuckDB and SQLite read a label of an EXISTS in
/// its WHERE. Both go before a column of the query around it, and the row before a label of the
/// SELECT that a GROUP BY names.
#[test]
fn a_name_with_a_nearer_meaning_is_no_column_further_out() {
    let exists = |item: &str, alias: &str, test: &str| {
        format!(
            "SELECT alias.id FROM @t AS alias WHERE EXISTS (SELECT {item} FROM (SELECT id AS k FROM @u) AS {alias} WHERE {test})"
        )
    };
    let far = "EXISTS (SELECT 1 FROM (SELECT id AS i FROM @u) AS v WHERE v.i = a)";
    for (sql, nearer) in [
        (exists("1", "a", "a IS NULL"), &["duckdb"][..]),
        (exists("1 AS a", "w", "a = 1"), &["duckdb", "sqlite"]),
        (exists("w.k AS A", "w", "a = 1"), &["duckdb", "sqlite"]),
        (exists("1 AS a", "w", far), &["duckdb", "sqlite"]),
        (exists("1 AS a", "w", "alias.a = 1"), &["duckdb"]),
        // The table's name or another label, and a column of the EXISTS goes first.
        (exists("1", "a", "alias.a IS NULL"), &[]),
        (exists("1 AS b", "w", "a = 1"), &[]),
        (exists("1 AS k", "w", "k = 1"), &[]),
        (exists("1 AS a", "w", "alias.id = 1"), &[]),
        (
            "SELECT 1 AS a, count(*) AS n FROM (SELECT id AS k FROM @u) AS a GROUP BY a".into(),
            &["duckdb"],
        ),
        (
            "SELECT 1 AS a, count(*) AS n FROM (SELECT id AS k FROM @u) AS w GROUP BY a".into(),
            &[],
        ),
    ] {
        for dialect in ["postgres", "mysql", "duckdb", "sqlite"] {
            let found = refusals(dialect, &sql);
            let words: Vec<_> = found.iter().map(|(word, _)| *word).collect();
            let wanted = nearer.contains(&dialect).then_some("sql_nearer");
            assert_eq!(words, Vec::from_iter(wanted), "{dialect}: {sql}");
            let place = found
                .first()
                .map(|(_, text)| text.trim_start_matches("alias."));
            assert_eq!(place, wanted.map(|_| "a"), "{dialect}: {sql}");
        }
    }
}

/// MySQL has no FULL JOIN. It takes the word for the alias of the table before it, so the JOIN is an
/// inner one, and it refuses the word behind another alias.
#[test]
fn a_full_join_is_none_on_mysql() {
    let short = "SELECT id, k FROM @t FULL JOIN (SELECT id AS k FROM @u) y ON id = k";
    let named = short.replace("FULL", "x full");
    for sql in [short, &named, &named.replace("full", "FULL OUTER")] {
        for dialect in ["postgres", "duckdb", "sqlite"] {
            let made = over(dialect, sql).unwrap_or_else(|r| panic!("{:?}: {sql}", r.refusals));
            assert!(made.text.contains("\n    full join y on "), "{}", made.text);
        }
        let refused = over("mysql", sql).unwrap_err().refusals;
        let found: Vec<_> = refused.iter().map(|r| (r.word, r.construct)).collect();
        assert_eq!(found, [(NO_RULE, Some("FULL JOIN"))], "{sql}");
    }
    // Behind AS the word is an alias like another one.
    let made = over("mysql", &named.replace("x full", "AS full")).unwrap();
    assert!(
        made.text.contains("\n    inner join y on "),
        "{}",
        made.text
    );
}

#[test]
fn a_column_that_a_dbt_table_leaves_out_is_no_label() {
    let whole = table("\"shop\".\"app\".\"lines\"", "source", None);
    let sql =
        "select qty + 1 as span, count(*) as n from \"shop\".\"app\".\"lines\" group by qty, span";
    assert!(modelled(sql, &whole).is_ok());
    let part = Table {
        left_out: vec![("span".into(), WhyLeftOut::Type("interval".into()))],
        ..whole
    };
    assert_eq!(modelled(sql, &part), Err("sql_column"));
}

/// PostgreSQL's `FigureColname` on 18.7. The other three show the text of the SQL.
#[test]
fn an_output_without_a_label_has_the_name_that_the_server_gives_it() {
    for (output, name) in [
        ("case when id > 2 then 0 else a end", "a"),
        ("case when id > 2 then 0 else x.a end", "a"),
        ("case when id > 2 then a else 0 end", "case"),
        ("case when id > 2 then a end", "case"),
        (
            "case when id > 2 then 0 else case when id > 1 then 1 else a end end",
            "a",
        ),
        ("case when id > 2 then 0 else a + 1 end", "case"),
        (
            "case when id > 2 then 0 else coalesce(a, 0) end",
            "coalesce",
        ),
        ("(case when id > 2 then 0 else a end)::numeric(20, 0)", "a"),
        ("cast((a + 1) as numeric(20, 0))", "numeric"),
        ("(a + 1)::bigint", "int8"),
        ("(a + 1)::pg_catalog.INT8", "int8"),
        ("(case when id > 2 then 0 else 1 end)::bigint", "int8"),
        ("(select max(a) as c from @u)", "c"),
        ("(select max(a) from @u)", "max"),
        ("(select max(a) from @u)::numeric(20, 0)", "max"),
        (
            "case when id > 2 then 0 else (select max(a) as c from @u) end",
            "c",
        ),
        ("substring(s from 1 for 2)", "substring"),
        ("substr(s, 1, 2)", "substr"),
        ("trim(s)", "btrim"),
        ("extract(year from d)", "extract"),
        ("exists (select 1 from @u where u.id = x.a)", "exists"),
        ("case when id > 2 then false else true end", "case"),
    ] {
        let sql = format!("select id, {output} from @t x order by \"{name}\", id");
        let made = over("postgres", &sql).unwrap_or_else(|r| panic!("{:?}: {sql}", r.refusals));
        // Beside a column of the name the output has another one in the module.
        let field = ["a", "c"].contains(&name);
        let label = if field { "column_2" } else { name };
        assert!(
            made.text.contains(&format!("\n        {label} = ")),
            "{}",
            made.text
        );
        assert!(
            made.text.contains(&format!("    order by {label}")),
            "{}",
            made.text
        );
        let premises = made.certificates.iter().flat_map(|c| &c.premises);
        assert_eq!(
            premises.filter(|p| p.about == "column_2").count(),
            usize::from(field),
            "{sql}"
        );
        // The others read the column of the table, or none.
        for dialect in ["mysql", "duckdb", "sqlite"] {
            let Ok(made) = over(
                dialect,
                &sql.replace('"', if dialect == "mysql" { "`" } else { "\"" }),
            ) else {
                // They have the columns `a` and `c`, and not each cast and function.
                assert!(name != "a" || output.contains("::"), "{dialect}: {sql}");
                continue;
            };
            assert!(["a", "c"].contains(&name), "{dialect}: {sql}");
            assert!(
                made.text.contains("column_2 = "),
                "{dialect}: {}",
                made.text
            );
            assert!(
                made.text.contains(&format!("    order by {name}")),
                "{}",
                made.text
            );
        }
    }
    // An expression reads the columns, and what has no name has no name to sort by.
    let sorted = |sql: &str| {
        over("postgres", sql)
            .map(|made| made.text)
            .map_err(|r| r.refusals[0].word)
    };
    let text = sorted("select id, a + 1 from @t order by a, id").unwrap();
    assert!(
        text.contains("column_2 = a + 1") && text.contains("order by a"),
        "{text}"
    );
    let text = sorted("select id, true from @t order by a, id").unwrap();
    assert!(text.contains("column_2 = True"), "{text}");
    // PostgreSQL reads neither of two outputs of one name, unless they are the same.
    let two = "select a, case when id > 2 then 0 else a end from @t order by a";
    assert_eq!(sorted(two), Err("sql_hidden"));
    let same = "select a::numeric(20, 0), a::numeric(20, 0) from @t order by a";
    assert!(sorted(same).unwrap().contains("order by column_1"));
}

#[test]
fn a_query_reads_an_output_only_by_a_name_that_the_server_knows() {
    let inner = "(select s, count(*) from @t group by s) x";
    for dialect in ["postgres", "mysql", "duckdb", "sqlite"] {
        let word = |sql: &str| over(dialect, sql).err().map(|r| r.refusals[0].word);
        let others = |word| (dialect != "postgres").then_some(word);
        let by_name = word(&format!("select x.count from {inner}"));
        assert_eq!(by_name, others("sql_column"), "{dialect}");
        let all = over(dialect, &format!("select * from {inner}"));
        assert!(all.unwrap().text.contains("\n        count\n"), "{dialect}");
        let sorted = word("select s, max(a) from @t group by s order by max");
        assert_eq!(sorted, others("sql_no_output"), "{dialect}");
    }
    let unnamed = "select x.column_1 from (select a + 1 from @t) x";
    assert_eq!(refusals("postgres", unnamed)[0].0, "sql_column");
}

/// Letters tell no two names apart there: the first of two such outputs has the name.
#[test]
fn the_first_of_two_outputs_has_their_name_in_any_letters() {
    let text = |dialect: &str, sql: &str| {
        let made = over(dialect, sql);
        (made.unwrap_or_else(|r| panic!("{:?}: {sql}", r.refusals))).text
    };
    for dialect in ["duckdb", "sqlite"] {
        for shown in ["x.a AS y", "*"] {
            let sql = format!("SELECT {shown} FROM (SELECT id AS a, a FROM @t) x");
            let other = sql.replace(", a ", ", A ");
            assert_eq!(text(dialect, &sql), text(dialect, &other), "{dialect}");
        }
    }
    // DuckDB shows the letters of the table.
    let sql = "SELECT * FROM (SELECT A, a FROM @t) x";
    assert_eq!(text("duckdb", sql), text("duckdb", &sql.replace('A', "a")));
}

#[test]
fn outputs_that_would_have_one_name_have_their_numbers() {
    let read = "(select id, id, a from @t) x";
    for dialect in ["postgres", "mysql", "duckdb", "sqlite"] {
        for (sql, lines) in [
            (
                "select id, sum(a), sum(a_key) from @t group by id",
                &["id\n", "column_2 = sum(a)", "column_3 = sum(a_key)"][..],
            ),
            ("select id, id from @t", &["column_1 = id", "column_2 = id"]),
            ("select a as id, id from @t", &["id = a", "column_2 = id"]),
            (
                "select sum(a), max(id) as sum from @t",
                &["column_1 = sum(a)", "sum = max(id)"],
            ),
            (
                "select id, id from @t order by id",
                &["column_1 = id", "order by column_1"],
            ),
            (&format!("select x.a from {read}"), &["a\n"]),
            (
                &format!("select * from {read}"),
                &["column_1\n", "column_2\n", "a\n"],
            ),
        ] {
            let made = over(dialect, sql).unwrap_or_else(|r| panic!("{:?}: {sql}", r.refusals));
            for line in lines {
                assert!(made.text.contains(line), "{dialect}, {line}: {}", made.text);
            }
        }
        // A label of the SQL stays.
        assert!(over(dialect, "select a as x, id as x from @t").is_err());
        // DuckDB and SQLite read the first of the two by the name, and no column beside it.
        let first = matches!(dialect, "duckdb" | "sqlite");
        let one = over(dialect, &format!("select x.id from {read}"));
        assert_eq!(one.is_ok(), first, "{dialect}");
        let beside = format!("select x.* from {read} join @u u on u.id = x.a order by id, x.a");
        let made = over(dialect, &beside).unwrap_or_else(|r| panic!("{:?}", r.refusals));
        assert_eq!(
            made.text.contains("id = x.column_1"),
            first,
            "{}",
            made.text
        );
        assert_eq!(
            made.text.contains("order by x.column_1"),
            first,
            "{}",
            made.text
        );
        // An ORDER BY reads a column that a `*` gives, however it is written.
        for key in ["x.a", "\"x\".\"a\"", "\"a\"", "a"] {
            let key = if dialect == "mysql" {
                key.replace('"', "`")
            } else {
                key.to_owned()
            };
            let sql = format!("select * from (select id, a from @t) x order by {key}, id");
            let made = over(dialect, &sql).unwrap_or_else(|r| panic!("{:?}: {sql}", r.refusals));
            assert!(made.text.contains("order by a"), "{}", made.text);
        }
    }
}

#[test]
fn a_refusal_says_what_the_statement_has() {
    let word = |dialect, sql: &str| over(dialect, sql).unwrap_err().refusals[0].word;
    for dialect in ["postgres", "mysql", "duckdb", "sqlite"] {
        // PostgreSQL has no such column; the others read the label.
        let label = match dialect {
            "postgres" => "sql_column",
            _ => "sql_label",
        };
        let having = "select s, sum(a) as t from @t group by s having t > 10";
        assert_eq!(word(dialect, having), label);
        let sorted = "select distinct s, sum(a) as t from @t group by s order by max(id)";
        assert_eq!(word(dialect, sorted), "sql_no_output");
        let nameless = "select id from (select id from @t)";
        assert_eq!(word(dialect, nameless), "sql_no_alias");
    }
}

/// A column of the tables has the name that PostgreSQL gives the output of `case`.
#[test]
fn an_order_by_reads_the_column_beside_an_output_of_its_name() {
    let case = "case when id > 2 then 0 else a end";
    for (sql, lines) in [
        ("select id, $ from @t x", "a = 0"),
        ("select id, $ from @t x order by id", "a = 0"),
        ("select id, $ from @t x order by x.a, id", "order by a, id"),
        (
            "select id, $ from @t x order by a + 0, id",
            "order by a + 0",
        ),
        ("select id, $ from @t x order by 2, id", "order by column_2"),
        ("select id, $ from @t x order by a, id", "order by column_2"),
        // An output is read by its whole number and by its own expression, and not by a literal,
        // an alias or a text that has its name.
        ("select id, $ from @t x order by $, id", "order by column_2"),
        ("select id, $ from @t x order by coalesce(id, 2)", "a = 0"),
        ("select id, $ from @t a order by a.id", "a = 0"),
        (
            "select id, $ from @t x order by case when s = 'a' then 1 else 0 end, id",
            "a = 0",
        ),
        (
            "select id, $ from @t x order by coalesce(a, 0), id",
            "column_2 = 0",
        ),
        (
            "select $ from @t x group by id, a having max(a) > 0",
            "a = 0",
        ),
        (
            "select $ from @t x group by id, a having max(id) > 0 and a > 1",
            "column_1 = 0",
        ),
        (
            "select id, $ from @t x group by id, a having a > 1",
            "having a > 1",
        ),
        (
            "select $ from @t x group by id, a order by a",
            "order by a\n",
        ),
    ] {
        let made = over("postgres", &sql.replace('$', case));
        let made = made.unwrap_or_else(|r| panic!("{:?}: {sql}", r.refusals));
        assert!(made.text.contains(lines), "{sql}: {}", made.text);
    }
    // The query around it reads the output by the name of the server.
    let inner = format!("(select id, {case} from @t order by a limit 3) y");
    for (sql, field) in [
        (format!("select y.a from {inner}"), "a = column_2"),
        (format!("select * from {inner}"), "a = column_2"),
        (
            format!("select y.* from {inner} join @u u on u.id = y.id order by a, y.id"),
            "order by y.column_2",
        ),
    ] {
        let sql = sql.replace("order by a limit", "order by a, id limit");
        let made = over("postgres", &sql).unwrap_or_else(|r| panic!("{:?}: {sql}", r.refusals));
        assert!(made.text.contains(field), "{}", made.text);
    }
}

#[test]
fn a_star_gives_an_output_no_name_that_the_server_does_not_know() {
    for dialect in ["postgres", "mysql", "duckdb", "sqlite"] {
        let (ns, int) = match dialect {
            "postgres" => ("app", "pg_int8"),
            "mysql" => ("app", "my_bigint"),
            "duckdb" => ("arrow", "arrow_int64"),
            _ => ("main", "sqlite_integer"),
        };
        let fields = ["id", "k", "abs", "column_2"].map(|name| (name, name, int, name != "id"));
        let tables = [
            source(ns, "words", "words", &fields[..2]),
            source(ns, "other", "other", &fields),
        ];
        let made = |sql: &str| {
            let sql = sql.replace('@', if dialect == "sqlite" { "main." } else { "" });
            let sql = match dialect {
                "postgres" | "mysql" => sql
                    .replace("words w", "app.words w")
                    .replace("other o", "app.other o"),
                _ => sql,
            };
            convert(&sql, &tables, "report", dialect, ns, &[], &[])
                .map(|made| made.text.replace("x_2", "x").replace("x_3", "x"))
                .map_err(|r| r.refusals[0].word)
        };
        let on = "join @other o on o.id = x.id";
        let call = "(select w.id, abs(w.k) from @words w) x";
        let sum = "(select w.id, w.k + 0 from @words w) x";
        let again = |inner: &str| format!("(select x.* from {inner}) x");
        let all = |inner: &str| format!("(select * from {}) x", again(inner));
        // PostgreSQL alone names an output after its call, and none a sum.
        let abs = if dialect == "postgres" {
            "x.abs"
        } else {
            "o.abs"
        };
        if dialect == "postgres" {
            // The importer has no other name for this output, and the premise is not needed.
            let same = "select w.id, case when w.id > 2 then 0 else w.column_2 end from @other w order by 2";
            let sql = same.replace("@other w", "app.other w");
            let made = convert(&sql, &tables, "report", dialect, ns, &[], &[]).unwrap();
            assert!(made.certificates.iter().all(|c| c.premises.is_empty()));
        }
        for (inner, name, read) in [
            (call.to_owned(), "abs", abs),
            (again(call), "abs", abs),
            (all(call), "abs", abs),
            (sum.to_owned(), "column_2", "o.column_2"),
            (again(sum), "column_2", "o.column_2"),
            (all(sum), "column_2", "o.column_2"),
        ] {
            let sql = format!("select x.* from {inner} {on} order by {name} desc, x.id");
            let text = made(&sql).unwrap_or_else(|word| panic!("{word}: {sql}"));
            assert!(
                text.contains(&format!("order by {read} desc")),
                "{dialect}: {text}"
            );
            // The module names the output all the same.
            assert!(
                text.contains(&format!("        {name} = x.{name}\n")),
                "{dialect}: {text}"
            );
            // Without the other table nothing has the name.
            let alone = made(&format!("select x.{name} from {inner}"));
            assert_eq!(alone.is_ok(), read == "x.abs", "{dialect}: {sql}");
        }
        // The importer's own mark is no name, and SQLite reads a text here.
        let quote = if dialect == "mysql" { '`' } else { '"' };
        let marked = made(&format!(
            "select x.id from {call} order by {quote}?abs{quote}, x.id"
        ));
        assert_eq!(marked, Err("sql_column"), "{dialect}");
    }
}

/// MySQL sorts an ENUM by the place of its label, and by its letters the text that it makes of one in
/// a computed value and in a set. PostgreSQL has the type in all of them.
#[test]
fn an_enum_of_mysql_is_taken_where_a_column_shows_it() {
    let run = |dialect: &str, sql: &str| {
        let kinds = match dialect {
            "mysql" => ["my_bigint", "my_enum"],
            _ => ["pg_int8", "pg_enum"],
        };
        let fields = [
            ("id", "id", kinds[0], false),
            ("mood", "mood", kinds[1], false),
            ("was", "was", kinds[1], true),
        ];
        let mut table = source("app", "person", "person", &fields);
        for field in &mut table.fields[1..] {
            field.labels = ["sad", "ok", "happy"].map(str::to_owned).to_vec();
        }
        let made = convert(sql, &[table], "report", dialect, "app", &[], &[]);
        made.map(|made| made.text)
            .map_err(|refused| refused.refusals[0].word)
    };
    for sql in [
        "SELECT id, mood FROM app.person ORDER BY mood DESC, id",
        "SELECT mood AS m FROM app.person ORDER BY m",
        "SELECT DISTINCT was FROM app.person ORDER BY was",
        "SELECT mood, count(*) AS n FROM app.person GROUP BY mood ORDER BY mood",
        "SELECT id, rank() OVER (PARTITION BY was ORDER BY mood) AS r FROM app.person",
        "SELECT t.m FROM (SELECT mood AS m FROM app.person) t ORDER BY t.m",
        "SELECT id FROM app.person WHERE was IS NULL",
    ] {
        for dialect in ["mysql", "postgres"] {
            let text = run(dialect, sql).unwrap_or_else(|word| panic!("{dialect} {sql}: {word}"));
            let start = "enum ImportedEnum1: sad, ok, happy\n\nshape ImportedRow1:\n    id: Int\n    \
                         mood: ImportedEnum1\n    was: ImportedEnum1 | None\n";
            assert!(text.contains(start), "{text}");
        }
    }
    for sql in [
        "SELECT id FROM app.person ORDER BY coalesce(was, mood), id",
        "SELECT coalesce(was, mood) AS x FROM app.person",
        "SELECT CASE WHEN id > 3 THEN mood ELSE was END AS x FROM app.person ORDER BY x",
        "SELECT id, rank() OVER (ORDER BY coalesce(was, mood)) AS r FROM app.person",
        "SELECT coalesce(was, mood) AS x, count(*) AS n FROM app.person GROUP BY coalesce(was, mood)",
        "SELECT mood AS x FROM app.person UNION ALL SELECT was FROM app.person ORDER BY x",
        "SELECT mood AS x FROM app.person UNION SELECT was FROM app.person",
    ] {
        assert_eq!(run("mysql", sql), Err("sql_enum"), "{sql}");
        assert!(run("postgres", sql).is_ok(), "{sql}");
    }
    // A key of a `WITH ROLLUP` is such a text too, also for a query around it.
    let totals = "SELECT mood, count(*) AS n FROM app.person GROUP BY ROLLUP (mood)";
    for (sql, sorts) in [
        (format!("{totals} ORDER BY n"), false),
        (format!("{totals} ORDER BY mood"), true),
        (
            totals.replace(" AS n", " AS n, rank() OVER (ORDER BY mood) AS r"),
            true,
        ),
        (
            totals.replace(
                " AS n",
                " AS n, rank() OVER (PARTITION BY mood ORDER BY count(*)) AS r",
            ),
            false,
        ),
        (
            format!("SELECT x.mood, sum(x.n) AS n FROM ({totals}) x GROUP BY x.mood"),
            false,
        ),
        (
            format!("SELECT x.mood FROM ({totals}) x ORDER BY x.mood"),
            true,
        ),
        (
            format!("SELECT DISTINCT x.mood FROM ({totals}) x ORDER BY x.mood"),
            true,
        ),
    ] {
        let mysql = sql.replace("ROLLUP (mood)", "mood WITH ROLLUP");
        let expected = if sorts { Err("sql_enum") } else { Ok(()) };
        assert_eq!(run("mysql", &mysql).map(drop), expected, "{mysql}");
        assert_eq!(run("postgres", &sql).map(drop), Ok(()), "{sql}");
    }
}

/// The value that EXISTS discards can still rename an outer column on MySQL.
#[test]
fn a_subquery_in_the_projection_of_an_exists_can_give_a_label() {
    let from = "(SELECT id, a_key AS v, a AS u FROM @t) x";
    for item in [
        "(SELECT x.u AS v)",
        "k.s LIKE (SELECT x.u AS v)",
        "substring(k.s, (SELECT x.u AS v), 1)",
        "coalesce((SELECT x.u v), 0)",
        "EXISTS (SELECT x.u AS v FROM @u h WHERE h.id = x.id)",
        "x.id IN (SELECT x.u AS v FROM @u h)",
        "CASE WHEN k.a > 0 THEN (SELECT (x.u) AS v) ELSE 0 END AS z",
        "(SELECT 1 FROM @u h WHERE EXISTS (SELECT x.u AS v))",
    ] {
        let sql = format!(
            "SELECT x.id, x.u, rank() OVER (ORDER BY v) AS r FROM {from} WHERE EXISTS (SELECT {item} FROM @u k WHERE k.id = x.id)"
        );
        let refused = over("mysql", &sql).unwrap_err();
        let report = refused.refusals[0].report("mysql").unwrap();
        assert_eq!(report.code, "PIE-M1002", "{sql}");
        assert!(report.suggestion.contains("SELECT 1"), "{sql}");
        let bare = sql
            .replace(" AS v)", ")")
            .replace(" AS v FROM", " FROM")
            .replace("x.u v", "x.u");
        assert_eq!(refusals("mysql", &bare), [], "{bare}");
        assert_eq!(refusals("postgres", &sql), [], "{sql}");
    }
    for item in ["1 AS v", "h.id AS v", "x.u + 1 AS v", "x.u", "x.u AS v"] {
        let rows = if item == "x.u AS v" {
            from.replace("SELECT id", "SELECT DISTINCT id")
        } else {
            from.to_owned()
        };
        let sql = format!(
            "SELECT x.id, rank() OVER (ORDER BY v) AS r FROM {rows} WHERE EXISTS (SELECT (SELECT {item} FROM @u h) FROM @u k WHERE k.id = x.id)"
        );
        assert_eq!(premises("mysql", &sql), BTreeSet::new(), "{sql}");
    }
    for item in [
        "(SELECT x.a AS v)",
        "k.s LIKE (SELECT x.s AS v)",
        "substring(k.s, (SELECT x.a AS v), 1)",
    ] {
        let sql = format!(
            "SELECT x.id FROM @t x WHERE EXISTS (SELECT {item} FROM @u k WHERE k.id = x.id)"
        );
        assert_eq!(
            premises("mysql", &sql),
            BTreeSet::from([("base_table", "app.t".to_owned())]),
            "{sql}",
        );
    }
    for item in [
        "(SELECT 1 FROM @t ORDER BY (SELECT x.u AS v))",
        "(SELECT h.v FROM (SELECT x.u AS v) h)",
    ] {
        let sql = format!(
            "SELECT x.id FROM {from} WHERE EXISTS (SELECT {item} FROM @u k WHERE k.id = x.id)"
        );
        let refused = over("mysql", &sql).unwrap_err();
        let report = refused.refusals[0].report("mysql").unwrap();
        assert_eq!(report.code, "PIE-M1002", "{sql}");
        assert!(report.suggestion.contains("SELECT 1"), "{sql}");
    }
}

/// A view can give the same item to a column in a computation and to a renamed output.
#[test]
fn a_label_of_a_merged_view_reaches_the_column_in_an_expression() {
    let relation = BTreeSet::from([("base_table", "app.t".to_owned())]);
    let key = "CASE WHEN a > 1 THEN a ELSE 0 END";
    let rows = "SELECT id, CASE WHEN a > 1 THEN a_key ELSE 0 END AS a, a_key AS u FROM @t";
    let sql = format!(
        "SELECT x.id, rank() OVER (ORDER BY {key}) AS r, x.a AS z, x.u AS a FROM ({rows}) x"
    );
    for query in [
        sql.clone(),
        sql.replace("ORDER BY", "PARTITION BY"),
        format!(
            "WITH x AS ({rows}) {}",
            sql.replace(&format!("({rows}) x"), "x")
        ),
        format!(
            "SELECT count(*) AS n, x.a AS z, x.u AS a FROM ({rows}) x GROUP BY {key}, x.a, x.u"
        ),
        // The label inside the merged query suffices, even when no output shows that column.
        sql.replace("x.a AS z, x.u AS a", "x.h AS z")
            .replace("END AS a, a_key AS u", "END AS h, a_key AS a"),
    ] {
        assert_eq!(premises("mysql", &query), relation, "{query}");
    }
    for query in [
        sql.replace(key, "CASE WHEN x.a > 1 THEN x.a ELSE 0 END"),
        sql.replace("x.u AS a", "x.u AS b"),
        sql.replace("SELECT id,", "SELECT DISTINCT id,"),
    ] {
        assert_eq!(premises("mysql", &query), BTreeSet::new(), "{query}");
    }
    assert_eq!(premises("postgres", &sql), BTreeSet::new());
    // On a view the first match disappears and the second takes its place.
    let swapped = "SELECT x.id, rank() OVER (ORDER BY a+1) AS r, x.h AS z, x.u AS c, x.g AS q, x.w AS a FROM (SELECT id, a, a+1 AS h, a AS u, a_key+1 AS g, a_key AS w FROM @t) x";
    assert_eq!(premises("mysql", swapped), relation);
    // The dbt source has the binding of its import, not a contract index in this model.
    let mut raw = table("`app`.`raw`", "source", None);
    let fields = source(
        "app",
        "raw",
        "raw",
        &[
            ("id", "id", "my_bigint", false),
            ("a", "a", "my_bigint", false),
            ("a_key", "a_key", "my_bigint", false),
        ],
    );
    raw.columns = columns_of(&fields, "mysql");
    raw.checked = crate::certify::columns_of(&fields, "mysql");
    let head = |_: &[usize]| {
        "from \"source/raw.pietto\" import source items as raw_items\nexport query review\n\n"
            .into()
    };
    let made = model(
        &sql.replace("@t", &raw.written),
        &[raw],
        ("review", true, false),
        "mysql",
        &head,
    )
    .unwrap();
    assert!(
        made.certificates
            .iter()
            .flat_map(|c| &c.premises)
            .any(|p| p.key == "base_table" && p.about == "raw_items")
    );
}

/// SQLite reads the name of a CTE in its own query and in those before it. DuckDB reads the table
/// there.
#[test]
fn a_table_that_sqlite_takes_for_a_cte_is_refused() {
    for sql in [
        "WITH t AS (SELECT id FROM t WHERE a > 1) SELECT id FROM t",
        "WITH t AS (SELECT id FROM u UNION SELECT id FROM T) SELECT id FROM t",
        "WITH x AS (SELECT id FROM \"t\"), T AS (SELECT id FROM u) \
         SELECT x.id FROM x JOIN t ON t.id = x.id",
        "WITH x AS (SELECT i.id FROM (SELECT id FROM t) AS i), t AS (SELECT id FROM u) \
         SELECT x.id FROM x JOIN t ON t.id = x.id",
        "WITH x AS (SELECT id FROM u WHERE EXISTS (SELECT 1 FROM t WHERE t.id = u.id)), \
         t AS (SELECT id FROM u) SELECT x.id FROM x JOIN t ON t.id = x.id",
        "WITH x AS (WITH y AS (SELECT id FROM t) SELECT id FROM y), t AS (SELECT id FROM u) \
         SELECT x.id FROM x JOIN t ON t.id = x.id",
        "WITH y AS (SELECT id FROM u), x AS (WITH y AS (SELECT id FROM y) SELECT id FROM y) \
         SELECT x.id FROM x JOIN y ON y.id = x.id",
        // The second query of the UNION reads the outer CTE, although one of its name stands within.
        "WITH y AS (WITH Y AS (SELECT id FROM t) SELECT id FROM y UNION SELECT id FROM y) \
         SELECT id FROM y",
    ] {
        let refused = refusals("sqlite", sql);
        let [(word, place)] = refused.as_slice() else {
            panic!("{refused:?}: {sql}");
        };
        assert_eq!(*word, "sql_cte_taken", "{sql}");
        assert!(
            ["t", "T", "\"t\"", "y"].contains(&place.as_str()),
            "{place}"
        );
        assert_eq!(refusals("duckdb", sql), [], "{sql}");
    }
    for sql in [
        "WITH t AS (SELECT id FROM main.t WHERE a > 1) SELECT id FROM t",
        "WITH x AS (SELECT id FROM t), y AS (SELECT id FROM x) SELECT id FROM y",
        "WITH y AS (SELECT id FROM u), x AS (WITH y AS (SELECT id FROM t) SELECT id FROM y) \
         SELECT x.id FROM x JOIN y ON y.id = x.id",
        "SELECT t.id FROM (WITH t AS (SELECT id FROM u) SELECT id FROM t) AS q \
         JOIN t ON t.id = q.id",
        "WITH y AS (WITH y AS (SELECT id FROM t) SELECT id FROM y) SELECT id FROM y",
        "WITH x AS (WITH y AS (SELECT id FROM t) SELECT id FROM y UNION SELECT id FROM y) \
         SELECT id FROM x",
    ] {
        assert_eq!(refusals("sqlite", sql), [], "{sql}");
    }
}
