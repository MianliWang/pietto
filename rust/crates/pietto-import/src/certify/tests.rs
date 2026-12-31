mod subtotals;

use super::*;
use crate::convert::{Field, WhyLeftOut};
use crate::map::{convert, convert_from};

fn sources() -> Vec<Source> {
    let field = |name: &str, storage: &str, decimal| Field {
        name: name.into(),
        column: name.into(),
        storage: storage.into(),
        decimal,
        nullable: name.ends_with("_n"),
        collation: None,
        labels: Vec::new(),
    };
    let source = |name: &str, key: &str| Source {
        name: name.into(),
        namespace: "app".into(),
        relation: name.into(),
        fields: vec![
            field(key, "my_bigint", None),
            field(&format!("{key}_day"), "my_date", None),
            field(&format!("{key}_text_n"), "my_varchar", None),
            field(&format!("{key}_price"), "my_decimal", Some((12, 2))),
        ],
        left_out: Some(Vec::new()),
    };
    vec![source("parts", "p"), source("lots", "q")]
}

const REPORT: &str =
    "SELECT p, year(p_day) AS y, avg(q_price) AS mean, min(q_text_n) AS low, count(DISTINCT q) AS n
FROM app.parts, app.lots
WHERE p = q AND p_day < DATE '1996-01-31' + INTERVAL 1 MONTH AND (p > 3 OR q_text_n LIKE 'a!%')
GROUP BY p, year(p_day)
HAVING sum(q_price) > 1.5
ORDER BY n DESC, low
LIMIT 7";

/// The module of [`REPORT`] and its certificates.
fn converted(sql: &str) -> (String, Vec<Certificate>) {
    let made = convert(sql, &sources(), "report", "mysql", "app", &[], &[]);
    let made = made.unwrap_or_else(|refused| panic!("{:?}: {sql}", refused.refusals));
    (made.text, made.certificates)
}

fn checked(sql: &str, module: &str, certificates: &[Certificate]) -> Located<()> {
    let sources = sources();
    check(&original(sql, &sources, None), module, certificates).map(drop)
}

#[test]
fn a_group_sort_checks_the_aggregate_that_no_output_shows() {
    let sql = "SELECT p FROM app.parts GROUP BY p ORDER BY max(p_price) DESC, p LIMIT 3";
    let (module, certificates) = converted(sql);
    assert_eq!(checked(sql, &module, &certificates), Ok(()), "{module}");
    // The expression and all the certificates still occupy the same places.
    let changed = module.replace("max(p_price)", "min(p_price)");
    assert_eq!(
        checked(sql, &changed, &certificates).unwrap_err().word,
        MISMATCH
    );
}

fn original<'a>(sql: &'a str, sources: &'a [Source], project: Option<&'a Project>) -> Original<'a> {
    Original {
        sql,
        dialect: "mysql",
        database: "app",
        query: "report",
        sources,
        tables: &[],
        keys: &[],
        parameters: &[],
        project,
        stored: true,
        bytes: false,
        translated: false,
    }
}

/// MySQL computes with an unsigned column or a YEAR otherwise than Pietto does with its Int, so a
/// query only passes one on.
#[test]
fn an_integer_that_mysql_computes_with_in_its_own_way_is_passed_on() {
    for (storage, computed) in [
        ("my_bigint", true),
        ("my_tinyint", true),
        ("my_mediumint", true),
        ("my_utinyint", false),
        ("my_usmallint", false),
        ("my_umediumint", false),
        ("my_uint", false),
        ("my_ubigint", false),
        ("my_year", false),
    ] {
        let mut sources = sources();
        sources[0].fields[0].storage = storage.into();
        let taken = |sql: &str| {
            let made = convert(sql, &sources, "report", "mysql", "app", &[], &[]);
            made.map(|made| made.text)
        };
        match taken("SELECT p, p_day FROM app.parts") {
            Ok(text) => assert!(text.contains("    p: Int\n"), "{storage}: {text}"),
            Err(refused) => panic!("{storage}: {:?}", refused.refusals),
        }
        for sql in [
            "SELECT p - 6 AS x FROM app.parts",
            "SELECT p_day FROM app.parts WHERE p = 24",
            "SELECT sum(p) AS t FROM app.parts",
        ] {
            assert_eq!(taken(sql).is_ok(), computed, "{storage}: {sql}");
        }
    }
}

#[test]
fn a_changed_module_is_refused() {
    let (module, certificates) = converted(REPORT);
    assert_eq!(checked(REPORT, &module, &certificates), Ok(()));
    for (old, new) in [
        ("p > 3", "p < 3"),
        ("p > 3", "p > 4"),
        ("p > 3", "q > 3"),
        ("1996-02-29", "1996-03-01"),
        ("a!!%", "a!%%"),
        ("sum(lots.q_price)", "max(lots.q_price)"),
        ("> 1.5", "> 1.6"),
        ("count_distinct(", "count("),
        ("n desc, low nulls first", "n desc, low"),
        ("n desc", "n"),
        ("n desc, low nulls first", "low nulls first, n desc"),
        ("limit 7", "limit 8"),
        ("), 6)", "), 5)"),
        ("inner join", "left join"),
        ("parts.p == lots.q", "parts.p == lots.q and parts.p > 0"),
        ("year(", "month("),
        ("group by parts.p, y", "group by y, parts.p"),
        ("group by parts.p, y", "group by rollup(parts.p, y)"),
        ("    where:\n", "    where:\n        parts.p > 0\n"),
        ("p: Int\n", "p: Int | None\n"),
        (
            "p_price: Decimal(12, 2)\n",
            "p_price: Decimal(12, 2)\n    k = unique(p)\n",
        ),
        ("app.parts", "app.lots"),
    ] {
        assert!(module.contains(old), "{old}\n{module}");
        let changed = module.replacen(old, new, 1);
        let refused = checked(REPORT, &changed, &certificates);
        assert_eq!(refused.unwrap_err().word, MISMATCH, "{old} -> {new}");
    }
    // Two labels that change places.
    let changed = (module.replacen("        mean = ", "        other = ", 1))
        .replacen("        n = ", "        mean = ", 1)
        .replacen("        other = ", "        n = ", 1);
    assert!(checked(REPORT, &changed, &certificates).is_err());
}

/// The parser drops the parentheses, so the module and the places are the same without them.
#[test]
fn a_test_within_a_test_is_refused_by_the_checker_too() {
    for (sql, inner) in [
        ("SELECT p FROM app.parts WHERE (p = 3) IN (TRUE)", "(p = 3)"),
        ("SELECT p FROM app.parts WHERE (p > 3) IS NULL", "(p > 3)"),
        (
            "SELECT p FROM app.parts WHERE (p BETWEEN 1 AND 3) = TRUE",
            "(p BETWEEN 1 AND 3)",
        ),
        (
            "SELECT p FROM app.parts WHERE TRUE = (NOT p = 2)",
            "(NOT p = 2)",
        ),
    ] {
        let (module, certificates) = converted(sql);
        assert_eq!(checked(sql, &module, &certificates), Ok(()));
        let open = sql.replace(inner, &format!(" {} ", &inner[1..inner.len() - 1]));
        let refused = checked(&open, &module, &certificates).unwrap_err();
        assert_eq!(refused.word, MISMATCH, "{open}");
    }
}

/// A constant behind an outer JOIN is NULL in some rows, so it takes no label from another output.
#[test]
fn a_constant_behind_an_outer_join_keeps_its_label() {
    for outputs in ["a.k AS x, b.k AS y", "b.k AS x, a.k AS y"] {
        let sql = format!(
            "WITH c AS (SELECT q, 1 AS k FROM app.lots) SELECT {outputs}, p FROM app.parts
LEFT JOIN c AS a ON a.q = p JOIN c AS b ON b.q = p ORDER BY p"
        );
        let (module, certificates) = converted(&sql);
        assert_eq!(checked(&sql, &module, &certificates), Ok(()), "{module}");
    }
}

/// The premises come from the checker's own reading: a certificate without one is refused.
#[test]
fn a_dropped_premise_is_refused() {
    let label = "CASE WHEN p > 1 THEN 'x' ELSE 'X' END";
    for (sql, key) in [
        (
            format!("SELECT DISTINCT {label} AS x FROM app.parts"),
            "text_collation",
        ),
        (
            format!("SELECT {label} AS x, p FROM app.parts ORDER BY x"),
            "text_collation",
        ),
        (
            format!("SELECT {label} AS x FROM app.parts GROUP BY 1"),
            "text_collation",
        ),
        (
            format!("SELECT count(DISTINCT {label}) AS n FROM app.parts"),
            "text_collation",
        ),
        (
            format!("SELECT p FROM app.parts WHERE {label} = 'x'"),
            "text_collation",
        ),
        (
            "SELECT 'a' AS x FROM app.parts UNION SELECT 'A' FROM app.parts".into(),
            "text_collation",
        ),
        (
            "SELECT p_price * p_price * p_price * p_price AS x FROM app.parts".into(),
            "number_range",
        ),
        (
            "SELECT p_price / p AS x FROM app.parts".into(),
            "zero_divisor",
        ),
        (
            "SELECT p_price / p AS x FROM app.parts".into(),
            "quotient_places",
        ),
        (
            "SELECT count(p) OVER (ORDER BY p) AS n FROM app.parts GROUP BY p WITH ROLLUP".into(),
            "rollup_values",
        ),
        (
            "SELECT DISTINCT k AS a, k AS b FROM (SELECT 1 AS k FROM app.parts) x".into(),
            "output_label",
        ),
        (
            "SELECT k AS a, k AS b, rank() OVER (ORDER BY p) AS r FROM (SELECT 1 AS k, p FROM app.parts) x"
                .into(),
            "output_label",
        ),
        (
            "SELECT DISTINCT a, b FROM (SELECT k AS a, k AS b FROM (SELECT 1 AS k FROM app.parts) x) y".into(),
            "output_label",
        ),
    ] {
        let (module, mut certificates) = converted(&sql);
        let before = certificates.iter().map(|c| c.premises.len()).sum::<usize>();
        (certificates.iter_mut()).for_each(|c| c.premises.retain(|p| p.key != key));
        assert!(
            certificates.iter().map(|c| c.premises.len()).sum::<usize>() < before,
            "{sql}"
        );
        assert!(checked(&sql, &module, &certificates).is_err(), "{sql}");
    }
}

/// The module of two integers, over a table that has a day or a real number in their place.
#[test]
fn a_column_of_mysql_changes_what_its_value_rests_on() {
    for (sql, storage, ty, word) in [
        (
            "SELECT nullif(p, p) AS x FROM app.parts",
            "my_date",
            "Date",
            Some(MISMATCH),
        ),
        (
            "SELECT coalesce(p, p) AS x FROM app.parts",
            "my_date",
            "Date",
            None,
        ),
        (
            "SELECT p * p AS x FROM app.parts",
            "my_double",
            "Float",
            Some(MISMATCH),
        ),
        (
            "SELECT p + p AS x FROM app.parts",
            "my_double",
            "Float",
            None,
        ),
    ] {
        let (module, certificates) = converted(sql);
        let mut sources = sources();
        sources[0].fields[0].storage = storage.into();
        let module = module.replace("    p: Int\n", &format!("    p: {ty}\n"));
        let read = check(&original(sql, &sources, None), &module, &certificates);
        assert_eq!(read.err().map(|refusal| refusal.word), word, "{sql}");
    }
}

/// The name of a column in the letters that MySQL shows, which are those of the query that it merges.
#[test]
fn a_label_has_the_letters_of_the_merged_query() {
    let (module, certificates) = converted("SELECT p FROM (SELECT p FROM app.parts) x");
    for (sql, word) in [
        ("SELECT P FROM (SELECT p FROM app.parts) x", None),
        ("SELECT p FROM (SELECT P FROM app.parts) x", Some(MISMATCH)),
    ] {
        let read = checked(sql, &module, &certificates);
        assert_eq!(read.err().map(|refusal| refusal.word), word, "{sql}");
    }
}

/// SQLite gives a column of a query below the letters that this one writes, and the user those of the
/// table.
#[test]
fn a_label_of_sqlite_has_the_letters_of_the_block() {
    let sources = [sales("sqlite")];
    let sql = "SELECT n FROM (SELECT N FROM sales) x";
    let from = Original {
        dialect: "sqlite",
        database: "main",
        ..original(sql, &sources, None)
    };
    let made = convert_from(&from).unwrap();
    assert!(made.text.contains("        N = n\n"), "{}", made.text);
    assert!(made.text.ends_with("        N\n"), "{}", made.text);
    assert!(check(&from, &made.text, &made.certificates).is_ok());
    let changed = made.text.replace("N = n", "n = n").replace(" N\n", " n\n");
    let refused = check(&from, &changed, &made.certificates).unwrap_err();
    assert_eq!(refused.word, MISMATCH);
}

/// SQL's NULL over nothing to add, and its 0: the `count` of a number counts rows, and the `round` of a
/// window's total stands inside `coalesce(sum(x), 0)`.
#[test]
fn a_sum_that_can_add_nothing_up_is_certified_in_each_form() {
    let before = "OVER (ORDER BY p ROWS BETWEEN 3 PRECEDING AND 1 PRECEDING)";
    let total = "coalesce(sum(p_price / p), 0)";
    for (sql, value) in [
        (
            "SELECT sum(1) AS n FROM app.parts".into(),
            "n = sum(1) if count() > 0 else None",
        ),
        (
            format!("SELECT p, sum(1.5) {before} AS n FROM app.parts"),
            "if count() window(order by p rows between 3 preceding and 1 preceding) > 0 else None",
        ),
        (
            "SELECT p, coalesce(sum(1 / 3.0) OVER (PARTITION BY p_day), 0) AS n FROM app.parts"
                .into(),
            "n = round(sum(1 / 3.0) window(partition by p_day), 4)",
        ),
        (
            format!("SELECT p, coalesce(sum(1 / 3.0) {before}, 0) * 2 AS n FROM app.parts"),
            "1 preceding), 4) * 2",
        ),
        (
            format!("SELECT p_day, {total} AS n FROM app.parts GROUP BY p_day"),
            "n = round(sum(p_price / p), 6)",
        ),
        (
            format!(
                "SELECT p_day, rank() OVER (ORDER BY {total}) AS n FROM app.parts GROUP BY p_day"
            ),
            "n = rank() window(order by round(sum(p_price / p), 6))",
        ),
        (
            format!(
                "SELECT p_day, max({total}) OVER (PARTITION BY {total}) AS n FROM app.parts GROUP BY p_day"
            ),
            "n = max(round(sum(p_price / p), 6)) window(partition by round(sum(p_price / p), 6))",
        ),
    ] {
        let (module, certificates) = converted(&sql);
        assert!(module.contains(&format!("{value}\n")), "{module}");
        assert!(checked(&sql, &module, &certificates).is_ok(), "{module}");
        for (old, new) in [("count()", "count(1)"), (", 6)", ", 5)"), (", 4)", ", 5)")] {
            let other = module.replacen(old, new, 1);
            let refused = checked(&sql, &other, &certificates).is_err();
            assert_eq!(refused, other != module, "{other}");
        }
    }
}

/// A quotient of a block has no fixed places, and an output of the statement has MySQL's.
#[test]
fn a_rounded_quotient_stands_in_the_outputs_alone() {
    let sql = "SELECT q AS q FROM (SELECT p_price / p AS q FROM app.parts) x";
    let (module, certificates) = converted(sql);
    for (old, new) in [
        ("q = round(q, 6)", "q = q"),
        ("q = p_price / p\n", "q = round(p_price / p, 6)\n"),
    ] {
        assert!(module.contains(old), "{module}");
        let changed = module.replacen(old, new, 1);
        assert!(checked(sql, &changed, &certificates).is_err(), "{new}");
    }
    // The server merges these blocks, and the subquery is a constant beside the window function.
    for (sql, bare) in [
        (
            "SELECT p FROM (SELECT p, p_price / p AS r, (SELECT max(q) FROM app.lots) AS n FROM app.parts) x WHERE r > 1",
            "p_price / p",
        ),
        (
            "SELECT p FROM (SELECT p, p_price / p AS r, CASE WHEN EXISTS (SELECT 1 FROM app.lots WHERE q > 3) THEN 1 ELSE 0 END AS n FROM app.parts) x WHERE r > 1",
            "p_price / p",
        ),
        (
            "SELECT p, CASE WHEN (SELECT avg(q_price) FROM app.lots) > rank() OVER (ORDER BY p) THEN 1 ELSE 0 END AS n FROM app.parts",
            "scalar one_row.avg",
        ),
    ] {
        let (module, certificates) = converted(sql);
        let (changed, moved) = with_round(&module, &certificates, bare, true);
        assert!(checked(sql, &changed, &moved).is_err(), "{changed}");
    }
    // A key without the places of its type is another one.
    let block = "(SELECT p, p_price / p AS q FROM app.parts) x";
    for (sql, old) in [
        (format!("SELECT count(*) AS n FROM {block} GROUP BY q"), "q"),
        (format!("SELECT q * 2 AS r FROM {block} GROUP BY q * 2"), "q * 2"),
        (format!("SELECT count(DISTINCT q) AS n FROM {block}"), "q"),
        (format!("SELECT p FROM {block} ORDER BY q, p"), "q"),
        (
            format!("SELECT p, count(*) OVER (PARTITION BY q) AS n FROM {block}"),
            "q",
        ),
        (
            format!("SELECT p, rank() OVER (ORDER BY q) AS n FROM {block}"),
            "q",
        ),
        (
            format!("SELECT p, max(q) OVER (ORDER BY p) AS n FROM {block}"),
            "q",
        ),
        (
            format!("SELECT p, q * rank() OVER (ORDER BY p) AS n FROM {block}"),
            "q",
        ),
        (
            format!("SELECT p, nullif(rank() OVER (ORDER BY p), q) AS n FROM {block}"),
            "q",
        ),
        (
            format!("SELECT p, max(q) * 2 AS m, rank() OVER (ORDER BY p) AS n FROM {block} GROUP BY p"),
            "max(q)",
        ),
        (
            "SELECT p FROM (SELECT p, p_price / p AS q, rank() OVER (ORDER BY p) AS n FROM app.parts) x WHERE q > 1"
                .into(),
            "p_price / p",
        ),
        (
            "SELECT p FROM (SELECT p, p_price / p AS q, CASE WHEN p IN (SELECT q FROM app.lots) THEN 1 ELSE 0 END AS n FROM app.parts) x WHERE q > 1"
                .into(),
            "p_price / p",
        ),
        (
            "SELECT p, p * (SELECT avg(q_price) FROM app.lots) * rank() OVER (ORDER BY p) AS n FROM app.parts"
                .into(),
            "p * scalar one_row.avg",
        ),
        (
            "SELECT p, sum((SELECT avg(q_price) FROM app.lots)) OVER () * 2 AS n FROM app.parts"
                .into(),
            "sum(scalar one_row.avg) window()",
        ),
        (
            "SELECT p_price, p_price / 3.0 * rank() OVER (ORDER BY p_price) AS n FROM app.parts GROUP BY p_price"
                .into(),
            "p_price / 3.0",
        ),
    ] {
        let (module, certificates) = converted(&sql);
        assert!(checked(&sql, &module, &certificates).is_ok(), "{module}");
        let rounded = format!("round({old}, 6)");
        assert!(module.contains(&rounded), "{module}");
        // Everything else keeps its place.
        for other in [format!("round({old}, 5)"), format!("      {old}    ")] {
            let changed = module.replacen(&rounded, &other, 1);
            assert!(checked(&sql, &changed, &certificates).is_err(), "{changed}");
        }
        let (changed, moved) = with_round(&module, &certificates, old, false);
        assert!(checked(&sql, &changed, &moved).is_err(), "{changed}");
    }
}

/// The module with a `round` around its first `bare`, or without the one that it has there, and
/// its certificates at the places that this gives them.
fn with_round(
    module: &str,
    certificates: &[Certificate],
    bare: &str,
    round: bool,
) -> (String, Vec<Certificate>) {
    let rounded = format!("round({bare}, 6)");
    let (old, new) = match round {
        true => (bare, rounded.as_str()),
        false => (rounded.as_str(), bare),
    };
    let before = module.split_once(old).unwrap().0;
    let line = before.matches('\n').count() + 1;
    let start = before.len() - before.rfind('\n').map_or(0, |n| n + 1) + 1;
    let end = start + old.len();
    // Where `bare` stands, how far it moves, and what follows it.
    let (first, last) = match round {
        true => (start, end),
        false => (start + 6, end - 4),
    };
    let moved = |column: usize, by: usize| if round { column + by } else { column - by };
    let mut all = certificates.to_vec();
    for ((from, a), (to, b)) in all.iter_mut().map(|c| &mut c.pietto) {
        let inside = (*from, *to) == (line, line) && *a >= first && *b <= last;
        for (at, column) in [(from, a), (to, b)] {
            if *at == line && inside {
                *column = moved(*column, 6);
            } else if *at == line && *column >= end {
                *column = moved(*column, 10);
            }
        }
    }
    (module.replacen(old, new, 1), all)
}

#[test]
fn a_changed_certificate_is_refused() {
    let (module, certificates) = converted(REPORT);
    for index in 0..certificates.len() {
        let mut fewer = certificates.clone();
        let dropped = fewer.remove(index);
        assert!(checked(REPORT, &module, &fewer).is_err(), "{dropped:?}");
        let mut twice = certificates.clone();
        twice.push(dropped);
        assert!(checked(REPORT, &module, &twice).is_err());
        let changed = |change: fn(&mut Certificate)| {
            let mut all = certificates.clone();
            change(&mut all[index]);
            (all != certificates).then(|| checked(REPORT, &module, &all))
        };
        for refused in [
            changed(|c| c.pietto.1.1 += 1),
            changed(|c| c.pietto.0.0 += 1),
            changed(|c| c.sql.end.column += 1),
            changed(|c| c.rule = "M99"),
            changed(|c| drop(c.premises.pop())),
        ] {
            assert!(
                refused.is_none_or(|r| r.is_err()),
                "{:?}",
                certificates[index]
            );
        }
    }
}

#[test]
fn a_day_moves_by_steps_as_by_arithmetic() {
    for (sql, wanted) in [
        ("DATE '1998-12-01' - INTERVAL 90 DAY", "1998-09-02"),
        ("DATE '1996-01-31' + INTERVAL 1 MONTH", "1996-02-29"),
        ("DATE '1900-03-31' - INTERVAL 1 MONTH", "1900-02-28"),
        (
            "DATE '1996-02-29' + INTERVAL 1 YEAR - INTERVAL 1 DAY",
            "1997-02-27",
        ),
        ("DATE '1999-12-31' + INTERVAL 1 DAY", "2000-01-01"),
        ("DATE '2000-03-01' - INTERVAL 1 DAY", "2000-02-29"),
        ("DATE '2000-01-01' - INTERVAL 13 MONTH", "1998-12-01"),
    ] {
        let sql = format!("SELECT p FROM app.parts WHERE p_day <> {sql}");
        let (module, _) = converted(&sql);
        assert!(
            module.contains(&format!("p_day != \"{wanted}\"")),
            "{module}"
        );
    }
}

/// `*` lists the tables in the order of the FROM, which the joins of a comma list do not keep.
#[test]
fn a_star_is_every_column_in_the_order_of_the_from() {
    let sql = "WITH a AS (SELECT p, p_day FROM app.parts), b AS (SELECT q, q_price FROM app.lots),
c AS (SELECT p AS k, p_price FROM app.parts)
SELECT * FROM a, b, c WHERE b.q = c.k AND c.k = a.p";
    let (module, certificates) = converted(sql);
    let written = "    from a
    inner join c on c.k == a.p
    inner join b on b.q == c.k
    select:
        p = a.p
        p_day = a.p_day
        q = b.q
        q_price = b.q_price
        k = c.k
        p_price = c.p_price
";
    assert!(module.ends_with(written), "{module}");
    assert_eq!(checked(sql, &module, &certificates), Ok(()));
    for (old, new) in [
        ("        p_day = a.p_day\n", ""),
        ("        q = b.q\n", "        q = c.k\n"),
        ("        q = b.q\n", "        q = b.q_price\n"),
        (
            "        p = a.p\n        p_day = a.p_day\n",
            "        p_day = a.p_day\n        p = a.p\n",
        ),
    ] {
        assert!(module.contains(old), "{old}");
        let changed = module.replacen(old, new, 1);
        assert!(checked(sql, &changed, &certificates).is_err(), "{old}");
    }
    let (module, _) = converted(&sql.replace("SELECT * FROM", "SELECT c.*, q FROM"));
    let written = "        k = c.k\n        p_price = c.p_price\n        q = b.q\n";
    assert!(module.ends_with(written), "{module}");
}

/// One table of `dialect` with a column of each kind.
fn sales(dialect: &str) -> Source {
    let (namespace, kinds) = match dialect {
        "sqlite" => (
            "main",
            [
                "sqlite_integer",
                "sqlite_decimal_real",
                "sqlite_real",
                "sqlite_text",
                "sqlite_date_text",
                "sqlite_timestamp_text_us",
                "sqlite_bool01",
            ],
        ),
        _ => (
            "arrow",
            [
                "arrow_int64",
                "arrow_decimal128",
                "arrow_float64",
                "arrow_string",
                "arrow_date32",
                "arrow_timestamp_us",
                "arrow_bool",
            ],
        ),
    };
    let names = ["n", "price", "rate", "item", "day", "at", "open"];
    let field = |(name, storage): (&str, &str)| Field {
        name: name.into(),
        column: name.into(),
        storage: storage.into(),
        decimal: (name == "price").then_some((12, 2)),
        nullable: false,
        collation: None,
        labels: Vec::new(),
    };
    Source {
        name: "sales".into(),
        namespace: namespace.into(),
        relation: "sales".into(),
        fields: names.into_iter().zip(kinds).map(field).collect(),
        left_out: Some(Vec::new()),
    }
}

#[test]
fn a_number_that_can_leave_its_range_needs_the_premise_at_its_own_node() {
    for (dialect, sql, ranges) in [
        ("sqlite", "SELECT -n AS neg, n / -1 AS q FROM sales", 2),
        (
            "sqlite",
            "SELECT CASE WHEN n > 1 THEN n ELSE price END AS a, coalesce(n, price) AS b, \
             rate * price AS c, n / rate AS d FROM sales",
            4,
        ),
        ("sqlite", "SELECT sum(rate) + 1 AS a FROM sales", 2),
        (
            "sqlite",
            "SELECT n FROM sales WHERE n > price / 2 OR price / 2 IN (n, 3) \
             OR n BETWEEN price AND price / 2 OR nullif(price / 2, n) > 1 \
             OR CASE n WHEN price / 2 THEN 1 ELSE 2 END = 1 OR n < price * price",
            6,
        ),
        (
            "sqlite",
            "SELECT a.n FROM sales a JOIN (SELECT n, avg(price) AS q, sum(price) AS s \
             FROM sales GROUP BY n) b ON a.n = b.q AND a.n = b.s",
            3,
        ),
        (
            "duckdb",
            "SELECT -sum(n) AS a, abs(sum(n)) AS b, sum(n) // -1 AS c, avg(rate) AS d FROM sales",
            7,
        ),
    ] {
        let sources = [sales(dialect)];
        let from = Original {
            dialect,
            database: if dialect == "sqlite" { "main" } else { "arrow" },
            ..original(sql, &sources, None)
        };
        let made = convert_from(&from).unwrap();
        assert!(check(&from, &made.text, &made.certificates).is_ok());
        let mut found = 0;
        for (at, certificate) in made.certificates.iter().enumerate() {
            for premise in &certificate.premises {
                if !premise.key.ends_with("_range") {
                    continue;
                }
                let mut fewer = made.certificates.clone();
                fewer[at].premises.retain(|p| p != premise);
                let refused = check(&from, &made.text, &fewer).unwrap_err();
                assert_eq!(refused.word, MISMATCH);
                assert_eq!(refused.span, Some(certificate.sql), "{sql}");
                found += 1;
            }
        }
        assert_eq!(found, ranges, "{sql}");
    }
}

#[test]
fn a_changed_form_of_duckdb_or_sqlite_is_refused() {
    for (dialect, sql, changes) in [
        (
            "sqlite",
            "SELECT strftime('%Y', day) AS y, strftime('%m', day) AS m, n / 2 AS half, \
             CAST(strftime('%d', day) AS INT) AS d, coalesce(price, 0.5) * rate AS p FROM sales \
             WHERE day < date('1996-01-31', '+1 month') AND item LIKE 'Ab|%%' ESCAPE '|' \
             AND open = 1 AND at >= '1996-03-02' AND price > 0.5 + 0.25",
            &[
                ("1996-03-02\"\n", "1996-02-29\"\n"),
                ("Text(year(day))", "Text(month(day))"),
                ("+ 100)", "+ 10)"),
                (", 2, 2)", ", 1, 2)"),
                ("d = day(day)", "d = month(day)"),
                ("lower(item)", "item"),
                ("ab!%%", "Ab!%%"),
                ("ab!%%", "ab%%"),
                ("open == True", "open == False"),
                ("at >= ", "at > "),
                ("Float(coalesce(price, 0.5))", "coalesce(price, 0.5)"),
                ("n / 2", "Float(n) / 2"),
                ("0.5 + 0.25", "0.75"),
            ][..],
        ),
        (
            "duckdb",
            "SELECT sum(price) AS a, coalesce(sum(rate), 0) AS b FROM sales",
            &[
                (" if count(price) > 0 else None", ""),
                ("count(price) > 0", "count(price) > 1"),
                ("count(price) > 0", "count(rate) > 0"),
                ("else None", "else 0"),
                (
                    "b = sum(rate)",
                    "b = sum(rate) if count(rate) > 0 else None",
                ),
            ][..],
        ),
        (
            "duckdb",
            "SELECT price / n AS a, n // 2 AS b, n / rate AS c, \
             CASE WHEN n > 1 THEN rate ELSE price END AS d, sum(price) OVER (ORDER BY n) AS e \
             FROM sales WHERE item LIKE 'Ab%'",
            &[
                ("Float(price) / Float(n)", "price / n"),
                ("Float(price) / Float(n)", "Float(price) / Float(n + 1)"),
                ("b = n / 2", "b = Float(n) / 2"),
                ("else Float(price)", "else Float(n)"),
                ("sum(price)", "sum(Float(price))"),
                ("\"Ab%\"", "\"ab%\""),
            ][..],
        ),
    ] {
        let sources = [sales(dialect)];
        let database = sources[0].namespace.clone();
        let made = convert(sql, &sources, "report", dialect, &database, &[], &[]);
        let made = made.unwrap_or_else(|refused| panic!("{:?}: {sql}", refused.refusals));
        let checked = |module: &str, certificates: &[Certificate]| {
            let from = Original {
                sql,
                dialect,
                database: &database,
                query: "report",
                sources: &sources,
                tables: &[],
                keys: &[],
                parameters: &[],
                project: None,
                stored: true,
                bytes: false,
                translated: false,
            };
            check(&from, module, certificates).map(drop)
        };
        for (old, new) in changes {
            assert!(made.text.contains(old), "{old}\n{}", made.text);
            let changed = made.text.replacen(old, new, 1);
            let refused = checked(&changed, &made.certificates);
            assert_eq!(refused.unwrap_err().word, MISMATCH, "{old} -> {new}");
        }
        for (index, certificate) in made.certificates.iter().enumerate() {
            for premise in 0..certificate.premises.len() {
                let mut fewer = made.certificates.clone();
                fewer[index].premises.remove(premise);
                assert!(checked(&made.text, &fewer).is_err(), "{certificate:?}");
            }
        }
    }
}

#[test]
fn a_constant_that_sqlite_rounds_passes_no_comparison() {
    let sources = [sales("sqlite")];
    // The module of one text beside another text: only the constant or the test differs.
    for (sql, other) in [
        ("price <= 0.06 + 0.02", "price <= 0.06 + 0.01"),
        (
            "price IN (0.07, 0.5)",
            "price IN (0.07, 0.1234567890123456)",
        ),
        ("at < '1996-03-01'", "at > '1996-03-01'"),
        ("n / 2 > 1", "CASE WHEN n > 1 THEN price ELSE n END / 2 > 1"),
        ("rate / n > 1", "coalesce(rate, n - 1) / n > 1"),
    ] {
        let [sql, other] = [sql, other].map(|t| format!("SELECT n FROM sales WHERE {t}"));
        let checked = |sql: &str, made: &crate::map::Converted| {
            let from = Original {
                sql,
                dialect: "sqlite",
                database: "main",
                query: "report",
                sources: &sources,
                tables: &[],
                keys: &[],
                parameters: &[],
                project: None,
                stored: true,
                bytes: false,
                translated: false,
            };
            check(&from, &made.text, &made.certificates).map(drop)
        };
        let made = convert(&sql, &sources, "report", "sqlite", "main", &[], &[]).unwrap();
        assert_eq!(checked(&sql, &made), Ok(()));
        let refused = convert(&other, &sources, "report", "sqlite", "main", &[], &[]);
        assert_ne!(refused.unwrap_err().refusals[0].word, MISMATCH, "{other}");
        assert!(checked(&other, &made).is_err());
    }
}

#[test]
fn a_constant_that_sqlite_rounds_is_told_however_it_is_written() {
    let sources = [sales("sqlite")];
    // Each constant stands for `K`: the first converts, and the second in its place does not.
    // This reader refuses the module that would belong to it, at the part that holds `word`.
    for (form, word, good, bad) in [
        ("price <= K / 3", "price", "0.24", "0.21"),
        ("price = -(K / 3)", "price", "0.24", "0.21"),
        ("price < K / 3", "price", "1.5", "1.0"),
        ("K / 3 IN (price, 2)", "price", "0.24", "0.21"),
        ("price IN (0.5, K / 3)", "price", "0.24", "0.21"),
        ("price BETWEEN K / 3 AND 5", "price", "0.24", "0.21"),
        ("1 >= K / 3", "1 >=", "0.24", "0.21"),
        ("price <= abs(K + 0.01)", "price", "0.02", "0.06"),
        ("price <= coalesce(K + 0.01, 1)", "price", "0.02", "0.06"),
        (
            "price = coalesce(nullif(n, 1), K + 0.01)",
            "price",
            "0.02",
            "0.06",
        ),
        ("price = max(K + 0.01) OVER ()", "price", "0.02", "0.06"),
        ("price <= nullif(K + 0.01, 1)", "nullif(", "0.02", "0.06"),
        (
            "price <= CASE WHEN open THEN K + 0.01 ELSE 1 END",
            "price",
            "0.02",
            "0.06",
        ),
        (
            "price IN (SELECT K + 0.01 AS k FROM sales)",
            "price",
            "0.02",
            "0.06",
        ),
        ("rate <= K + 0.01", "rate", "0.02", "0.06"),
        // A Float that the constant can give.
        (
            "coalesce(nullif(rate, 1), K + 0.01) <= 0.5",
            "coalesce(",
            "0.02",
            "0.06",
        ),
        (
            "nullif(coalesce(nullif(rate, 1), K / 3), 0.5) IS NULL",
            "coalesce(",
            "0.24",
            "0.21",
        ),
        (
            "CASE WHEN open THEN K WHEN n > 1 THEN 0.5 ELSE rate END <= 0.5",
            "CASE",
            "0.1234567890123456",
            "0.1234567890123456789",
        ),
        (
            "price <= K",
            "price",
            "0.12345678901234",
            "0.1234567890123456",
        ),
        (
            "rate <= K",
            "rate",
            "0.1234567890123456",
            "0.1234567890123456789",
        ),
    ] {
        let sql = |k: &str| format!("SELECT n, {} AS x FROM sales", form.replace('K', k));
        let made = convert(&sql(good), &sources, "report", "sqlite", "main", &[], &[]);
        let made = made.unwrap_or_else(|refused| panic!("{:?}: {form}", refused.refusals));
        let refused = convert(&sql(bad), &sources, "report", "sqlite", "main", &[], &[]);
        assert_eq!(
            refused.unwrap_err().refusals[0].word,
            "sql_binary64",
            "{form}"
        );
        let sql = sql(bad);
        let from = Original {
            sql: &sql,
            dialect: "sqlite",
            database: "main",
            query: "report",
            sources: &sources,
            tables: &[],
            keys: &[],
            parameters: &[],
            project: None,
            stored: true,
            bytes: false,
            translated: false,
        };
        let refused = check(&from, &made.text.replace(good, bad), &made.certificates);
        let place = refused.unwrap_err().span.unwrap();
        let [start, end] = [place.start, place.end].map(|l| l.column as usize - 1);
        assert!(
            sql[start..end].contains(word),
            "{form}: {}",
            &sql[start..end]
        );
    }
}

/// Two sources in one module, of which the new module declares none or the second.
fn project(own: bool) -> Project {
    let declared = |name: &str| ("shop.pietto".to_owned(), name.to_owned());
    let table = |name, shape, own| reuse::Table {
        declared: declared(name),
        shape: declared(shape),
        own,
    };
    let relationship = |name, shapes: [&str; 2], pairs: &[(&str, &str)]| reuse::Relationship {
        declared: declared(name),
        shapes: shapes.map(declared),
        equalities: (pairs.iter())
            .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
            .collect(),
        own: false,
    };
    let key = ("q", "p");
    Project {
        tables: vec![table("parts", "Part", false), table("lots", "Lot", own)],
        relationships: vec![
            relationship("LotPart", ["Lot", "Part"], &[key]),
            relationship("DayPart", ["Lot", "Part"], &[key, ("q_day", "p_day")]),
            relationship("TextPart", ["Lot", "Part"], &[("q_text_n", "p_text_n")]),
            relationship("Twin", ["Part", "Part"], &[("p", "p")]),
        ],
        declarations: if own {
            "# Drafted.\n\nshape Lot:\n    q: Int\n\nsource lots: Lot = x\n".to_owned()
        } else {
            String::new()
        },
        names: (["lots", "Lot"].iter().filter(|_| own))
            .map(|s| (*s).to_owned())
            .collect(),
    }
}

const JOINS: &str = "SELECT a.p, b.q_day
FROM app.parts a
JOIN app.lots b ON b.q = a.p AND a.p_price > 2 AND a.p_day = b.q_day
JOIN app.parts c ON c.p = a.p
WHERE b.q > 1";
const LIST: &str = "SELECT parts.p, lots.q_day
FROM app.lots, app.parts
WHERE q_day = p_day AND (q > 1 AND q = p OR q < 0 AND q = p)";

/// The module of `sql` in the project and its certificates.
fn joined(sql: &str, project: &Project) -> (String, Vec<Certificate>) {
    let sources = sources();
    let made = convert_from(&original(sql, &sources, Some(project)));
    let made = made.unwrap_or_else(|refused| panic!("{:?}: {sql}", refused.refusals));
    (made.text, made.certificates)
}

#[test]
fn a_changed_import_or_call_is_refused() {
    let sources = sources();
    for (sql, own, lines, changes) in [
        (
            JOINS,
            false,
            "from \"shop.pietto\" import source parts, source lots
from \"shop.pietto\" import relationship DayPart, relationship Twin

query report:
    let a = parts
    let b = lots
    let c = parts
    from a
    inner join b on DayPart(b, a) and a.p_price > 2
    inner join c on Twin(c, a)
",
            [
                ("DayPart(b, a)", "DayPart(a, b)"),
                ("DayPart(b, a)", "Twin(b, a)"),
                ("Twin(c, a)", "Twin(b, a)"),
                ("Twin(c, a)", "Twin(c, c)"),
                ("Twin(c, a)", "Twin(c, a, a)"),
                (
                    "import relationship DayPart",
                    "import relationship LotPart as DayPart",
                ),
                ("source parts", "source lots as parts"),
                ("source lots\n", "source lots, source more\n"),
                (
                    "relationship Twin\n",
                    "relationship Twin, relationship LotPart\n",
                ),
                (
                    "shop.pietto\" import source",
                    "other.pietto\" import source",
                ),
                ("\n\nquery", "\n\nshape More:\n    p: Int\n\nquery"),
                (" and a.p_price > 2", ""),
                ("DayPart(b, a) and", "b.q == a.p and"),
            ]
            .as_slice(),
        ),
        (
            LIST,
            true,
            "from \"shop.pietto\" import source parts
from \"shop.pietto\" import relationship DayPart
# Drafted.

shape Lot:
    q: Int

source lots: Lot = x

query report:
    from lots
    inner join parts on DayPart(lots, parts)
    where (lots.q > 1 or lots.q < 0)
",
            [
                ("    q: Int\n", "    q: Int | None\n"),
                ("DayPart(lots, parts)", "DayPart(parts, lots)"),
                ("lots.q > 1 or", "lots.q > 1 and"),
                ("(lots.q > 1 or", "(lots.q == parts.p and lots.q > 1 or"),
            ]
            .as_slice(),
        ),
    ] {
        let project = project(own);
        let (module, certificates) = joined(sql, &project);
        assert!(module.starts_with(lines), "{module}");
        let checked = |module: &str, certificates: &[Certificate], project: &Project| {
            check(
                &original(sql, &sources, Some(project)),
                module,
                certificates,
            )
            .map(drop)
        };
        assert_eq!(checked(&module, &certificates, &project), Ok(()));
        for (old, new) in changes {
            assert!(module.contains(old), "{old}\n{module}");
            let changed = module.replacen(old, new, 1);
            assert_ne!(changed, module);
            let refused = checked(&changed, &certificates, &project).map_err(|r| r.word);
            assert_eq!(refused, Err(MISMATCH), "{old} -> {new}");
        }
        // Something after the query, and a body that is more or less than the equalities.
        let more = format!("{module}\nexport query report\n");
        assert!(checked(&more, &certificates, &project).is_err());
        for pairs in [
            vec![("q", "p")],
            vec![("q", "p"), ("q_day", "p_day"), ("q_text_n", "p_text_n")],
        ] {
            let mut other = self::project(own);
            other.relationships[1].equalities = (pairs.into_iter())
                .map(|(a, b)| (a.to_owned(), b.to_owned()))
                .collect();
            assert!(checked(&module, &certificates, &other).is_err());
        }
        let calls: Vec<usize> = (certificates.iter().enumerate())
            .filter(|(_, c)| c.rule == "M28")
            .map(|(i, _)| i)
            .collect();
        assert!(calls.len() >= 2);
        for index in calls {
            let mut fewer = certificates.clone();
            fewer.remove(index);
            assert!(checked(&module, &fewer, &project).is_err());
            let mut other = certificates.clone();
            other[index].sql = other[0].sql;
            assert!(checked(&module, &other, &project).is_err());
        }
    }
}

#[test]
fn a_call_has_the_premises_of_its_equalities() {
    let mut tables = sources();
    tables[1].fields[2].collation = Some("utf8mb4_0900_ai_ci".to_owned());
    let project = project(false);
    let sql = "SELECT p, q FROM app.parts JOIN app.lots ON p_text_n = q_text_n";
    let from = original(sql, &tables, Some(&project));
    let mut made = convert_from(&from).unwrap();
    assert!(made.text.contains("join lots on TextPart(lots, parts)\n"));
    let call = made
        .certificates
        .iter()
        .position(|c| c.rule == "M28")
        .unwrap();
    let premises = &made.certificates[call].premises;
    assert_eq!(premises.len(), 1);
    assert_eq!(
        (premises[0].key, premises[0].about.as_str()),
        ("text_collation", "lots.q_text_n utf8mb4_0900_ai_ci")
    );
    made.certificates[call].premises.clear();
    assert!(check(&from, &made.text, &made.certificates).is_err());
}

#[test]
fn a_column_without_a_field_stands_for_no_other() {
    for sql in [
        "SELECT p FROM app.parts WHERE EXISTS (SELECT 1 FROM app.lots WHERE q = p)",
        "SELECT q + 1 AS p, count(*) AS n FROM app.lots GROUP BY q, p",
    ] {
        let (module, certificates) = converted(sql);
        let with = |left_out| {
            let mut sources = sources();
            sources[1].left_out = left_out;
            check(&original(sql, &sources, None), &module, &certificates).map(drop)
        };
        let column = |name: &str| Some(vec![(name.to_owned(), WhyLeftOut::Open)]);
        assert_eq!(with(column("other")), Ok(()), "{sql}");
        for left_out in [None, column("p")] {
            assert_eq!(with(left_out).unwrap_err().word, MISMATCH, "{sql}");
        }
    }
}

/// MySQL groups by the output `p` where two tables have a column `p`, and by the column of one.
#[test]
fn a_group_by_reads_no_column_that_a_second_table_may_have() {
    let join = "FROM app.parts JOIN app.lots ON q = parts.p GROUP BY p";
    for (items, columns, word) in [
        ("2 AS p, count(*) AS n", Some("other"), None),
        ("2 AS p, count(*) AS n", Some("P"), Some("sql_ambiguous")),
        ("2 AS p, count(*) AS n", None, Some("sql_column_open")),
        ("parts.p AS p, count(*) AS n", None, None),
        (
            "parts.p AS p, count(*) AS n",
            Some("P"),
            Some("sql_ambiguous"),
        ),
        ("parts.p, count(*) AS n, parts.p AS p", None, None),
        // MySQL groups by a constant or a computed output before the column itself.
        ("parts.p, count(*) AS n, 'p'", None, Some("sql_column_open")),
        (
            "parts.p AS p, 'p', max(q) AS n",
            None,
            Some("sql_column_open"),
        ),
        (
            "+parts.p, max(q) AS n, 2 AS p",
            None,
            Some("sql_column_open"),
        ),
        // It refuses an output that is the bare name where two tables have the column.
        ("p, count(*) AS n, 'p'", None, None),
        ("p, count(*) AS n, 'p'", Some("P"), Some("sql_ambiguous")),
        ("+p, max(q) AS p", None, None),
        ("count(*) AS p, (p) AS x", None, None),
    ] {
        let sql = &format!("SELECT {items} {join}");
        let (module, certificates) = converted(sql);
        let mut sources = sources();
        sources[1].left_out = columns.map(|name| vec![(name.to_owned(), WhyLeftOut::Open)]);
        let read = convert(sql, &sources, "report", "mysql", "app", &[], &[]);
        assert_eq!(read.err().map(|r| r.refusals[0].word), word, "{sql}");
        let checked = |module: &str| {
            let read = check(&original(sql, &sources, None), module, &certificates);
            read.err().map(|refusal| refusal.word)
        };
        assert_eq!(checked(&module), word.map(|_| MISMATCH), "{sql}");
        let changed = module.replace("group by parts.p", "group by lots.q");
        assert_ne!(changed, module, "{sql}");
        assert_eq!(checked(&changed), Some(MISMATCH), "{sql}");
    }
}

#[test]
fn on_duckdb_a_table_is_not_read_for_a_column_with_parts() {
    let sql = "SELECT p FROM parts WHERE EXISTS (SELECT 1 FROM lots WHERE q = 1 AND parts.p = 3)";
    let with = |storage: &str, column: &str, left_out: Vec<LeftOut>| {
        let mut sources = sources();
        for source in &mut sources {
            source.namespace = "arrow".into();
            source.fields.truncate(1);
            source.fields[0].storage = "arrow_int64".into();
        }
        let doc = Field {
            name: "doc".into(),
            column: column.into(),
            storage: storage.into(),
            ..sources[1].fields[0].clone()
        };
        sources[1].fields.push(doc);
        sources[1].left_out = Some(left_out);
        sources
    };
    // The module does not hold the name of a column that its query does not read.
    let checked = |storage: &str, column: &str, left_out: Vec<LeftOut>| {
        let whole = with(storage, "doc", Vec::new());
        let made = convert(sql, &whole, "report", "duckdb", "arrow", &[], &[]).unwrap();
        let sources = with(storage, column, left_out);
        let original = Original {
            dialect: "duckdb",
            database: "arrow",
            ..original(sql, &sources, None)
        };
        check(&original, &made.text, &made.certificates).map_err(|refusal| refusal.word)
    };
    let why = |of: &str| WhyLeftOut::Type(of.to_owned());
    let left_out = |of: Option<&str>| vec![("PARTS".to_owned(), of.map_or(WhyLeftOut::Open, why))];
    for (storage, column, others, read) in [
        ("arrow_string", "doc", Vec::new(), true),
        ("arrow_string", "Parts", Vec::new(), true),
        ("arrow_json_utf8", "doc", Vec::new(), true),
        ("arrow_json_utf8", "Parts", Vec::new(), false),
        ("arrow_string", "doc", left_out(None), true),
        (
            "arrow_string",
            "doc",
            left_out(Some("STRUCT(p BIGINT)")),
            false,
        ),
    ] {
        let found = checked(storage, column, others).map(drop);
        assert_eq!(found, if read { Ok(()) } else { Err(MISMATCH) }, "{column}");
    }
}

/// The label or the alias `x` leaves the outer `p` alone; `p` in its place is what DuckDB or SQLite
/// reads. The module is the same for both.
#[test]
fn a_name_with_a_nearer_meaning_reads_no_query_around() {
    for (sql, refusing) in [
        (
            "SELECT p FROM parts WHERE EXISTS (SELECT 1 AS x FROM lots WHERE q = 1 AND p = 3)",
            &["duckdb", "sqlite"][..],
        ),
        (
            "SELECT p FROM parts WHERE EXISTS (SELECT 1 FROM lots AS x WHERE q = 1 AND p = 3)",
            &["duckdb"],
        ),
        (
            "SELECT 7 AS p, count(*) AS n FROM lots AS x GROUP BY p",
            &["duckdb"],
        ),
    ] {
        for (dialect, database, storage) in [
            ("duckdb", "arrow", "arrow_int64"),
            ("sqlite", "main", "sqlite_integer"),
        ] {
            let mut sources = sources();
            for source in &mut sources {
                source.namespace = database.into();
                source.fields.truncate(1);
                source.fields[0].storage = storage.into();
            }
            let made = convert(sql, &sources, "report", dialect, database, &[], &[]).unwrap();
            let checked = |sql: &str| {
                let original = Original {
                    dialect,
                    database,
                    ..original(sql, &sources, None)
                };
                check(&original, &made.text, &made.certificates).map(drop)
            };
            assert_eq!(checked(sql), Ok(()), "{dialect}: {sql}");
            let other = checked(&sql.replace("AS x", "AS p")).map_err(|refusal| refusal.word);
            let wanted = match refusing.contains(&dialect) {
                true => Err(MISMATCH),
                false => Ok(()),
            };
            assert_eq!(other, wanted, "{dialect}: {sql}");
        }
    }
}

/// `0.125` has a place more than `10.25`. DuckDB has no digit for it beside a total.
#[test]
fn a_place_that_duckdb_lacks_beside_a_total_is_refused() {
    fn from<'a>(sql: &'a str, sources: &'a [Source]) -> Original<'a> {
        Original {
            dialect: "duckdb",
            database: "arrow",
            ..original(sql, sources, None)
        }
    }
    let sources = [sales("duckdb")];
    for (sql, refused) in [
        ("SELECT coalesce(sum(price), 10.25) AS a FROM sales", true),
        ("SELECT coalesce(10.25, sum(price)) AS a FROM sales", true),
        ("SELECT coalesce(10.25, max(price)) AS a FROM sales", false),
        (
            "SELECT CASE WHEN count(*) > 1 THEN 10.25 ELSE round(sum(price), 2) END AS a FROM sales",
            true,
        ),
        (
            "SELECT a FROM (SELECT sum(price) AS a FROM sales) x WHERE a IN (SELECT price + 10.25 FROM sales)",
            true,
        ),
        // The type of the inner one has no third place, and that of `nullif` is no DOUBLE.
        (
            "SELECT CASE WHEN count(*) > 1 THEN 10.25 ELSE coalesce(sum(price), 0.000) END AS a FROM sales",
            true,
        ),
        (
            "SELECT coalesce(nullif(10.25, avg(price)), sum(price)) AS a FROM sales",
            true,
        ),
        // The type of the product counts ten digits for the constant.
        (
            "SELECT coalesce(max(n * price) * 1, 10.25) AS a FROM sales",
            true,
        ),
        (
            "SELECT coalesce(max(n * price), 10.25) AS a FROM sales",
            false,
        ),
        // The type of the sum has 38 digits, and none for the place that the module adds.
        (
            "SELECT coalesce(nullif(max(CAST(price AS DECIMAL(38, 2))), 0.000) + 0, 10.25) AS a FROM sales",
            true,
        ),
        // `round` keeps the digits of a type, and a product of short numbers has 18.
        (
            "SELECT coalesce(round(max(CAST(price AS DECIMAL(38, 9))), 2), 10.25) AS a FROM sales",
            true,
        ),
        (
            "SELECT coalesce(max(price) * min(price) * max(price) * min(price), 10.25) AS a FROM sales",
            false,
        ),
        // A BIGINT has 19 digits, a constant ten.
        (
            "SELECT coalesce(CAST(1 AS BIGINT) * max(CAST(price AS DECIMAL(19, 2))), 10.25) AS a FROM sales",
            true,
        ),
        (
            "SELECT coalesce(1 * max(CAST(price AS DECIMAL(19, 2))), 10.25) AS a FROM sales",
            false,
        ),
        ("SELECT coalesce(max(price), 10.25) AS a FROM sales", false),
        ("SELECT sum(price) + 10.25 AS a FROM sales", false),
        (
            "SELECT CASE WHEN count(*) > 1 THEN 10.25 ELSE avg(price) END AS a FROM sales",
            false,
        ),
        (
            "SELECT a FROM (SELECT max(price) AS a FROM sales) x WHERE a IN (SELECT price + 10.25 FROM sales)",
            false,
        ),
    ] {
        let made = convert_from(&from(sql, &sources)).unwrap();
        for (number, refused) in [("10.25", false), ("0.125", refused)] {
            let (sql, module) = (
                sql.replace("10.25", number),
                made.text.replace("10.25", number),
            );
            let read = check(&from(&sql, &sources), &module, &made.certificates);
            let word = read.err().map(|refusal| refusal.word);
            assert_eq!(word, refused.then_some(MISMATCH), "{sql}\n{module}");
        }
    }
    // An integer constant has ten digits, which leave 28 places to the number after the next one. It
    // takes none from the one that it meets. DuckDB begins with the ELSE.
    let long = "max(CAST(price AS DECIMAL(38, 28)))";
    for (value, refused) in [
        (
            format!("coalesce(nullif(7, 1), nullif(0.5, 1), {long})"),
            true,
        ),
        (format!("coalesce(nullif(7, 1), {long}, 0.5)"), false),
        (
            format!("CASE count(*) WHEN 1 THEN 7 WHEN 2 THEN {long} ELSE 0.5 END"),
            true,
        ),
        (
            format!("CASE count(*) WHEN 1 THEN {long} WHEN 2 THEN 7 ELSE 0.5 END"),
            false,
        ),
    ] {
        let sql = format!("SELECT {value} AS a FROM sales");
        let made = convert_from(&from(&sql, &sources)).unwrap();
        assert!(
            made.text.contains("Decimal(price, 38, 28)"),
            "{}",
            made.text
        );
        let (sql, module) = (
            sql.replace("38, 28", "38, 29"),
            made.text.replace("38, 28", "38, 29"),
        );
        let read = check(&from(&sql, &sources), &module, &made.certificates);
        let word = read.err().map(|refusal| refusal.word);
        assert_eq!(word, refused.then_some(MISMATCH), "{sql}\n{module}");
    }
}

#[test]
fn a_constant_is_none_where_sqlite_has_a_column_of_its_name() {
    for sql in [
        "SELECT n, true AS t FROM sales",
        "SELECT n FROM sales WHERE n IN (SELECT n FROM days WHERE true)",
    ] {
        let mut days = sales("sqlite");
        (days.name, days.relation) = ("days".into(), "days".into());
        let mut sources = [sales("sqlite"), days];
        let made = convert(sql, &sources, "report", "sqlite", "main", &[], &[]).unwrap();
        for (column, refused) in [("false", None), ("TRUE", Some(MISMATCH))] {
            sources[0].left_out = Some(vec![(column.to_owned(), WhyLeftOut::Open)]);
            let from = Original {
                dialect: "sqlite",
                database: "main",
                ..original(sql, &sources, None)
            };
            let read = check(&from, &made.text, &made.certificates);
            assert_eq!(read.err().map(|refusal| refusal.word), refused, "{column}");
        }
    }
}

/// MySQL sorts by the output `'p'` and not by the column `p`.
#[test]
fn a_constant_without_a_label_hides_a_column_from_an_order_of_mysql() {
    for (sql, refused) in [
        ("SELECT 'x', p_day FROM app.parts ORDER BY p", true),
        ("SELECT 'x' AS k, p_day FROM app.parts ORDER BY p", false),
        ("SELECT 'x', p_day FROM app.parts ORDER BY parts.p", false),
        (
            "SELECT p_price + 1 AS p, 'x' FROM app.parts ORDER BY p",
            false,
        ),
        (
            "SELECT 'x', p_price + 1 AS p FROM app.parts ORDER BY p",
            true,
        ),
        ("SELECT p_price AS p, 'x' FROM app.parts ORDER BY p", true),
    ] {
        let (module, certificates) = converted(sql);
        let (sql, module) = (sql.replace("'x'", "'p'"), module.replace("\"x\"", "\"p\""));
        let word = checked(&sql, &module, &certificates).err();
        assert_eq!(word.map(|r| r.word), refused.then_some(MISMATCH), "{sql}");
    }
}

/// A module that reads the column `p` is none of a text whose `p` is that constant for MySQL.
#[test]
fn a_constant_without_a_label_has_its_text_for_a_name_to_the_checker() {
    for (sql, refused) in [
        (
            "SELECT p FROM app.parts WHERE EXISTS (SELECT 1 FROM (SELECT ' x', q AS i FROM app.lots) z WHERE z.i = p_price AND p = 3)",
            true,
        ),
        (
            "SELECT p FROM app.parts WHERE EXISTS (SELECT 1 FROM (SELECT ' x' AS k, q AS i FROM app.lots) z WHERE z.i = p_price AND p = 3)",
            false,
        ),
        (
            "SELECT 'x', p + 1 AS n, count(*) AS m FROM app.parts GROUP BY p + 1 HAVING p + 1 > 3",
            true,
        ),
        (
            "SELECT 'x', p + 1 AS n, count(*) AS m FROM app.parts GROUP BY p + 1 HAVING count(*) > 3",
            false,
        ),
        // Without the premise that the relation is no view.
        (
            "SELECT 'x', p AS n, count(*) AS m FROM app.parts GROUP BY p HAVING p > 3",
            true,
        ),
        (
            "SELECT 'x', p, count(*) AS m FROM (SELECT DISTINCT p, p_day FROM app.parts) y GROUP BY p, p + 1 HAVING p + 1 > 3",
            false,
        ),
        (
            "SELECT 'x', p, count(*) AS m FROM (SELECT p_price + 1 AS p FROM app.parts) y GROUP BY p HAVING p > 3",
            true,
        ),
        (
            "SELECT p, 'x', count(*) AS m FROM (SELECT p_price + 1 AS p FROM app.parts) y GROUP BY p HAVING p > 3",
            false,
        ),
    ] {
        let (module, certificates) = converted(sql);
        let (sql, module) = (sql.replace("x'", "p'"), module.replace("x\"", "p\""));
        let word = checked(&sql, &module, &certificates).err();
        assert_eq!(word.map(|r| r.word), refused.then_some(MISMATCH), "{sql}");
    }
}

/// A month is an integer of MySQL, and a year has a type of its own.
#[test]
fn a_year_of_mysql_is_told_from_a_month() {
    for (sql, refused) in [
        ("SELECT nullif(month(p_day), 3) AS y FROM app.parts", true),
        (
            "SELECT nullif(y, 3) AS z FROM (SELECT month(p_day) AS y FROM app.parts) x",
            true,
        ),
        (
            "SELECT month(p_day) AS y FROM app.parts UNION SELECT month(q_day) FROM app.lots",
            true,
        ),
        ("SELECT nullif(3, month(p_day)) AS y FROM app.parts", false),
        (
            "SELECT nullif(month(p_day) + 0, 3) AS y FROM app.parts",
            false,
        ),
        (
            "SELECT nullif(CAST(month(p_day) AS SIGNED), 3) AS y FROM app.parts",
            false,
        ),
        (
            "SELECT month(p_day) AS y FROM app.parts UNION SELECT q FROM app.lots",
            false,
        ),
    ] {
        let (module, certificates) = converted(sql);
        // The space keeps every place.
        let year = |text: &str| text.replace("month(", "year (");
        let word = checked(&year(sql), &year(&module), &certificates).err();
        assert_eq!(word.map(|r| r.word), refused.then_some(MISMATCH), "{sql}");
    }
}

/// SQLite looks for the constant among the labels in each clause but the SELECT list.
#[test]
fn a_constant_is_none_where_sqlite_has_a_label_of_its_name() {
    for (sql, refused) in [
        ("SELECT n - 1 AS \"TRUX\" FROM sales WHERE true", true),
        ("SELECT n - 1 AS \"TRUX\", true AS t FROM sales", false),
        (
            "SELECT n - 1 AS \"TRUX\" FROM sales ORDER BY CASE WHEN true THEN n ELSE 0 END",
            true,
        ),
    ] {
        let sources = [sales("sqlite")];
        let made = convert(sql, &sources, "report", "sqlite", "main", &[], &[]).unwrap();
        for (label, refused) in [("TRUX", false), ("TRUE", refused)] {
            let (sql, module) = (sql.replace("TRUX", label), made.text.replace("TRUX", label));
            let from = Original {
                dialect: "sqlite",
                database: "main",
                ..original(&sql, &sources, None)
            };
            let read = check(&from, &module, &made.certificates);
            let word = read.err().map(|refusal| refusal.word);
            assert_eq!(word, refused.then_some(MISMATCH), "{sql}");
        }
    }
}

/// The first output that is the column `p` is `k`, and SQLite sorts by it. DuckDB sorts by the name.
#[test]
fn a_set_operation_is_sorted_by_the_output_that_sqlite_finds() {
    let sql = "SELECT p AS k, p FROM parts UNION ALL SELECT q, 1 FROM lots ORDER BY p";
    let of = |namespace: &str, storage: &str| {
        let mut sources = sources();
        for source in &mut sources {
            source.namespace = namespace.into();
            source.fields.truncate(1);
            source.fields[0].storage = storage.into();
        }
        sources
    };
    let (arrow, main) = (of("arrow", "arrow_int64"), of("main", "sqlite_integer"));
    let duckdb = Original {
        dialect: "duckdb",
        database: "arrow",
        ..original(sql, &arrow, None)
    };
    let made = convert_from(&duckdb).unwrap();
    assert!(check(&duckdb, &made.text, &made.certificates).is_ok());
    let module = made.text.replace("duckdb.arrow(", "sqlite.table(");
    for (order, refused) in [("ORDER BY p", Some(MISMATCH)), ("ORDER BY 2", None)] {
        let sql = sql.replace("ORDER BY p", order);
        let sqlite = Original {
            dialect: "sqlite",
            database: "main",
            ..original(&sql, &main, None)
        };
        let read = check(&sqlite, &module, &made.certificates);
        let word = read.err().map(|refusal| refusal.word);
        assert_eq!(word, refused, "{order}");
    }
}

/// The module of a time that SQLite keeps as text, over the same time as an integer.
#[test]
fn a_time_that_sqlite_keeps_as_an_integer_is_shown_by_no_output() {
    let of = |storage: &str| {
        let mut source = sales("sqlite");
        source.fields[5].storage = storage.into();
        [source]
    };
    let text = of("sqlite_instant_text_us");
    let integer = of("sqlite_instant_integer_us");
    for (sql, shown) in [
        (
            "SELECT n FROM sales WHERE at IS NOT NULL ORDER BY at",
            false,
        ),
        ("SELECT count(DISTINCT at) AS n FROM sales", false),
        ("SELECT count(*) AS n FROM sales GROUP BY at", false),
        ("SELECT n, at FROM sales", true),
        ("SELECT max(at) AS last FROM sales", true),
        ("SELECT DISTINCT at FROM sales", true),
        ("SELECT at, count(*) AS n FROM sales GROUP BY at", true),
    ] {
        let from = |sources| Original {
            dialect: "sqlite",
            database: "main",
            ..original(sql, sources, None)
        };
        let made = convert_from(&from(&text)).unwrap();
        for (sources, refused) in [(&text, false), (&integer, shown)] {
            let read = check(&from(sources), &made.text, &made.certificates);
            let word = read.err().map(|refusal| refusal.word);
            assert_eq!(word, refused.then_some(MISMATCH), "{sql}");
        }
    }
}

#[test]
fn a_full_join_of_mysql_is_one_of_the_tsql_reader_alone() {
    let sources = sources();
    let sql = "SELECT p, q FROM app.parts FULL OUTER JOIN app.lots ON p = q";
    let of = |translated| Original {
        translated,
        ..original(sql, &sources, None)
    };
    assert!(convert_from(&of(false)).is_err());
    let made = convert_from(&of(true)).unwrap();
    assert!(made.text.contains("full join lots on parts.p == lots.q"));
    let checked = |translated| {
        let read = check(&of(translated), &made.text, &made.certificates);
        read.map(drop).map_err(|refusal| refusal.word)
    };
    assert_eq!((checked(true), checked(false)), (Ok(()), Err(MISMATCH)));
}

/// The key `nm` is the first column of the list. MySQL takes it for the output `k` where that column
/// has the label `nm` below the list.
#[test]
fn a_column_list_leaves_an_item_of_mysql_the_label_from_within() {
    let sql = "SELECT k, count(*) AS n FROM (SELECT p AS d, p_price AS zz FROM app.parts) AS x (nm, k) \
               GROUP BY nm, k";
    let (module, certificates) = converted(sql);
    assert_eq!(checked(sql, &module, &certificates), Ok(()), "{module}");
    let other = checked(&sql.replace("zz", "nm"), &module, &certificates);
    assert_eq!(other.unwrap_err().word, MISMATCH);
}

#[test]
fn an_output_that_shows_a_column_hides_it_from_no_order_by() {
    let field = |name: &str| Field {
        name: name.into(),
        column: name.into(),
        storage: "my_bigint".into(),
        decimal: None,
        nullable: true,
        collation: None,
        labels: Vec::new(),
    };
    let mut sources = sources();
    sources[0].fields.push(field("column_2"));
    // The importer calls the output as MySQL calls the column.
    let table = &sources[0].relation;
    let sql = format!("SELECT p, CAST(column_2 AS SIGNED) FROM app.{table} ORDER BY column_2");
    let made = convert(&sql, &sources, "report", "mysql", "app", &[], &[]);
    let made = made.unwrap_or_else(|refused| panic!("{:?}: {sql}", refused.refusals));
    assert!(made.text.contains("order by column_2"), "{}", made.text);
    // Another output of the name does hide it.
    let other = sql.replace("CAST(column_2 AS SIGNED)", "p + 1");
    let made = convert(&other, &sources, "report", "mysql", "app", &[], &[]);
    assert_eq!(made.unwrap_err().refusals[0].word, "sql_hidden");
}

/// MySQL reads `v` alone as the label and `x.v` as the column: the module of the one is none of the
/// other, whatever the importer says.
#[test]
fn a_key_that_reads_a_label_has_no_certificate() {
    let block = "(SELECT p, p AS v, p_text_n AS u FROM app.parts) x";
    let rank = "SELECT p, rank() OVER (ORDER BY x.v) AS r, u AS v FROM ";
    let share = "SELECT p, count(*) OVER (PARTITION BY x.v) AS r, u AS v FROM ";
    let stored = block.replace("SELECT p,", "SELECT DISTINCT p,");
    let texts = "SELECT p, rank() OVER (ORDER BY coalesce(x.v, 0)) AS r, n FROM (SELECT t.p, t.w AS v, coalesce(t.v, 0) AS n FROM (SELECT DISTINCT p, p AS v, p + 1 AS w FROM app.parts) t) x";
    let lots = "SELECT q_price, rank() OVER (ORDER BY x.q) AS r, q_day AS q FROM app.lots x";
    let groups = "SELECT q_day AS q, count(*) AS n FROM app.lots x GROUP BY x.q, q_day";
    for (sql, premise) in [
        (format!("{rank}{block}"), None),
        (format!("{share}{block}"), None),
        (format!("{rank}{stored}"), Some(false)),
        (texts.to_owned(), None),
        (lots.to_owned(), Some(true)),
        (groups.to_owned(), Some(true)),
    ] {
        let (module, mut certificates) = converted(&sql);
        assert_eq!(checked(&sql, &module, &certificates), Ok(()), "{sql}");
        let alone = sql.replace("x.v", "`v`").replace("x.q", "`q`");
        let found = checked(&alone, &module, &certificates).is_ok();
        assert_eq!(found, premise == Some(false), "{alone}");
        if premise != Some(true) {
            continue;
        }
        // Over a table it rests on the premise that the relation is one.
        let one = (certificates.iter_mut()).find(|c| matches!(c.rule, "M05" | "M23"));
        one.unwrap().premises.push(crate::map::Premise {
            key: "base_table",
            about: "app.lots".into(),
        });
        assert_eq!(checked(&alone, &module, &certificates), Ok(()), "{alone}");
    }
}

/// The checker finds on its own which output has the text of a key: the module of a key that says its
/// table is none of the key without it, where that is another output to MySQL.
#[test]
fn a_key_that_reads_a_text_has_no_certificate() {
    let rows = "(SELECT DISTINCT p, p AS v, p + 1 AS w, p_text_n AS s, lower(p_text_n) AS k FROM app.parts) t";
    let flag = |test: &str| format!("CASE WHEN {test} THEN 1 ELSE 0 END");
    let pairs = [
        ("x.v * (x.v + 1)", "v * (v + 1)", "x.v * x.v + 1"),
        ("x.v - (p - 1)", "v - (p - 1)", "x.v - p - 1"),
        (
            "CAST(x.v AS SIGNED INTEGER)",
            "CAST(v AS SIGNED)",
            "x.v + 1",
        ),
        ("round(x.v * 1.5)", "ROUND(v * 1.50, 0)", "x.v + 1"),
    ];
    let mut cases: Vec<(String, String, String)> = pairs
        .map(|(key, made, beside)| (key.into(), made.into(), beside.into()))
        .to_vec();
    for (key, made, beside) in [
        ("x.v = 1", "v = 1", "x.v <> 1"),
        ("x.v = 1", "v IN (1)", "NOT x.v = 1"),
        ("x.v > 1", "NOT v <= 1", "x.v <= 1"),
        ("x.v IS NULL", "NOT v IS NOT NULL", "x.v IS NOT NULL"),
        (
            "NOT (x.v = 1 OR x.v = 2)",
            "v <> 1 AND v <> 2",
            "x.v = 1 OR x.v = 2",
        ),
        (
            "x.v = 1 OR (x.v = 2 OR p = 3)",
            "v = 1 OR v = 2 OR p = 3",
            "x.v = 1",
        ),
        (
            "NOT x.v BETWEEN 1 AND 2",
            "v NOT BETWEEN 1 AND 2",
            "x.v BETWEEN 1 AND 2",
        ),
        ("NOT x.s LIKE \"a%\"", "s NOT LIKE 'a%'", "x.s LIKE 'a%'"),
    ] {
        cases.push((flag(key), flag(made), flag(beside)));
    }
    for (key, made, beside) in cases {
        let block = format!("(SELECT t.p, t.w AS v, t.k AS s, {made} AS n FROM {rows}) x");
        for (outputs, reads) in [
            ("n".to_owned(), true),
            (format!("{beside} AS o, n"), true),
            (format!("{beside} AS o, {key} AS q, n"), false),
        ] {
            let sql =
                format!("SELECT p, rank() OVER (ORDER BY {key}) AS r, {outputs} FROM {block}");
            let (module, certificates) = converted(&sql);
            assert_eq!(checked(&sql, &module, &certificates), Ok(()), "{sql}");
            let from = sql.find("ORDER BY").unwrap();
            let (head, tail) = sql.split_at(from);
            let to = tail.find(") AS r").unwrap();
            let bare = tail[..to].replace("x.v", "`v`").replace("x.s", "`s`");
            let sql = format!("{head}{bare}{}", &tail[to..]);
            assert_eq!(
                checked(&sql, &module, &certificates).is_err(),
                reads,
                "{sql}"
            );
        }
    }
    // Two outputs have the text once a label has renamed one: the first is the key.
    let block = "(SELECT p, p AS v, p_price AS u FROM app.parts) x";
    for (outputs, reads) in [
        ("u AS v, u + 1 AS q, x.v + 1 AS k", true),
        ("u AS v, x.v + 1 AS k, u + 1 AS q", false),
    ] {
        let sql = format!("SELECT p, rank() OVER (ORDER BY x.v + 1) AS r, {outputs} FROM {block}");
        let (module, certificates) = converted(&sql);
        let sql = sql.replacen("x.v", "`v`", 1);
        assert_eq!(
            checked(&sql, &module, &certificates).is_err(),
            reads,
            "{sql}"
        );
    }
    let sql = "SELECT p, CASE p > 2 WHEN p = 1 THEN p > 1 END AS a, rank() OVER (ORDER BY p) AS r FROM app.parts";
    let (module, certificates) = converted(sql);
    assert_eq!(checked(sql, &module, &certificates), Ok(()));
}

/// Both readers must require the premise at the same places.
fn connection_collation(sql: &str, required: bool) {
    let (module, certificates) = converted(sql);
    assert_eq!(checked(sql, &module, &certificates), Ok(()), "{sql}");
    let mut found = false;
    for (index, c) in certificates.iter().enumerate() {
        if c.premises.iter().any(|p| p.key == "text_collation") {
            found = true;
            let mut changed = certificates.clone();
            changed[index]
                .premises
                .retain(|p| p.key != "text_collation");
            assert!(checked(sql, &module, &changed).is_err(), "{sql}");
        }
    }
    assert_eq!(found, required, "{sql}");
}

#[test]
fn a_merged_value_keeps_its_comparisons_past_the_expansion_limit() {
    let flag = |s: &str| format!("CASE WHEN p_text_n = '{s}' THEN 1 ELSE 0 END");
    for (text, rests) in [("A", true), ("a", false)] {
        let mut from = format!(
            "(SELECT p, {} AS h, {} AS l FROM app.parts) x",
            flag("a"),
            flag(text)
        );
        for n in [60, 61] {
            let more = ", p".repeat(n);
            connection_collation(
                &format!(
                    "SELECT DISTINCT coalesce(h{more}) AS hi, coalesce(l{more}) AS lo FROM {from}"
                ),
                rests,
            );
        }
        for n in 0..6 {
            from = format!("(SELECT p, h+h AS h, l+l AS l FROM {from}) x{n}");
            if n >= 3 {
                for head in [
                    "SELECT DISTINCT h, l",
                    "SELECT h, l, count(*) AS n",
                    "SELECT h, rank() OVER (ORDER BY l) AS r",
                    "SELECT h, count(*) OVER (PARTITION BY l) AS n",
                ] {
                    let group = if head.contains("l, count") {
                        " GROUP BY h, l"
                    } else {
                        ""
                    };
                    connection_collation(&format!("{head} FROM {from}{group}"), rests);
                }
            }
        }
    }
}

#[test]
fn a_boolean_condition_can_meet_an_operand_of_an_equality() {
    for otherwise in ["FALSE", "NULL"] {
        let flag =
            |s: &str| format!("CASE WHEN p_text_n LIKE '{s}%' THEN TRUE ELSE {otherwise} END");
        let (a, b) = (flag("A"), flag("a"));
        for test in [
            format!("{a} = TRUE AND NOT {b}"),
            format!("NOT {b} AND {a} = TRUE"),
            format!("{a} = FALSE AND ({b} OR p = 3)"),
            format!("{b} AND {a} IN (TRUE)"),
        ] {
            connection_collation(&format!("SELECT p FROM app.parts WHERE {test}"), true);
        }
    }
}

#[test]
fn a_single_in_compares_both_operands() {
    let a = "coalesce(p_text_n,'a') = 'a'";
    let b = "'A' IN (coalesce(p_text_n,'A'))";
    for test in [format!("{a} AND {b}"), format!("{b} AND {a}")] {
        connection_collation(&format!("SELECT p FROM app.parts WHERE {test}"), true);
    }
}

#[test]
fn equalities_of_one_bound_column_need_distinguishable_texts() {
    for test in [
        "p_text_n = 'a' AND (p_text_n = 'A' OR p = 3)",
        "('A' IN (t.p_text_n) OR p = 3) AND p_text_n IN ('a')",
        "NOT (p_text_n <> 'a' OR NOT ('A' = t.p_text_n))",
        "p_text_n = 'a' AND p_text_n = 'A'",
    ] {
        connection_collation(&format!("SELECT p FROM app.parts t WHERE {test}"), true);
    }
    connection_collation(
        "SELECT p FROM app.parts WHERE p_text_n = 'a' AND p_text_n IN ('a')",
        false,
    );
    connection_collation(
        "SELECT t.p FROM app.parts t JOIN app.parts u ON t.p = u.p WHERE t.p_text_n = 'a' AND u.p_text_n = 'A'",
        false,
    );
    connection_collation(
        "SELECT h FROM (SELECT p AS h, p_text_n AS s FROM app.parts WHERE p_text_n = 'a') x WHERE x.s = 'A'",
        true,
    );
}

#[test]
fn text_bindings_follow_join_equalities_and_pushed_conditions() {
    for sql in [
        "SELECT t.p FROM app.parts t JOIN app.lots w ON t.p_text_n = w.q_text_n WHERE t.p_text_n = 'a' AND (w.q_text_n = 'A' OR w.q = 3)",
        "SELECT t.p FROM app.parts t, app.lots w WHERE t.p_text_n = 'a' AND w.q_text_n = 'A' AND t.p_text_n = w.q_text_n",
        "SELECT t.p FROM app.parts t WHERE t.p_text_n = 'a' AND EXISTS (SELECT 1 FROM app.lots w WHERE w.q_text_n = 'A' AND t.p_text_n = w.q_text_n)",
        "SELECT p FROM (SELECT DISTINCT p, p_text_n AS s FROM app.parts WHERE p_text_n = 'a') z WHERE s = 'A' OR p = 3",
        "SELECT x.p FROM app.parts x JOIN app.lots y ON x.p_text_n = y.q_text_n JOIN app.parts z ON z.p_text_n = y.q_text_n WHERE x.p_text_n IN ('a') AND z.p_text_n = 'A'",
    ] {
        connection_collation(sql, true);
    }
}

#[test]
fn outside_tests_can_meet_a_set_operand_or_a_membership_filter() {
    let arm = "SELECT p, p_text_n AS s FROM app.parts";
    let filtered = format!("{arm} WHERE p_text_n = 'a'");
    for set in [
        format!("{arm} UNION ALL {filtered}"),
        format!("{filtered} UNION {arm}"),
    ] {
        connection_collation(
            &format!("SELECT p FROM ({set}) z WHERE s = 'A' OR p = 3"),
            true,
        );
    }
    connection_collation(
        "SELECT p FROM app.parts WHERE p_text_n = 'a' AND p_text_n IN (SELECT q_text_n FROM app.lots WHERE q_text_n = 'A')",
        true,
    );
    connection_collation(
        "SELECT p FROM app.parts WHERE p_text_n = 'a' AND p IN (SELECT q FROM app.lots WHERE q_text_n = 'A')",
        false,
    );
    connection_collation(
        &format!("SELECT p FROM ({filtered} UNION ALL {arm} WHERE p_text_n = 'A') z WHERE p = 3"),
        false,
    );
}

#[test]
fn a_set_operand_reads_the_binding_of_an_outer_cte() {
    let with = "WITH x AS (SELECT p, p_text_n AS s FROM app.parts WHERE p_text_n = 'a')";
    for statement in [
        "SELECT p FROM x WHERE s = 'A' OR p = 3 UNION ALL SELECT p FROM app.parts",
        "SELECT p FROM app.parts UNION ALL SELECT p FROM x WHERE s = 'A' OR p = 3",
        "SELECT p FROM app.parts WHERE p IN (SELECT p FROM x WHERE s = 'A' OR p = 3)",
    ] {
        connection_collation(&format!("{with} {statement}"), true);
    }
    connection_collation(
        "WITH x AS (SELECT p, p_text_n AS s FROM app.parts) SELECT p FROM x WHERE s = 'a' UNION ALL SELECT p FROM x WHERE s = 'A'",
        false,
    );
}

#[test]
fn absorbed_join_alternatives_leave_no_comparisons() {
    let extra = "(t.p = w.q AND coalesce(t.p_text_n, 'a') = 'a')";
    let test = "coalesce(t.p_text_n, 'A') = 'A'";
    for branches in [
        format!("{extra} OR t.p = w.q"),
        format!("t.p = w.q OR {extra}"),
    ] {
        for kept in [
            format!("({branches}) AND {test}"),
            format!("{test} AND ({branches})"),
        ] {
            connection_collation(
                &format!("SELECT t.p FROM app.parts t, app.lots w WHERE {kept}"),
                false,
            );
        }
    }
}

#[test]
fn comparisons_belong_to_their_own_set_operand() {
    for second in ["app.parts", "app.parts y"] {
        for (a, b) in [
            (
                "CASE p > 2 WHEN p = 1 THEN p > 1 END",
                "CASE WHEN p = 1 THEN p > 1 ELSE p > 2 END",
            ),
            ("coalesce(p_text_n,'a')", "coalesce(p_text_n,'A')"),
        ] {
            let sql = format!(
                "SELECT DISTINCT {a} AS n FROM app.parts UNION ALL SELECT DISTINCT {b} AS n FROM {second}"
            );
            connection_collation(&sql, false);
        }
    }
    connection_collation(
        "WITH x AS (SELECT p_text_n AS s FROM app.parts) SELECT DISTINCT coalesce(s,'a') AS n FROM x UNION ALL SELECT DISTINCT coalesce(s,'A') AS n FROM x",
        false,
    );
    connection_collation(
        "SELECT p FROM app.parts x WHERE p_text_n = 'A' AND EXISTS (SELECT 1 FROM app.parts y WHERE y.p = x.p AND x.p_text_n = 'a')",
        true,
    );
}

/// The checker asks on its own where the collation of the connection has to tell two values apart.
#[test]
fn a_constant_text_that_tells_values_apart_has_its_premise() {
    let (upper, lower) = ("coalesce(p_text_n, 'A')", "coalesce(p_text_n, 'a')");
    for (sql, rests) in [
        (
            "SELECT p, $ AS u, rank() OVER (ORDER BY #) AS r FROM app.parts",
            1,
        ),
        (
            "SELECT p, rank() OVER (ORDER BY $) AS u, rank() OVER (ORDER BY #) AS l FROM app.parts",
            2,
        ),
        (
            "SELECT $ AS u, # AS l, count(*) AS n FROM app.parts GROUP BY 1, 2",
            2,
        ),
        ("SELECT DISTINCT $ AS u, # AS l FROM app.parts", 1),
        (
            "SELECT DISTINCT u, l FROM (SELECT $ AS u, # AS l FROM app.parts) x",
            1,
        ),
        ("SELECT p, $ AS u FROM app.parts ORDER BY #, p", 1),
        ("SELECT p FROM app.parts WHERE $ = 'x' AND # = 'y'", 2),
        ("SELECT p FROM app.parts WHERE $ = 'x' AND NOT # < 'y'", 2),
        (
            "SELECT p FROM app.parts WHERE NOT $ IN ('x') AND # BETWEEN 'a' AND 'b'",
            2,
        ),
        ("SELECT p, $ AS u, # AS l FROM app.parts", 0),
        (
            "SELECT p, # AS l, $ AS u, rank() OVER (ORDER BY #) AS r FROM app.parts",
            0,
        ),
        ("SELECT p FROM app.parts WHERE $ > 'x' AND # < 'y'", 0),
        (
            "SELECT p FROM app.parts WHERE p_text_n = 'x' AND p_text_n <> 'X'",
            0,
        ),
    ] {
        let sql = sql.replace('$', upper).replace('#', lower);
        let (module, certificates) = converted(&sql);
        assert_eq!(checked(&sql, &module, &certificates), Ok(()), "{sql}");
        let on = |c: &Certificate| c.premises.iter().any(|p| p.key == "text_collation");
        assert_eq!(
            certificates.iter().filter(|c| on(c)).count(),
            rests,
            "{sql}"
        );
        for index in 0..certificates.len() {
            let mut changed = certificates.clone();
            match on(&changed[index]) {
                true => changed[index]
                    .premises
                    .retain(|p| p.key != "text_collation"),
                false => changed[index].premises.push(crate::map::Premise {
                    key: "text_collation",
                    about: String::new(),
                }),
            }
            assert!(checked(&sql, &module, &changed).is_err(), "{index}: {sql}");
        }
    }
}

/// A label in an EXISTS is that of a merged column for the queries around it.
#[test]
fn an_exists_that_labels_an_outer_column_has_no_certificate() {
    let block = "(SELECT p, p AS v, p_price AS u FROM app.parts) x";
    let exists = "WHERE EXISTS (SELECT $ FROM app.lots WHERE q = x.p)";
    let stored = block.replace("(SELECT p,", "(SELECT DISTINCT p,");
    for (from, found) in [(block, false), (stored.as_str(), true)] {
        let sql = format!("SELECT x.p, rank() OVER (ORDER BY x.v) AS r FROM {from} {exists}");
        let bare = sql.replace('$', "x.u     ");
        let (module, certificates) = converted(&bare);
        assert_eq!(checked(&bare, &module, &certificates), Ok(()), "{bare}");
        let sql = sql.replace('$', "x.u AS v");
        assert_eq!(
            checked(&sql, &module, &certificates).is_ok(),
            found,
            "{sql}"
        );
    }
    let table = format!("SELECT x.p FROM app.parts x {exists}");
    let sql = table.replace('$', "x.p_price AS v");
    let (module, mut certificates) = converted(&sql);
    assert_eq!(checked(&sql, &module, &certificates), Ok(()));
    let one = certificates.iter_mut().find(|c| c.rule == "M16").unwrap();
    assert_eq!(one.premises.pop().unwrap().key, "base_table");
    assert!(checked(&sql, &module, &certificates).is_err());
}

/// The tables that stand above the query of a module with an `any`, and nothing beside them.
#[test]
fn the_tables_of_a_module_are_the_blocks_of_the_sql() {
    let sql = "WITH x AS (SELECT q, q_price FROM app.lots WHERE q > 2) SELECT p FROM app.parts a WHERE EXISTS (SELECT 1 FROM x WHERE x.q = a.p) AND NOT EXISTS (SELECT 1 FROM (SELECT q AS n FROM app.lots UNION ALL SELECT p FROM app.parts) y WHERE y.n = a.p)";
    let sources = sources();
    for project in [None, Some(project(false)), Some(project(true))] {
        let from = original(sql, &sources, project.as_ref());
        let made = convert_from(&from).unwrap_or_else(|r| panic!("{:?}", r.refusals));
        let checked = |module: &str| check(&from, module, &made.certificates).map(drop);
        assert_eq!(checked(&made.text), Ok(()));
        for (old, new) in [
            ("where q > 2", "where q > 3"),
            ("for y_row in y)", "for y_row in x)"),
            ("not any(", "any("),
            ("union all", "union distinct"),
            ("\ntable x:", "\nquery x:"),
            ("\ntable y:", "\nquery y:"),
            (
                "\n\ntable y:",
                "\nrelationship More(a: A, b: B): a.p == b.q\ntable y:",
            ),
            (
                "\n\nquery ",
                "\nrelationship More(a: A, b: B): a.p == b.q\nquery ",
            ),
            ("\n\nquery ", "\n# More\nquery "),
        ] {
            let changed = made.text.replacen(old, new, 1);
            assert_ne!(changed, made.text, "{old}");
            let refused = checked(&changed).map_err(|r| r.word);
            // Only a project states each line of the module.
            let comment = new.contains('#') && project.is_none();
            assert_eq!(refused.is_ok(), comment, "{old} -> {new}\n{changed}");
        }
    }
}

/// Keep the SQL spans but give an item of a nested SELECT a label.
#[test]
fn the_certificate_checks_labels_below_an_exists_projection() {
    for item in [
        "(SELECT $)",
        "q_text_n LIKE (SELECT $)",
        "substring(q_text_n, (SELECT $), 1)",
        "coalesce((SELECT $), 0)",
        "EXISTS (SELECT $ FROM app.lots h WHERE h.q = x.p)",
        "x.p IN (SELECT $ FROM app.lots h)",
        "(SELECT 1 FROM app.lots h WHERE EXISTS (SELECT $))",
    ] {
        let sql = format!(
            "SELECT x.p, x.u, rank() OVER (ORDER BY v) AS r FROM (SELECT p, p AS v, p_price AS u FROM app.parts) x WHERE EXISTS (SELECT {item} FROM app.lots WHERE q = x.p)"
        );
        let bare = sql.replace('$', "x.u     ");
        let (module, certificates) = converted(&bare);
        assert_eq!(checked(&bare, &module, &certificates), Ok(()), "{bare}");
        let labelled = sql.replace('$', "x.u AS v");
        assert!(
            checked(&labelled, &module, &certificates).is_err(),
            "{labelled}"
        );
    }
}

/// The premise concerns the relation behind the merged query.
#[test]
fn the_certificate_checks_the_view_behind_a_renamed_column() {
    let sql = "SELECT x.p, rank() OVER (ORDER BY a + 1) AS r, x.a AS z, x.u AS a FROM (SELECT p, p + 1 AS a, p AS u FROM app.parts) x";
    let (module, mut certificates) = converted(sql);
    assert_eq!(checked(sql, &module, &certificates), Ok(()));
    for certificate in &mut certificates {
        certificate.premises.retain(|p| p.key != "base_table");
    }
    assert!(checked(sql, &module, &certificates).is_err());
}

/// The text over the tables of a dialect that finds one without its schema.
fn over<'a>(dialect: &'a str, sql: &'a str, sources: &'a [Source]) -> Original<'a> {
    Original {
        dialect,
        database: &sources[0].namespace,
        ..original(sql, sources, None)
    }
}

/// Where DuckDB reads the table or a CTE within, SQLite reads the CTE of that name.
#[test]
fn a_name_that_sqlite_takes_for_a_cte_has_no_certificate() {
    let (arrow, sources) = ([sales("duckdb")], [sales("sqlite")]);
    for (sql, refused) in [
        ("WITH x AS (SELECT n FROM sales) SELECT n FROM x", false),
        (
            "WITH sales AS (SELECT n FROM sales) SELECT n FROM sales",
            true,
        ),
        (
            "WITH x AS (SELECT n FROM sales), sales AS (SELECT n FROM x) SELECT n FROM sales",
            true,
        ),
        (
            "WITH x AS (WITH y AS (SELECT n FROM sales) SELECT n FROM y UNION SELECT n FROM y) SELECT n FROM x",
            false,
        ),
        (
            "WITH x AS (WITH x AS (SELECT n FROM sales) SELECT n FROM x UNION SELECT n FROM x) SELECT n FROM x",
            true,
        ),
    ] {
        let made = convert_from(&over("duckdb", sql, &arrow)).unwrap();
        let module = made.text.replace("duckdb.arrow(", "sqlite.table(");
        let read = check(&over("sqlite", sql, &sources), &module, &made.certificates);
        let word = read.err().map(|refusal| refusal.word);
        assert_eq!(word, refused.then_some(MISMATCH), "{sql}");
    }
}

/// A `*` stands for the columns behind their table, whose letters DuckDB and SQLite read in either
/// case, so the output is one key of the ORDER BY to both readers.
#[test]
fn a_star_over_a_table_with_a_capital_is_certified() {
    for dialect in ["sqlite", "duckdb"] {
        let sources = [sales(dialect)];
        for sql in [
            "SELECT * FROM (SELECT n AS a FROM sales) AS \"Total\" JOIN (SELECT n AS b FROM sales) \
             AS \"Other\" ON \"Other\".b = \"Total\".a ORDER BY \"Total\".\"a\" DESC, total.\"a\"",
            "WITH \"Total\" AS (SELECT n AS a FROM sales) SELECT \"Total\".* FROM \"Total\" \
             JOIN \"Total\" AS \"Other\" ON \"Other\".a = \"Total\".a ORDER BY \"Total\".\"a\"",
        ] {
            let from = over(dialect, sql, &sources);
            let made = convert_from(&from).unwrap_or_else(|r| panic!("{:?}: {sql}", r.refusals));
            assert!(check(&from, &made.text, &made.certificates).is_ok());
        }
    }
}
