use std::sync::Arc;

use pietto_emit::_project::project_sql_emission_ast::{RowColumn, Unit};
use pietto_emit::_project::project_sql_emission_rows::{RowValue, SQLOperation, mysql_sum_test};
use pietto_emit::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery as Query;
use pietto_plan::_project::project_sql_emission_parameters::{
    PyValue, SQLAnchor, SQLLiteral, SQLUnary,
};
use pietto_plan::py::{SQLAnchorOrSQLUnary, SQLLiteralOrSQLParameter as Leaf};
use pyvalue::PyInt;

use crate::forge::{build_case, cases};
use crate::forge_l5fx_qbir::FIXTURE;

/// tests/test_sql_conditional_aggregates.py::test_mysql_g7_test_sign_belongs_to_the_unary_operator
#[test]
fn test_mysql_g7_test_sign_belongs_to_the_unary_operator() {
    let (_, calls) = cases(
        FIXTURE,
        "test_sql_conditional_aggregates",
        "test_mysql_g7_test_sign_belongs_to_the_unary_operator",
    )
    .remove(0);
    let case = build_case(&calls[0]);
    let Query::SQLRowQuery(query) = case.query() else {
        panic!("type(outcome.artifact.ast) is SQLRowQuery")
    };
    let Unit::Row(body) = &query.bodies[0] else {
        panic!("bodies[0] is a row body")
    };
    let RowColumn::AggregateValue(column) = &body.columns[0] else {
        panic!("columns[0] is an aggregate value column")
    };
    let comparison = column.delimiter.clone().expect("a delimiter");
    let RowValue::SQLOperation(operation) = &comparison else {
        panic!("the delimiter is a comparison")
    };
    let [left, RowValue::SQLUnary(minus)] = operation.operands.as_slice() else {
        panic!("left, minus = comparison.operands")
    };
    let SQLAnchorOrSQLUnary::SQLAnchor(anchor) = &minus.operand else {
        panic!("anchor = minus.operand")
    };
    let Leaf::SQLLiteral(literal) = &anchor.operand else {
        panic!("anchor.operand is a literal")
    };
    assert!(matches!(&literal.value, PyValue::Int(v) if *v == PyInt::from(5)));
    assert!(mysql_sum_test(&case.ast, &comparison));
    // negative = replace(anchor, operand=replace(anchor.operand, value=-5))
    let negative = Arc::new(SQLAnchor {
        original: anchor.original.clone(),
        physical_type: anchor.physical_type.clone(),
        operand: Leaf::SQLLiteral(Arc::new(SQLLiteral {
            original: literal.original.clone(),
            site: literal.site.clone(),
            value: PyValue::Int(PyInt::from(-5)),
        })),
    });
    // for right in (negative, replace(minus, operand=negative))
    let rights = [
        RowValue::SQLAnchor(negative.clone()),
        RowValue::SQLUnary(Arc::new(SQLUnary {
            original: minus.original.clone(),
            operand: SQLAnchorOrSQLUnary::SQLAnchor(negative.clone()),
        })),
    ];
    for right in rights {
        // replace(comparison, operands=(left, right))
        let forged = RowValue::SQLOperation(Arc::new(SQLOperation {
            original: operation.original.clone(),
            kind: operation.kind.clone(),
            operands: vec![left.clone(), right],
            repeats: Vec::new(),
            realization: operation.realization.clone(),
        }));
        assert!(!mysql_sum_test(&case.ast, &forged));
    }
}
