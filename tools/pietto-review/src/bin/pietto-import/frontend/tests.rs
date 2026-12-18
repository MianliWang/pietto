//! Cross-check bindings and output identity independently of SQL emission.
use super::*;

fn sources() -> Vec<Source> {
    fn source(name: &str, fields: &[(&str, &str, &str, bool)]) -> Source {
        Source {
            name: name.into(),
            namespace: "app".into(),
            relation: name.into(),
            fields: fields
                .iter()
                .map(|&(column, logical, storage, nullable)| Field {
                    column: column.into(),
                    name: logical.into(),
                    storage: storage.into(),
                    decimal: None,
                    nullable,
                })
                .collect(),
        }
    }
    // Contract order differs from the FROM and JOIN order.
    vec![
        source(
            "orders",
            &[
                ("id", "id", "pg_int8", false),
                ("customer_id", "buyer", "pg_int8", true),
                ("qty", "units", "pg_int4", true),
            ],
        ),
        source(
            "customers",
            &[
                ("id", "id", "pg_int8", false),
                ("age", "age", "pg_int2", true),
            ],
        ),
        source(
            "lines",
            &[
                ("id", "id", "pg_int8", false),
                ("order_id", "order_id", "pg_int8", false),
            ],
        ),
    ]
}

fn translate_pg(sql: &str) -> Result<Candidate, &'static str> {
    translate(sql, &sources(), "report", "warehouse")
}

fn projection(sql: &str) -> Vec<(String, String, bool)> {
    parsed(sql, "postgres", |statements| {
        let [Statement::Query(q)] = statements else {
            panic!("expected one query")
        };
        let b = block(q, &sources(), "warehouse", &[], "report", &[])?;
        Ok(b.fields
            .into_iter()
            .map(|f| (f.column, f.storage, f.nullable))
            .collect())
    })
    .unwrap()
}

#[test]
fn postgres_checks_column_and_relation_heads_without_restricting_suffixes() {
    for q in [
        r#"SELECT select.id FROM app.orders AS "select""#,
        r#"SELECT "analyse".id FROM app.orders AS analyse"#,
        r#"WITH isnull AS (SELECT id FROM app.orders) SELECT id FROM "isnull""#,
        r#"WITH "select" AS (SELECT id FROM app.orders) SELECT id FROM select"#,
        "SELECT id AS analyse FROM app.orders ORDER BY analyse",
    ] {
        assert_eq!(translate_pg(q).unwrap_err(), "sql_identifier", "{q}");
    }
    let mut inputs = sources();
    inputs[0].namespace = "order".into();
    inputs[0].relation = "select".into();
    inputs[0].fields[0].column = "select".into();
    let convert = |sql| translate(sql, &inputs, "report", "warehouse");
    for q in [
        "SELECT id FROM order.select",
        r#"SELECT select AS n FROM "order".select"#,
        r#"SELECT qty FROM "order".select WHERE select = 1"#,
    ] {
        assert_eq!(convert(q).unwrap_err(), "sql_identifier", "{q}");
    }
    let q = r#"SELECT "order".select AS select FROM "order".select AS "order" WHERE "select" = 1"#;
    assert!(convert(q).unwrap().text.contains("select = id"));
}

#[test]
fn postgres_postfix_null_test_cannot_be_reinterpreted_as_an_alias() {
    // Only projection aliases can reach this veto on the current PG subset.
    for word in PG_NEEDS_AS.split_ascii_whitespace() {
        assert!(relation_alias(&Ident::new(word)).is_err(), "{word}");
    }
    for q in [
        "SELECT qty ISNULL FROM app.orders",
        "SELECT qty /* 中文 */ isnull FROM app.orders",
        "SELECT qty year FROM app.orders",
        "WITH r AS (SELECT qty isnull FROM app.orders) SELECT r.isnull FROM r",
    ] {
        assert_eq!(inspect(q, "postgres"), Ok(1));
        assert_eq!(translate_pg(q).unwrap_err(), "sql_unsupported", "{q}");
    }
    for alias in ["AS ISNULL", "AS /* 中文 */ isnull", r#""isnull""#] {
        let q = format!("SELECT qty {alias} FROM app.orders");
        assert!(translate_pg(&q).unwrap().text.contains("isnull = units"));
    }
    assert!(translate_pg("SELECT qty AS year FROM app.orders").is_ok());
    assert!(translate_pg("SELECT qty total FROM app.orders").is_ok());
}

#[test]
fn postgres_requires_a_separator_between_integer_and_word() {
    let q = |s| format!("SELECT qty FROM app.orders WHERE qty=2{s}AND id=1");
    assert_eq!(inspect(&q(""), "postgres"), Ok(1));
    assert_eq!(translate_pg(&q("")).unwrap_err(), "sql_syntax");
    for sep in [" ", "\t", "\u{b}", "/* 中文 */", "-- 中文\u{2028}\n"] {
        assert!(translate_pg(&q(sep)).is_ok(), "{sep:?}");
    }
    assert!(translate_pg("SELECT qty AS total\u{2028} FROM app.orders").is_err());
}

#[test]
fn joins_keep_authored_order_predicates_and_null_extension() {
    let sql = "SELECT c.id, o.id AS order_id, l.id AS line_id FROM app.customers c
        LEFT JOIN app.orders o ON c.id = o.customer_id AND o.id = c.id
        INNER JOIN app.lines l ON l.order_id = o.id
        WHERE (o.qty >= 3 AND c.age <= 4) AND l.id IS NOT NULL";
    let c = translate_pg(sql).unwrap();
    assert_eq!(c.source_index, 1);
    let bindings: Vec<_> = c
        .bindings
        .iter()
        .map(|b| {
            (
                b.source_index,
                b.qualifier.as_str(),
                b.name.as_str(),
                b.join,
            )
        })
        .collect();
    assert_eq!(
        bindings,
        [
            (1, "c", "c", None),
            (0, "o", "o", Some("left")),
            (2, "l", "l", Some("inner"))
        ]
    );
    assert!(c.text.ends_with(
        "query report:
    let c = customers
    from c
    let o = orders
    left join o on c.id == o.buyer and o.id == c.id
    let l = lines
    inner join l on l.order_id == o.id
    where o.units >= 3 and c.age <= 4 and l.id is not None
    select:
        id = c.id
        order_id = o.id
        line_id = l.id
"
    ));
    let cols = projection(sql);
    assert!(!cols[0].2 && cols[1].2 && !cols[2].2);
}

#[test]
fn self_join_occurrences_do_not_share_field_identity() {
    let sql = "SELECT a.id, b.id AS peer FROM app.customers a LEFT OUTER JOIN app.customers b ON b.id = a.id WHERE b.age IS NULL ORDER BY peer DESC NULLS FIRST";
    let c = translate_pg(sql).unwrap();
    assert_eq!(c.bindings[0].source_index, c.bindings[1].source_index);
    assert_ne!(c.bindings[0].name, c.bindings[1].name);
    assert!(
        c.text
            .contains("left join b on b.id == a.id\n    where b.age is None")
    );
    assert!(c.text.ends_with("    order by b.id desc\n"));
    let grouped = "SELECT a.id, COUNT(*) AS n FROM app.customers a JOIN app.customers b ON a.id=b.id GROUP BY ";
    assert!(translate_pg(&format!("{grouped}a.id")).is_ok());
    assert!(translate_pg(&format!("{grouped}b.id")).is_err());
}

#[test]
fn no_guessing_column_ownership_or_moving_an_on_filter() {
    for sql in [
        "SELECT id FROM app.orders o JOIN app.customers c ON o.customer_id=c.id",
        "SELECT orders.id FROM app.orders o JOIN app.customers c ON o.customer_id=c.id",
        "SELECT o.id FROM app.orders o JOIN app.customers o ON o.id=o.id",
        "SELECT o.id FROM app.orders o JOIN app.customers c ON o.id=o.customer_id",
        "SELECT o.id FROM app.orders o LEFT JOIN app.customers c ON c.id=o.id AND c.age>1",
        "SELECT o.id FROM app.orders o JOIN app.customers c ON c.id=other.id",
        "SELECT o.id FROM app.orders o JOIN app.customers c ON c.id!=o.id",
        "SELECT o.id FROM app.orders o RIGHT JOIN app.customers c ON c.id=o.id",
        "SELECT o.id FROM app.orders o JOIN app.customers c USING(id)",
        "SELECT o.id FROM app.orders o JOIN app.customers c ON c.id=o.id OR c.age=o.qty",
        "SELECT o.id FROM app.orders o JOIN app.customers c ON l.id=o.id JOIN app.lines l ON l.id=o.id",
        "SELECT o.id,c.id FROM app.orders o JOIN app.customers c ON c.id=o.customer_id",
    ] {
        assert!(translate_pg(sql).is_err(), "{sql}");
    }
}

#[test]
fn filters_keep_column_identity_on_both_sides_of_a_left_join() {
    let sql = "SELECT o.id FROM app.orders o LEFT JOIN app.customers c ON c.id=o.id
        WHERE (c.age>1 OR o.qty IS NULL) AND (-2 <= o.qty OR c.id IS NOT NULL)";
    let c = translate_pg(sql).unwrap();
    assert!(c.text.contains("left join c on c.id == o.id\n    where (c.age > 1 or o.units is None) and (-2 <= o.units or c.id is not None)\n"));
    let c = translate_pg("SELECT qty FROM app.orders WHERE qty=5 OR (qty<0 AND id<3)").unwrap();
    assert!(
        c.text
            .contains("where units == 5 or (units < 0 and id < 3)")
    );
}

#[test]
fn aggregates_preserve_postgres_width_and_count_only_non_null_arguments() {
    let sql = "SELECT COUNT(*), COUNT(id) AS ids, COUNT(qty) AS known, SUM(qty), MIN(qty), MAX(qty) FROM app.orders";
    let c = translate_pg(sql).unwrap();
    assert!(
        c.text
            .contains("count = count()\n        ids = count(id)\n        known = count(units)")
    );
    let fields = projection(sql);
    let actual: Vec<_> = fields
        .iter()
        .map(|(n, t, null)| (n.as_str(), t.as_str(), *null))
        .collect();
    assert_eq!(
        actual,
        [
            ("count", "pg_int8", false),
            ("ids", "pg_int8", false),
            ("known", "pg_int8", false),
            ("sum", "pg_int8", true),
            ("min", "pg_int4", true),
            ("max", "pg_int4", true)
        ]
    );
    assert_eq!(
        projection("SELECT SUM(age) FROM app.customers")[0].1,
        "pg_int8"
    );
    for q in [
        "SELECT SUM(id) FROM app.orders",
        "SELECT COUNT(DISTINCT qty) FROM app.orders",
        "SELECT SUM(qty+1) FROM app.orders",
        "SELECT AVG(qty) FROM app.orders",
        "SELECT COUNT(2) FROM app.orders",
        "SELECT count(qty) FILTER (WHERE qty > 0) FROM app.orders",
    ] {
        assert!(translate_pg(q).is_err(), "{q}");
    }
}

#[test]
fn cte_names_follow_position_and_hide_the_inner_labels() {
    let input = "WITH r(k, v) AS (SELECT customer_id AS old, qty AS price FROM app.orders)";
    let c = translate_pg(&format!("{input} SELECT v, k FROM r")).unwrap();
    assert!(c.text.contains("k = buyer\n            v = units"));
    assert!(translate_pg(&format!("{input} SELECT old FROM r")).is_err());
    for list in ["k", "k,v,w", "k,K", "k,select"] {
        assert!(
            translate_pg(&format!(
                "WITH r({list}) AS (SELECT id, qty FROM app.orders) SELECT k FROM r"
            ))
            .is_err(),
            "{list}"
        );
    }
}

#[test]
fn typed_integer_filters_and_sum_do_not_imply_general_cast_elision() {
    for ty in ["pg_catalog.int8", "BIGINT", r#""pg_catalog"."int8""#] {
        let q = format!(
            "SELECT CAST(SUM(CAST(id AS {ty})) AS {ty}) AS total FROM app.orders WHERE CAST(-12 AS {ty}) < id"
        );
        let c = translate_pg(&q).unwrap();
        assert!(c.text.contains("where -12 < id"));
        assert!(c.text.contains("total = sum(id)"));
        assert_eq!(projection(&q), [("total".into(), "pg_int8".into(), true)]);
    }
    for e in [
        "CAST(0 AS foo.int8)",
        "CAST(0 AS pg_catalog.int4)",
        "CAST(1.2 AS BIGINT)",
        "CAST(9223372036854775808 AS BIGINT)",
        "TRY_CAST(1 AS BIGINT)",
        "CAST(qty AS BIGINT)",
    ] {
        assert!(
            translate_pg(&format!("SELECT id FROM app.orders WHERE id > {e}")).is_err(),
            "{e}"
        );
    }
    for e in [
        "SUM(CAST(qty AS BIGINT))",
        "CAST(SUM(id) AS BIGINT)",
        "CAST(COUNT(CAST(id AS BIGINT)) AS BIGINT)",
        "CAST(SUM(CAST(id AS BIGINT)) AS INT)",
        "CAST(SUM(DISTINCT CAST(id AS BIGINT)) AS BIGINT)",
    ] {
        assert!(
            translate_pg(&format!("SELECT {e} AS t FROM app.orders")).is_err(),
            "{e}"
        );
    }
}

#[test]
fn positions_resolve_in_projection_order_and_count_cannot_be_null() {
    let s = "SELECT COUNT(1) AS n, qty AS x FROM app.orders GROUP BY 2";
    let translated = translate_pg(&format!("{s} ORDER BY 1 DESC NULLS LAST, 2")).unwrap();
    assert!(translated.text.contains("group by units\n"));
    assert!(translated.text.contains("n = count()"));
    assert!(translated.text.ends_with("order by n desc, x asc\n"));
    for pos in ["0", "-1", "1.0", "3", "9999999999999999999999999", "1+1"] {
        assert!(translate_pg(&format!("{s} ORDER BY {pos}")).is_err());
        assert!(translate_pg(&format!("SELECT qty FROM app.orders GROUP BY {pos}")).is_err());
    }
    assert!(translate_pg("SELECT COUNT(1) AS n FROM app.orders GROUP BY 1").is_err());
    assert!(translate_pg(&format!("{s} ORDER BY 2 DESC NULLS LAST")).is_err());
}

#[test]
fn order_by_uses_visible_labels_and_only_native_null_placement() {
    let s = "SELECT qty FROM app.orders WHERE qty > 1 AND qty < 4 ORDER BY qty";
    let c = translate_pg(s).unwrap();
    assert!(c.text.contains("where units > 1 and units < 4"));
    assert!(c.text.ends_with("order by orders.units asc\n"));
    assert!(translate_pg(&format!("{s} ASC NULLS LAST")).is_ok());
    assert!(translate_pg(&format!("{s} DESC NULLS FIRST")).is_ok());
    let grouped = "SELECT qty, count(*) AS n FROM app.orders GROUP BY qty ORDER BY n DESC, qty ASC NULLS LAST";
    assert!(
        translate_pg(grouped)
            .unwrap()
            .text
            .ends_with("order by n desc, qty asc\n")
    );
    for suffix in [
        " ASC NULLS FIRST",
        " DESC NULLS LAST",
        " USING >",
        " + 1",
        ", id",
    ] {
        assert!(translate_pg(&format!("{s}{suffix}")).is_err());
    }
    for key in ["where", "all"] {
        let sql = format!("SELECT qty AS \"{key}\" FROM app.orders ORDER BY ");
        assert!(translate_pg(&format!("{sql}{key}")).is_err());
        assert!(translate_pg(&format!("{sql}\"{key}\"")).is_ok());
    }
}

#[test]
fn one_physical_source_cannot_hide_a_dbt_self_join_through_a_cte() {
    let sql = "WITH r AS (SELECT id FROM app.orders) SELECT a.id, b.id AS peer FROM r a LEFT JOIN r b ON a.id = b.id";
    let input = sources();
    assert_eq!(translate_pg(sql).unwrap().bindings.len(), 1);
    assert_eq!(
        super::translate_pg(sql, &input, "report", "warehouse", true, &[]).unwrap_err(),
        "dbt_dependency"
    );
}
