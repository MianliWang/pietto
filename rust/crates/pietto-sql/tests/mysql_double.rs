//! `is_mysql_double` over a node that two parents share, as an IR built by cloning an `Arc`
//! holds: it decides each node once, by identity, and skips a decided node it meets again.

use std::sync::Arc;

use pietto_ir::ir::model::{BinaryIR, DefinitionIR, ExpressionIR};
use pietto_ir::oracle_codec::{dec_ScriptIR, lookup, parse};
use pietto_sql::sql::mysql_expressions::is_mysql_double;

#[test]
fn a_float_sum_of_one_shared_field_is_a_double() {
    let field = crate::oracle_expressions::dump_text()
        .lines()
        .filter_map(|line| lookup(&parse(line), "ir").map(dec_ScriptIR))
        .flat_map(|script| script.definitions)
        .filter_map(|definition| match definition {
            DefinitionIR::RelationIR(relation) => Some(relation),
            _ => None,
        })
        .flat_map(|relation| relation.projections.clone())
        .map(|projection| projection.expression.clone())
        .find(|expression| {
            matches!(expression, ExpressionIR::FieldRefIR(field)
                if field.value_type.canonical_name == "Float")
        })
        .expect("a Float field in the edge dump");
    let ExpressionIR::FieldRefIR(reference) = &field else {
        unreachable!()
    };
    let sum = |right: ExpressionIR| {
        ExpressionIR::BinaryIR(Arc::new(BinaryIR {
            span: reference.span.clone(),
            value_type: reference.value_type.clone(),
            left: field.clone(),
            operator: "+".to_owned(),
            right,
        }))
    };
    // The same field read twice by one node, and two equal fields: one answer.
    assert!(is_mysql_double(&sum(field.clone())));
    assert!(is_mysql_double(&sum(ExpressionIR::FieldRefIR(Arc::new(
        (**reference).clone()
    )))));
}
