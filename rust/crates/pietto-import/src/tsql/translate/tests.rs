use super::*;
use crate::convert::{Field, WhyLeftOut};
use crate::map;

fn source(target: &str) -> Source {
    let (namespace, int, text) = match target {
        "postgres" => ("app", "pg_int8", "pg_text"),
        "mysql" => ("app", "my_bigint", "my_text"),
        "sqlite" => ("main", "sqlite_integer", "sqlite_text"),
        "duckdb" => ("arrow", "arrow_int64", "arrow_string"),
        _ => panic!("unexpected target"),
    };
    let fields = [
        ("order_id", int, false),
        ("qty", int, true),
        ("unit_cents", int, false),
        ("Note", text, true),
    ];
    Source {
        name: "items".into(),
        namespace: namespace.into(),
        relation: "lines".into(),
        fields: fields
            .iter()
            .map(|&(name, storage, nullable)| Field {
                name: name.to_ascii_lowercase(),
                column: name.into(),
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

fn checked(sql: &str, target: &str) -> Translation {
    let sources = [source(target)];
    let db = &sources[0].namespace;
    let translated =
        translate(sql, target, db, &sources).unwrap_or_else(|r| panic!("{sql}: {r:?}"));
    let original = map::Original {
        sql: &translated.sql,
        dialect: target,
        database: db,
        query: "report",
        sources: &sources,
        tables: &[],
        keys: &[],
        parameters: &[],
        project: None,
        stored: true,
        bytes: false,
        translated: true,
    };
    if let Err(r) = map::convert_from(&original) {
        panic!("{}: {:?}", translated.sql, r.refusals);
    }
    translated
}

#[test]
fn bracketed_reports_round_trip_through_target_binding() {
    for target in ["postgres", "mysql", "duckdb", "sqlite"] {
        let table = if matches!(target, "postgres" | "mysql") {
            "[app].[lines]"
        } else {
            "[lines]"
        };
        let sql = format!("SELECT [order_id], [qty], [unit_cents] FROM {table} WHERE [qty] >= 2");
        let result = checked(&sql, target);
        assert!(result.sql.ends_with(" >= 2"));
    }
}

fn refused(sql: &str) -> Refusal {
    translate(sql, "postgres", "app", &[source("postgres")])
        .err()
        .unwrap_or_else(|| panic!("unexpected admission: {sql}"))
}

#[test]
fn top_moves_behind_the_sort_and_all_changes_keep_source_locations() {
    let sql = "-- 😀 [fake] TOP\nSELECT TOP (3) [qty], [order_id]\nFROM [app].[lines] ORDER BY [qty], [order_id] DESC;";
    let translated = checked(sql, "postgres");
    assert_eq!(
        translated.sql,
        "SELECT \"qty\", \"order_id\" FROM \"app\".\"lines\" ORDER BY \"qty\" ASC NULLS FIRST, \"order_id\" DESC NULLS LAST LIMIT 3"
    );
    let changes = &translated.changes;
    assert_eq!(changes[0].rule, "top_limit");
    assert_eq!(
        changes[0].span,
        parse::place_of_words(sql, "tsql", "TOP").unwrap()
    );
    assert!(changes.iter().all(|c| c.span != Span::empty()));
    assert!(
        changes
            .array_windows()
            .all(|[a, b]| a.span.start <= b.span.start)
    );
    let ordered = changes.iter().filter(|c| c.rule == "null_placement");
    assert_eq!(ordered.count(), 2);
    for target in ["mysql", "duckdb", "sqlite"] {
        let table = if target == "mysql" {
            "app.lines"
        } else {
            "lines"
        };
        let text = format!("SELECT TOP 2 qty, order_id FROM {table} ORDER BY qty DESC, 2");
        let order = checked(&text, target).sql;
        assert!(order.ends_with("LIMIT 2"), "{order}");
        assert_eq!(
            order.contains("DESC NULLS LAST, 2 ASC NULLS FIRST"),
            target == "duckdb"
        );
    }
}

#[test]
fn every_change_names_its_rule_at_the_text_that_it_replaces() {
    let sql = "SELECT TOP (1) order_id, SUM(qty) AS s, COUNT_BIG(*) AS n \
               FROM app.lines AS l WHERE l.qty > -5 GROUP BY order_id ORDER BY 1";
    let translated = checked(sql, "postgres");
    let changes: Vec<_> = translated
        .changes
        .iter()
        .map(|c| {
            assert_eq!((c.span.start.line, c.span.end.line), (1, 1));
            let [start, end] = [c.span.start, c.span.end].map(|at| at.column as usize);
            (c.rule, start, &sql[start - 1..end - 1])
        })
        .collect();
    assert_eq!(
        changes,
        [
            ("top_limit", 8, "TOP"),
            ("identifier_quote", 16, "order_id"),
            ("aggregate_range", 26, "SUM"),
            ("identifier_quote", 30, "qty"),
            ("identifier_quote", 38, "s"),
            ("count_big", 41, "COUNT_BIG"),
            ("identifier_quote", 57, "n"),
            ("identifier_quote", 64, "app"),
            ("identifier_quote", 68, "lines"),
            ("identifier_quote", 77, "l"),
            ("identifier_quote", 85, "l"),
            ("identifier_quote", 87, "qty"),
            // The parser keeps no place of a sign.
            ("int_literal", 94, "5"),
            ("identifier_quote", 105, "order_id"),
            // A position is no integer of the rows.
            ("null_placement", 123, "1"),
        ]
    );
}

#[test]
fn a_column_that_the_contract_leaves_out_can_be_the_one_that_is_read() {
    let mut lines = source("postgres");
    lines.left_out = Some(vec![("code".into(), WhyLeftOut::Open)]);
    let mut orders = source("postgres");
    (orders.name, orders.relation) = ("orders".into(), "orders".into());
    orders.fields[1].column = "Code".into();
    let sources = [lines, orders];
    let read = |column: &str| {
        let sql = format!(
            "SELECT {column} FROM app.lines l JOIN app.orders o ON l.order_id = o.order_id"
        );
        translate(&sql, "postgres", "app", &sources).map_err(|r| r.word)
    };
    assert_eq!(read("Code").err(), Some("sql_ambiguous"));
    assert_eq!(read("l.Code").err(), Some("sql_column"));
    assert!(read("o.Code").is_ok());
}

#[test]
fn a_name_before_a_column_is_a_table_of_the_from_in_the_same_letters() {
    for sql in [
        "SELECT L.qty FROM app.lines l",
        "SELECT l.qty FROM app.lines l WHERE lines.qty > 1",
        "SELECT qty FROM app.lines l ORDER BY L.qty",
    ] {
        let refusal = refused(sql);
        let name = (refusal.word, refusal.construct);
        assert_eq!(name, ("tsql_alias", Some("table alias")), "{sql}");
        let [start, end] = [
            refusal.span.unwrap().start.column as usize,
            refusal.span.unwrap().end.column as usize,
        ];
        assert!(matches!(&sql[start - 1..end - 1], "L" | "lines"), "{sql}");
    }
}

#[test]
fn a_table_hint_is_refused_at_its_name() {
    let refusal = refused("SELECT qty FROM app.lines AS l WITH (NOLOCK)");
    assert_eq!(refusal.construct, Some("table hint"));
    assert_eq!(refusal.span.unwrap().start.column, 38);
}

#[test]
fn a_value_without_a_rule_is_called_what_it_is() {
    for (value, construct) in [
        ("N'x'", "literal"),
        ("NULL", "literal"),
        ("1.5", "literal"),
        ("-2147483648", "literal"),
        ("-qty", "operator"),
    ] {
        let refusal = refused(&format!("SELECT {value} AS n, qty FROM app.lines"));
        assert_eq!(refusal.construct, Some(construct), "{value}");
    }
}

#[test]
fn an_output_form_is_refused_at_its_words() {
    for form in ["FOR JSON AUTO", "FOR XML PATH", "FOR BROWSE"] {
        let refusal = refused(&format!("SELECT qty\nFROM app.lines\n{form}"));
        let clause = refusal.construct.unwrap();
        assert!(form.starts_with(clause), "{clause}");
        let span = refusal.span.unwrap();
        assert_eq!((span.start.line, span.start.column), (3, 1));
        assert_eq!(span.end.column as usize, clause.len() + 1);
    }
}

#[test]
fn full_outer_join_keeps_its_sides_and_predicate() {
    let sql = "SELECT l.qty, r.order_id FROM app.lines l FULL JOIN app.lines r ON l.order_id = r.order_id";
    let long = sql.replace("FULL JOIN", "FULL /* both sides */ OUTER JOIN");
    for (target, join) in [
        ("postgres", " FULL JOIN "),
        // MySQL would read the shorter form as an inner join.
        ("mysql", " FULL OUTER JOIN "),
    ] {
        let text = checked(sql, target).sql;
        assert!(text.contains(join), "{text}");
        assert_eq!(checked(&long, target).sql, text);
    }
    refused(&sql.replace("FULL JOIN", "FULL OUTER OUTER JOIN"));
    refused(&sql.replace("FULL JOIN", "INNER OUTER JOIN"));
}

#[test]
fn joined_group_counts_retain_the_group_and_filter() {
    let sql = "SELECT l.order_id, COUNT_BIG(*) AS [n], SUM(r.qty) AS total \
               FROM app.lines l LEFT JOIN app.lines r ON l.order_id = r.order_id \
               WHERE (l.qty BETWEEN -2 AND 4 OR l.qty IS NULL) AND r.order_id IN (1, 3) \
               GROUP BY l.order_id HAVING COUNT_BIG(*) > 1 ORDER BY [n] DESC, l.order_id";
    let converted = checked(sql, "postgres");
    assert!(converted.sql.contains(
        "LEFT JOIN \"app\".\"lines\" AS \"r\" ON \"l\".\"order_id\" = \"r\".\"order_id\""
    ));
    assert!(
        converted
            .sql
            .contains("GROUP BY \"l\".\"order_id\" HAVING COUNT(*) > 1 ORDER BY \"n\" DESC")
    );
    assert_eq!(
        converted
            .changes
            .iter()
            .filter(|c| c.rule == "count_big")
            .count(),
        2
    );
    assert!(converted.changes.iter().all(|c| c.span != Span::empty()));
}

#[test]
fn noninteger_columns_can_pass_through_without_inventing_a_collation() {
    let converted = checked(
        "SELECT [Note] FROM app.lines WHERE [Note] IS NOT NULL",
        "postgres",
    );
    assert_eq!(
        converted.sql,
        "SELECT \"Note\" FROM \"app\".\"lines\" WHERE \"Note\" IS NOT NULL"
    );
    for sql in [
        "SELECT [Note] FROM app.lines WHERE [Note] = [Note]",
        "SELECT DISTINCT [Note] FROM app.lines",
        "SELECT [Note] FROM app.lines GROUP BY [Note]",
        "SELECT [Note] FROM app.lines ORDER BY [Note]",
        "SELECT [Note] AS n FROM app.lines ORDER BY n",
        "SELECT [Note] AS n FROM app.lines ORDER BY 1",
        "SELECT MIN([Note]) AS n FROM app.lines",
        "SELECT COUNT_BIG(DISTINCT [Note]) AS n FROM app.lines",
        "SELECT qty FROM app.lines WHERE [Note] BETWEEN 1 AND 2",
        "SELECT qty FROM app.lines WHERE [Note] IN (1, 2)",
        "SELECT qty FROM app.lines WHERE qty = '2'",
    ] {
        refused(sql);
    }
}

#[test]
fn rejects_effects_ambiguous_spelling_and_unhandled_clauses_as_a_whole() {
    for sql in [
        "SELECT qty INTO staging FROM app.lines",
        "SELECT qty FROM app.lines; SELECT qty FROM app.lines",
        "SELECT qty FROM app.lines; DELETE FROM app.lines",
        "SELECT qty FROM app.lines END",
        "WITH lines AS (SELECT qty FROM app.lines) SELECT qty FROM lines",
        "SELECT qty FROM app.lines UNION ALL SELECT qty FROM app.lines",
        "SELECT qty FROM app.lines WITH (NOLOCK)",
        "SELECT qty FROM app.lines (NOLOCK)",
        "SELECT qty FROM app.lines OPTION (RECOMPILE)",
        "SELECT qty FROM app.lines FOR JSON AUTO",
        "SELECT qty FROM app.lines FOR XML PATH",
        "SELECT qty FROM app.lines FOR SYSTEM_TIME ALL",
        "SELECT qty FROM app.lines ORDER BY qty OFFSET 1 ROWS FETCH NEXT 2 ROWS ONLY",
        "SELECT qty FROM app.lines WHERE qty IN (SELECT qty FROM app.lines)",
        "SELECT qty FROM app.lines WHERE qty = 2AND qty = 3",
        "SELECT qty FROM app.lines WHERE qty == 1",
        "SELECT qty FROM app.lines WHERE qty = NULL",
        "SELECT qty FROM app.lines WHERE qty",
        "SELECT * FROM app.lines",
        "SELECT l.* FROM app.lines l",
        "SELECT [bad]]name] FROM app.lines",
        "SELECT \"qty\" FROM app.lines",
        "SELECT qty AS 'label' FROM app.lines",
        "SELECT qty 'label' FROM app.lines",
        "SELECT col = qty FROM app.lines",
        "SELECT @x = qty FROM app.lines",
        "SELECT qty AS [n], order_id AS [N] FROM app.lines",
        "SELECT @qty FROM app.lines",
        "SELECT [qty] FROM app..lines",
        "SELECT qty FROM #lines",
        "SELECT SUM(qty) OVER () AS n FROM app.lines",
        "SELECT AVG(qty) AS n FROM app.lines",
        "SELECT dbo.COUNT_BIG(qty) AS n FROM app.lines",
        "SELECT [COUNT_BIG](qty) AS n FROM app.lines",
        "SELECT MAX(COUNT(qty)) AS n FROM app.lines",
        "SELECT CAST(qty AS NUMERIC(5, 2)) AS n FROM app.lines",
        "SELECT qty / 2 AS n FROM app.lines",
        "SELECT qty AS n FROM app.lines ORDER BY n NULLS LAST",
        "SELECT qty FROM app.lines WHERE qty = 1.0",
        "SELECT qty FROM app.lines WHERE qty = 1e5",
        "SELECT qty FROM app.lines WHERE qty = -2147483648",
        "SELECT qty FROM app.lines WHERE qty = 2147483648",
    ] {
        let r = refused(sql);
        assert!(r.span.is_some(), "{r:?} for {sql}");
    }
}

#[test]
fn top_requires_one_positive_integer_and_an_order() {
    for top in [
        "(1) PERCENT",
        "(1) WITH TIES",
        "(@n)",
        "(1 + 1)",
        "(0)",
        "(-1)",
        "(2.5)",
        "(2147483648)",
        "9223372036854775808",
    ] {
        refused(&format!("SELECT TOP {top} qty FROM app.lines ORDER BY qty"));
    }
    let r = refused("SELECT TOP (1) qty FROM app.lines");
    assert_eq!(r.construct, Some("TOP"));
    assert_eq!(r.span.unwrap().start.column, 8);
}

#[test]
fn identity_comes_from_unique_exact_physical_names() {
    let pg = source("postgres");
    let report = "SELECT qty FROM app.lines";
    assert_eq!(
        translate(report, "postgres", "app", &[pg.clone(), pg])
            .err()
            .unwrap()
            .word,
        "sql_table_twice"
    );
    assert_eq!(
        translate(report, "mysql", "other", &[source("mysql")])
            .err()
            .unwrap()
            .word,
        "sql_other_database"
    );
    for target in ["sqlite", "duckdb", "mssql", "tsql"] {
        assert!(translate(report, target, "app", &[]).is_err());
    }
    for sql in [
        "SELECT qty FROM app.Lines",
        "SELECT qty FROM lines",
        "SELECT qty FROM dbo.lines",
        "SELECT qty FROM db.app.lines",
        "SELECT QTY FROM app.lines",
        "SELECT note FROM app.lines",
        "SELECT qty FROM app.lines a JOIN app.lines b ON a.order_id = b.order_id",
        "SELECT a.qty FROM app.lines a JOIN app.lines A ON a.order_id = A.order_id",
        "SELECT a.qty FROM app.lines A",
        "SELECT lines.qty FROM app.lines a",
    ] {
        refused(sql);
    }
}

#[test]
fn conditional_counts_and_sums_keep_missing_and_zero_rows_distinct() {
    let sql = "SELECT SUM(CASE WHEN qty > 0 THEN unit_cents ELSE 0 END) AS paid, \
        COUNT_BIG(CASE WHEN qty IS NULL THEN 1 END) AS missing, \
        COUNT(CASE WHEN qty BETWEEN 1 AND 3 THEN qty ELSE NULL END) AS small \
        FROM app.lines";
    let translated = checked(sql, "postgres");
    assert!(translated.sql.contains("THEN \"unit_cents\" ELSE 0 END"));
    assert!(
        translated
            .sql
            .contains("COUNT(CASE WHEN \"qty\" IS NULL THEN 1 END)")
    );
    assert!(translated.sql.contains("THEN \"qty\" ELSE NULL END"));
    for body in [
        "CASE WHEN qty > 0 THEN [Note] ELSE 0 END",
        "CASE WHEN qty IS NULL THEN 1 ELSE '2' END",
        "CASE WHEN qty > 0 THEN SUM(qty) END",
        "CASE WHEN [Note] = 'new' THEN 1 END",
    ] {
        refused(&format!("SELECT SUM({body}) AS n FROM app.lines"));
    }
}

#[test]
fn long_conjunctions_do_not_acquire_deep_nesting() {
    let conditions = ["qty >= 0"; 48].join(" AND ");
    let sql = format!("SELECT qty FROM app.lines WHERE (qty IS NULL OR qty < 2) AND {conditions}");
    let translated = checked(&sql, "postgres");
    assert!(
        translated
            .sql
            .contains("(\"qty\" IS NULL OR \"qty\" < 2) AND")
    );
    assert_eq!(translated.sql.matches("\"qty\" >= 0").count(), 48);
}

#[test]
fn sort_keys_resolve_to_columns_before_uniqueness_and_distinct_checks() {
    for order in [
        "qty, qty DESC",
        "1, qty",
        "n, 1",
        "n, lines.qty",
        "qty, lines.qty",
    ] {
        let sql = format!("SELECT qty AS n FROM app.lines ORDER BY {order}");
        assert_eq!(refused(&sql).construct, Some("duplicate ORDER BY key"));
    }
    refused("SELECT DISTINCT qty FROM app.lines ORDER BY order_id");
    refused("SELECT SUM(qty) AS n FROM app.lines ORDER BY SUM(lines.qty), n");
    refused("SELECT SUM(qty) AS n FROM app.lines ORDER BY n, SUM((qty))");
    refused(
        "SELECT DISTINCT qty, COUNT_BIG(*) AS n FROM app.lines GROUP BY qty ORDER BY COUNT(*), qty",
    );
    refused(
        "SELECT DISTINCT qty, COUNT_BIG(1) AS n FROM app.lines GROUP BY qty ORDER BY COUNT(1), qty",
    );
    refused("SELECT SUM(CASE WHEN qty > 0 THEN qty END) AS n FROM app.lines ORDER BY n");
    refused("SELECT qty AS x, qty AS y FROM app.lines ORDER BY x, 2");
    checked(
        "SELECT DISTINCT TOP (2) qty FROM app.lines ORDER BY lines.qty",
        "postgres",
    );
    checked(
        "SELECT a.qty AS x, b.qty AS y FROM app.lines a JOIN app.lines b \
        ON a.order_id = b.order_id ORDER BY x, b.qty",
        "postgres",
    );
}

#[test]
fn a_bracketed_keyword_is_a_name_and_never_a_session_value() {
    let mut table = source("postgres");
    table.relation = "order".into();
    table.fields[0].column = "current_user".into();
    let tables = [table];
    let sql = "SELECT [current_user] AS [owner_id] FROM [app].[order]";
    let translated = translate(sql, "postgres", "app", &tables).unwrap();
    assert_eq!(
        translated.sql,
        "SELECT \"current_user\" AS \"owner_id\" FROM \"app\".\"order\""
    );
    assert!(
        map::convert(
            &translated.sql,
            &tables,
            "report",
            "postgres",
            "app",
            &[],
            &[]
        )
        .is_ok()
    );
    for value in [
        "CURRENT_USER",
        "current_user",
        "\"current_user\"",
        "[current]]user]",
    ] {
        let sql = format!("SELECT {value} AS [owner_id] FROM [app].[order]");
        assert!(
            translate(&sql, "postgres", "app", &tables).is_err(),
            "{sql}"
        );
    }
}
