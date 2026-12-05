//! `compiled_operator_records` (py `project_query_block_ir.py:5281`): an unnest record moves to
//! just before the JOIN its `layout[2]` names; an unnest whose JOIN is no relation fails closed.

use std::sync::Arc;

use indexmap::IndexMap;
use pietto_project_base::_project::project_compiled_schema::{
    Address, CompiledError, Record, SchemaError, Value,
};
use pietto_qbir::_project::project_query_block_ir::compiled_operator_records;

fn records(items: Vec<Record>) -> IndexMap<Arc<Address>, Arc<Record>> {
    items
        .into_iter()
        .map(|record| (Arc::new(record.address.clone()), Arc::new(record)))
        .collect()
}

fn plain(kind: &str, position: i64) -> Record {
    Record {
        address: Address::new(kind, position),
        values: Vec::new(),
    }
}

/// An unnest record (`owner, position, source, fields, outputs, layout`) laid out before `join`.
fn unnest(position: i64, join: Address) -> Record {
    let mut values = vec![Value::None; 5];
    values.push(Value::Tuple(vec![
        Value::Int(0),
        Value::Int(0),
        Value::Address(join),
    ]));
    Record {
        address: Address::new("unnest", position),
        values,
    }
}

fn kinds(result: &[Arc<Record>]) -> Vec<String> {
    result
        .iter()
        .map(|record| format!("{}:{}", record.address.kind, record.address.position))
        .collect()
}

#[test]
fn unnest_precedes_its_join() {
    let input = records(vec![
        plain("source", 0),
        plain("port", 0),
        unnest(0, Address::new("join", 0)),
        plain("join", 0),
        plain("result", 0),
    ]);
    let result = compiled_operator_records(&input).unwrap();
    assert_eq!(
        kinds(&result),
        ["source:0", "unnest:0", "join:0", "result:0"]
    );
}

#[test]
fn unnest_without_a_relation_fails_closed() {
    let input = records(vec![plain("source", 0), unnest(0, Address::new("port", 0))]);
    assert_eq!(
        compiled_operator_records(&input).unwrap_err(),
        SchemaError::Compiled(CompiledError::new("COMPILED_IR_UNNEST"))
    );
    let shared = records(vec![
        unnest(0, Address::new("join", 0)),
        unnest(1, Address::new("join", 0)),
        plain("join", 0),
    ]);
    assert_eq!(
        compiled_operator_records(&shared).unwrap_err(),
        SchemaError::Compiled(CompiledError::new("COMPILED_IR_UNNEST"))
    );
}
