//! A changed module of a query with subtotals.
use super::*;

const TOTALS: &str = "SELECT p, year(p_day) AS y, GROUPING(p, year(p_day)) AS g, sum(p_price) AS v
FROM app.parts
GROUP BY p, year(p_day), p_text_n WITH ROLLUP
HAVING GROUPING(p) = 0 AND sum(p_price) > 1.5
ORDER BY GROUPING(p_text_n), g DESC, p";

#[test]
fn a_changed_subtotal_is_refused() {
    let (module, certificates) = converted(TOTALS);
    assert_eq!(checked(TOTALS, &module, &certificates), Ok(()), "{module}");
    for (old, new) in [
        ("rollup(p, y", "rollup(y, p"),
        ("rollup(p", "cube(p"),
        ("group by rollup(p, y, p_text_n)", "group by p, y, p_text_n"),
        ("rollup(p, y, p_text_n)", "p, rollup(y, p_text_n)"),
        ("rollup(p, y, p_text_n)", "grouping sets((p, y, p_text_n))"),
        ("g = grouping_id(p, y)", "g = grouping_id(y, p)"),
        ("g = grouping_id(p, y)", "g = grouping_id(p)"),
        ("having grouping_id(p) == 0", "having grouping_id(y) == 0"),
        (" and count() > 0", ""),
        ("count() > 0", "count() > 1"),
        ("count() > 0", "count(p) > 0"),
        (
            "order_key = grouping_id(p_text_n)",
            "order_key = grouping_id(p)",
        ),
        ("order by order_key,", "order by g,"),
        (
            "order by order_key, g desc",
            "order by order_key desc, g desc",
        ),
        ("p nulls first", "p"),
        // The query above shows the outputs, for which it has no certificates.
        ("        y\n        g\n", "        g\n        y\n"),
    ] {
        assert!(module.contains(old), "{old}\n{module}");
        let changed = module.replacen(old, new, 1);
        let refused = checked(TOTALS, &changed, &certificates);
        assert_eq!(refused.unwrap_err().word, MISMATCH, "{old} -> {new}");
    }
}

#[test]
fn a_hidden_sort_output_cannot_take_the_name_of_a_key_or_an_output() {
    let sql = "SELECT count(*) AS total_qty FROM (SELECT p AS saved_key FROM app.parts) w \
               GROUP BY saved_key WITH ROLLUP HAVING saved_key > 0 ORDER BY GROUPING(saved_key)";
    let (module, certificates) = converted(sql);
    assert_eq!(checked(sql, &module, &certificates), Ok(()), "{module}");
    // Both the alias and its use change, without moving any certificate.
    for taken in ["saved_key", "total_qty"] {
        let changed = module.replace("order_key", taken);
        assert_eq!(
            checked(sql, &changed, &certificates).unwrap_err().word,
            MISMATCH,
            "{changed}"
        );
    }
}

/// With its place moved too, so that only the word tells the change.
#[test]
fn another_form_at_a_right_place_is_refused() {
    let sql = "SELECT p, count(*) AS n FROM app.parts GROUP BY p, p_day WITH ROLLUP";
    let (module, mut certificates) = converted(sql);
    let changed = module.replacen("rollup(p", "  cube(p", 1);
    for certificate in &mut certificates {
        if certificate.construct == "grouping set" {
            certificate.pietto.0.1 += 2;
        }
    }
    assert!(checked(sql, &changed, &certificates).is_err(), "{changed}");
}

/// Of PostgreSQL's forms, each with changes of its sets.
#[test]
fn a_changed_set_is_refused() {
    let sources = sources();
    let mut sources: Vec<Source> = sources;
    for field in sources.iter_mut().flat_map(|s| &mut s.fields) {
        field.storage = field
            .storage
            .replace("my_bigint", "pg_int8")
            .replace("my_date", "pg_date");
        field.storage = field
            .storage
            .replace("my_varchar", "pg_text")
            .replace("my_decimal", "pg_numeric");
    }
    let select = "SELECT p, count(*) AS n, sum(p) AS v FROM app.parts GROUP BY";
    for (clause, changes) in [
        (
            "GROUPING SETS ((p, p_text_n), (p), ())",
            &[
                ("(p, p_text_n), (p), ()", "(p, p_text_n), (p_text_n), ()"),
                ("(p, p_text_n), (p), ()", "(p, p_text_n), (p)"),
                ("(p, p_text_n), (p), ()", "(p, p_text_n), (), (p)"),
                (" if count(p) > 0 else None", ""),
            ][..],
        ),
        (
            "ROLLUP ((p, p_text_n), p_day)",
            &[
                (
                    "grouping sets((p, p_text_n, p_day), (p, p_text_n), ())",
                    "rollup(p, p_text_n, p_day)",
                ),
                ("(p, p_text_n), ()", "(p, p_day   ), ()"),
                ("(p, p_text_n), ()", "(p), ()"),
            ][..],
        ),
        (
            "CUBE ((p, p_text_n), p_day)",
            &[("(p_day), ()", "(p), ()"), (", (p_day)", "")][..],
        ),
        (
            "p, ROLLUP (p_text_n)",
            &[
                ("p, rollup(p_text_n)", "rollup(p_text_n), p"),
                ("p, rollup(p_text_n)", "rollup(p, p_text_n)"),
            ][..],
        ),
    ] {
        let sql = format!("{select} {clause}");
        let made = convert(&sql, &sources, "report", "postgres", "app", &[], &[]);
        let made = made.unwrap_or_else(|refused| panic!("{:?}: {sql}", refused.refusals));
        let from = Original {
            dialect: "postgres",
            ..original(&sql, &sources, None)
        };
        assert!(check(&from, &made.text, &made.certificates).is_ok());
        for (old, new) in changes {
            assert!(made.text.contains(old), "{old}\n{}", made.text);
            let changed = made.text.replacen(old, new, 1);
            assert!(
                check(&from, &changed, &made.certificates).is_err(),
                "{old} -> {new}"
            );
        }
    }
}

#[test]
fn the_checker_refuses_recomputation_even_when_the_module_matches_the_sql() {
    let sql = "SELECT p * 1 AS x, count(*) AS n FROM app.parts GROUP BY p + 01, p WITH ROLLUP";
    let (module, certificates) = converted(sql);
    assert_eq!(checked(sql, &module, &certificates), Ok(()), "{module}");
    assert!(module.contains("p * 1"), "{module}");
    // Neither the certificate locations nor the operators in the module give away the
    // mistake. MySQL can read p + 1 as the first key, even when the second is missing.
    let changed = module.replace("p * 1", "p + 1");
    let sql = sql.replace("p * 1", "p + 1");
    assert_eq!(
        checked(&sql, &changed, &certificates).unwrap_err().word,
        MISMATCH
    );
}

#[test]
fn a_computed_order_on_a_key_needs_its_own_premise() {
    for (output, order) in [("p", "p <> 0"), ("p <> 0 AS z", "z"), ("p <> 0 AS z", "1")] {
        let sql = format!(
            "SELECT {output}, count(*) AS n FROM app.parts GROUP BY p WITH ROLLUP ORDER BY {order}, GROUPING(p), p"
        );
        let (module, mut certificates) = converted(&sql);
        assert_eq!(checked(&sql, &module, &certificates), Ok(()), "{module}");
        let key = certificates.iter_mut().find(|c| c.rule == "M21").unwrap();
        assert!(
            key.premises.iter().any(|p| p.key == "rollup_values"),
            "{sql}"
        );
        key.premises.clear();
        assert_eq!(
            checked(&sql, &module, &certificates).unwrap_err().word,
            MISMATCH
        );
    }
}
