use crate::parser_api::{_parse_contained, ParseResult, Reading, parse_source};
use crate::source_format::format_source;
use crate::tokens::RULE_recursiveStep;
use pietto_ast::ast_nodes::{Definition, Expr, LetRelationDef, LiteralValue, RelationBody};

const GRAPH: &str = "query q:
    let walk:
        recursive union all limit 3:
            anchor 1
            step 1, 2
            step 1, 3
            step 2, 4
            step 3, 4
            step 4, 1
    from walk
    select vertex, depth
";

const SOURCES: &str = "shape Seed:
    id: Int | None

shape Edge:
    src: Int
    dst: Int | None

source seeds: Seed = postgres.table(\"app.seeds\")
source edges: Edge = postgres.table(\"app.edges\")

query q:
    let walk:
        recursive union all limit 3:
            anchor seeds.id
            step edges.src, edges.dst
    from walk
    select vertex, depth
";

fn locals(p: &ParseResult) -> Vec<&LetRelationDef> {
    assert!(p.diagnostics.is_empty(), "{:?}", p.diagnostics);
    let ast = &p.nodes;
    let Some(Definition::BlockRelationDef(b)) = ast.get(p.ast.unwrap()).definitions.last() else {
        panic!("expected a block");
    };
    ast.get(*b)
        .let_relations
        .iter()
        .map(|&n| ast.get(n))
        .collect()
}

fn values(p: &ParseResult) -> Vec<Vec<Option<i64>>> {
    let ast = &p.nodes;
    let RelationBody::ValuesBody(v) = locals(p)[0].body else {
        panic!("expected VALUES");
    };
    let body = ast.get(v);
    assert_eq!(ast.get(body.columns[0]).name, "vertex");
    let mut identities = std::collections::BTreeSet::new();
    body.rows
        .iter()
        .map(|&r| {
            let row = ast.get(r);
            assert!(identities.insert(row.span.occurrence));
            row.values
                .iter()
                .map(|expr| {
                    let Expr::LiteralExpr(k) = expr else {
                        panic!("expected a literal")
                    };
                    match &ast.get(*k).value {
                        LiteralValue::None => None,
                        LiteralValue::Int(n) => Some(n.decimal_unlimited().parse().unwrap()),
                        _ => panic!("expected a vertex or depth"),
                    }
                })
                .collect()
        })
        .collect()
}

#[test]
fn copies_retain_edge_positions_and_the_original_cst() {
    let mut trees = Vec::new();
    let p = _parse_contained(GRAPH, None, Reading::MODERN, Some(&mut trees));
    let expected = [(1, 0), (2, 1), (3, 1), (4, 2), (4, 2), (1, 3), (1, 3)];
    assert_eq!(values(&p), expected.map(|(v, d)| vec![Some(v), Some(d)]));
    let RelationBody::ValuesBody(v) = locals(&p)[0].body else {
        unreachable!()
    };
    let lines: Vec<_> = p
        .nodes
        .get(v)
        .rows
        .iter()
        .map(|&r| p.nodes.get(r).span.line)
        .collect();
    assert_eq!(lines, [4, 5, 6, 7, 8, 9, 9]);
    let tree = trees.pop().unwrap();
    assert_eq!(
        tree.nodes
            .iter()
            .filter(|n| n.rule == RULE_recursiveStep)
            .count(),
        5
    );
    assert_eq!(tree.source, GRAPH);
    let formatted = format_source(GRAPH, None).unwrap().source.unwrap();
    assert!(formatted.contains("recursive union all limit 3:"));
    assert_eq!(values(&parse_source(&formatted, None)), values(&p));
}

#[test]
fn distinct_converges_on_vertices_including_null_and_integer_limits() {
    let src = GRAPH.replace("all limit 3","distinct").replace("vertex, depth","vertex")
        .replace("anchor 1","anchor 1\n            anchor None\n            anchor 1")
        .replace("step 4, 1","step 4, 1\n            step 4, None\n            step None, 99\n            step 1, -9223372036854775808\n            step -9223372036854775808, 9223372036854775807");
    assert_eq!(
        values(&parse_source(&src, None)),
        [
            Some(1),
            None,
            Some(2),
            Some(3),
            Some(i64::MIN),
            Some(4),
            Some(i64::MAX)
        ]
        .map(|v| vec![v])
    );
}

#[test]
fn no_anchor_and_one_null_anchor_differ() {
    let empty = "query q:\n    let walk:\n        recursive union all limit 0:\n            anchor\n            step\n    from walk\n    select vertex, depth\n";
    let p = parse_source(empty, None);
    let layers = locals(&p);
    let RelationBody::SelectBody(body) = layers[1].body else {
        panic!("expected empty filter")
    };
    let filter = p.nodes.get(body).where_clause.unwrap();
    let Expr::LiteralExpr(k) = p.nodes.get(filter).expression else {
        panic!("expected false")
    };
    assert!(matches!(p.nodes.get(k).value, LiteralValue::Bool(false)));
    let null = parse_source(&empty.replace("anchor", "anchor None"), None);
    assert_eq!(values(&null), [vec![None, Some(0)]]);
    let zero = parse_source(&GRAPH.replace("limit 3", "limit 0"), None);
    assert_eq!(values(&zero), [vec![Some(1), Some(0)]]);
}

#[test]
fn physical_layers_are_separate_and_previous_only() {
    for depth in [0_usize, 1, 3, 8, 12] {
        let p = parse_source(&SOURCES.replace("limit 3", &format!("limit {depth}")), None);
        let defs = locals(&p);
        let (last, layers) = defs.split_last().unwrap();
        assert_eq!(last.name, "walk");
        let RelationBody::SetOperationBody(id) = last.body else {
            panic!("expected a union")
        };
        let union = p.nodes.get(id);
        assert_eq!(union.operator_span.column, 19);
        assert_eq!(union.operands.len(), depth.max(1) + 1);
        assert_eq!(layers.len(), union.operands.len());
        for (i, (&operand, step)) in union.operands.iter().zip(layers).enumerate() {
            assert_eq!(p.nodes.get(operand).relation_name, step.name);
            let RelationBody::SelectBody(id) = step.body else {
                panic!("expected a layer")
            };
            let layer = p.nodes.get(id);
            assert_eq!(layer.where_clause.is_some(), i > depth);
            let pietto_ast::ast_nodes::SelectFrom::FromClause(from) = layer.from_clause else {
                panic!("expected a direct source")
            };
            assert_eq!(
                p.nodes.get(from).source_name,
                if i == 0 { "seeds" } else { &layers[i - 1].name }
            );
            if i > 0 {
                assert_eq!(
                    p.nodes.get(layer.join_clauses[0]).target_relation_name,
                    "edges"
                );
            }
        }
    }
}

#[test]
fn a_table_fixed_point_keeps_the_edge_key_private() {
    let file = SOURCES
        .replace("all limit 3", "distinct")
        .replace(", depth", "");
    let p = parse_source(&file, None);
    let defs = locals(&p);
    let (walk, layers) = defs.split_last().unwrap();
    let RelationBody::SelectBody(project) = walk.body else {
        panic!("expected the vertex projection")
    };
    assert_eq!(p.nodes.get(project).select_items.len(), 1);
    let RelationBody::SetOperationBody(id) = layers.last().unwrap().body else {
        panic!("expected the fixed point")
    };
    let set = p.nodes.get(id);
    assert_eq!(set.kind.value(), "recursive_union");
    assert_eq!(set.quantifier.unwrap().value(), "distinct");
    assert_eq!(set.operands.len(), 2);
    assert_eq!(set.operator_span.column, 19);
}

#[test]
fn a_table_distance_starts_below_the_count_of_the_reached_vertices() {
    let file = SOURCES
        .replace("all limit 3", "distinct as distances")
        .replace(", depth", ", distance");
    let p = parse_source(&file, None);
    let defs = locals(&p);
    let [seeds, edges, reached, total, starts, steps, visits, walk] = defs.as_slice() else {
        panic!("expected the private layers and one public walk")
    };
    let select = |layer: &LetRelationDef| {
        let RelationBody::SelectBody(id) = layer.body else {
            panic!("expected a projection")
        };
        p.nodes.get(id)
    };
    let source = |layer: &LetRelationDef| {
        let pietto_ast::ast_nodes::SelectFrom::FromClause(from) = select(layer).from_clause else {
            panic!("expected a direct input")
        };
        p.nodes.get(from).source_name.clone()
    };
    let joined = |layer: &LetRelationDef| -> Vec<String> {
        let joins = select(layer).join_clauses.iter();
        joins
            .map(|&join| p.nodes.get(join).target_relation_name.clone())
            .collect()
    };
    // The first walk gives each reached vertex once, and the second one distances.
    for (layer, inputs) in [(reached, [seeds, edges]), (visits, [starts, steps])] {
        let RelationBody::SetOperationBody(id) = layer.body else {
            panic!("expected a recursive union")
        };
        let set = p.nodes.get(id);
        assert_eq!(set.kind.value(), "recursive_union");
        assert_eq!(set.quantifier.unwrap().value(), "distinct");
        for (&operand, input) in set.operands.iter().zip(inputs) {
            assert_eq!(p.nodes.get(operand).relation_name, input.name);
        }
    }
    assert_eq!([source(seeds), source(edges)], ["seeds", "edges"]);
    let [target, key] = select(edges).select_items.as_slice() else {
        panic!("expected both edge endpoints")
    };
    let (src, dst) = (&p.nodes.get(*key).span, &p.nodes.get(*target).span);
    assert_eq!((src.column, dst.column), (18, 29));
    let scope = &edges.span;
    assert!((scope.line, scope.column) <= (src.line, src.column));
    assert!((dst.end_line, dst.end_column) <= (scope.end_line, scope.end_column));
    // Only the seeds and the result read the count. A step reads its edges alone.
    assert_eq!(source(total), reached.name);
    let Expr::BinaryExpr(less) = p.nodes.get(select(total).select_items[0]).expression else {
        panic!("expected 1 less the count")
    };
    assert_eq!(p.nodes.get(less).operator, "-");
    let Expr::CallExpr(count) = p.nodes.get(less).right else {
        panic!("expected a count")
    };
    assert!(p.nodes.get(count).arguments.is_empty());
    assert_eq!([source(starts), source(steps)], ["seeds", "edges"]);
    assert_eq!(joined(starts), [total.name.as_str()]);
    assert!(joined(steps).is_empty());
    let Expr::LiteralExpr(end) = p.nodes.get(select(steps).select_items[2]).expression else {
        panic!("expected the end of the steps")
    };
    assert!(
        matches!(&p.nodes.get(end).value, LiteralValue::Int(n) if n.decimal_unlimited() == "0")
    );
    assert_eq!(walk.name, "walk");
    assert_eq!(
        (source(walk), joined(walk)),
        (visits.name.clone(), vec![total.name.clone()])
    );
    let projection = select(walk);
    assert!(projection.group_by_clause.is_some());
    assert_eq!(projection.select_items.len(), 2);
    assert_eq!(
        p.nodes.get(projection.select_items[1]).alias.as_deref(),
        Some("distance")
    );
}

#[test]
fn a_table_distance_with_a_limit_ends_its_steps_there() {
    for limit in [0, 3, 12] {
        let file = SOURCES
            .replace("limit 3", &format!("limit {limit} as distances"))
            .replace(", depth", ", distance");
        let p = parse_source(&file, None);
        let defs = locals(&p);
        let [seeds, edges, visits, walk] = defs.as_slice() else {
            panic!("expected the private layers and one public walk")
        };
        let RelationBody::SetOperationBody(id) = visits.body else {
            panic!("expected a recursive union")
        };
        let set = p.nodes.get(id);
        assert_eq!(set.kind.value(), "recursive_union");
        assert_eq!(set.quantifier.unwrap().value(), "distinct");
        for ((&operand, input), number) in set.operands.iter().zip([seeds, edges]).zip([0, limit]) {
            assert_eq!(p.nodes.get(operand).relation_name, input.name);
            let RelationBody::SelectBody(id) = input.body else {
                panic!("expected a projection")
            };
            let input = p.nodes.get(id);
            assert!(input.join_clauses.is_empty() && input.where_clause.is_none());
            let Expr::LiteralExpr(id) = p.nodes.get(input.select_items[2]).expression else {
                panic!("expected a written distance")
            };
            assert!(matches!(&p.nodes.get(id).value,
                LiteralValue::Int(n) if n.decimal_unlimited() == number.to_string()));
        }
        assert_eq!(walk.name, "walk");
        let RelationBody::SelectBody(id) = walk.body else {
            panic!("expected the least distances")
        };
        let least = p.nodes.get(id);
        assert!(least.group_by_clause.is_some() && least.join_clauses.is_empty());
        let Expr::CallExpr(_) = p.nodes.get(least.select_items[1]).expression else {
            panic!("expected a plain minimum")
        };
    }
}

#[test]
fn malformed_bounds_sources_and_excess_work_fail_at_the_authored_line() {
    for (file, line) in [
        (GRAPH.replace("limit 3", "limit 257"), 3),
        (GRAPH.replace("limit 3", "limit 1.0"), 3),
        (GRAPH.replace("all limit 3", "all"), 3),
        (GRAPH.replace("all limit 3", "distinct limit 3"), 3),
        (GRAPH.replace("anchor 1", "anchor 9223372036854775808"), 4),
        (
            GRAPH.replace("step 4, 1", "step 4, -9223372036854775809"),
            9,
        ),
        (GRAPH.replace("step 4, 1", "step 4, 1.0"), 9),
        (GRAPH.replace("anchor 1", "anchor\n            anchor 1"), 4),
        (GRAPH.replace("step 4, 1", "step"), 9),
        (
            GRAPH
                .replace("limit 3", "limit 256")
                .replace("step 4, 1", "step 4, 1\n            step 4, 1"),
            6,
        ),
        (SOURCES.replace("limit 3", "limit 13"), 13),
        (SOURCES.replace("all limit 3", "distinct limit 8"), 13),
        (
            SOURCES
                .replace("all limit 3", "distinct")
                .replace("edges.src", "1"),
            15,
        ),
        (SOURCES.replace("seeds.id", "missing.id"), 14),
        (SOURCES.replace("edges.dst", "seeds.id"), 15),
        (SOURCES.replace("src: Int", "src: Text"), 15),
    ] {
        let parsed = parse_source(&file, None);
        assert!(parsed.ast.is_none(), "{file}");
        assert_eq!(parsed.diagnostics[0].code, "PIE-P1000", "{file}");
        assert_eq!(parsed.diagnostics[0].location.line, line, "{file}");
    }
}
