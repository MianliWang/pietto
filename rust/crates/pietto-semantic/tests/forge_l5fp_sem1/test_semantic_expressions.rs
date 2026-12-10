//! `tests/test_semantic_expressions.py`: `_null_reads` over let DAGs. The
//! Python tests count `_callee_name` calls through a monkeypatched module
//! attribute (inject: a call counter); that half has no Rust seam (Q2, no
//! `forge-counters` feature in pietto-semantic). The values, the analysis
//! and, for the shared DAG, termination at a depth where any re-expansion
//! would take `2**18` walks are ported.

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{Definition, Expr};
use pietto_semantic::semantic::expressions::{_UNKNOWN_VALUE_TYPE, _null_reads, Lets};
use pietto_semantic::semantic::model::RowSchema;

use crate::forge;
use crate::forge_l5fp_sem1::common::{codes, message};

const Q1_SOURCE: &str = "shape User:\n    count: Int\n    name: Text | None\n    active: Bool | None\nsource users: User = postgres.table(\"users\")\n";

/// The last table's `naming_declarations` as `{name: expression}`.
fn bindings(
    ast: &pietto_ast::ast_nodes::Ast,
    script: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::Script>,
) -> IndexMap<String, Expr> {
    let Some(Definition::TableDef(table)) = ast.get(script).definitions.last().copied() else {
        panic!("a table last")
    };
    ast.get(table)
        .naming_declarations
        .iter()
        .map(|item| (ast.get(*item).name.clone(), ast.get(*item).expression))
        .collect()
}

/// tests/test_semantic_expressions.py::test_null_value_reads_bound_shared_dags_by_identity
#[test]
fn test_null_value_reads_bound_shared_dags_by_identity() {
    let depth = 18;
    let lets: String = (1..=depth)
        .map(|i| format!("    let a{i} = coalesce(a{}, a{})\n", i - 1, i - 1))
        .collect();
    let source = format!(
        "{Q1_SOURCE}table projected:\n    from users\n\n    let a0 = None\n{lets}    select:\n        count\n"
    );
    let (mut ast, script) = forge::parse(&source, "expressions.pietto");
    let bindings = bindings(&ast, script);
    assert_eq!(
        bindings.keys().cloned().collect::<Vec<_>>(),
        (0..=depth).map(|i| format!("a{i}")).collect::<Vec<_>>()
    );
    let types: IndexMap<String, _> = bindings
        .keys()
        .map(|name| (name.clone(), _UNKNOWN_VALUE_TYPE.clone()))
        .collect();
    let reads = _null_reads(
        &ast,
        &[
            bindings[&format!("a{depth}")],
            bindings[&format!("a{}", depth - 1)],
        ],
        &RowSchema::default(),
        Some(&types),
        Some(Lets::Plain(&bindings)),
        true,
        None,
    );
    assert_eq!(reads, [true, true]);
    let result = pietto_semantic::semantic::analyzer::analyze(&mut ast, script, None);
    assert!(
        result.diagnostics.is_empty(),
        "{:?}",
        codes(&result.diagnostics)
    );
}

/// tests/test_semantic_expressions.py::test_null_value_reads_terminate_composite_self_references
#[test]
fn test_null_value_reads_terminate_composite_self_references() {
    let source = "shape Row:\n    id: Int\nsource items: Row = postgres.table(\"items\")\ntable projected:\n    from items\n\n    let a = coalesce(a, a)\n    select:\n        v = coalesce(a, 0)\n";
    let (mut ast, script) = forge::parse(source, "expressions.pietto");
    let bindings = bindings(&ast, script);
    assert_eq!(bindings.keys().collect::<Vec<_>>(), ["a"]);
    let types: IndexMap<String, _> =
        IndexMap::from([("a".to_owned(), _UNKNOWN_VALUE_TYPE.clone())]);
    let reads = _null_reads(
        &ast,
        &[bindings["a"]],
        &RowSchema::default(),
        Some(&types),
        Some(Lets::Plain(&bindings)),
        true,
        None,
    );
    assert_eq!(reads, [false]);
    let result = pietto_semantic::semantic::analyzer::analyze(&mut ast, script, None);
    let located: Vec<(String, String, i64, i64)> = result
        .diagnostics
        .iter()
        .map(|d| {
            (
                d.code.clone(),
                message(d),
                d.location.line,
                d.location.column,
            )
        })
        .collect();
    let row = |column| {
        (
            "PIE-S2330".to_owned(),
            "Let binding cannot reference itself: a".to_owned(),
            7,
            column,
        )
    };
    assert_eq!(located, [row(22), row(25)]);
}
