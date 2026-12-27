//! `tests/test_cli_emit_sql_grouped.py` (base `c32efdd`); its emitter forge
//! (`test_malformed_grouped_ir_direct_emitters_fail_closed_with_pie_b1000`) is in
//! `pietto-sql/tests/forge_l5fx_front/`.

use super::{SEMANTIC, SQL, diagnostic, json, run, s, scratch, stand_in_sql, tmp_files, write};

const SOURCE_SHAPE: &str = "shape Order:\n    region: Text\n    status: Text\n    amount: Int\n    \
                            tax: Int\n    score: Float\n    weight: Float\n";
const EXPRESSION_ARGUMENT_SHAPE: &str = "shape Order:\n    status: Text\n    region: Text\n    \
                                         amount: Int\n    tax: Int\n    score: Float\n    \
                                         weight: Float\n    price: Decimal\n";
const COUNT_EXPRESSION_SHAPE: &str = "shape Order:\n    region: Text\n    status: Text\n    \
                                      active: Bool\n    optional_active: Bool | None\n    \
                                      amount: Int\n    tax: Int\n";
const ORDERS: &str = "source orders: Order = postgres.table(\"orders\")\n";

/// `_expression_argument_source("postgres.table", select_body, grouped=, satisfying=)`.
fn expression_argument_source(
    select_body: &str,
    grouped: bool,
    satisfying: Option<&str>,
) -> String {
    let group = if grouped {
        "    group by:\n        region\n"
    } else {
        ""
    };
    let having = satisfying.map_or(String::new(), |s| format!("    having:\n        {s}\n"));
    format!(
        "{EXPRESSION_ARGUMENT_SHAPE}{ORDERS}table aggregate_stats:\n    from orders\n{group}    \
         select:\n        {select_body}\n{having}"
    )
}

/// The JSON emit-sql run over `source` into an existing `old SQL` output, and that it wrote
/// nothing: the assertions every case of these tests shares.
fn refused_json(source: &str, expected: &[&str]) -> super::Run {
    let dir = scratch();
    let path = write(&dir, "input.pietto", source);
    let output = write(&dir, "output.sql", "old SQL\n");
    let result = run(&[
        "emit-sql",
        s(&path),
        "--dialect",
        "postgres",
        "--format=json",
        "--output",
        s(&output),
    ]);
    assert_eq!(result.code, 1, "{source}: {result:?}");
    let document = result.json();
    assert_eq!(document["ok"], false);
    assert_eq!(result.codes(), expected, "{source}");
    assert_eq!(document["cli_errors"], json!([]));
    assert_eq!(document["artifacts"], json!([]));
    assert_eq!(
        document["output"],
        json!({"path": s(&output), "written": false})
    );
    assert_eq!(std::fs::read_to_string(&output).unwrap(), "old SQL\n");
    assert!(tmp_files(&dir).is_empty());
    result
}

/// tests/test_cli_emit_sql_grouped.py::test_unsupported_expression_argument_json_output_does_not_write
#[test]
fn test_unsupported_expression_argument_json_output_does_not_write() {
    for (projection, expected_code) in [
        ("value = sum(amount / tax)", "PIE-S2315"),
        ("value = sum(amount % tax)", "PIE-S2315"),
        ("value = count_distinct(len(status))", "PIE-S2315"),
        ("value = count_distinct(lower(amount))", "PIE-S2315"),
        ("value = count(1)", "PIE-S2315"),
        ("value = min(amount / tax)", "PIE-S2315"),
        ("value = max(score / weight)", "PIE-S2315"),
        ("value = sum(avg(amount))", "PIE-S2311"),
        (
            "value = sum(amount) if any(o.amount > 0 for o in orders) else 1",
            "PIE-S2310",
        ),
    ] {
        // A `/` of two Int values also warns that it truncates (PIE-S2106).
        let mut expected = vec![expected_code];
        if projection.contains("amount / tax") {
            expected.push("PIE-S2106");
        }
        let result = refused_json(
            &expression_argument_source(projection, false, None),
            &expected,
        );
        assert!(!result.codes().contains(&"PIE-B1000".to_owned()));
        assert_eq!(result.stages, SEMANTIC);
    }
}

/// tests/test_cli_emit_sql_grouped.py::test_invalid_satisfying_expression_argument_boundaries_do_not_write_output
#[test]
fn test_invalid_satisfying_expression_argument_boundaries_do_not_write_output() {
    for (satisfying, expected_code) in [
        ("sum(status) > 1000", "PIE-S2314"),
        ("sum(sum(amount)) > 1000", "PIE-S2311"),
        ("total > 1000", "PIE-S2323"),
    ] {
        let grouped = expected_code != "PIE-S2323";
        let body = if grouped {
            "region\n        total = sum(amount + tax)\n        \
             normalized = count_distinct(lower(trim(status)))"
        } else {
            "total = sum(amount + tax)"
        };
        let source = expression_argument_source(body, grouped, Some(satisfying));
        assert_eq!(refused_json(&source, &[expected_code]).stages, SEMANTIC);
    }
}

/// tests/test_cli_emit_sql_grouped.py::test_deferred_count_expression_forms_do_not_write_json_output
#[test]
fn test_deferred_count_expression_forms_do_not_write_json_output() {
    for (projection, expected_code) in [
        ("value = count(1)", "PIE-S2315"),
        ("value = count(amount > 1)", "PIE-S2315"),
        ("value = count_if(active)", "PIE-S2103"),
        ("value = min(amount % tax)", "PIE-S2315"),
        ("value = max(amount % tax)", "PIE-S2315"),
        ("value = count(count())", "PIE-S2311"),
        (
            "value = count(amount) if any(o.amount > 0 for o in orders) else 1",
            "PIE-S2310",
        ),
    ] {
        let source = format!(
            "{COUNT_EXPRESSION_SHAPE}{ORDERS}table aggregate_stats:\n    from orders\n    \
             select:\n        {projection}\n"
        );
        let result = refused_json(&source, &[expected_code]);
        assert!(!result.codes().contains(&"PIE-B1000".to_owned()));
        assert_eq!(result.stages, SEMANTIC);
    }
}

/// tests/test_cli_emit_sql_grouped.py::test_cli_json_count_field_backend_error_does_not_write_output
#[test]
fn test_cli_json_count_field_backend_error_does_not_write_output() {
    let dir = scratch();
    // `tests/fixtures/phase23/postgres_count_field_aggregate.pietto`.
    let input = write(
        &dir,
        "postgres_count_field_aggregate.pietto",
        "shape Order:\n    status: Text\n    amount: Int | None\n    score: Float | None\n\n\
         source orders: Order = postgres.table(\"orders\")\n\n\
         table order_completeness:\n    from orders\n    where status == \"paid\"\n    select:\n        \
         total = count()\n        known_amounts = count(amount)\n        \
         known_scores = count(orders.score)\n",
    );
    let output = write(&dir, "backend-error.sql", "original SQL\n");
    let mut location = diagnostic(Some(s(&input)), "PIE-B1000", "unsupported backend case");
    let forged = std::sync::Arc::make_mut(&mut location);
    forged.location = std::sync::Arc::new(pietto_diag::errors::SourceLocation::new(
        Some(s(&input).into()),
        1,
        1,
        Some(1),
        Some(1),
    ));
    stand_in_sql(vec![], vec![location]);
    let result = run(&[
        "emit-sql",
        s(&input),
        "--dialect",
        "postgres",
        "--format",
        "json",
        "--output",
        s(&output),
    ]);
    assert_eq!(result.code, 1, "{result:?}");
    let document = result.json();
    assert_eq!(document["ok"], false);
    assert_eq!(result.codes(), ["PIE-B1000"]);
    assert_eq!(document["cli_errors"], json!([]));
    assert_eq!(document["artifacts"], json!([]));
    assert_eq!(
        document["output"],
        json!({"path": s(&output), "written": false})
    );
    assert_eq!(std::fs::read_to_string(&output).unwrap(), "original SQL\n");
    assert_eq!(result.stages, SQL);
}

/// tests/test_cli_emit_sql_grouped.py::test_invalid_grouped_order_json_output_does_not_replace_existing_file
#[test]
fn test_invalid_grouped_order_json_output_does_not_replace_existing_file() {
    let source = format!(
        "{SOURCE_SHAPE}{ORDERS}table grouped_orders:\n    from orders\n    group by:\n        \
         region\n    select:\n        region\n        total = sum(amount + tax)\n    \
         order by:\n        sum(amount)\n"
    );
    assert_eq!(refused_json(&source, &["PIE-S2321"]).stages, SEMANTIC);
}

/// tests/test_cli_emit_sql_grouped.py::test_invalid_numeric_literal_aggregate_json_output_does_not_replace_file
#[test]
fn test_invalid_numeric_literal_aggregate_json_output_does_not_replace_file() {
    let source = format!(
        "{SOURCE_SHAPE}{ORDERS}table aggregate_stats:\n    from orders\n    select:\n        \
         value = sum(amount / tax)\n"
    );
    // `amount / tax` divides two Int values, so it also warns (PIE-S2106).
    assert_eq!(
        refused_json(&source, &["PIE-S2315", "PIE-S2106"]).stages,
        SEMANTIC
    );
}
