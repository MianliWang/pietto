//! `tests/test_semantic_relation_schemas.py`.

use pietto_ast::ast_nodes::Definition;
use pietto_semantic::py::TableDefOrQueryDef;
use pietto_semantic::semantic::model::EffectiveNullability;

use crate::forge;

/// tests/test_semantic_relation_schemas.py::test_a_long_chain_of_computed_tables_is_refined_in_linear_work
///
/// Inject: Python counts the tables `type_relation_expressions` types per
/// pass (below `4 * (count + 1)` in all); that counter has no Rust seam (Q2).
/// The 150-table chain's types and its one diagnostic, in both orders, are
/// ported (l5tsem3 keeps the public rewrite of this name in Python).
#[test]
fn test_a_long_chain_of_computed_tables_is_refined_in_linear_work() {
    let count = 150;
    for reverse in [false, true] {
        let mut tables: Vec<String> = (1..=count)
            .map(|index| {
                format!(
                    "table t{index}:\n    from t{}\n    select:\n        a = a + 1\n",
                    index - 1
                )
            })
            .collect();
        if reverse {
            tables.reverse();
        }
        let source = format!(
            "shape T:\n    a: Int\nsource t0: T = postgres.table(\"t0\")\n{}table last:\n    from t{count}\n    select:\n        b = missing\n",
            tables.concat()
        );
        let (_, _, result) = forge::analyze(&source, "relations.pietto");
        for index in 1..=count {
            let Definition::TableDef(table) = result.model.relation_symbols[&format!("t{index}")]
            else {
                panic!("t{index} is a table")
            };
            let field = &result.model.relation_row_schemas[&TableDefOrQueryDef::TableDef(table)]
                .fields["a"];
            assert_eq!(
                (field.resolved_type.name.as_str(), field.nullability),
                ("Int", EffectiveNullability::Unknown)
            );
        }
        let located: Vec<(String, i64, i64)> = result
            .diagnostics
            .iter()
            .map(|item| (item.code.clone(), item.location.line, item.location.column))
            .collect();
        assert_eq!(
            located,
            [("PIE-S2102".to_owned(), 4 * count + 7, 13)],
            "reverse {reverse}"
        );
    }
}
