//! `_forged_unit` stubs `build_values_unit` so the changed unit is the one realized, rendered and
//! required; `_realize_row_query` then refuses with `PIE-B1008 internal_plan_ast_correspondence` exactly
//! when `verify_row_query` rejects the realized query. The ports build the honest query, put the
//! changed unit in its place (INDEX §4 stub route) and ask that verifier; an unchanged copy in
//! the same place verifies (the control).

use std::sync::Arc;

use pietto_emit::_project::project_sql_emission_ast::{SQLSymbol, Unit};
use pietto_emit::_project::project_sql_emission_values::{
    SERIES_IDENTITY, ValuesBody, ValuesOutputColumn,
};
use pietto_emit::_project::project_sql_emission_verification::{
    verify_row_bytes, verify_row_query,
};

use crate::forge::{Case, Record, build_case, cases, rendered_with, replace_unit};
use crate::forge_l5fx_qbir::FIXTURE;

/// `tests/test_sql_table_function.py`'s `EXPECTED["let_join"]`.
const LET_JOIN_SQL: &str = concat!(
    r#"WITH "p0" ("c0") AS (SELECT "n"."n" FROM pg_catalog.generate_series("#,
    r#"CAST(1 AS pg_catalog.int8), CAST(2 AS pg_catalog.int8), "#,
    r#"CAST(1 AS pg_catalog.int8)) AS "n"("n")), "#,
    r#""p1" ("c0") AS (SELECT "s0"."c0" AS "c0" FROM "p0" AS "s0"), "#,
    r#""p2" ("c0", "c1", "c2") AS (SELECT "m0"."order.id" AS "c0", "#,
    r#""m0"."key value" AS "c1", "m1"."c0" AS "c2" "#,
    r#"FROM "public"."phase66 lhs é" AS "m0" INNER JOIN "p1" AS "m1" "#,
    r#"ON ("m0"."order.id" = "m1"."c0")) "#,
    r#"SELECT "t0"."c0" AS "a", "t0"."c2" AS "b" FROM "p2" AS "t0""#,
);

/// One build of a test whose every call builds the same project (the control and each change
/// rebuild it in Python).
fn one_case(function: &str, calls: usize) -> (Case, Vec<Record>) {
    let (_, records) = cases(FIXTURE, "test_sql_table_function", function).remove(0);
    assert_eq!(records.len(), calls);
    for record in &records {
        assert_eq!(
            (&record.files, &record.contract, &record.policy),
            (&records[0].files, &records[0].contract, &records[0].policy)
        );
    }
    (build_case(&records[0]), records)
}

/// The query's one zero-input (VALUES or series) unit.
fn values_unit(case: &Case) -> Arc<ValuesBody> {
    let found: Vec<_> = (case.units().into_iter())
        .filter_map(|u| match u {
            Unit::Values(v) => Some(v),
            _ => None,
        })
        .collect();
    assert_eq!(found.len(), 1);
    found[0].clone()
}

/// A change of `_forged_unit`: `replace(unit, **change(unit))` over the fields the tests change.
#[derive(Default)]
struct Change {
    function: Option<Option<String>>,
    arguments: Option<Vec<i64>>,
    scope: Option<Arc<SQLSymbol>>,
    columns: Option<Vec<Arc<ValuesOutputColumn>>>,
}

fn changed(unit: &ValuesBody, change: Change) -> ValuesBody {
    ValuesBody {
        definition: unit.definition.clone(),
        body: unit.body.clone(),
        index: unit.index,
        columns: change.columns.unwrap_or_else(|| unit.columns.clone()),
        rows: unit.rows.clone(),
        terminals: unit.terminals.clone(),
        r#final: unit.r#final,
        symbol: unit.symbol.clone(),
        cte_columns: unit.cte_columns.clone(),
        scope: change.scope.unwrap_or_else(|| unit.scope.clone()),
        predicate: (),
        aggregation: (),
        window: (),
        function: change.function.unwrap_or_else(|| unit.function.clone()),
        arguments: change.arguments.unwrap_or_else(|| unit.arguments.clone()),
    }
}

/// `replace(column, physical=...)`.
fn physical(column: &ValuesOutputColumn, physical: &str) -> Arc<ValuesOutputColumn> {
    Arc::new(ValuesOutputColumn {
        ordinal: column.ordinal,
        source: column.source.clone(),
        export: column.export.clone(),
        output: column.output.clone(),
        realization: column.realization.clone(),
        physical: physical.to_owned(),
        symbol: column.symbol.clone(),
        label: column.label.clone(),
        column: column.column.clone(),
    })
}

/// Whether the query with `unit` changed by `change` passes the independent row-query check.
fn verifies(case: &Case, unit: &Arc<ValuesBody>, change: Change) -> bool {
    let artifact = case.artifact();
    let forged = replace_unit(
        &artifact.ast,
        &Unit::Values(unit.clone()),
        Unit::Values(Arc::new(changed(unit, change))),
    );
    verify_row_query(&case.ast, &artifact.request, &forged, None)
}

fn sql(case: &Case) -> String {
    String::from_utf8(case.artifact().rendered.sql.clone()).expect("UTF-8")
}

/// tests/test_sql_table_function.py::test_the_emission_verifier_rejects_a_series_unit_the_builder_changed
#[test]
fn test_the_emission_verifier_rejects_a_series_unit_the_builder_changed() {
    let (case, _) = one_case(
        "test_the_emission_verifier_rejects_a_series_unit_the_builder_changed",
        7,
    );
    assert_eq!(
        (case.outcome.status.as_str(), sql(&case).as_str()),
        ("VERIFIED", LET_JOIN_SQL)
    );
    let unit = values_unit(&case);
    assert!(verifies(&case, &unit, Change::default()), "control");
    let function = unit.function.clone().expect("a series");
    let scope = &unit.scope;
    let changes = [
        Change {
            arguments: Some(vec![1, 3, 1]),
            ..Change::default()
        },
        Change {
            arguments: Some(vec![2, 1, 1]),
            ..Change::default()
        },
        Change {
            function: Some(Some(function.replace("int8", "int4"))),
            ..Change::default()
        },
        Change {
            scope: Some(Arc::new(SQLSymbol {
                position: scope.position,
                binding: scope.binding.clone(),
                name: "m".to_owned(),
            })),
            ..Change::default()
        },
        Change {
            function: Some(None),
            arguments: Some(vec![]),
            ..Change::default()
        },
        Change {
            columns: Some(vec![physical(&unit.columns[0], "pg_int4")]),
            ..Change::default()
        },
    ];
    for (position, change) in changes.into_iter().enumerate() {
        assert!(!verifies(&case, &unit, change), "{position}");
    }
}

/// tests/test_sql_table_function.py::test_a_values_unit_cannot_pass_as_a_series
#[test]
fn test_a_values_unit_cannot_pass_as_a_series() {
    let (case, _) = one_case("test_a_values_unit_cannot_pass_as_a_series", 4);
    assert_eq!(case.outcome.status, "VERIFIED");
    assert!(!sql(&case).contains("generate_series") && sql(&case).contains("VALUES"));
    let unit = values_unit(&case);
    assert!(verifies(&case, &unit, Change::default()), "control");
    let changes = [
        Change {
            function: Some(Some(SERIES_IDENTITY.to_owned())),
            arguments: Some(vec![1, 1000, 1]),
            ..Change::default()
        },
        Change {
            function: Some(Some(SERIES_IDENTITY.to_owned())),
            ..Change::default()
        },
        Change {
            arguments: Some(vec![7, 9, 1]),
            ..Change::default()
        },
    ];
    for (position, change) in changes.into_iter().enumerate() {
        assert!(!verifies(&case, &unit, change), "{position}");
    }
}

/// tests/test_sql_table_function.py::test_the_byte_verifier_rederives_every_series_token
#[test]
fn test_the_byte_verifier_rederives_every_series_token() {
    let (case, _) = one_case("test_the_byte_verifier_rederives_every_series_token", 1);
    assert_eq!(case.outcome.status, "VERIFIED");
    let artifact = case.artifact();
    let query = &artifact.ast;
    assert!(verify_row_query(&case.ast, &artifact.request, query, None));
    assert_eq!(
        verify_row_bytes(&case.ast, query, &artifact.rendered),
        Ok(true)
    );
    for (old, new) in [
        ("CAST(2 AS", "CAST(3 AS"),
        ("pg_catalog.generate_series", "generate_series"),
        (
            r#"CAST(1 AS pg_catalog.int8)) AS "n""#,
            r#"CAST(1 AS pg_catalog.int4)) AS "n""#,
        ),
        (r#"AS "n"("n")"#, r#"AS "n"("m")"#),
    ] {
        let tampered = rendered_with(
            &artifact.rendered,
            sql(&case).replacen(old, new, 1).into_bytes(),
        );
        assert_ne!(tampered.sql, artifact.rendered.sql, "{old}");
        assert_eq!(
            verify_row_bytes(&case.ast, query, &tampered),
            Ok(false),
            "{old}"
        );
    }
}
