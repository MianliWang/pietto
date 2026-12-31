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
    let data = crate::vectors::stored("duckdb_laws.vectors.zst");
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
                        got == "order by a source field, a SELECT output or an expression that select admits; DuckDB project SQL orders by no Bytes or Json value"
                    }
                    // The dump predates multi-block reads and ordered aggregates.
                    (Value::Str(_), Ok(got)) if detail == "query_shape_not_admitted" => {
                        got == "DuckDB emission admits duckdb.arrow source reads joined by cross joins or by inner, left, right or full joins with any where test in on, such as inner join customers on orders.customer_id == customers.id, then where, group by, having, select, order by and limit; asof joins take a backward time test and optional equality keys, of matching Decimal precision and scale. Write a read of a relation let that takes fields of the outer row as any(...), and try simple projections in each block of a window, set operation or derived relation"
                    }
                    // The dump predates computed keys in staged blocks.
                    (Value::Str(_), Ok(got)) if detail == "group_key_not_admitted" => {
                        got == "group by source fields, such as group by customer; to group by a computed value, name it with let or select it in an earlier query and group by that name; DuckDB project SQL groups by no Bytes or Json value"
                    }
                    (Value::Str(_), Ok(got)) if detail == "aggregate_not_admitted" => {
                        got == "use count(), count(field), count_distinct of fields, sum or avg of an Int, Float, Decimal or Duration field, Float variance, pvariance, stddev or pstdev, or min or max of an Int, Float, Decimal, Date, Timestamp, Instant or Duration field. For conditional totals use sum(o.amount for o in group if o.paid). For ordered values use first, last or string_agg with order by"
                    }
                    (Value::Str(want), Ok(got)) if detail == "field_type_not_admitted" => {
                        want.as_str().unwrap().replace("Date and Timestamp fields", "Date, Timestamp, Instant, UUID, Bytes and Json fields") == got
                    }
                    // The dump predates the sets that give a None output its type.
                    (Value::Str(_), Ok(got)) if detail == "expression_evidence_missing" => {
                        got == "Run check --project and resolve its diagnostics. Where it warns of an output that is only None (PIE-S2385) and only a set operation reads the relation, write that relation as a `let` of the query that has the set: it has no SQL of its own. Keep any other part without a type in check/plan rather than fabricating plan evidence."
                    }
                    // The dump predates parameters wherever a literal stands.
                    (Value::Str(_), Ok(got)) if detail == "parameter_not_admitted" => {
                        got == "declare Int, Text, Bool, Float, Date, Timestamp, UUID or Decimal(p, s) parameters, p at most 38, and read each one where this target takes a literal of its type"
                    }
                    (Value::Str(want), Ok(got)) if detail == "select_expression_not_admitted" => {
                        want.as_str().unwrap().replace(
                            "other computed values are not available on DuckDB",
                            "for a scalar projection use a supported call such as year(day) or len(note); write a value that is no column, literal or arithmetic between an exact number and a Float as two comparisons, such as low <= abs(n) and abs(n) <= rate",
                        )
                        .replace("two Int or two Float values", "Int and Float values") == got
                    }
                    (Value::Str(want), Ok(got)) if detail == "filter_predicate_not_admitted" => {
                        let want = want.as_str().unwrap().replace(
                            "of the same type, and join",
                            "of the same type, or numbers of any two types, and join",
                        );
                        want + "; write a value that is no column, literal or arithmetic between an exact number and a Float as two comparisons" == got
                    }
                    // The types that a set joins have a way of their own since the dump.
                    (Value::Str(_), Ok(got)) if detail == "set_column_storage_mismatch" => {
                        got == "The database keeps the columns at this place in types that it does not join, such as json beside jsonb, or two enum types. Read one of them from a view that converts it, and describe that view in the contract."
                    }
                    // The dump had the way of a form for an aggregate that the target lacks.
                    (Value::Str(_), Ok(got)) if detail == "aggregate_function_not_admitted" => {
                        got == "This target has no rule for this aggregate function: use one that the language page lists for it, or emit the query for another target."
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
    assert!(cases > 5_800, "{cases}");
}
