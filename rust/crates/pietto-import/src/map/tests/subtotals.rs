//! `ROLLUP`, `CUBE`, `GROUPING SETS` and `GROUPING`.
use super::*;

fn text(dialect: &str, sql: &str) -> String {
    over(dialect, sql)
        .unwrap_or_else(|r| panic!("{:?}: {sql}", r.refusals))
        .text
}

/// The query of a module.
fn query_of(dialect: &str, sql: &str) -> String {
    let text = text(dialect, sql);
    let at = text.find("query report:\n").unwrap();
    text[at + "query report:\n".len()..].to_owned()
}

#[test]
fn each_form_keeps_its_word() {
    for (clause, group) in [
        ("ROLLUP (id, a)", "rollup(id, a)"),
        ("rollup(id), a", "rollup(id), a"),
        ("a, CUBE (id, s)", "a, cube(id, s)"),
        (
            "GROUPING SETS ((id, a), (id), ())",
            "grouping sets((id, a), (id), ())",
        ),
        ("GROUPING SETS (id, a)", "grouping sets((id), (a))"),
        ("ROLLUP (id), CUBE (a)", "rollup(id), cube(a)"),
        (
            "GROUPING SETS ((a, id), (id, a), a)",
            "grouping sets((a, id), (id, a), (a))",
        ),
        // Several keys in one step have no form in Pietto.
        (
            "ROLLUP ((id, a), s)",
            "grouping sets((id, a, s), (id, a), ())",
        ),
        ("ROLLUP ((id, a))", "grouping sets((id, a), ())"),
        (
            "CUBE ((id, a), s)",
            "grouping sets((id, a, s), (id, a), (s), ())",
        ),
        (
            "CUBE (s, (id, a))",
            "grouping sets((s, id, a), (s), (id, a), ())",
        ),
        // A position is that output.
        ("ROLLUP (1)", "rollup(id)"),
        // Parentheses around one key change nothing.
        ("ROLLUP ((id), a)", "rollup(id, a)"),
        ("ROLLUP ((lower(s)), id)", "rollup(key, id)"),
        ("CUBE ((coalesce(id, 1)), id)", "cube(key, id)"),
        (
            "GROUPING SETS ((id), a, ())",
            "grouping sets((id), (a), ())",
        ),
        (
            "GROUPING SETS ((coalesce(id, 1)), (id, a))",
            "grouping sets((key), (id, a))",
        ),
    ] {
        for dialect in ["postgres", "duckdb"] {
            let made = query_of(
                dialect,
                &format!("SELECT id, count(*) AS n FROM @t GROUP BY {clause}"),
            );
            assert!(
                made.contains(&format!("    group by {group}\n")),
                "{clause}: {made}"
            );
        }
    }
}

/// The count of a value that is never NULL is one of rows behind a JOIN. A window counts the groups,
/// and a total lacks its keys.
#[test]
fn a_window_over_totals_counts_the_key() {
    for (dialect, total) in [
        ("postgres", "ROLLUP (x.id)"),
        ("duckdb", "ROLLUP (x.id)"),
        ("mysql", "x.id WITH ROLLUP"),
    ] {
        for (keys, counted) in [("x.id", "count()"), (total, "count(x.id)")] {
            let made = query_of(
                dialect,
                &format!(
                    "SELECT count(x.id) AS a, count(x.id) OVER (PARTITION BY max(x.a)) AS n \
                     FROM @t x JOIN @u y ON y.id = x.id GROUP BY {keys}"
                ),
            );
            let window = format!("        n = {counted} window(partition by ");
            assert!(made.contains("        a = count()\n"), "{made}");
            assert!(made.contains(&window), "{dialect} {keys}: {made}");
        }
    }
}

#[test]
fn a_key_of_several_sets_that_is_an_expression_has_one_name() {
    let sql = "SELECT a + 1 AS k, s, count(*) AS n FROM @t \
               GROUP BY GROUPING SETS ((a + 1, s), (a + 1), k, (1, s), ())";
    let made = query_of("postgres", sql);
    assert!(made.contains("    let k = a + 1\n"), "{made}");
    let group = "group by grouping sets((k, s), (k), (k), (k, s), ())\n";
    assert!(made.contains(group), "{made}");
    assert_eq!(made.matches("let ").count(), 1, "{made}");
}

#[test]
fn a_flag_is_a_number_in_each_place_over_groups() {
    let sql = "SELECT CASE WHEN GROUPING(s) = 1 THEN 'All' ELSE s END AS name, \
                      GROUPING(id, s) AS level, sum(id) AS total \
               FROM @t GROUP BY ROLLUP (id, s) HAVING GROUPING(id) = 0 ORDER BY level, name";
    let made = query_of("postgres", sql);
    for line in [
        "    group by rollup(id, s)\n",
        "        name = \"All\" if grouping_id(s) == 1 else s\n",
        "        level = grouping_id(id, s)\n",
        "    having grouping_id(id) == 0\n",
        "    order by level, name\n",
    ] {
        assert!(made.contains(line), "{line}: {made}");
    }
    let plain = "SELECT id, GROUPING(id) AS g, count(*) AS n FROM @t GROUP BY id";
    assert_eq!(refusals("mysql", plain)[0].0, "sql_unsupported");
    // A plain GROUP BY on PostgreSQL has the flags too, all 0.
    let made = query_of(
        "postgres",
        "SELECT id, GROUPING(id) AS g, count(*) AS n FROM @t GROUP BY id",
    );
    assert!(made.contains("g = grouping_id(id)\n"), "{made}");
    for (sql, word) in [
        (
            "SELECT id, GROUPING(a) AS g FROM @t GROUP BY ROLLUP (id)",
            "sql_ungrouped",
        ),
        (
            "SELECT id, GROUPING(1) AS g FROM @t GROUP BY ROLLUP (id)",
            "sql_ungrouped",
        ),
        ("SELECT GROUPING(id) AS g FROM @t", "sql_unsupported"),
        (
            "SELECT id, count(*) AS n FROM @t WHERE GROUPING(id) = 0 GROUP BY id",
            "sql_unsupported",
        ),
        (
            "SELECT id, sum(GROUPING(id)) AS n FROM @t GROUP BY ROLLUP (id)",
            "sql_unsupported",
        ),
    ] {
        assert_eq!(refusals("postgres", sql)[0].0, word, "{sql}");
    }
}

/// SQL's sum of nothing is NULL and Pietto's is 0: the total of an empty input adds nothing.
#[test]
fn a_sum_beside_a_total_keeps_its_null() {
    let sum = |clause: &str| {
        let sql = format!("SELECT id, sum(id) AS v, max(id) AS m FROM @t GROUP BY {clause}");
        query_of("postgres", &sql).contains("v = sum(id) if count(id) > 0 else None\n")
    };
    for (clause, guarded) in [
        ("id", false),
        ("ROLLUP (id)", true),
        ("CUBE (id, a)", true),
        ("GROUPING SETS ((id), ())", true),
        ("ROLLUP (id), GROUPING SETS ((a), ())", true),
        // Each set has a key, so each of its groups has a row.
        ("GROUPING SETS ((id), (a))", false),
        ("a, ROLLUP (id)", false),
        ("ROLLUP (id), GROUPING SETS ((a), (s))", false),
    ] {
        assert_eq!(sum(clause), guarded, "{clause}");
    }
}

/// MySQL gives no row for the total of an empty input, and Pietto gives one.
#[test]
fn mysql_has_no_total_of_an_empty_input() {
    let made = query_of(
        "mysql",
        "SELECT id, sum(id) AS v FROM @t GROUP BY id, a WITH ROLLUP",
    );
    assert!(made.contains("    group by rollup(id, a)\n"), "{made}");
    assert!(made.contains("        v = sum(id)\n"), "{made}");
    assert!(made.ends_with("    having count() > 0\n"), "{made}");
    for (having, line) in [
        (
            "sum(a) > 1",
            "(sum(a) if count(a) > 0 else None) > 1 and count() > 0",
        ),
        (
            "id > 1 AND a > 2 AND s = 'x'",
            "id > 1 and a > 2 and s == \"x\" and count() > 0",
        ),
        ("id > 1 OR a > 2", "(id > 1 or a > 2) and count() > 0"),
        ("NOT (id > 1)", "not id > 1 and count() > 0"),
    ] {
        let sql = format!(
            "SELECT id, a, s, count(*) AS n FROM @t GROUP BY id, a, s WITH ROLLUP HAVING {having}"
        );
        let made = query_of("mysql", &sql);
        assert!(made.contains(&format!("    having {line}\n")), "{made}");
    }
}

#[test]
fn a_filter_of_a_total_is_a_test_of_its_value() {
    let sql = "SELECT count(*) FILTER (WHERE a > 1) AS n, sum(id) FILTER (WHERE a > 1 OR s IS NULL) AS v, \
               max(a) FILTER (WHERE id = 1) AS m FROM @t GROUP BY ROLLUP(s)";
    for dialect in ["postgres", "duckdb"] {
        let made = query_of(dialect, sql);
        for line in [
            "n = count(1 if a > 1 else None)\n",
            "m = max(a if id == 1 else None)\n",
            "v = sum(id if a > 1 or s is None else None) if count(id if a > 1 or s is None else None) > 0 else None\n",
        ] {
            assert!(made.contains(line), "{dialect} {line}: {made}");
        }
    }
    for sql in [
        "SELECT rank() FILTER (WHERE a > 1) OVER (ORDER BY id) AS r FROM @t",
        "SELECT sum(id) FILTER (WHERE a % 2 = 1) AS v FROM @t",
    ] {
        assert_eq!(refusals("postgres", sql)[0].0, "sql_unsupported", "{sql}");
    }
}

/// In a MySQL HAVING the expression may need both its key and the keys of its columns.
#[test]
fn mysql_knows_the_columns_alone_among_the_keys_in_having() {
    let sql = |keys: &str, having: &str| {
        format!("SELECT count(*) AS n FROM @t GROUP BY {keys} WITH ROLLUP HAVING {having}")
    };
    let made = query_of("mysql", &sql("a + 1, a", "a * 2 > 0"));
    assert!(
        made.contains("having a * 2 > 0 and count() > 0\n"),
        "{made}"
    );
    for keys in ["a, a + 1", "a + 1, a"] {
        for test in [
            "a + 1 IS NOT NULL",
            "a + 1 > 0",
            "t.a + 1 > 0",
            "GROUPING(a + 1) = 0",
        ] {
            assert_eq!(
                refusals("mysql", &sql(keys, test))[0].0,
                "sql_ungrouped",
                "{keys} {test}"
            );
        }
    }
    for having in ["GROUPING(a + 1) = 0", "a + 1 > 2", "t.a + 1 > 2"] {
        for key in ["a + 1", "t.a + 1"] {
            let refused = refusals("mysql", &sql(key, having));
            assert_eq!(refused[0].0, "sql_ungrouped", "{key} {having}");
        }
    }
    let made = query_of(
        "postgres",
        "SELECT count(*) AS n FROM @t GROUP BY ROLLUP (a + 1, a) HAVING a + 1 IS NOT NULL",
    );
    assert!(made.contains("having key is not None\n"), "{made}");
}

/// MySQL 8.4.13 can compute `a + count(*)` with the key of another row, so that the original is wrong.
#[test]
fn mysql_can_read_the_key_of_another_row_beside_a_total() {
    let stated = |dialect: &str, item: &str, end: &str| {
        let sql = format!("SELECT {item} AS v FROM @t GROUP BY a, s{end}");
        let found = premises(dialect, &sql);
        found.iter().any(|(key, _)| *key == "rollup_values")
    };
    for (item, wrong) in [
        ("a + count(*)", true),
        ("CASE WHEN a > 1 THEN sum(id) END * 2", true),
        ("rank() OVER (ORDER BY a + count(*))", true),
        ("a + 1", false),
        ("count(*) + 1", false),
        ("CASE WHEN GROUPING(a) = 1 THEN count(*) ELSE 0 END", false),
        ("rank() OVER (PARTITION BY a ORDER BY count(*))", false),
        ("sum(a) + 1", false),
    ] {
        assert_eq!(stated("mysql", item, " WITH ROLLUP"), wrong, "{item}");
        if !item.contains("GROUPING") {
            assert!(!stated("mysql", item, ""), "{item}");
        }
    }
    let having = "SELECT a FROM @t GROUP BY a WITH ROLLUP HAVING a > 1 AND count(*) > 1";
    assert!(premises("mysql", having).is_empty());
    // It loses rows of a DISTINCT beside a window function.
    for (item, wrong) in [
        ("sum(id) + 1", false),
        ("rank() OVER (ORDER BY sum(id))", true),
    ] {
        assert_eq!(
            stated("mysql", &format!("DISTINCT {item}"), " WITH ROLLUP"),
            wrong
        );
    }
    // Or takes a key for the constant that it is in the rows.
    let block = "(SELECT a, 5 AS five FROM @t) x";
    for (key, wrong) in [("five", true), ("a", false)] {
        let sql = format!("SELECT count(*) AS n FROM {block} GROUP BY {key} WITH ROLLUP");
        let found = premises("mysql", &sql);
        assert_eq!(
            found.iter().any(|(key, _)| *key == "rollup_values"),
            wrong,
            "{key}"
        );
    }
    let sql = "SELECT a + count(*) AS v FROM @t GROUP BY ROLLUP (a)";
    assert!(premises("postgres", sql).is_empty());
    // Or gives NULL for the count of a key in a window that has none.
    for (item, wrong) in [
        ("count(a) OVER (PARTITION BY a)", true),
        ("count(a) OVER (ORDER BY s)", true),
        ("count(a + 1) OVER (PARTITION BY a)", false),
        ("count(*) OVER (PARTITION BY a)", false),
        ("count(a)", false),
    ] {
        assert_eq!(stated("mysql", item, " WITH ROLLUP"), wrong, "{item}");
        assert!(!stated("mysql", item, ""), "{item}");
    }
    let sql = "SELECT count(a) OVER (PARTITION BY a) AS v FROM @t GROUP BY ROLLUP (a)";
    assert!(premises("postgres", sql).is_empty());
}

/// A flag is 0 or more, so no quotient by one leaves the integers.
#[test]
fn a_quotient_by_a_flag_stays_in_its_range() {
    let ranges = |by: &str| {
        let sql = format!("SELECT sum(a) // {by} AS x FROM @t GROUP BY ROLLUP (s)");
        let found = premises("duckdb", &sql);
        found.iter().filter(|p| p.0 == "number_range").count()
    };
    assert_eq!(ranges("GROUPING(s)"), 0);
    assert_eq!(ranges("(GROUPING(s) - 1)"), 1);
}

/// The place of NULL: a key that some set lacks is NULL there.
#[test]
fn a_total_sorts_where_the_server_puts_null() {
    let order = |dialect: &str, clause: &str, order: &str| {
        let sql = format!("SELECT id, count(*) AS n FROM @t GROUP BY {clause} ORDER BY {order}");
        let made = query_of(dialect, &sql);
        made.lines().last().unwrap().trim().to_owned()
    };
    let sets = "GROUPING SETS ((id, a), (id))";
    assert_eq!(order("postgres", "ROLLUP (id)", "id"), "order by id");
    assert_eq!(
        order("postgres", "ROLLUP (id)", "id DESC"),
        "order by id desc nulls first"
    );
    assert_eq!(order("postgres", sets, "id DESC"), "order by id desc");
    assert_eq!(
        order("postgres", "id, ROLLUP (a)", "id DESC"),
        "order by id desc"
    );
    assert_eq!(
        order("postgres", "GROUPING SETS ((id), (a))", "id DESC"),
        "order by id desc nulls first"
    );
    assert_eq!(
        order("mysql", "id, a WITH ROLLUP", "id"),
        "order by id nulls first"
    );
    assert_eq!(
        order("mysql", "id, a WITH ROLLUP", "id DESC"),
        "order by id desc"
    );
}

/// `order by` over groups reads outputs in Pietto. What the SQL sorts by beside them is an output
/// of a query below the one that shows the outputs.
#[test]
fn an_order_of_groups_reads_what_no_output_shows() {
    let sql = "SELECT id, count(*) AS n FROM @t GROUP BY ROLLUP (id) \
               ORDER BY GROUPING(id) DESC, n, sum(a) + 1 LIMIT 3";
    let made = query_of("postgres", sql);
    assert_eq!(
        made,
        "    let groups:
        from t
        group by rollup(id)
        select:
            id
            n = count()
            order_key = grouping_id(id)
            order_key_2 = (sum(a) if count(a) > 0 else None) + 1
    from groups
    select:
        id
        n
    order by order_key desc, n, order_key_2
    limit 3
"
    );
    let made = query_of(
        "mysql",
        "SELECT id, s FROM @t GROUP BY id, s WITH ROLLUP ORDER BY avg(a)",
    );
    assert!(
        made.contains("order_key = round(avg(a * 1.0), 4)\n        having count() > 0\n"),
        "{made}"
    );
    assert!(
        made.ends_with("    order by order_key nulls first\n"),
        "{made}"
    );
    for (sql, word) in [
        (
            "SELECT DISTINCT id FROM @t GROUP BY ROLLUP (id) ORDER BY GROUPING(id)",
            "sql_no_output",
        ),
        (
            "SELECT id, count(*) AS n FROM @t GROUP BY ROLLUP(id) ORDER BY rank() OVER (ORDER BY id)",
            "sql_unsupported",
        ),
        (
            "SELECT count(*) AS n FROM @t ORDER BY sum(a)",
            "sql_unsupported",
        ),
    ] {
        assert_eq!(refusals("postgres", sql)[0].0, word, "{sql}");
    }
}

#[test]
fn hidden_order_keys_leave_the_inputs_and_outputs_of_the_block_alone() {
    for (dialect, keys) in [
        ("postgres", "ROLLUP(order_key, order_key_2)"),
        ("duckdb", "CUBE(order_key, order_key_2)"),
        ("mysql", "order_key, order_key_2 WITH ROLLUP"),
    ] {
        let sql = format!(
            "WITH w AS (SELECT id AS order_key, a AS order_key_2 FROM @t) \
             SELECT count(*) AS order_key_3 FROM w GROUP BY {keys} HAVING order_key > 0 \
             ORDER BY GROUPING(order_key), GROUPING(order_key_2), order_key_3"
        );
        let made = query_of(dialect, &sql);
        assert!(made.contains("having order_key > 0"), "{dialect}: {made}");
        assert!(
            made.ends_with("    order by order_key_4, order_key_5, order_key_3\n"),
            "{dialect}: {made}"
        );
    }
    let sql = "SELECT count(*) AS n FROM @t JOIN (SELECT id AS order_key FROM @u) w \
               ON t.id = w.order_key GROUP BY ROLLUP(w.order_key + 1) \
               HAVING w.order_key + 1 > 0 ORDER BY GROUPING(w.order_key + 1)";
    let made = query_of("postgres", sql);
    assert!(made.contains("let key = w.order_key + 1\n"), "{made}");
    assert!(made.contains("order_key_2 = grouping_id(key)\n"), "{made}");
    let sql = "SELECT count(*) AS order_key FROM (SELECT id AS order_key FROM @t) w \
               GROUP BY ROLLUP(order_key) HAVING order_key > 0 ORDER BY GROUPING(order_key)";
    assert_eq!(refusals("postgres", sql)[0].0, "sql_hidden");
}

#[test]
fn a_dbt_sort_avoids_the_field_name_even_when_the_sql_column_is_named_otherwise() {
    let mut raw = table("app.lines", "source", None);
    let mut fields = lines();
    fields.fields[1].name = "order_key".into();
    raw.columns = columns_of(&fields, "postgres");
    raw.checked = crate::certify::columns_of(&fields, "postgres");
    let sql = "SELECT count(*) AS n FROM app.lines GROUP BY GROUPING SETS ((qty), ()) \
               HAVING qty > 0 ORDER BY sum(line_id)";
    let made = modelled(sql, &raw).unwrap();
    assert!(made.contains("having order_key > 0\n"), "{made}");
    assert!(made.ends_with("    order by order_key_2\n"), "{made}");
}

/// Such an order reads the column `a` beside the label `a` where the relation is no view.
#[test]
fn an_order_that_no_output_shows_rests_on_a_table() {
    let sql = "SELECT s AS a, count(*) AS n FROM @t GROUP BY s WITH ROLLUP ORDER BY max(a) DESC";
    let found = premises("mysql", sql);
    assert!(
        found.iter().any(|(key, _)| *key == "base_table"),
        "{found:?}"
    );
}

/// MySQL reads the label `a` for `t.a` there, after `WITH ROLLUP` alone.
#[test]
fn an_order_by_a_column_whose_name_another_output_has_is_refused_after_with_rollup() {
    let refused = |end: &str, order: &str| {
        let sql = format!(
            "SELECT t.a AS b, t.s AS a FROM @t AS t GROUP BY t.a, t.s{end} ORDER BY {order}"
        );
        refusals("mysql", &sql).first().map(|r| r.0)
    };
    assert_eq!(refused(" WITH ROLLUP", "t.a"), Some("sql_hidden"));
    assert_eq!(refused("", "t.a"), None);
    assert_eq!(refused(" WITH ROLLUP", "b"), None);
    assert_eq!(refused(" WITH ROLLUP", "GROUPING(t.s)"), None);
}

#[test]
fn a_query_above_reads_the_groups_of_a_block() {
    let block = "SELECT id, a, GROUPING(a) AS g, count(*) AS n FROM @t GROUP BY ROLLUP (id, a)";
    for sql in [
        format!("WITH w AS ({block}) SELECT id, n FROM w WHERE g = 1 AND id IS NOT NULL"),
        format!("SELECT id, n FROM ({block}) AS w WHERE g = 1 AND id IS NOT NULL"),
    ] {
        let made = query_of("postgres", &sql);
        assert!(made.contains("group by rollup(id, a)\n"), "{made}");
        assert!(
            made.contains("where:\n        g == 1\n        id is not None\n"),
            "{made}"
        );
    }
}

#[test]
fn a_form_without_a_rule_is_refused_at_its_place() {
    let refused = |dialect: &str, clause: &str| {
        let sql = format!("SELECT count(*) AS n FROM @t GROUP BY {clause}");
        let refused = over(dialect, &sql).unwrap_err().refusals;
        let first = refused[0].clone();
        (first.word, first.construct.unwrap())
    };
    let nested = ("sql_sets", "grouping set within another");
    assert_eq!(
        refused("postgres", "GROUPING SETS (ROLLUP (id, a), s)"),
        nested
    );
    assert_eq!(
        refused("postgres", "GROUPING SETS (cube(id, a), s)"),
        nested
    );
    let nine = "CUBE ((id, a), id, a, s, c, d, f, a_key, id + 1)";
    assert_eq!(
        refused("postgres", nine),
        ("sql_sets", "GROUP BY of over 256 sets")
    );
    assert_eq!(
        refused("postgres", "GROUPING SETS (())"),
        ("sql_unsupported", "GROUP BY ()")
    );
    assert_eq!(
        refused("postgres", "ROLLUP (DATE '2024-01-01')").1,
        "constant in a grouping set"
    );
    assert_eq!(
        refused("mysql", "id WITH CUBE"),
        ("sql_unsupported", "grouping set")
    );
    assert_eq!(
        refused("mysql", "ROLLUP (id)"),
        ("sql_unsupported", "function call")
    );
    assert_eq!(
        refused("sqlite", "ROLLUP (id)"),
        ("sql_unsupported", "function call")
    );
    assert_eq!(refused("postgres", "ROLLUP (id, nothing)").0, "sql_column");
}

#[test]
fn another_spelling_still_reads_the_expression_key() {
    for (key, column, other) in [
        ("a + 1", "a", "(t.a) + 1"),
        ("lower(s)", "s", "LOWER((t.s))"),
        (
            "CASE WHEN a > 1 THEN a END",
            "a",
            "CASE WHEN t.a > 1 THEN (a) END",
        ),
    ] {
        for (dialect, group) in [
            ("postgres", format!("ROLLUP({key}, {column})")),
            ("duckdb", format!("ROLLUP({key}, {column})")),
            ("mysql", format!("{key}, {column} WITH ROLLUP")),
        ] {
            let sql = format!(
                "SELECT {other} AS k, GROUPING({other}) AS g, count(*) AS n FROM @t t GROUP BY {group}"
            );
            let made = query_of(dialect, &sql);
            assert!(made.contains("    group by rollup(key, "), "{made}");
            assert!(
                made.contains("        k = key\n        g = grouping_id(key)"),
                "{made}"
            );
        }
        let sql = format!(
            "SELECT count(*) AS n FROM @t t GROUP BY GROUPING SETS (({key}), ({other}), ())"
        );
        let made = query_of("postgres", &sql);
        assert!(made.contains("grouping sets((key), (key), ())"), "{made}");
    }
}

#[test]
fn a_rollup_inside_another_query_can_lose_the_total() {
    let part = "SELECT a, count(*) AS n FROM @t WHERE id = 1 GROUP BY a WITH ROLLUP";
    for sql in [
        format!("SELECT a, n FROM ({part}) x"),
        format!("WITH w AS ({part}) SELECT a, n FROM w"),
    ] {
        let found = premises("mysql", &sql);
        assert!(
            found.contains(&(
                "rollup_values",
                "a subtotal query used as a relation".to_owned()
            )),
            "{found:?}"
        );
    }
    assert!(premises("mysql", part).is_empty());
}

#[test]
fn mysql_compares_subtotal_keys_even_past_the_expansion_limit() {
    let many = |text: &str| {
        let whens = (0..40).map(|n| format!(" WHEN s = '{text}{n}' THEN {n}"));
        format!("CASE{} END", whens.collect::<String>())
    };
    let sql = format!(
        "SELECT u, l, count(*) AS n FROM (SELECT {} AS u, {} AS l FROM @t) x GROUP BY 1, 2 WITH ROLLUP",
        many("A"),
        many("a")
    );
    assert!(
        premises("mysql", &sql)
            .contains(&("text_collation", "the connection's collation".to_owned()))
    );
    let tested = "CASE WHEN a = 1 THEN c > 1 ELSE a > 2 END";
    let valued = "CASE a > 2 WHEN a = 1 THEN c > 1 END";
    for keys in ["1, 2", "x, y"] {
        let sql = format!(
            "SELECT {tested} AS x, {valued} AS y, count(*) AS n FROM @t GROUP BY {keys} WITH ROLLUP"
        );
        assert!(
            refusals("mysql", &sql)
                .iter()
                .any(|r| r.0 == "sql_same_case"),
            "{sql}"
        );
    }
}

#[test]
fn a_server_can_fold_a_different_expression_into_a_subtotal_key() {
    for (dialect, key, other) in [
        ("postgres", "a + 1", "a + (2 - 1)"),
        ("postgres", "NOT (a > 0)", "NOT ((a > 0) = TRUE)"),
        ("mysql", "a + 1", "a + 01"),
        ("mysql", "a + 1", "(+a) + 1"),
        ("mysql", "a + 1.0", "a + 1.00"),
        (
            "duckdb",
            "CASE WHEN a > 0 THEN 2 END",
            "CASE WHEN a > 0 THEN 2 ELSE NULL END",
        ),
    ] {
        let keys = match dialect {
            "mysql" => format!("{key}, a WITH ROLLUP"),
            _ => format!("ROLLUP ({key}, a)"),
        };
        for clause in [
            format!("SELECT {other} AS k, count(*) AS n FROM @t GROUP BY {keys}"),
            format!("SELECT count(*) AS n FROM @t GROUP BY {keys} ORDER BY {other}"),
        ] {
            let refused = refusals(dialect, &clause);
            assert!(
                refused.iter().any(|r| r.0 == "sql_ungrouped"),
                "{clause}: {refused:?}"
            );
        }
    }
    let sql = "SELECT count(*) AS n FROM @t GROUP BY GROUPING SETS ((a + 1), (a + 01))";
    assert_eq!(refusals("postgres", sql)[0].0, "sql_ungrouped");
}

#[test]
fn mysql_can_sort_a_total_by_a_comparison_as_if_its_key_were_present() {
    let window = "SELECT rank() OVER (ORDER BY id IS NULL) AS r, count(*) AS n FROM @t GROUP BY id WITH ROLLUP";
    assert!(
        premises("mysql", window)
            .contains(&("rollup_values", "an order expression over a key".to_owned()))
    );
    let select = "SELECT id, count(*) AS n FROM @t GROUP BY id WITH ROLLUP ORDER BY";
    for (key, needed) in [
        ("id <> 0", true),
        ("CASE WHEN id > 0 THEN 1 ELSE 0 END", true),
        ("id", false),
        ("GROUPING(id)", false),
        ("count(*)", false),
    ] {
        let sql = format!("{select} {key}, GROUPING(id), id");
        let found = premises("mysql", &sql);
        assert_eq!(
            found.contains(&("rollup_values", "an order expression over a key".to_owned())),
            needed,
            "{sql}: {found:?}"
        );
    }
}

#[test]
fn comparisons_and_casts_can_be_rewritten_before_the_server_matches_keys() {
    for (key, other) in [
        ("NOT (a > 1)", "a <= 1"),
        ("a IN (1)", "a = 1"),
        ("a BETWEEN 1 AND 3", "a >= 1 AND a <= 3"),
        ("a IS NOT NULL", "NOT (a IS NULL)"),
    ] {
        let sql = format!(
            "SELECT CASE WHEN {other} THEN 1 ELSE 0 END AS k, count(*) AS n FROM @t GROUP BY ROLLUP({key}, a)"
        );
        assert_eq!(
            refusals("postgres", &sql).first().map(|r| r.0),
            Some("sql_ungrouped"),
            "{sql}"
        );
    }
    let sql = "SELECT count(*) AS n FROM @t GROUP BY GROUPING SETS ((a), (CAST(a AS BIGINT)), ())";
    assert_eq!(
        refusals("postgres", sql).first().map(|r| r.0),
        Some("sql_ungrouped")
    );
}

#[test]
fn a_folded_case_and_other_substring_spellings_can_hide_a_key() {
    for (key, other, column) in [
        ("CASE WHEN TRUE THEN a + 1 ELSE 2 END", "a + 1", "a"),
        ("SUBSTRING(s, 1, 2)", "SUBSTR(s, 1, 2)", "s"),
        ("SUBSTRING(s FROM 1 FOR 2)", "SUBSTRING(s, 1, 2)", "s"),
    ] {
        let sql =
            format!("SELECT {other} AS x, count(*) AS n FROM @t GROUP BY ROLLUP({key}, {column})");
        assert_eq!(
            refusals("postgres", &sql).first().map(|r| r.0),
            Some("sql_ungrouped"),
            "{sql}"
        );
    }
}

#[test]
fn a_window_can_partition_a_total_as_if_its_key_were_present() {
    for (part, needed) in [
        ("id <> 0", true),
        ("CASE WHEN id IS NULL THEN 1 ELSE 0 END", true),
        ("GROUPING(id)", false),
        ("id", false),
    ] {
        let sql = format!(
            "SELECT id, count(*) AS n, count(*) OVER (PARTITION BY {part}) AS p FROM @t GROUP BY id WITH ROLLUP"
        );
        let found = premises("mysql", &sql);
        let about = "a partition expression over a key";
        assert_eq!(
            found.contains(&("rollup_values", about.to_owned())),
            needed,
            "{sql}: {found:?}"
        );
    }
}

/// DuckDB 2.0.1 takes a key in two spellings for two keys, each NULL where the other one groups, and
/// PostgreSQL 18.7 one that two outputs show.
#[test]
fn a_key_of_several_sets_is_written_alike_in_each() {
    let refused = |dialect: &str, items: &str, first: &str, second: &str| {
        let sql = format!(
            "SELECT {items}, count(*) AS n FROM @t t GROUP BY GROUPING SETS (({first}), ({second}, id))"
        );
        match refusals(dialect, &sql).as_slice() {
            [] => false,
            [("sql_ungrouped", place)] if place == second => true,
            refused => panic!("{refused:?}: {sql}"),
        }
    };
    for (item, first, second, duckdb) in [
        ("a AS k", "a", "t.a", true),
        ("a AS k", "a", "k", true),
        ("a AS k", "t.a", "1", true),
        ("a AS k", "k", "1", true),
        ("a + 1 AS k", "a + 1", "t.a + 1", true),
        ("a + 1 AS k", "a + 1", "k", true),
        ("a AS k", "a", "A", false),
        ("a AS k", "a", "\"a\"", false),
        ("a AS k", "t.a", "T.a", false),
        ("a AS k", "k", "k", false),
        ("a AS k", "1", "1", false),
        ("a + 1 AS k", "a + 1", "(A) + 1", false),
    ] {
        assert_eq!(refused("duckdb", item, first, second), duckdb, "{second}");
        assert!(!refused("postgres", item, first, second), "{second}");
    }
    for (items, first, second, postgres) in [
        ("a AS k, a AS m", "1", "2", true),
        ("a AS k, a AS m", "k", "m", true),
        ("a AS k, a AS m", "t.a", "m", true),
        ("a + 1 AS k, a + 1 AS m", "a + 1", "2", true),
        // The key is the first output that shows it.
        ("a AS k, a AS m", "a", "t.a", false),
        ("a AS k, a AS m", "t.a", "k", false),
        ("a AS k, a AS m", "1", "k", false),
        ("a + 1 AS k, a + 1 AS m", "a + 1", "1", false),
        // PostgreSQL leaves out a cast that changes nothing, and then the first output is another one.
        ("CAST(a AS BIGINT) AS k, a AS m", "a", "2", true),
        ("CAST(a AS BIGINT) AS k, a AS m", "a", "t.a", false),
        ("a AS k, CAST(a AS BIGINT) AS m", "a", "1", false),
        ("a AS k, a AS m", "2", "2", false),
        ("a AS k, a AS m", "a", "a", false),
        ("a AS k, sum(a) + 1 AS m", "a", "k", false),
        ("a AS k, coalesce(a, 0) AS m", "a", "1", false),
    ] {
        assert_eq!(
            refused("postgres", items, first, second),
            postgres,
            "{items}: {second}"
        );
    }
    let plain = "SELECT a, id, count(*) AS n FROM @t t GROUP BY t.a, GROUPING SETS ((a, id), ())";
    assert_eq!(refusals("duckdb", plain), [("sql_ungrouped", "a".into())]);
    assert_eq!(refusals("postgres", plain), []);
}
