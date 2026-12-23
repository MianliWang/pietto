//! Differential test of the DuckDB emission table laws against the oracle dump
//! (`tools/emit2/dump_duckdb_laws.py`): `suggestion` (raises included) and `_fits`.

use std::panic::{AssertUnwindSafe, catch_unwind};

use pietto_emit::_project::project_duckdb_emission as duck;
use pietto_emit::_project::project_sql_emission_suggestions::INTERNAL_CHECK;
use pyvalue::PyStr;
use pyvalue::json::Value;

fn items(value: &Value) -> &[Value] {
    match value {
        Value::Array(items) => items,
        other => panic!("not a list: {other:?}"),
    }
}

fn text(value: &Value) -> Option<String> {
    match value {
        Value::Str(s) => Some(s.as_str().unwrap().to_owned()),
        Value::Null => None,
        other => panic!("not a str: {other:?}"),
    }
}

fn int(value: &Value) -> i64 {
    match value {
        Value::Int(n) => n.decimal_unlimited().parse().unwrap(),
        other => panic!("not an int: {other:?}"),
    }
}

#[test]
fn duckdb_table_laws_match_the_oracle() {
    let data = include_str!("fixtures/duckdb_laws.vectors");
    let (mut cases, mut failures) = (0, Vec::new());
    let quiet = crate::thread_hook::thread_panic_hook(|_| {});
    for raw in data.lines() {
        let line =
            pyvalue::json_read::loads(&PyStr::from(raw), &mut pyvalue::json_read::Hooks::default())
                .unwrap();
        let line = items(&line);
        cases += 1;
        let equal = match text(&line[0]).unwrap().as_str() {
            "suggestion" => {
                let (code, detail) = (text(&line[1]).unwrap(), text(&line[2]).unwrap());
                let got = catch_unwind(AssertUnwindSafe(|| duck::suggestion(&code, &detail)));
                match (&line[3], got) {
                    // One action for each internal check now.
                    (Value::Str(_), Ok(got)) if detail.starts_with("internal_") => {
                        got == INTERNAL_CHECK
                    }
                    // The snapshot predates checked integer sort keys.
                    (Value::Str(_), Ok(got)) if detail == "order_key_not_admitted" => {
                        got == "order by a source field or selected output. For a simple Int key, select amount and use order by -amount"
                    }
                    // The dump predates multi-block reads and ordered aggregates.
                    (Value::Str(_), Ok(got)) if detail == "query_shape_not_admitted" => {
                        got == "DuckDB emission admits duckdb.arrow source reads joined by cross joins or by inner, left, right or full joins on equalities of fields of one type, such as inner join customers on orders.customer_id == customers.id, then where, group by, having, select, order by and limit; asof joins take a backward time test and optional equality keys. Use matching Decimal precision and scale for join keys. Try simple projections in each block of a window, set operation or derived relation"
                    }
                    // The dump predates computed keys in staged blocks.
                    (Value::Str(_), Ok(got)) if detail == "group_key_not_admitted" => {
                        got == "group by source fields, such as group by customer; to group by a computed value, name it with let or select it in an earlier query and group by that name; a query with a JOIN groups by fields only, so select its rows in one query and group them in the next"
                    }
                    (Value::Str(_), Ok(got)) if detail == "aggregate_not_admitted" => {
                        got == "use count(), count(field), count_distinct of fields, sum or avg of an Int or Float field, Float variance, pvariance, stddev or pstdev, or min or max of an Int, Float, Decimal, Date or Timestamp field. With one source read and no joins, sum also accepts a Decimal field. For conditional totals use sum(o.amount for o in group if o.paid). For ordered values use first, last or string_agg with order by"
                    }
                    (Value::Str(want), Ok(got)) if detail == "field_type_not_admitted" => {
                        want.as_str().unwrap().replace("Date and Timestamp fields", "Date, Timestamp, UUID, Bytes and Json fields") == got
                    }
                    // The dump predates parameters wherever a literal stands.
                    (Value::Str(_), Ok(got)) if detail == "parameter_not_admitted" => {
                        got == "declare Int, Text, Bool, Float, Date, Timestamp, UUID or Decimal(p, s) parameters, p at most 38, and read each one where this target takes a literal of its type"
                    }
                    (Value::Str(want), Ok(got)) if detail == "select_expression_not_admitted" => {
                        want.as_str().unwrap().replace(
                            "other computed values are not available on DuckDB",
                            "for a scalar projection use a supported call such as year(day) or len(note)",
                        ) == got
                    }
                    // The dump includes shared JOIN advice from before MySQL FULL lowering.
                    (Value::Str(want), Ok(got))
                        if want.as_str() == Some("Use the documented JOIN kind and direct equality domain for this target, or keep this JOIN in check/plan. Arbitrary ON expressions and MySQL FULL JOIN are not admitted.") =>
                    {
                        got == "For FULL JOIN use direct == or same_value comparisons between fields of the two inputs. Combine supported equalities with and. Check the target's comparison domains for other joins."
                    }
                    // A JOIN `on` admits every operator that a `where` does: no text is left.
                    (Value::Str(_), Err(_)) => detail == "match_binary_operator_not_admitted",
                    (Value::Str(want), Ok(got)) => want.as_str() == Some(got.as_str()),
                    (Value::Object(_), Err(_)) => true,
                    _ => false,
                }
            }
            "fits" => {
                let name = text(&line[1]);
                let decimal = match &line[3] {
                    Value::Null => None,
                    pair => Some((int(&items(pair)[0]), int(&items(pair)[1]))),
                };
                duck::_fits(name.as_deref(), &line[2], decimal)
                    == matches!(line[4], Value::Bool(true))
            }
            other => panic!("unknown vector {other}"),
        };
        if !equal {
            failures.push(raw.to_owned());
        }
    }
    drop(quiet);
    assert!(
        failures.is_empty(),
        "{} / {cases} differ: {:?}",
        failures.len(),
        &failures[..failures.len().min(5)]
    );
    assert!(cases > 5_900, "{cases}");
}
