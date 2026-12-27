//! The SQL of a relation with several grouping sets, on each target of single files. The relation
//! is made here from one with a plain GROUP BY, as the split of a query writes it: keys, flags of
//! them and aggregates.

use std::sync::Arc;

use pietto_ir::ir::model::{
    AggregateCallIR, DefinitionIR, ExpressionIR, RelationIR, ScriptIR, TypeRefIR,
};
use pietto_sql::sql::model::SqlResult;
use pietto_sql::sql::mysql::emit_mysql_sql;
use pietto_sql::sql::postgres::emit_postgres_sql;
use pietto_sql::sql::sqlite::emit_sqlite_sql;

/// `flag` and `level` stand for `grouping(nation)` and `grouping_id(region, nation)`.
const SOURCE: &str = "shape Sale:
    id: Int
    region: Int
    nation: KEY | None
    qty: Int
    sale_key = unique(id)
source sales: Sale = TARGET.table(\"sales\")

table totals:
    from sales
    group by region, nation
    select:
        region
        nation
        flag = any(o.qty > 0 for o in group)
        level = count(id)
        total = sum(qty)
        orders = count()

query report:
    from totals
    select region, nation, flag, level, total, orders
    order by level, region, nation
";

/// The IR of the file with `sets` in `totals`.
fn script(target: &str, key: &str, sets: &[&[usize]]) -> ScriptIR {
    let source = SOURCE.replace("TARGET", target).replace("KEY", key);
    let parsed = pietto_syntax::parser_api::parse_source(&source, None);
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
    let mut script = (**lowered.ir.as_ref().expect("IR")).clone();
    for item in &mut script.definitions {
        if let DefinitionIR::RelationIR(relation) = item
            && relation.name == "totals"
        {
            let relation = Arc::make_mut(relation);
            flags(relation);
            relation.grouping_sets = sets.iter().map(|set| set.to_vec()).collect();
            relation.__post_init__().expect("grouping sets");
        }
    }
    script
}

fn flags(relation: &mut RelationIR) {
    let keys = relation.group_keys.clone();
    for (name, function, arguments) in [
        ("flag", "grouping", keys[1..].to_vec()),
        ("level", "grouping_id", keys),
    ] {
        let item = (relation.projections.iter_mut())
            .find(|item| item.name.as_deref() == Some(name))
            .expect("a flag");
        let value = &item.expression;
        let value_type: Arc<TypeRefIR> = value.value_type().clone();
        let call = AggregateCallIR {
            or_zero: false,
            span: value.span().clone(),
            value_type,
            function: function.to_owned(),
            arguments,
            order_by: Vec::new(),
        };
        Arc::make_mut(item).expression = ExpressionIR::AggregateCallIR(Arc::new(call));
    }
}

/// The SQL of `report`.
fn sql(result: &SqlResult) -> String {
    assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
    let artifact = result.artifacts.iter().find(|item| item.name == "report");
    artifact.expect("the SQL of the query").sql.clone()
}

const ROLLUP: &[&[usize]] = &[&[0, 1], &[0], &[]];
const CUBE: &[&[usize]] = &[&[0, 1], &[0], &[1], &[]];

/// A statement with one blank between its words.
fn words(sql: &str) -> String {
    sql.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[test]
fn postgresql_writes_the_clause() {
    for (sets, clause) in [
        (ROLLUP, "GROUP BY ROLLUP (\"region\", \"nation\") )"),
        (CUBE, "GROUP BY CUBE (\"region\", \"nation\") )"),
        (
            &ROLLUP[..2],
            "GROUP BY GROUPING SETS ( (\"region\", \"nation\"), (\"region\") ) )",
        ),
    ] {
        let sql = words(&sql(&emit_postgres_sql(&script("postgres", "Text", sets))));
        assert!(sql.contains(clause), "{sql}");
        assert!(sql.contains("(GROUPING(\"nation\") = 1) AS \"flag\""));
        assert!(sql.contains("CAST(GROUPING(\"region\", \"nation\") AS bigint) AS \"level\""));
    }
}

#[test]
fn mysql_writes_the_chains_and_the_total_of_no_row() {
    let mysql = |key: &str, sets| {
        let result = emit_mysql_sql(&script("mysql", key, sets), false).expect("SQL");
        words(&sql(&result))
    };
    let whole = mysql("Int", ROLLUP);
    assert!(
        whole.contains(
            "FROM (SELECT 1 AS `one`) AS `__pietto_one` LEFT JOIN ( SELECT \
         COALESCE(`region`, `region`) AS `region`, `nation` AS `nation`, \
         GROUPING(`nation`) AS `flag`, GROUPING(COALESCE(`region`, `region`), `nation`) AS `level`, SUM(`qty`) AS `total`, COUNT(*) AS `orders` \
         FROM `sales` GROUP BY COALESCE(`region`, `region`), `nation` WITH ROLLUP \
         UNION ALL SELECT NULL, NULL, NULL, NULL, NULL, NULL HAVING COUNT(*) = 0 \
         ) AS `__pietto_totals` ON TRUE LIMIT 18446744073709551615"
        ),
        "{whole}"
    );
    for empty in ["`flag`, 1", "`level`, 3", "`orders`, 0"] {
        assert!(whole.contains(&format!("COALESCE(`__pietto_totals`.{empty})")));
    }
    // No total over all, so no row of no input, and a test in place of the set left out.
    let two = mysql("Int", &ROLLUP[..2]);
    assert!(two.contains(
        "GROUPING(COALESCE(`region`, `region`), `nation`) AS `__pietto_set` FROM `sales` \
         GROUP BY COALESCE(`region`, `region`), `nation` WITH ROLLUP HAVING `__pietto_set` IN (0, 1) \
         UNION ALL SELECT NULL, NULL, NULL, NULL, NULL, NULL, NULL HAVING COUNT(*) = 0 LIMIT"
    ));
    assert!(!two.contains("LEFT JOIN"));
    // ANY_VALUE would show the nation of another group.
    let text = mysql("Text", CUBE);
    assert!(!text.contains("ANY_VALUE"));
    assert!(
        text.contains("`nation` COLLATE utf8mb4_0900_bin AS `nation`, GROUPING("),
        "{text}"
    );
    assert!(text.contains(
        "UNION ALL SELECT NULL AS `region`, `nation` COLLATE utf8mb4_0900_bin AS `nation`, \
         FALSE AS `flag`, \
         2 AS `level`, SUM(`qty`) AS `total`, COUNT(*) AS `orders` FROM `sales` \
         GROUP BY `nation` COLLATE utf8mb4_0900_bin LIMIT"
    ));
    assert_eq!(text.matches("WITH ROLLUP").count(), 1);
}

#[test]
fn sqlite_writes_one_select_for_each_set() {
    let sql = words(&sql(&emit_sqlite_sql(
        &script("sqlite", "Text", CUBE),
        None,
    )));
    assert_eq!(sql.matches(" UNION ALL ").count(), 3);
    for shown in [
        "`sales`.`nation` AS `nation`, 0 AS `flag`, 0 AS `level`",
        "NULL AS `nation`, 1 AS `flag`, 1 AS `level`",
        "NULL AS `region`, `sales`.`nation` AS `nation`, 0 AS `flag`, 2 AS `level`",
        "NULL AS `region`, NULL AS `nation`, 1 AS `flag`, 3 AS `level`",
    ] {
        assert!(sql.contains(shown), "{sql}");
    }
    // The total over all has no GROUP BY, which gives its row for no input.
    assert_eq!(sql.matches("GROUP BY").count(), 3);
}
