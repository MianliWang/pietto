use std::sync::Arc;

use pietto_emit::_project::project_sql_emission_ast::Unit;
use pietto_emit::_project::project_sql_emission_values::{ValuesBody, ValuesOutputColumn};
use pietto_emit::_project::project_sql_emission_verification::{
    verify_row_bytes, verify_row_query,
};
use pietto_project_core::_project::project_values::ProjectValuesLiteral as Literal;
use pyvalue::PyInt;

use crate::forge::{build_case, cases, rendered_with, swap_unit};
use crate::forge_l5fx_emit::FIXTURE;

/// `replace(unit, rows=..., columns=...)`.
fn values_with(
    unit: &ValuesBody,
    rows: Option<Vec<Vec<Literal>>>,
    columns: Option<Vec<Arc<ValuesOutputColumn>>>,
) -> ValuesBody {
    ValuesBody {
        definition: unit.definition.clone(),
        body: unit.body.clone(),
        index: unit.index,
        columns: columns.unwrap_or_else(|| unit.columns.clone()),
        rows: rows.unwrap_or_else(|| unit.rows.clone()),
        terminals: unit.terminals.clone(),
        r#final: unit.r#final,
        symbol: unit.symbol.clone(),
        cte_columns: unit.cte_columns.clone(),
        scope: unit.scope.clone(),
        predicate: (),
        aggregation: (),
        window: (),
        function: unit.function.clone(),
        arguments: unit.arguments.clone(),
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

/// tests/test_sql_values.py::test_the_independent_checks_reject_a_changed_values_unit
#[test]
fn test_the_independent_checks_reject_a_changed_values_unit() {
    for (id, calls) in cases(
        FIXTURE,
        "test_sql_values",
        "test_the_independent_checks_reject_a_changed_values_unit",
    ) {
        let case = build_case(&calls[0]);
        let artifact = case.artifact();
        let query = &artifact.ast;
        let found: Vec<_> = (case.units().into_iter())
            .filter_map(|u| match u {
                Unit::Values(v) => Some(v),
                _ => None,
            })
            .collect();
        assert_eq!(found.len(), 1, "{id}");
        let unit = &found[0];
        assert!(
            verify_row_query(&case.ast, &artifact.request, query, None),
            "{id}"
        );
        assert_eq!(
            verify_row_bytes(&case.ast, query, &artifact.rendered),
            Ok(true),
            "{id}"
        );
        let changed_rows = values_with(
            unit,
            Some(vec![
                vec![Literal::Int(PyInt::from(1)), Literal::Str("a".into())],
                vec![Literal::Int(PyInt::from(3)), Literal::None],
            ]),
            None,
        );
        let changed_type = values_with(
            unit,
            None,
            Some(vec![
                physical(&unit.columns[0], "pg_int4"),
                unit.columns[1].clone(),
            ]),
        );
        for changed in [changed_rows, changed_type] {
            let swapped = swap_unit(
                query,
                &Unit::Values(unit.clone()),
                Unit::Values(Arc::new(changed)),
            );
            assert!(
                !verify_row_query(&case.ast, &artifact.request, &swapped, None),
                "{id}"
            );
        }
        let tampered = rendered_with(
            &artifact.rendered,
            (std::str::from_utf8(&artifact.rendered.sql).expect("UTF-8"))
                .replace("CAST(2 AS", "CAST(3 AS")
                .into_bytes(),
        );
        assert_ne!(tampered.sql, artifact.rendered.sql, "{id}");
        assert_eq!(
            verify_row_bytes(&case.ast, query, &tampered),
            Ok(false),
            "{id}"
        );
    }
}
