//! The keys of a relation as `pietto_sql::sql::mysql_ctes::Reader::is_key` finds them: MySQL pushes
//! a reader's test of a computed output down into a relation that it keeps where that output is
//! one of them.

use std::collections::HashMap;
use std::sync::Arc;

use pietto_ir::ir::model::{DefinitionIR, ExpressionIR, RelationIR};
use pietto_sql::sql::mysql_ctes::Ctes;

const SOURCE: &str = "shape T:
    id: Int
    u: Text | None
    v: Int | None
    t_key = unique(id)
source t: T = mysql.table(\"t\")

table w:
    from t
    select id, c = coalesce(v, 0)
table grouped:
    from t
    let p = w
    left join p on t.id == p.id
    let k = p.c + 1
    group by:
        k
        t.u
    select:
        k
        u = t.u
        above = k + 1
        n = count()
table windowed:
    from t
    let p = w
    left join p on t.id == p.id
    select:
        k = p.c + 1
        r = rank() window(partition by t.u order by t.id)
        s = sum(t.v) window(partition by p.c)
";

/// The relations of a file by name.
fn relations(source: &str) -> HashMap<String, Arc<RelationIR>> {
    let parsed = pietto_syntax::parser_api::parse_source(source, None);
    assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
    let mut nodes = parsed.nodes;
    let script = parsed.ast.expect("an AST");
    let semantic = pietto_semantic::semantic::analyzer::analyze(&mut nodes, script, None);
    assert!(
        semantic.diagnostics.is_empty(),
        "{:?}",
        semantic.diagnostics
    );
    let root = semantic.script.expect("a script");
    let lowered = pietto_ir::ir::builder::build_ir(&nodes, root, &semantic.model).expect("IR");
    let script = lowered.ir.as_ref().expect("IR");
    (script.definitions.iter())
        .filter_map(|item| match item {
            DefinitionIR::RelationIR(item) => Some((item.name.clone(), item.clone())),
            _ => None,
        })
        .collect()
}

#[test]
fn the_keys_are_those_of_group_by_and_the_partitions_of_the_windows() {
    let relations = relations(SOURCE);
    let ctes = Ctes::default();
    // The computed outputs, which `Reader::output` asks about.
    let keys = |name: &str| {
        let relation = &relations[name];
        let reader = ctes.reader(relation, "");
        (relation.projections.iter())
            .filter(|item| !matches!(item.expression, ExpressionIR::FieldRefIR(_)))
            .filter(|item| reader.is_key(&item.expression))
            .filter_map(|item| item.name.clone())
            .collect::<Vec<_>>()
    };
    // The `let` that the relation groups by, not an expression over it or an aggregate.
    assert_eq!(keys("grouped"), ["k"]);
    // Pietto partitions a window by fields only, so no computed output is such a key.
    assert!(keys("windowed").is_empty());
    let windowed = &relations["windowed"];
    let reader = ctes.reader(windowed, "");
    let ExpressionIR::WindowCallIR(rank) = &windowed.projections[1].expression else {
        panic!("rank() is a window call");
    };
    let ExpressionIR::AggregateWindowCallIR(sum) = &windowed.projections[2].expression else {
        panic!("sum() is an aggregate window call");
    };
    assert!(reader.is_key(&rank.spec.partition_by[0]));
    assert!(reader.is_key(&sum.spec.partition_by[0]));
    assert!(!reader.is_key(&rank.spec.order_by[0].expression));
}
