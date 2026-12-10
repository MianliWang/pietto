//! tests/test_ir_join_lowering.py (base `c32efdd`). The file's hand-built `RelationIR`
//! violations and JOIN-fact tables are ported in `tests/join_invariants.rs` (lane l5tir); the
//! functions here forge the analyzer's own facts of a parsed source.

use std::sync::Arc;

use pietto_ast::ast_nodes::{Definition, Expr, GroupByClause, Id, NameOrDotted, QueryDef};
use pietto_ir::ir::builder::{_lower_group_keys, Derived};
use pietto_ir::ir::joins::JoinReads;
use pietto_ir::ir::lowering::LetExpansions;
use pietto_ir::ir::model::{ExpressionIR, FieldId, SymbolId, SymbolNamespace};
use pietto_semantic::py::{TableDefOrQueryDef, span};
use pietto_semantic::semantic::model::RelationJoinsInfo;

use crate::forge_l5fp_qbir2::common::{Analyzed, FACT_FAILURE, analyzed, located, relations};

const PATH: &str = "join-lowering.pietto";
const NULL_EXTENSION: &str = "relation join null extensions must match the join kind";

const INTEGRATION_PREFIX: &str = "shape Node:\n    id: Int\n    parent_id: Int | None\n\
\x20   score: Float\n    node_key = unique(id)\nsource nodes: Node = postgres.table(\"nodes\")\n";

const ROW_JOIN: &str = "query joined:\n    from nodes\n    let peer = nodes\n\
\x20   left join peer on nodes.parent_id == peer.id\n    let peer_score = peer.score\n\
\x20   let renamed_score = peer_score\n    where nodes.id > 0\n    select:\n        own = nodes.id\n\
\x20       other = peer.id\n        score = renamed_score\n    order by peer.id desc\n";

const GROUPED_JOIN: &str = "query grouped:\n    from nodes\n    let peer = nodes\n    cross join peer\n\
\x20   let peer_key = peer.id\n    let key_again = peer_key\n    let own_key = nodes.id\n\
\x20   let measure = peer.score\n    group by:\n        nodes.id\n        key_again\n    select:\n\
\x20       own = nodes.id\n        other = peer.id\n        total = count()\n\
\x20       score_total = sum(measure)\n    having:\n\
\x20       other > 0 and total > 0 and sum(measure) > 0.0\n    order by:\n        key_again desc\n\
\x20       own_key\n        score_total\n";

/// `_build_join`'s script: the last definition is the joined query.
fn last_query(built: &Analyzed) -> Id<QueryDef> {
    let Some(Definition::QueryDef(query)) = built.definitions().last().copied() else {
        panic!("a query");
    };
    query
}

fn facts(built: &Analyzed, query: Id<QueryDef>) -> RelationJoinsInfo {
    (**built
        .model
        .relation_joins
        .get(&TableDefOrQueryDef::QueryDef(query))
        .expect("JOIN facts"))
    .clone()
}

/// `build_ir(script, replace(model, relation_joins={query: damaged}))`.
fn build_damaged(
    built: &Analyzed,
    query: Id<QueryDef>,
    damaged: Option<RelationJoinsInfo>,
) -> Arc<pietto_ir::ir::model::IrResult> {
    let mut model = built.model();
    model.relation_joins.clear();
    if let Some(damaged) = damaged {
        model
            .relation_joins
            .insert(TableDefOrQueryDef::QueryDef(query), Arc::new(damaged));
    }
    built.build_with(model)
}

fn at(
    built: &Analyzed,
    node: pietto_ast::ast_nodes::NodeId,
    fact: &str,
) -> Vec<(String, String, i64, i64)> {
    let node = span(&built.ast, node);
    vec![(
        "PIE-I1000".to_owned(),
        format!("{FACT_FAILURE}{fact}"),
        node.line.into(),
        node.column.into(),
    )]
}

/// tests/test_ir_join_lowering.py::test_recursive_expression_lowering_never_falls_back_to_from_fields
#[test]
fn test_recursive_expression_lowering_never_falls_back_to_from_fields() {
    for expression in [
        "-peer.score",
        "peer.score + nodes.score",
        "peer.score if nodes.id > 0 else nodes.score",
        "peer.id in (nodes.id, 2)",
        "Float(peer.id)",
        "peer.id == nodes.id",
        "nodes.id <= peer.id <= 100",
        "peer.id is None",
        "coalesce(peer.score, nodes.score)",
    ] {
        let built = analyzed(
            &format!(
                "{INTEGRATION_PREFIX}query joined:\n    from nodes\n    let peer = nodes\n\
                 \x20   cross join peer\n    select:\n        value = {expression}\n"
            ),
            Some(PATH),
        );
        built.ir();
        let query = last_query(&built);
        let mut damaged = facts(&built, query);
        let missing: Expr = *(damaged.field_reads.iter())
            .find(|(_, reference)| reference.input == 1)
            .expect("a read of input 1")
            .0;
        damaged.field_reads.shift_remove(&missing);
        let result = build_damaged(&built, query, Some(damaged));
        assert!(result.ir.is_none(), "{expression}");
        assert_eq!(
            located(&result.diagnostics),
            at(&built, missing.raw(), "resolved JOIN field read"),
            "{expression}"
        );
    }
}

/// tests/test_ir_join_lowering.py::test_join_group_key_missing_resolution_is_reported_instead_of_skipped
#[test]
fn test_join_group_key_missing_resolution_is_reported_instead_of_skipped() {
    let built = analyzed(&format!("{INTEGRATION_PREFIX}{GROUPED_JOIN}"), Some(PATH));
    built.ir();
    let query = last_query(&built);
    let clause = built.ast.get(query).group_by_clause.expect("GROUP BY");
    let key = match built.ast.get(built.ast.get(clause).items[0]).key {
        NameOrDotted::NameExpr(id) => Expr::NameExpr(id),
        NameOrDotted::DottedNameExpr(id) => Expr::DottedNameExpr(id),
    };
    let mut damaged = facts(&built, query);
    assert!(damaged.field_reads.shift_remove(&key).is_some());
    let result = build_damaged(&built, query, Some(damaged));
    assert!(result.ir.is_none());
    assert_eq!(
        located(&result.diagnostics),
        at(&built, key.raw(), "resolved JOIN field read")
    );
}

/// tests/test_ir_join_lowering.py::test_builder_reports_join_fact_and_invariant_failures_at_first_join
#[test]
fn test_builder_reports_join_fact_and_invariant_failures_at_first_join() {
    let built = analyzed(&format!("{INTEGRATION_PREFIX}{ROW_JOIN}"), Some(PATH));
    built.ir();
    let query = last_query(&built);
    let clause = built.ast.get(query).join_clauses[0];
    for damage in ["missing", "invariant"] {
        let (damaged, fact) = if damage == "missing" {
            (None, "resolved JOIN facts".to_owned())
        } else {
            let mut info = facts(&built, query);
            Arc::make_mut(&mut info.joins[0]).null_extends.clear();
            info.joins.truncate(1);
            (Some(info), format!("JOIN invariant: {NULL_EXTENSION}"))
        };
        let result = build_damaged(&built, query, damaged);
        assert!(result.ir.is_none(), "{damage}");
        assert_eq!(
            located(&result.diagnostics),
            at(&built, clause.raw(), &fact),
            "{damage}"
        );
    }
}

/// tests/test_ir_join_lowering.py::test_duplicate_join_group_keys_deduplicate_by_input_identity
#[test]
fn test_duplicate_join_group_keys_deduplicate_by_input_identity() {
    let mut built = analyzed(&format!("{INTEGRATION_PREFIX}{GROUPED_JOIN}"), Some(PATH));
    let relation = relations(&built.ir()).pop().expect("the relation");
    let query = last_query(&built);
    let clause = built.ast.get(query).group_by_clause.expect("GROUP BY");
    // `replace(clause, items=(*clause.items, *clause.items))` as a new clause node.
    let mut doubled = built.ast.get(clause).clone();
    doubled.items = doubled
        .items
        .iter()
        .chain(&doubled.items)
        .copied()
        .collect();
    let doubled: Id<GroupByClause> = built.ast.push(doubled);
    let key = TableDefOrQueryDef::QueryDef(query);
    let duplicated = Derived {
        group_by_clause: Some(doubled),
        ..Derived::of(&built.ast, key)
    };
    let facts = facts(&built, query);
    let scope = built
        .model
        .let_scopes
        .get(&key)
        .expect("a let scope")
        .clone();
    let let_expansions: LetExpansions = (scope.bindings.iter())
        .map(|binding| {
            let binding = built.ast.get(*binding);
            (binding.name.clone(), binding.expression)
        })
        .collect();
    let join_reads = Arc::new(JoinReads {
        inputs: relation.inputs.clone(),
        field_reads: facts.field_reads.clone(),
        output_aliases: None,
    });
    let keys = _lower_group_keys(
        &built.ast,
        &duplicated,
        &built.model,
        &facts.row_schema,
        &Arc::new(SymbolId {
            namespace: SymbolNamespace::Relation,
            name: "nodes".to_owned(),
        }),
        "nodes",
        &let_expansions,
        Some(&join_reads),
    )
    .unwrap_or_else(|error| panic!("{error:?}"));
    assert_eq!(keys, relation.group_keys);
    let fields: Vec<_> = (keys.iter())
        .map(|key| {
            let ExpressionIR::FieldRefIR(key) = key else {
                panic!("a field key");
            };
            key.field.clone().map(|field| (*field).clone())
        })
        .collect();
    let input_field = |input, name: &str| {
        Some(FieldId {
            owner: Some(Arc::new(SymbolId {
                namespace: SymbolNamespace::Relation,
                name: "nodes".to_owned(),
            })),
            name: name.to_owned(),
            input: Some(input),
        })
    };
    assert_eq!(fields, [input_field(0, "id"), input_field(1, "id")]);
}

/// tests/test_ir_join_lowering.py::test_an_asof_join_lowers_its_joined_time_field_and_needs_it
#[test]
fn test_an_asof_join_lowers_its_joined_time_field_and_needs_it() {
    // `_pietto_semantic_join_asof.CANONICAL`.
    const CANONICAL: &str = "shape Order:\n    id: Int\n    product_id: Int\n    ordered_at: Timestamp\n\n\
shape Price:\n    product_id: Int\n    valid_from: Timestamp\n    amount_cents: Int\n\
\x20   price_key = unique(product_id, valid_from)\n\nsource orders: Order = postgres.table(\"shop.orders\")\n\n\
source prices: Price = postgres.table(\"shop.prices\")\n\nquery order_prices:\n    from orders\n\
\x20   let price = prices\n\
\x20   asof left join price on orders.product_id == price.product_id and orders.ordered_at >= price.valid_from\n\
\x20   select order_id = orders.id, price_cents = price.amount_cents\n";
    let built = analyzed(CANONICAL, Some("asof.pietto"));
    let lowered = built.build_with(built.model());
    assert!(lowered.diagnostics.is_empty(), "{:?}", lowered.diagnostics);
    let relations = relations(lowered.ir.as_ref().expect("IR"));
    let [relation] = &relations[..] else {
        panic!("one relation");
    };
    let [join] = &relation.joins[..] else {
        panic!("one join");
    };
    let latest = join.latest.as_ref().expect("the joined time field");
    assert_eq!(
        (latest.qualifier.as_slice(), latest.name.as_str()),
        (&["price".to_owned()][..], "valid_from")
    );
    assert_eq!(
        latest.field.as_deref(),
        Some(&FieldId {
            owner: Some(relation.inputs[1].target.clone()),
            name: "valid_from".to_owned(),
            input: Some(1),
        })
    );
    // Facts that drop the time field would render a fan-out LEFT JOIN.
    let query = last_query(&built);
    let mut damaged = facts(&built, query);
    Arc::make_mut(&mut damaged.joins[0]).latest = None;
    damaged.joins.truncate(1);
    let result = build_damaged(&built, query, Some(damaged));
    assert!(result.ir.is_none());
    let pairs: Vec<_> = (located(&result.diagnostics).into_iter())
        .map(|(code, message, _, _)| (code, message))
        .collect();
    assert_eq!(
        pairs,
        [(
            "PIE-I1000".to_owned(),
            format!("{FACT_FAILURE}resolved JOIN facts")
        )]
    );
}
